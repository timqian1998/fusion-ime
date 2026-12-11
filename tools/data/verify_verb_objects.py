"""Compare release CLIs on complete verb–object spellings with the installed pack."""

import argparse
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

from .chinese import HAN_RUN
from .storage import ROOT, cache_home, read_tsv, write_tsv
from .verify_common_words import evaluate
from .verify_zh_internet import EVAL_HEADER

CASES = ROOT / "data/zh_verb_object.tsv"
SPLITS = ("dev", "holdout")


def probes(cases, scheme, codes):
    for index, (split, verb, noun, reading) in enumerate(cases, 1):
        keys = pinyin_keys(reading, scheme, codes)
        yield (split, str(index), scheme, keys, verb + noun, "zh", "top1", "ranked",
               "", "0", "", "", "", "T71", "")


def load_cases(path, codes):
    seen = set()
    for split, verb, noun, pinyin in read_tsv(path):
        reading = reading_syllables(pinyin)
        if (split not in SPLITS or not 1 <= len(verb) <= 2 or not noun
                or not HAN_RUN.fullmatch(verb + noun) or len(reading) != len(verb + noun)
                or any(not set(reading).issubset(codes[scheme]) for scheme in SCHEMES)
                or verb + noun in seen):
            raise ValueError(f"Invalid or duplicate case: {split}, {verb}, {noun}, {pinyin}")
        seen.add(verb + noun)
        yield split, verb, noun, reading


def compare(before, after, output, splits):
    codes = pinyin_codes()
    cases = [case for case in load_cases(CASES, codes) if case[0] in splits]
    dictionary = cache_home() / "dict"
    failures = []
    for scheme in SCHEMES:
        rows = list(probes(cases, scheme, codes))
        path = output / f"{scheme}-probes.tsv"
        write_tsv(path, EVAL_HEADER, rows)
        old = evaluate(before, dictionary, output, scheme, path, rows)
        new = evaluate(after, dictionary, output, scheme, path, rows) if after else old
        results = list(zip(rows, old, new, strict=True))
        for split in splits:
            group = [result for result in results if result[0][0] == split]
            counts = [sum(row[column][1] == 1 for row in group) for column in (1, 2)]
            print(f"{scheme} {split}: {counts[0]}/{len(group)} -> {counts[1]}/{len(group)}",
                  flush=True)
        for row, (old_first, old_rank), (new_first, new_rank) in results:
            if old_rank != 1 or new_rank != 1:
                failures.append((scheme, row[0], row[3], row[4], old_first, old_rank or "",
                                 new_first, new_rank or ""))
    write_tsv(output / "failures.tsv", ("scheme", "split", "keys", "expected", "before",
              "before_rank", "after", "after_rank"), failures)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--after", type=Path)
    parser.add_argument("--split", choices=(*SPLITS, "all"), default="all")
    args = parser.parse_args()
    compare(args.before.resolve(), args.after.resolve() if args.after else None,
            args.output.resolve(), SPLITS if args.split == "all" else (args.split,))
