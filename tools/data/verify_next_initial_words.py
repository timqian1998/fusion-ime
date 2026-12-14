"""Compare release engines on common Chinese words with only the last initial typed."""

import argparse
from itertools import islice
import json
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys

from .storage import ROOT, cache_home, read_tsv, write_tsv
from .verify_common_words import PROBE_COUNT, common_readings, evaluate
from .verify_zh_internet import EVAL_HEADER


def probe_readings(rows, codes, initials, count):
    # Reuse T66d's frequency order, 2–4 Han characters, and one word per
    # reading from the base lexicon. Sample the same readings in all three
    # schemes. Skip a one-letter final full-pinyin syllable (nothing to omit).
    return list(islice(
        ((word, reading) for word, reading in common_readings(rows, codes, len(rows))
         if reading[-1] != initials[reading[-1]] and all(
             all(syllable in codes[scheme] for syllable in reading) for scheme in SCHEMES
         )),
        count,
    ))


def partial_keys(reading, scheme, codes, initials):
    prefix = pinyin_keys(reading[:-1], scheme, codes)
    if scheme != "quanpin":
        # The scheme's actual first key also covers its zero-initial convention.
        return prefix + codes[scheme][reading[-1]][0]
    initial = initials[reading[-1]]
    separator = "'" if initial in ("a", "e", "o") else ""
    return prefix + separator + initial


def compare(before_cli, after_cli, dictionary, lexicon, output, count, *, after_dictionary=None):
    codes = pinyin_codes()
    syllables = json.loads((ROOT / "data/pinyin_syllables.json").read_text(encoding="utf-8"))
    initials = {row["syllable"]: row["initial"] or row["syllable"][0] for row in syllables}
    readings = probe_readings(list(read_tsv(lexicon)), codes, initials, count)
    if len(readings) != count:
        raise ValueError(f"Expected {count} probe readings, found {len(readings)}")
    results = []
    for scheme in SCHEMES:
        probes = [
            ("zh_next_initial", str(index), scheme, partial_keys(reading, scheme, codes, initials),
             word, "zh", "top1", "ranked", "", "0", "", "", "", "zh_lexicon", "")
            for index, (word, reading) in enumerate(readings, 1)
        ]
        path = output / f"{scheme}-probes.tsv"
        write_tsv(path, EVAL_HEADER, probes)
        before = evaluate(before_cli, dictionary, output, scheme, path, probes)
        after = evaluate(after_cli, after_dictionary or dictionary, output, scheme, path, probes)
        for probe, (_, reading), (old_first, old_rank), (new_first, new_rank) in zip(
                probes, readings, before, after, strict=True):
            results.append((scheme, probe[3], " ".join(reading), probe[4],
                            old_first, old_rank or "", new_first, new_rank or ""))
        for label, limit in (("first", 1), ("first page", 9)):
            old_hits = sum(rank is not None and rank <= limit for _, rank in before)
            new_hits = sum(rank is not None and rank <= limit for _, rank in after)
            print(f"{scheme} {label}: {old_hits}/{count} ({old_hits / count:.2%}) -> "
                  f"{new_hits}/{count} ({new_hits / count:.2%})", flush=True)
    write_tsv(output / "ranks.tsv",
              ("scheme", "keys", "pinyin", "expected", "before", "before_rank", "after",
               "after_rank"), results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before_cli", type=Path)
    parser.add_argument("after_cli", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--dict-dir", type=Path, default=cache_home() / "dict")
    parser.add_argument("--after-dict-dir", type=Path, help="updated dictionaries, defaults to --dict-dir")
    parser.add_argument("--lexicon", type=Path, default=cache_home() / "build/zh_lexicon.tsv")
    parser.add_argument("--count", type=int, default=PROBE_COUNT)
    args = parser.parse_args()
    if args.count < 1:
        parser.error("--count must be positive")
    compare(args.before_cli.resolve(), args.after_cli.resolve(), args.dict_dir.resolve(),
            args.lexicon.resolve(), args.output.resolve(), args.count,
            after_dictionary=args.after_dict_dir.resolve() if args.after_dict_dir else None)
