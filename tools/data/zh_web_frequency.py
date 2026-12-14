"""Find Chinese word candidates by document dispersion, cohesion and boundaries."""

import argparse
import gzip
import json
import math
import re
import unicodedata
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from hashlib import blake2b, sha256
from pathlib import Path
from urllib.parse import urlsplit

from .storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from .zh_common_frequency import lexical_form
from .zh_modern import simplify_characters

PREPARED = "documents.json"
HASH_BASE = 1000003
BLOCK = 3_000_000
CONTEXT_BUCKETS = 16  # zero is reserved for paragraph/punctuation boundaries
HAN = re.compile(r"[\u3400-\u9fff]+")
BOILERPLATE = re.compile(
    r"^(?:广告|广告位|免责声明|版权所有|版权声明|网站地图|友情链接|联系我们|"
    r"相关推荐|相关阅读|上一篇|下一篇|点击查看|本文来源|本文原标题|温馨提示)[：:\s]"
)
PROMOTIONAL = re.compile(
    r"高颜值|无水印|高清完整版|免费观看|无码|国产剧情|极品|"
    r"啪啪|爆操|嫩模|巨乳|嫩穴|抽插|白虎妹|道具自慰|收费大秀|成人视频|"
    r"小说最新章节|免费小说阅读|在线免费观看|下载安装包|全站资源免费下载"
)
SITE_DOC_CAP = 1500
TEMPLATE_CAP = 8
FREQUENCY_HEADER = ("word", "documents", "per_million_han", "left_entropy", "right_entropy",
                    "cohesion", "candidate")
COLLOQUIAL_PROBES = {"知道了", "真的假的", "有道理"}


def site_name(host):
    parts = host.rstrip(".").lower().split(".")
    count = 3 if ".".join(parts[-2:]) in {"com.cn", "org.cn", "net.cn", "gov.cn", "edu.cn",
                                           "com.hk", "com.tw", "co.uk", "co.jp"} else 2
    return ".".join(parts[-count:])


def prose(text, conversion):
    """Keep Chinese spans in natural-text lines and preserve every boundary."""
    if len(set(PROMOTIONAL.findall(text[:12_000]))) >= 3:
        return []
    lines = []
    for line in uncoded_lines(text):
        if not BOILERPLATE.match(line):
            tokens = HAN.findall(line.translate(conversion))
            count = sum(map(len, tokens))
            if count >= 12 and count >= len(line) * 0.48:
                lines.append((" ".join(tokens), count))
    return lines


def uncoded_lines(text):
    return dict.fromkeys(unicodedata.normalize("NFKC", line.strip())
                         for line in text.splitlines() if line.strip())


