"""Measure the project-authored modern Chinese words against a full dictionary."""

import argparse
import json
from pathlib import Path

from tools.eval.encoding import pinyin_codes, pinyin_keys, reading_syllables

from .storage import cache_home, write_tsv
from .verify_zh_internet import EVAL_HEADER, first_candidates, probe, run
from .zh_modern_words import read_words

SCHEMES = ("quanpin", "xiaohe")
SEARCH_LIMIT = 512


def in_chinese_candidates(cli, home, scheme, keys, word):
    candidates = run(cli, home, "candidates", "--scheme", scheme, "--dict", "full",
                     "--limit", str(SEARCH_LIMIT), keys)
    return any(fields[0] == word for line in candidates.splitlines()[1:]
               if (fields := line.split(" | ", 1)[0].split(maxsplit=1)))


def measure(cli, home, output):
    codes = pinyin_codes()
    words = list(read_words())
    for scheme in SCHEMES:
        probes = [probe("zh_modern_words", word, scheme,
                        pinyin_keys(reading_syllables(reading), scheme, codes), word)
                  for word, reading, _ in words]
        path = output / f"{scheme}-cases.tsv"
        write_tsv(path, EVAL_HEADER, probes)
        result = run(cli, output, "eval", "--set", path, "--scheme", scheme, "--dict", "full",
                     "--dict-dir", home / "dict")
        record_path = Path(result.strip().splitlines()[-1].removeprefix("Run directory: "))
        record = json.loads((record_path / "run.json").read_text(encoding="utf-8"))
        results = []
        for row, (first, rank) in zip(probes, first_candidates(probes, record), strict=True):
            word, keys = row[1], row[3]
            found = rank is not None or in_chinese_candidates(cli, home, scheme, keys, word)
            results.append((word, keys, first, rank or "", found))
        write_tsv(output / f"{scheme}-results.tsv", ("word", "keys", "first", "rank9", "found"),
                  results)
        print(f"{scheme}: first page {sum(bool(row[3]) for row in results)}/{len(results)}, "
              f"top 3 {sum(bool(row[3]) and row[3] <= 3 for row in results)}, "
              f"absent {sum(not row[4] for row in results)}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="Path to a release fusion-cli executable")
    parser.add_argument("output", type=Path, help="Directory for per-word results")
    args = parser.parse_args()
    measure(args.cli.resolve(), cache_home(), args.output.resolve())
