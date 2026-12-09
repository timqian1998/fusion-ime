"""Measure an independent famous-person test set with the three-language ranking."""

import argparse
import json
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, romaji_codes, romaji_keys

from .storage import ROOT, cache_home, read_tsv, write_tsv
from .verify_zh_internet import EVAL_HEADER, first_candidates, run

CASES = ROOT / "data/famous_people_cases.tsv"
HOLDOUT = ROOT / "data/famous_people_holdout.tsv"


def case_rows(scheme, path=CASES):
    pinyin = pinyin_codes()
    romaji = romaji_codes()
    for index, (language, category, name, reading) in enumerate(read_tsv(path), 1):
        if language == "zh":
            keys = pinyin_keys(reading.split(), scheme, pinyin)
        elif language == "ja":
            keys = romaji_keys(reading, romaji)
        else:
            keys = reading
        if not keys:
            raise ValueError(f"{name}: invalid reading {reading!r}")
        yield (f"names_{language}", str(index), scheme, keys, name, language, "top1",
               "ranked", "", "0", "", "", "", category, "")


def measure(cli, dictionary, output, cases=CASES):
    header = ("language", "category", "name", "keys", "first", "rank9")
    for scheme in SCHEMES:
        probes = list(case_rows(scheme, cases))
        path = output / f"{scheme}-cases.tsv"
        write_tsv(path, EVAL_HEADER, probes)
        result = run(cli, output, "eval", "--set", path, "--scheme", scheme, "--dict", "full",
                     "--dict-dir", dictionary)
        record_path = Path(result.strip().splitlines()[-1].removeprefix("Run directory: "))
        record = json.loads((record_path / "run.json").read_text(encoding="utf-8"))
        rows = [(row[5], row[13], row[4], row[3], first, rank or "")
                for row, (first, rank) in zip(probes, first_candidates(probes, record), strict=True)]
        write_tsv(output / f"{scheme}-results.tsv", header, rows)
        write_tsv(output / f"{scheme}-missing.tsv", header, (row for row in rows if not row[-1]))
        for language in ("zh", "ja", "en"):
            subset = [row for row in rows if row[0] == language]
            print(f"{scheme} {language}: page {sum(bool(row[-1]) for row in subset)}/{len(subset)}, "
                  f"top 1 {sum(row[-1] == 1 for row in subset)}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--dict-dir", type=Path, default=cache_home() / "dict")
    parser.add_argument("--cases", type=Path, default=CASES)
    args = parser.parse_args()
    measure(args.cli.resolve(), args.dict_dir.resolve(), args.output.resolve(), args.cases)
