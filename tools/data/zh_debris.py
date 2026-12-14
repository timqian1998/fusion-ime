"""Find Chinese vocabulary in boundaries of a fixed unigram segmentation."""

import argparse
import gzip
import json
import math
import pickle
import subprocess
import sys
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
from heapq import merge, nsmallest
from itertools import islice
from pathlib import Path
from uuid import uuid4

from .storage import atomic_open, cache_home, read_tsv, write_json, write_tsv
from .zh_common_frequency import WHOLE_INPUT_ONLY
from .zh_modern import simplify_characters
from .zh_web_frequency import PREPARED, entropy, prepare
from .zh_web_words import traditional_characters

MAX_WORD = 6
PARTITIONS = 128
PARTICLES = frozenset("的了是在和被把着与及且而或并但之其将该所于吗呀呢吧啊么地得")
HEADER = ("word", "documents", "occurrences", "per_million_han", "segments", "pmi",
          "left_entropy", "right_entropy", "left_neighbor", "left_share",
          "right_neighbor", "right_share", "extension")
_cut = None
_known = _traditional = _target = frozenset()


class Segmenter:
    def __init__(self, rows):
        self.scores = {}
        for word, pinyin, frequency, source in rows:
            if source.endswith(WHOLE_INPUT_ONLY) or len(word) != len(pinyin.split()):
                continue
            if not all("\u3400" <= char <= "\u9fff" for char in word):
                continue
            score = math.log(max(float(frequency), 2e-9))
            self.scores[word] = max(self.scores.get(word, -math.inf), score)
        self.max_length = defaultdict(lambda: 1)
        for word in self.scores:
            self.max_length[word[-1]] = max(self.max_length[word[-1]], len(word))
        self.cut = lru_cache(maxsize=50_000)(self._cut)

    def _cut(self, text):
        best = [0.0] * (len(text) + 1)
        previous = [0] * (len(text) + 1)
        scores = self.scores
        for end in range(1, len(text) + 1):
            start = end - 1
            score = best[start] + scores.get(text[start], -22.0)
            for offset in range(max(0, end - self.max_length.get(text[start], 1)), start):
                weight = scores.get(text[offset:end])
                if weight is not None and best[offset] + weight > score:
                    score, start = best[offset] + weight, offset
            best[end], previous[end] = score, start
        result = []
        end = len(text)
        while end:
            start = previous[end]
            result.append(text[start:end])
            end = start
        return tuple(reversed(result))


def windows(tokens):
    """Enumerate complete token windows inside a punctuation-delimited span."""
    for start, first in enumerate(tokens):
        if first in PARTICLES:
            continue
        word = ""
        for end in range(start, min(start + 3, len(tokens))):
            token = tokens[end]
            if token in PARTICLES:
                break
            word += token
            if len(word) > MAX_WORD:
                break
            if end > start:
                yield word, start, end + 1


def worker(lexicon, membership, traditional, target=None):
    global _cut, _known, _traditional, _target
    _traditional = frozenset(traditional_characters(traditional))
    _target = frozenset() if target is None else frozenset(target)
    if lexicon is not None:
        _cut = Segmenter(read_tsv(lexicon)).cut
        _known = (frozenset(row[0] for row in read_tsv(membership))
                  if membership else frozenset())


def propose(job):
    path, segmented = job
    counts, units = Counter(), Counter()
    with gzip.open(path, "rt", encoding="utf-8") as source, atomic_open(segmented, binary=True) as raw:
        with gzip.GzipFile(filename="", fileobj=raw, mode="wb", compresslevel=1, mtime=0) as out:
            for line in source:
                _, text = json.loads(line)
                found = set()
                spans = []
                for span in text.split():
                    tokens = _cut(span)
                    units.update(tokens)
                    found.update(word for word, _, _ in windows(tokens)
                                 if word not in _known and _traditional.isdisjoint(word))
                    spans.append(" ".join(tokens))
                counts.update(found)
                out.write(("\t".join(spans) + "\n").encode())
    return counts, units


