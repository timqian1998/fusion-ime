"""Compare 2–4 character vocabulary on a fixed, independently counted web holdout."""

import argparse
from pathlib import Path

from tools.data.storage import cache_home, read_tsv, write_json, write_tsv
from tools.data.zh_common_frequency import lexical_form
from tools.data.zh_internet import LEXICON
from tools.data.zh_web_words import traditional_characters


def top_words(frequencies, count, traditional):
    for word, docs, _, left, right, cohesion, _ in frequencies:
        if (2 <= len(word) <= 4 and lexical_form(word) and int(docs) >= 4
                and traditional.isdisjoint(word) and min(float(left), float(right)) >= 0.7
                and max(float(left), float(right)) >= 1.25 and float(cohesion) >= -1.2):
            yield word, int(docs)
            count -= 1
            if count == 0:
                return


def coverage(frequencies, dictionaries, traditional=frozenset(), size=20_000):
    targets = list(top_words(frequencies, size, traditional))
    if len(targets) < size:
        raise ValueError(f"Only {len(targets)} holdout word forms pass the filter; expected {size}")
    surfaces = [{row[0] for row in entries} for entries in dictionaries]
    for word, docs in targets:
        yield (word, docs, *(int(word in words) for words in surfaces))


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=home / "rebuild-t81b")
    parser.add_argument("--t80", type=Path, default=home / "rebuild-t80/build" / LEXICON)
    parser.add_argument("--t81", type=Path, default=home / "rebuild-t81/build" / LEXICON)
    args = parser.parse_args()
    traditional = set(traditional_characters(home / "raw/TSCharacters.txt"))
    versions = ("T80", "T81", "T81b")
    paths = args.t80, args.t81, args.root / "build" / LEXICON
    matches = list(coverage(read_tsv(args.root / "holdout-frequency.tsv"),
                            [read_tsv(path) for path in paths], traditional))
    write_tsv(args.root / "holdout-coverage.tsv", ("word", "documents", *versions), matches)
    summary = {version: {"covered": sum(row[index] for row in matches), "total": len(matches)}
               for index, version in enumerate(versions, 2)}
    write_json(args.root / "holdout-coverage.json", summary)
    print(summary)


if __name__ == "__main__":
    main()
