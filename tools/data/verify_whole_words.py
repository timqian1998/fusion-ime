"""Measure whole-word and opening-character ranks using the Release probe test.

Build each version with `cargo test --release -p fusion-cli --test whole_words
--no-run` and keep the two test executables. Use the same probe test source and
dictionary for both versions. Run from the repository root with `python -B -m
tools.data.verify_whole_words BEFORE AFTER OUTPUT`.
"""

import argparse
from collections import defaultdict
from dataclasses import dataclass
import json
import os
from pathlib import Path
import subprocess

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

from .chinese import HAN_RUN
from .storage import cache_home, read_tsv, write_tsv


SAMPLES = {
    "jiui": "ji shi", "xnuu": "xiao shu", "uiui": "shi shi", "yiui": "yi shi",
    "uiji": "shi ji", "gsui": "gong shi", "xkui": "xing shi",
    "uzxiuc": "shou xi shao", "whyi": "wang yi", "lqdehx": "liu de hua",
}


@dataclass(frozen=True)
class Request:
    scheme: str
    keys: str
    languages: str
    mode: str

    def row(self):
        return self.scheme, self.keys, self.languages, self.mode


def readings(lexicon, codes, threshold):
    homophones = defaultdict(set)
    words = defaultdict(set)
    characters = defaultdict(dict)
    for text, pronunciation, value, source in read_tsv(lexicon):
        reading = reading_syllables(pronunciation)
        if (len(reading) != len(text) or len(reading) not in (1, 2)
                or not HAN_RUN.fullmatch(text)
                or not all(all(s in codes[scheme] for s in reading) for scheme in SCHEMES)):
            continue
        frequency = abs(float(value))
        if len(reading) == 1:
            if frequency >= 0.000_002:
                previous = characters[reading[0]].get(text, 0)
                characters[reading[0]][text] = max(previous, frequency)
        else:
            homophones[reading].add(text)
            # Match the dictionary compiler's whole_input_only flag. A name
            # also found in the base lexicon still has ordinary word evidence.
            if (frequency >= threshold and not source.endswith(";whole-input-only")
                    and source != "wikidata-famous-people"):
                words[reading].add(text)
    top_characters = {
        syllable: sorted(values, key=lambda text: (-values[text], text))[:10]
        for syllable, values in characters.items()
    }
    return sorted(key for key, texts in homophones.items() if len(texts) > 3), words, top_characters


def run(binary, output, dictionary, requests, label):
    request_path = output / "requests.tsv"
    result_path = output / f"{label}.jsonl"
    request_path.write_text("".join("\t".join(r.row()) + "\n" for r in requests), encoding="utf-8")
    env = os.environ | {
        "FUSION_WORD_PROBE_INPUT": str(request_path.resolve()),
        "FUSION_WORD_PROBE_OUTPUT": str(result_path.resolve()),
        "FUSION_WORD_PROBE_DICT": str(dictionary.resolve()),
    }
    subprocess.run([str(binary.resolve()), "--ignored", "--exact", "whole_word_probe"],
                   env=env, check=True)
    with result_path.open(encoding="utf-8") as results:
        return dict(zip(requests, map(json.loads, results), strict=True))


