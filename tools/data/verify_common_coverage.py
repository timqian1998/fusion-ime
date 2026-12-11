"""Compare common-word coverage across full pinyin, Xiaohe and Microsoft."""

import argparse
import gzip
import random
from collections import Counter, defaultdict
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

from .storage import ROOT, Sources, cache_home, read_tsv, write_tsv
from .verify_common_words import evaluate
from .verify_zh_internet import EVAL_HEADER
from .zh_common_frequency import (GOOGLE, google_counts, is_lexical_pos, lexical_inputs, short_word,
                                  valid_reading)

TOP = 3_000
MID_END = 30_000
MID_SIZE = 2_000
SEED = 20261210


def standard_readings(base, jieba, phrases, chars, inventory):
    # Require a word in a permissive lexicon. A recognized word is not enough
    # to validate an informal reading. Prefer phrase readings, plus explicit
    # AOSP readings, before using the standard single-character defaults.
    readings = {word: set(values) for word, values in phrases.items()
                if word in jieba and is_lexical_pos(jieba[word][1])}
    for word, raw, _, _ in base:
        if word in jieba and is_lexical_pos(jieba[word][1]):
            reading = reading_syllables(raw)
            if valid_reading(word, reading, inventory):
                readings.setdefault(word, set()).add(reading)
    for word, (_, pos) in jieba.items():
        if word in readings or not is_lexical_pos(pos):
            continue
        raw = " ".join(chars.get(ch, ("",))[0] for ch in word)
        reading = reading_syllables(raw)
        if valid_reading(word, reading, inventory):
            readings[word] = {reading}
    return readings


def rime_rows(lines, readings):
    for line in lines:
        fields = line.rstrip("\n").split("\t")
        if len(fields) < 3:
            continue
        word, raw, weight = fields[:3]
        if not weight.isascii() or not weight.isdecimal() or word not in readings:
            continue
        if (reading := reading_syllables(raw)) in readings[word]:
            yield word, reading, int(weight)


def book_rows(books, readings):
    # Untagged book counts are for spellings. Only associate a count with
    # pinyin when the permissive lexicons agree on a single standard reading.
    for word, (count, volumes) in books:
        if volumes >= 20 and len(readings[word]) == 1:
            yield word, next(iter(readings[word])), count


def sample(rows, top=TOP, mid_end=MID_END, mid_size=MID_SIZE):
    highest = {}
    for word, reading, weight in rows:
        ranked = (-weight, word)
        if reading not in highest or ranked < highest[reading]:
            highest[reading] = ranked
    ranked = [(word, reading) for reading, (_, word) in sorted(
        highest.items(), key=lambda item: (item[1], item[0])
    )]
    mid = range(top, min(mid_end, len(ranked)))
    selected = sorted(random.Random(SEED).sample(mid, min(len(mid), mid_size)))
    return {"top": ranked[:top], "mid": [ranked[i] for i in selected]}


def lexicon_entries(path):
    entries = defaultdict(set)
    for word, raw, _, _ in read_tsv(path):
        if short_word(word):
            entries[word].add(reading_syllables(raw))
    return entries


def outcome(rank, lexicon, word, reading):
    if rank == 1:
        return "top1"
    if rank is not None and 2 <= rank <= 9:
        return "other_page1"
    if word not in lexicon:
        return "missing_word"
    if reading not in lexicon[word]:
        return "missing_reading"
    return "outside_page1"


def compare(cli, before, after, output, groups, old_lexicon, new_lexicon, codes):
    changes, summary = [], []
    categories = ("top1", "other_page1", "missing_word", "missing_reading", "outside_page1")
    for scheme in SCHEMES:
        probes, inputs = [], []
        for group, rows in groups.items():
            for index, (word, reading) in enumerate(rows, start=1):
                inputs.append((group, word, reading))
                probes.append((group, str(index), scheme, pinyin_keys(reading, scheme, codes),
                               word, "zh", "top1", "ranked", "", "0", "", "", "", group, ""))
        path = output / f"{scheme}-probes.tsv"
        write_tsv(path, EVAL_HEADER, probes)
        old = evaluate(cli, before, output, scheme, path, probes)
        new = evaluate(cli, after, output, scheme, path, probes)
        counts = {group: (Counter(), Counter()) for group in groups}
        for (group, word, reading), probe, before_hit, after_hit in zip(inputs, probes, old, new, strict=True):
            old_first, old_rank = before_hit
            new_first, new_rank = after_hit
            old_status = outcome(old_rank, old_lexicon, word, reading)
            new_status = outcome(new_rank, new_lexicon, word, reading)
            counts[group][0][old_status] += 1
            counts[group][1][new_status] += 1
            if before_hit != after_hit or old_status != new_status or old_rank != 1:
                changes.append((group, scheme, word, " ".join(reading), probe[3],
                                old_first, old_rank or "", old_status, new_first, new_rank or "", new_status))
        for group, (prior, current) in counts.items():
            for label, totals in (("before", prior), ("after", current)):
                total = totals.total()
                if total:
                    missing = total - totals["top1"] - totals["other_page1"]
                    print(f"{group} {scheme} {label}: {total} cases, "
                          f"top1 {totals['top1'] / total:.2%}, missing {missing / total:.2%}", flush=True)
                    summary.append((group, scheme, label, total,
                                    *(totals[category] for category in categories), missing))
    write_tsv(output / "summary.tsv", ("group", "scheme", "dictionary", "total", *categories, "missing"), summary)
    write_tsv(output / "details.tsv",
              ("group", "scheme", "word", "pinyin", "keys", "before", "before_rank", "before_status",
               "after", "after_rank", "after_status"), changes)


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("before", type=Path, help="baseline cache root with build/ and dict/")
    parser.add_argument("after", type=Path, help="updated cache root with build/ and dict/")
    parser.add_argument("output", type=Path)
    parser.add_argument("--rime", type=Path, default=home / "raw/t01/rime-base.yaml")
    args = parser.parse_args()
    output = args.output.resolve()
    if output.is_relative_to(ROOT):
        parser.error("Probe output contains local reference data. Choose a directory outside the repository.")
    sources = Sources(home)
    inventory, jieba, phrases, chars = lexical_inputs(sources)
    base = args.before / "build"
    readings = standard_readings(read_tsv(base / "zh_lexicon.tsv"), jieba, phrases, chars, inventory)
    groups = {}
    if args.rime.is_file():
        with args.rime.open(encoding="utf-8-sig") as stream:
            groups.update((f"rime_{name}", rows) for name, rows in sample(rime_rows(stream, readings)).items())
    else:
        print(f"Skipping optional Rime reference: {args.rime} is absent.", flush=True)
    with gzip.open(sources.get(GOOGLE), "rt", encoding="utf-8") as stream:
        groups.update((f"books_{name}", rows) for name, rows in sample(
            book_rows(google_counts(stream, readings), readings)
        ).items())
    compare(args.cli.resolve(), (args.before / "dict").resolve(), (args.after / "dict").resolve(),
            output, groups, lexicon_entries(base / "zh_lexicon_merged.tsv"),
            lexicon_entries(args.after / "build/zh_lexicon_merged.tsv"), pinyin_codes())


if __name__ == "__main__":
    main()