def prepare(corpus, output, conversion, additional_corpora=(), sample_path=None):
    """Deduplicate across shards before hashing whole documents into the two folds."""
    manifests = [(directory, (directory / "manifest.json").read_bytes())
                 for directory in (corpus, *additional_corpora)]
    output.mkdir(parents=True, exist_ok=True)
    totals = {"train": Counter(), "holdout": Counter()}
    owners, urls = set(), set()
    sites, templates = Counter(), Counter()
    blocks = {split: [] for split in totals}
    buffers = {split: [] for split in totals}
    sizes = Counter()

    def flush(split):
        path = output / f"{split}-{len(blocks[split]):04d}.jsonl.gz"
        with gzip.open(path, "wt", encoding="utf-8", compresslevel=1, newline="\n") as stream:
            for row in buffers[split]:
                stream.write(json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n")
        blocks[split].append(path.name)
        buffers[split].clear()
        sizes[split] = 0

    def accept_shard(path, shard):
        with path.open("rb") as stream:
            if sha256(stream.read()).hexdigest() != shard["sample_sha256"]:
                raise ValueError(f"Sample digest mismatch: {path}")
        with gzip.open(path, "rt", encoding="utf-8") as stream:
            for line in stream:
                _, url, text = json.loads(line)
                try:
                    parsed = urlsplit(url)
                    host = parsed.hostname
                except ValueError:
                    continue
                if not host:
                    continue
                site = site_name(host)
                address = host, parsed.path.rstrip("/")
                if address in urls or sites[site] >= SITE_DOC_CAP:
                    continue
                lines = prose(text, conversion)
                if sum(count for _, count in lines) < 80:
                    continue
                signature = blake2b("\n".join(line for line, _ in lines).encode(),
                                    digest_size=16).digest()
                if signature in owners:
                    continue
                # Frequency is per document. Suppress recurring short lines on a site,
                # such as navigation, catalog labels, and promotional footers.
                kept, han = [], 0
                for content, count in lines:
                    if count < 100:
                        template = site, blake2b(content.encode(), digest_size=8).digest()
                        templates[template] += 1
                        if templates[template] > TEMPLATE_CAP:
                            continue
                    kept.append(content)
                    han += count
                if han < 80:
                    continue
                owners.add(signature)
                urls.add(address)
                sites[site] += 1
                split = "holdout" if int.from_bytes(signature[:8], "little") % 20 == 0 else "train"
                # Smaller, disjoint document sample used only to propose n-grams.
                proposal = split == "holdout" or int.from_bytes(signature[8:], "little") % 5 == 0
                cleaned = " ".join(kept)
                buffers[split].append((proposal, cleaned))
                sizes[split] += len(cleaned)
                totals[split].update(documents=1, han=han)
                if sizes[split] >= BLOCK:
                    flush(split)
        print("Prepared", shard["sample"], {fold: dict(values) for fold, values in totals.items()},
              flush=True)
    for directory, manifest in manifests:
        for shard in json.loads(manifest)["shards"]:
            path = directory / shard["sample"]
            accept_shard(sample_path(path) if sample_path else path, shard)
    for split in blocks:
        if buffers[split]:
            flush(split)
    write_json(output / PREPARED, {"manifest_sha256": sha256(manifests[0][1]).hexdigest(),
                                   **({"additional_manifests_sha256": [sha256(data).hexdigest()
                                                                     for _, data in manifests[1:]]}
                                      if additional_corpora else {}),
                                   "totals": totals, "sites": len(sites), "blocks": blocks})


def read_block(paths, proposal_only=False):
    import numpy as np

    texts = []
    for path in paths:
        with gzip.open(path, "rt", encoding="utf-8") as stream:
            for line in stream:
                proposal, text = json.loads(line)
                if proposal or not proposal_only:
                    texts.append(text)
    merged = " ".join(texts)
    chars = np.frombuffer(merged.encode("utf-32-le"), dtype="<u4")
    lengths = np.array([len(text) + 1 for text in texts], dtype=np.int32)
    return chars, lengths


def windows(chars, max_length=6):
    """Vectorized rolling keys. A window cannot cross a non-Han boundary."""
    import numpy as np

    key = chars.astype(np.uint64)
    valid = chars != 32
    for length in range(2, min(max_length, len(chars)) + 1):
        end = chars[length - 1:]
        key = key[:-1] * HASH_BASE + end
        valid = valid[:-1] & (end != 32)
        positions = np.flatnonzero(valid)
        yield length, key[positions], positions


def word_key(word):
    key = 0
    for char in word:
        key = (key * HASH_BASE + ord(char)) & ((1 << 64) - 1)
    return key


def proposals(paths):
    import numpy as np

    chars, _ = read_block(paths, proposal_only=True)
    if len(chars) < 6:
        return Counter()
    result = Counter()
    for length, keys, positions in windows(chars):
        _, indices, counts = np.unique(keys, return_index=True, return_counts=True)
        frequent = counts >= 3
        for index, count in zip(positions[indices[frequent]].tolist(), counts[frequent].tolist()):
            result[chars[index:index + length].tobytes().decode("utf-32-le")] += count
    return result


def bucket(keys, mask):
    return (((keys ^ (keys >> 32)) * 11400714819323198485) & mask).astype("intp")


class WordIndex:
    """Vectorized open-addressing table for checking the proposal set in every document."""

    def __init__(self, words):
        import numpy as np

        self.words = words
        self.max_length = max(map(len, words), default=2)
        keys = np.array([word_key(word) for word in words], dtype=np.uint64)
        if len(np.unique(keys)) != len(keys) or np.any(keys == 0):
            raise ValueError("Candidate rolling-key collision")
        self.mask = (1 << (max(1, len(words)) * 5).bit_length()) - 1
        self.keys = np.zeros(self.mask + 1, np.uint64)
        self.ids = np.zeros(self.mask + 1, np.int32)
        pending = np.arange(len(words))
        slots = bucket(keys, self.mask)
        while pending.size:
            current = slots[pending]
            free = self.keys[current] == 0
            available = pending[free]
            _, first = np.unique(slots[available], return_index=True)
            inserted = available[first]
            self.keys[slots[inserted]] = keys[inserted]
            self.ids[slots[inserted]] = inserted
            keep = np.ones(pending.size, dtype=bool)
            keep[np.searchsorted(pending, inserted)] = False
            pending = pending[keep]
            slots[pending] = (slots[pending] + 1) & self.mask

    def find(self, keys):
        import numpy as np

        slots = bucket(keys, self.mask)
        pending = np.arange(len(keys))
        while pending.size:
            current = slots[pending]
            matches = self.keys[current] == keys[pending]
            yield pending[matches], self.ids[current[matches]]
            pending = pending[~matches & (self.keys[current] != 0)]
            slots[pending] = (slots[pending] + 1) & self.mask


def hit_counts(packed):
    import numpy as np

    return np.unique((np.unique(packed) >> 32).astype(np.intp), return_counts=True)


def scan(path, index):
    import numpy as np

    chars, lengths = read_block([path])
    docs = np.repeat(np.arange(len(lengths), dtype=np.uint64), lengths)[:-1]
    # Count the characters for the cohesion denominator, one hit per document.
    han = chars != 32
    char_docs = np.unique((chars[han].astype(np.uint64) << 32) | docs[han])
    characters = np.bincount((char_docs >> 32).astype(np.intp), minlength=0xa000)
    results = []
    starts = np.flatnonzero((chars[:-1] != 32) & (chars[1:] != 32))
    keys = chars[starts].astype(np.uint64) * HASH_BASE + chars[starts + 1]
    for length in range(2, index.max_length + 1):
        matches = [(found, ids) for found, ids in index.find(keys) if found.size]
        if not matches:
            break
        found, ids = (np.concatenate(arrays) for arrays in zip(*matches))
        positions = starts[found]
        document_ids = docs[positions]
        ids = ids.astype(np.uint64)
        frequencies = hit_counts((ids << 32) | document_ids)
        boundary = []
        for offset in (-1, length):
            bins = contexts(chars, positions + offset)
            boundary.append(hit_counts(((ids * CONTEXT_BUCKETS + bins) << 32) | document_ids))
        results.append((frequencies, boundary))
        # The index is closed under prefixes, so a longer hit must start at
        # a shorter hit. Drop everything else before probing the next length.
        reaches = np.flatnonzero(positions + length < len(chars))
        next_chars = chars[positions[reaches] + length]
        valid = next_chars != 32
        starts = positions[reaches[valid]]
        keys = keys[found[reaches[valid]]] * HASH_BASE + next_chars[valid]
    return characters, results


def contexts(chars, positions):
    import numpy as np

    values = chars[positions.clip(0, len(chars) - 1)]
    bucket_id = 1 + ((values ^ (values >> 4)) % (CONTEXT_BUCKETS - 1))
    return np.where((positions < 0) | (positions >= len(chars)) | (values == 32), 0, bucket_id)


def fitted_stats(blocks, words, workers):
    import numpy as np

    index = WordIndex(words)
    counts = np.zeros(len(words), np.int64)
    boundaries = np.zeros((2, len(words), CONTEXT_BUCKETS), np.int64)
    characters = np.zeros(0xa000, np.int64)
    with ThreadPoolExecutor(max_workers=workers) as pool:
        for first in range(0, len(blocks), workers):
            batch = blocks[first:first + workers]
            for frequencies, results in pool.map(lambda p: scan(p, index), batch):
                characters += frequencies
                for (ids, hits), boundary in results:
                    counts[ids] += hits
                    for side, (bins, occurrences) in enumerate(boundary):
                        boundaries[side].reshape(-1)[bins] += occurrences
            if first % (workers * 8) == 0:
                print("Counted", first + len(batch), "/", len(blocks), "blocks", flush=True)
    return counts, boundaries, characters


def entropy(counts):
    total = sum(counts)
    return -sum((count / total) * math.log2(count / total) for count in counts if count)


def rank(words, counts, boundaries, characters, totals):
    by_word = {word: int(count) for word, count in zip(words, counts)}
    for index in sorted(range(len(words)), key=lambda i: (-counts[i], words[i])):
        word, count = words[index], int(counts[index])
        if not count:
            break
        left, right = (entropy(side[index].tolist()) for side in boundaries)
        splits = []
        for cut in range(1, len(word)):
            a, b = word[:cut], word[cut:]
            x, y = (int(characters[ord(part)]) if len(part) == 1 else by_word.get(part, count)
                    for part in (a, b))
            splits.append(math.log2(count * totals["documents"] / (max(x, count) * max(y, count))))
        cohesion = min(splits)
        ppm = count * 1e6 / totals["han"]
        candidate = (len(word) <= 6 and lexical_form(word) and count >= 4 and cohesion >= 0.5
                     and min(left, right) >= 0.75 and max(left, right) >= 1.4)
        yield (word, count, f"{ppm:.8g}", f"{left:.4f}", f"{right:.4f}",
               f"{cohesion:.4f}", int(candidate))


def count_words(prepared, split, output, targets, workers):
    metadata = json.loads((prepared / PREPARED).read_text("utf-8"))
    blocks = [prepared / name for name in metadata["blocks"][split]]
    if not blocks:
        raise ValueError(f"No documents in {split} fold")
    # Group training blocks so each proposal batch sees several shards. Holdout
    # proposals are generated from its own documents, without the training targets.
    batch_size = 10 if split == "train" else 2
    batches = [blocks[start:start + batch_size] for start in range(0, len(blocks), batch_size)]
    pooled = Counter()
    with ThreadPoolExecutor(max_workers=min(workers, 4)) as pool:
        for part in pool.map(proposals, batches):
            pooled.update(part)
    max_words = 650_000 if split == "train" else 350_000
    selected = set(w for w, _ in pooled.most_common(max_words)) | targets
    subwords = {word[start:end] for word in selected for start in range(len(word))
                for end in range(start + 2, len(word) + 1) if end - start < len(word)}
    words = sorted(selected | subwords)
    del pooled
    print(split, len(words), "proposals and requested terms", flush=True)
    result = fitted_stats(blocks, words, workers)
    count = write_tsv(output, FREQUENCY_HEADER, rank(words, *result, metadata["totals"][split]))
    print(split, count, "terms with corpus evidence", flush=True)


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=home / "rebuild-t81b")
    subcommands = parser.add_subparsers(dest="command", required=True)
    subcommands.add_parser("prepare").add_argument("--corpus", type=Path)
    count = subcommands.add_parser("count")
    count.add_argument("split", choices=("train", "holdout"))
    count.add_argument("--workers", type=int, default=6)
    count.add_argument("--baseline", type=Path, default=home / "rebuild-t81/build/zh_lexicon_merged.tsv")
    count.add_argument("--review", type=Path, default=ROOT / "data/zh_daily_words.tsv")
    args = parser.parse_args()
    prepared = args.output / "prepared"
    if args.command == "prepare":
        with (home / "raw/TSCharacters.txt").open(encoding="utf-8") as stream:
            conversion = simplify_characters(stream)
        prepare(args.corpus or args.output / "corpus", prepared, conversion)
    else:
        targets = set()
        if args.split == "train":
            targets = {row[0] for row in read_tsv(args.baseline) if 2 <= len(row[0]) <= 6
                       and lexical_form(row[0])}
            targets.update(row[0] for row in read_tsv(args.review) if lexical_form(row[0]))
            targets.update(COLLOQUIAL_PROBES)
        count_words(prepared, args.split, args.output / f"{args.split}-frequency.tsv",
                    targets, max(1, args.workers))


if __name__ == "__main__":
    main()
