"""Audit every new reading against independent pre-T81 words and character frequencies."""

import argparse
import random
from collections import defaultdict
from pathlib import Path

from tools.eval.encoding import pinyin_codes, reading_syllables

from .storage import ROOT, cache_home, read_tsv, write_tsv
from .zh_common_frequency import LEXICON, WHOLE_INPUT_ONLY

AUDIT_HEADER = ("word", "pinyin", "rule", "offset", "substring", "observed", "reference")


def references(rows):
    by_word = defaultdict(dict)
    for word, raw, frequency, source in rows:
        reading = reading_syllables(raw)
        if len(word) != len(reading):
            continue
        readings = by_word[word]
        weight = float(frequency)
        if source.endswith(WHOLE_INPUT_ONLY):
            weight = 0.0
        readings[reading] = max(weight, readings.get(reading, 0.0))
    return by_word


def common_reading(readings):
    return min(readings, key=lambda reading: (-readings[reading], reading))


def audit(entries, reference, inventory):
    for word, reading in entries:
        raw = " ".join(reading)
        if len(word) != len(reading) or not inventory.issuperset(reading):
            yield word, raw, "invalid", 0, word, raw, ""
            continue
        for index, char in enumerate(word):
            options = reference.get(char)
            if options and (expected := common_reading(options)) != (reading[index],):
                yield (word, raw, "character", index, char, reading[index], " ".join(expected))
            for end in range(index + 2, len(word) + 1):
                part = word[index:end]
                observed = reading[index:end]
                options = reference.get(part)
                if options and observed not in options:
                    yield (word, raw, "substring", index, part, " ".join(observed),
                           " / ".join(" ".join(option) for option in sorted(options)))


def sample(entries, size=500, seed=2026121302):
    entries = sorted(entries)
    if len(entries) < size:
        raise ValueError(f"Reading sample requires {size} entries, found {len(entries)}")
    return random.Random(seed).sample(entries, size)


def read_entries(path):
    return [(row[0], reading_syllables(row[1])) for row in read_tsv(path)]


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tables", nargs="*", type=Path)
    parser.add_argument("--baseline", type=Path, default=home / "rebuild-t80/build" / LEXICON)
    parser.add_argument("--output", type=Path, default=home / "rebuild-t81b/reading-audit")
    parser.add_argument("--sample-size", type=int, default=500)
    args = parser.parse_args()
    tables = args.tables or [ROOT / "data/zh_daily_words.tsv", ROOT / "data/zh_web_words.tsv"]
    entries = [entry for path in tables for entry in read_entries(path)]
    reference = references(read_tsv(args.baseline))
    inventory = set.intersection(*(set(codes) for codes in pinyin_codes().values()))
    count = write_tsv(args.output / "conflicts.tsv", AUDIT_HEADER, audit(entries, reference, inventory))
    if args.sample_size:
        write_tsv(args.output / "sample.tsv", ("word", "pinyin"),
                  ((word, " ".join(reading)) for word, reading in sample(entries, args.sample_size)))
    print(f"{len(entries)} readings, {count} reference conflicts")


if __name__ == "__main__":
    main()
