"""Freeze a blind T81c holdout sample and score explicitly annotated words."""

import argparse
import random
from itertools import islice
from pathlib import Path

from tools.data.storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from tools.data.zh_common_frequency import lexical_form
from tools.data.zh_debris_words import first_candidates
from tools.data.zh_internet import LEXICON

from .encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

SAMPLE_HEADER = ("id", "word", "documents", "label")
ANNOTATIONS = ROOT / "data/zh_debris_holdout.tsv"
LABELS = {"词语", "片段", "范围外"}
VERSIONS = ("T80", "T81", "T81b", "T81c")
POOL_SIZE = 20_000
SIZE = 2_000
SEED = 2026121403


def sample(rows, size=SIZE, pool_size=POOL_SIZE):
    eligible = ((word, docs) for word, docs, *rest in rows
                if 2 <= len(word) <= 6 and lexical_form(word) and not rest[-1])
    pool = list(islice(eligible, pool_size))
    if len(pool) != pool_size:
        raise ValueError(f"Holdout pool needs {pool_size} distinct forms, got {len(pool)}")
    return [(str(index), *entry, "") for index, entry in
            enumerate(random.Random(SEED).sample(pool, size), 1)]


def score(sample_rows, annotations, dictionaries):
    if len(annotations) != len(sample_rows):
        raise ValueError(f"Expected {len(sample_rows)} annotations, got {len(annotations)}")
    if len({row[1] for row in annotations}) != len(annotations):
        raise ValueError("Holdout must contain unique forms")
    if any(tuple(row[:3]) != tuple(expected[:3]) or row[3] not in LABELS for row, expected in
           zip(annotations, sample_rows, strict=True)):
        raise ValueError("The annotations must label every row of the frozen sample in order")
    words = [row[1] for row in annotations if row[3] == "词语"]
    if not words:
        raise ValueError("No true words were annotated")
    return [(word, *(int(word in dictionary) for dictionary in dictionaries)) for word in words]


def first_changes(cli, before, after, output):
    codes = pinyin_codes()
    groups = {}
    prior = {}
    for word, reading, weight, source in read_tsv(before / "build" / LEXICON):
        key = reading_syllables(reading)
        if len(word) != 2 or len(key) != 2 or not lexical_form(word):
            continue
        value = float(weight)
        prior[word, key] = max(prior.get((word, key), (0, "")), (value, source))
        if value >= 5e-6 and all(all(syl in codes[scheme] for syl in key) for scheme in SCHEMES):
            groups[key] = max(groups.get(key, (0, "")), (value, word))
    entries = [(str(index), word, key) for index, (key, (_, word)) in
               enumerate(sorted(groups.items()), 1)]
    old = first_candidates(cli, before / "dict", output / "before", entries, codes, "common", SCHEMES)
    new = first_candidates(cli, after / "dict", output / "after", entries, codes, "common", SCHEMES)
    rows = []
    displaced = 0
    for scheme, initial, final in zip(SCHEMES, old, new, strict=True):
        for identity, word, reading in entries:
            first, _ = initial[identity]
            changed, _ = final[identity]
            if first != changed:
                value, source = prior.get((first, reading), (0, ""))
                if source.startswith("wikidata-famous-people"):
                    reason = f"{first} 的该读音来自专名表，收录日常或专业用语 {changed} 后取得首位"
                elif not value:
                    reason = f"{first} 在该读音下没有二字整词词条，词表扩充后首选变为 {changed}"
                else:
                    reason = f"{first} 的原词频为每百万 {value * 1e6:.4g}，扩充词表后首选变为 {changed}"
                    displaced += value >= 5e-6
                rows.append((scheme, pinyin_keys(reading, scheme, codes), " ".join(reading),
                             word, first, changed, reason))
    count = write_tsv(output / "changes.tsv", ("scheme", "keys", "pinyin", "common_word",
                                              "before", "after", "reason"), rows)
    print(f"{len(entries)} frequent readings per scheme, {count} first-candidate changes, "
          f"{displaced} exact frequent first choices outside the name source displaced")


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("sample", "score", "first-changes"))
    parser.add_argument("--output", type=Path, default=home / "rebuild-t81c")
    parser.add_argument("--annotations", type=Path, default=ANNOTATIONS)
    parser.add_argument("--cli", type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    if args.command == "first-changes":
        if args.cli is None:
            parser.error("first-changes requires --cli")
        first_changes(args.cli.resolve(), home / "rebuild-t81b", output, output / "verification/first-changes")
        return
    frozen = sample(read_tsv(output / "holdout-segments.tsv"))
    if args.command == "sample":
        write_tsv(output / "holdout-blind.tsv", SAMPLE_HEADER, frozen)
        return
    paths = tuple(home / f"rebuild-{version.lower()}" / "build" / LEXICON for version in VERSIONS[:-1])
    paths += (output / "build" / LEXICON,)
    matches = score(frozen, list(read_tsv(args.annotations)),
                    [{row[0] for row in read_tsv(path)} for path in paths])
    write_tsv(output / "holdout-coverage.tsv", ("word", *VERSIONS), matches)
    summary = {version: {"covered": sum(row[index] for row in matches), "total": len(matches)}
               for index, version in enumerate(VERSIONS, 1)}
    write_json(output / "holdout-coverage.json", summary)
    print(summary)


if __name__ == "__main__":
    main()