def details(job):
    path, = job
    splits, left, right = context_counters()
    with gzip.open(path, "rt", encoding="utf-8") as source:
        for line in source:
            for span in line.rstrip("\n").split("\t"):
                tokens = span.split()
                for word, start, stop in windows(tokens):
                    if word in _target:
                        splits[tuple(tokens[start:stop])] += 1
                        left[word][tokens[start - 1] if start else ""] += 1
                        right[word][tokens[stop] if stop < len(tokens) else ""] += 1
    return splits, left, right


def context_counters():
    return Counter(), defaultdict(Counter), defaultdict(Counter)


def merge_contexts(totals, partial):
    totals[0].update(partial[0])
    for combined, batch in zip(totals[1:], partial[1:], strict=True):
        for word, counts in batch.items():
            combined[word].update(counts)


def rank(counts, units, splits, left, right, han):
    token_total = units.total()
    best_split, occurrences = {}, Counter()
    for tokens, count in splits.items():
        word = "".join(tokens)
        occurrences[word] += count
        previous = best_split.get(word)
        if previous is None or (count, tokens) > previous:
            best_split[word] = (count, tokens)
    for word in sorted(best_split, key=lambda form: (-counts[form], form)):
        count, tokens = best_split[word]
        pmi = math.log2(count * token_total ** (len(tokens) - 1) /
                        math.prod(units[token] for token in tokens))
        neighbors = []
        dispersion = []
        for side in (left[word], right[word]):
            neighbor, hits = min(side.items(), key=lambda item: (-item[1], item[0]))
            neighbors.append((neighbor, hits / occurrences[word]))
            dispersion.append(entropy(side.values()))
        (before, before_share), (after, after_share) = neighbors
        extension = ""
        for neighbor, share, longer in sorted(((before, before_share, before + word),
                                               (after, after_share, word + after)),
                                              key=lambda item: (-item[1], item[2])):
            if share > 0.5 and neighbor and neighbor not in PARTICLES:
                extension = longer
                break
        yield (word, counts[word], occurrences[word], f"{occurrences[word] * 1e6 / han:.8g}",
               " ".join(tokens), f"{pmi:.4f}", *(f"{value:.4f}" for value in dispersion),
               before, f"{before_share:.6f}", after, f"{after_share:.6f}", extension)


def worker_batches(specification):
    """Use files between workers so counting also runs in the Windows sandbox."""
    spec = json.loads(specification.read_text("utf-8"))
    lexicon, membership, traditional = (Path(value) if value else None for value in spec["paths"])
    if target := spec["targets"]:
        target = json.loads(Path(target).read_text("utf-8"))
    worker(lexicon, membership, traditional, target)
    task = propose if lexicon is not None else details
    for name, jobs in spec["batches"]:
        combined = (Counter(), Counter()) if lexicon is not None else context_counters()
        for job in jobs:
            result = task(tuple(map(Path, job)))
            if lexicon is not None:
                for total, counts in zip(combined, result, strict=True):
                    total.update(counts)
            else:
                merge_contexts(combined, result)
        with atomic_open(specification.parent / name, binary=True) as stream:
            if spec["partitioned"]:
                forms, tokens = combined
                pickle.dump(tokens, stream, protocol=pickle.HIGHEST_PROTOCOL)
                groups = [[] for _ in range(PARTITIONS)]
                for word, amount in forms.items():
                    index = (ord(word[0]) * 31 + ord(word[1])) % PARTITIONS
                    groups[index].append((word, amount))
                offsets = []
                for group in groups:
                    offsets.append(stream.tell())
                    pickle.dump(group, stream, protocol=pickle.HIGHEST_PROTOCOL)
                write_json(specification.parent / f"{name}.json", offsets)
            else:
                pickle.dump(combined, stream, protocol=pickle.HIGHEST_PROTOCOL)


def order(row):
    return -row[1], row[0]


def merge_top(scratch, batches, units, limit):
    offsets = [json.loads((scratch / f"{name}.json").read_text("utf-8")) for name, _ in batches]
    leaders = []
    for partition in range(PARTITIONS):
        forms = Counter()
        for (name, _), positions in zip(batches, offsets, strict=True):
            with (scratch / name).open("rb") as stream:
                if partition == 0:
                    units.update(pickle.load(stream))
                stream.seek(positions[partition])
                for word, count in pickle.load(stream):
                    forms[word] += count
        cutoff = leaders[-1][1] if len(leaders) == limit else 0
        eligible = (row for row in forms.items() if row[1] >= cutoff)
        local = nsmallest(limit, eligible, key=order)
        leaders = list(islice(merge(leaders, local, key=order), limit))
    return dict(leaders)