def measure(groups, words, characters, codes, old, new, output):
    changes = []
    details = []
    for scheme in SCHEMES:
        counts = [defaultdict(int), defaultdict(int)]
        for reading in groups:
            keys = pinyin_keys(reading, scheme, codes)
            request = Request(scheme, keys, "zh", "words")
            before, after = old[request], new[request]
            for result, stats in zip((before, after), counts, strict=True):
                ranks = {text: index for index, text in enumerate(result, 1)}
                first_character = next((index for text, index in ranks.items() if len(text) == 1),
                                       len(result) + 1)
                for text in sorted(words[reading]):
                    rank = ranks.get(text)
                    stats["targets"] += 1
                    if rank is None:
                        stats["missing"] += 1
                    else:
                        stats["sum"] += rank
                        stats["worst"] = max(stats["worst"], rank)
                        stats["behind"] += rank > first_character
                    if result is after and (rank is None or rank > first_character):
                        details.append((scheme, keys, " ".join(reading), text,
                                        rank or "", first_character))
            prior = {text: index for index, text in enumerate(before, 1)}
            final = {text: index for index, text in enumerate(after, 1)}
            for text in characters.get(reading[0], ()):
                if text in prior and text in final and final[text] != prior[text]:
                    changes.append((scheme, keys, " ".join(reading), text, prior[text], final[text],
                                    final[text] - prior[text], len(words[reading])))
        print(f"{scheme}: {len(groups):,} readings, {counts[0]['targets']:,} words")
        for label, stats in zip(("before", "after"), counts, strict=True):
            mean = stats["sum"] / max(1, stats["targets"] - stats["missing"])
            print(f"  {label}: {stats['behind']} behind, {stats['missing']} missing, "
                  f"mean {mean:.2f}, worst {stats['worst']}")
    changes.sort(key=lambda row: (-row[6], row[0], row[1], row[3]))
    write_tsv(output / "character-changes.tsv",
              ("scheme", "keys", "reading", "character", "before", "after", "change", "words"),
              changes)
    write_tsv(output / "whole-word-exceptions.tsv",
              ("scheme", "keys", "reading", "word", "rank", "first_character"), details)
    return len(details)


def write_samples(codes, old, new, output):
    rows = []
    for name, reading in SAMPLES.items():
        for scheme in SCHEMES:
            keys = pinyin_keys(reading.split(), scheme, codes)
            for stage, results in (("before", old), ("after", new)):
                zh = results[Request(scheme, keys, "zh", "sample")]["candidates"]
                pages = results[Request(scheme, keys, "all", "sample")]["pages"]
                rows.append((name, scheme, keys, stage, "、".join(c["text"] for c in zh[:30]),
                             *("、".join(f"{c['text']} [{c['language']}]" for c in page)
                               for page in pages)))
    write_tsv(output / "samples.tsv",
              ("sample", "scheme", "keys", "stage", "zh30", "all_page1", "all_page2"), rows)


def sample_requests(codes, mode):
    return dict.fromkeys(Request(scheme, pinyin_keys(reading.split(), scheme, codes), languages, mode)
                         for reading in SAMPLES.values() for scheme in SCHEMES
                         for languages in ("zh", "all"))


def measure_paging(old, new, output):
    rows = []
    for request, before in old.items():
        for direction, offset in (("down", 0), ("up", 1)):
            columns = []
            for timings in (before, new[request]):
                values = sorted(timings[offset::2])
                columns.extend(round(values[(len(values) * q + 99) // 100 - 1] / 1_000_000, 4)
                               for q in (50, 95))
            rows.append((request.scheme, request.keys, request.languages, direction, *columns))
    write_tsv(output / "page-turns.tsv",
              ("scheme", "keys", "languages", "direction", "before_p50_ms", "before_p95_ms",
               "after_p50_ms", "after_p95_ms"), rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--dict-dir", type=Path, default=cache_home() / "rebuild-t74/dict")
    parser.add_argument("--lexicon", type=Path,
                        default=cache_home() / "rebuild-t74/build/zh_lexicon_merged.tsv")
    parser.add_argument("--threshold-ppb", type=int, default=400)
    parser.add_argument("--paging-only", action="store_true", help="time page turns in the shared session")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    codes = pinyin_codes()
    if args.paging_only:
        requests = sample_requests(codes, "paging")
        old = run(args.before, args.output, args.dict_dir, requests, "before")
        new = run(args.after, args.output, args.dict_dir, requests, "after")
        measure_paging(old, new, args.output)
        return 0
    groups, words, characters = readings(args.lexicon, codes, args.threshold_ppb / 1_000_000_000)
    requests = dict.fromkeys(Request(scheme, pinyin_keys(reading, scheme, codes), "zh", "words")
                             for scheme in SCHEMES for reading in groups)
    requests.update(sample_requests(codes, "sample"))
    old = run(args.before, args.output, args.dict_dir, requests, "before")
    new = run(args.after, args.output, args.dict_dir, requests, "after")
    exceptions = measure(groups, words, characters, codes, old, new, args.output)
    write_samples(codes, old, new, args.output)
    return int(exceptions != 0)


if __name__ == "__main__":
    raise SystemExit(main())