def collect(jobs, paths, output, workers, totals, label, targets=None, top_limit=0):
    scratch = output / f"count-{uuid4().hex}"
    scratch.mkdir(parents=True)
    try:
        iterator = iter(jobs)
        batches = []
        while batch := list(islice(iterator, 4)):
            batches.append((f"{len(batches):04}.pkl", [list(map(str, job)) for job in batch]))
        target_path = scratch / "targets.json"
        if targets:
            write_json(target_path, list(targets))

        def execute(index):
            specification = scratch / f"worker-{index}.json"
            owned = batches[index::workers]
            write_json(specification, {"paths": [str(path) if path else "" for path in paths],
                                       "targets": str(target_path) if targets else "", "batches": owned,
                                       "partitioned": bool(top_limit)})
            subprocess.run([sys.executable, "-B", "-m", "tools.data.zh_debris", "--worker", specification],
                           check=True)
            return owned

        with ThreadPoolExecutor(max_workers=workers) as pool:
            for index, owned in enumerate(pool.map(execute, range(min(workers, len(batches)))), 1):
                if top_limit:
                    print(label, "workers finished", index, flush=True)
                    continue
                for name, _ in owned:
                    path = scratch / name
                    with path.open("rb") as stream:
                        merge_contexts(totals, pickle.load(stream))
                    path.unlink()
                print(label, "workers merged", index, "forms", len(totals[0]), flush=True)
        if top_limit:
            return merge_top(scratch, batches, totals[0], top_limit)
    finally:
        for path in scratch.iterdir():
            path.unlink()
        scratch.rmdir()


def count(prepared, output, split, lexicon, membership, traditional, workers, limit):
    metadata = json.loads((prepared / PREPARED).read_text("utf-8"))
    blocks = [prepared / name for name in metadata["blocks"][split]]
    if not blocks:
        raise ValueError(f"No prepared documents in {split}")
    segmented = [output / "segments" / path.name for path in blocks]
    jobs = list(zip(blocks, segmented))
    units = Counter()
    targets = collect(jobs, (lexicon, membership, traditional), output, workers, (units,),
                      f"{split} segmentation", top_limit=limit)
    splits, left, right = context_counters()
    collect([(path,) for path in segmented], (None, None, traditional), output,
            workers, (splits, left, right), f"{split} context", targets)
    totals = metadata["totals"][split]
    records = write_tsv(output / f"{split}-segments.tsv", HEADER,
                        rank(targets, units, splits, left, right, totals["han"]))
    write_json(output / f"{split}-segments.json", {"totals": totals, "records": records})
    for path in segmented:
        path.unlink()


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=home / "rebuild-t81c")
    commands = parser.add_subparsers(dest="command", required=True)
    preparation = commands.add_parser("prepare")
    preparation.add_argument("corpus", nargs="+", type=Path)
    counting = commands.add_parser("count")
    counting.add_argument("split", choices=("train", "holdout"))
    counting.add_argument("--prepared", type=Path)
    counting.add_argument("--lexicon", type=Path, default=home / "rebuild-t80/build/zh_lexicon_merged.tsv")
    counting.add_argument("--membership", type=Path)
    counting.add_argument("--workers", type=int, default=8)
    counting.add_argument("--limit", type=int, default=200_000)
    args = parser.parse_args()
    output = args.output.resolve()
    if not output.is_relative_to(home / "rebuild-t81c"):
        parser.error("Output must be inside rebuild-t81c")
    traditional = home / "raw/TSCharacters.txt"
    if args.command == "prepare":
        with traditional.open(encoding="utf-8") as stream:
            conversion = simplify_characters(stream)
        prepare(args.corpus[0], output / "prepared", conversion, args.corpus[1:])
    else:
        if min(args.limit, args.workers) < 1 or (args.split == "holdout" and args.membership):
            parser.error("Use positive limits and no dictionary membership filter on holdout")
        count(args.prepared or output / "prepared", output, args.split, args.lexicon,
              args.membership, traditional, args.workers, args.limit)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--worker":
        worker_batches(Path(sys.argv[2]))
    else:
        main()
