"""Compare first candidates on the same high-frequency Chinese readings."""

import argparse
import json
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

from .chinese import HAN_RUN
from .storage import cache_home, read_tsv, write_tsv
from .verify_zh_internet import EVAL_HEADER, first_candidates, run

PROBE_COUNT = 6000


def common_readings(rows, codes, count=PROBE_COUNT):
    # Use the base lexicon (zh_lexicon.tsv), with no additions from the name
    # list. Keep the highest-frequency 2–4 Han-character word for each
    # supported reading, then take the highest-frequency 6,000 readings.
    # Break ties by word and reading so the result does not depend on row order.
    ranked = sorted(
        (-float(frequency), word, reading_syllables(reading))
        for word, reading, frequency, _ in rows
        if 2 <= len(word) <= 4 and HAN_RUN.fullmatch(word)
    )
    seen = set()
    for _, word, reading in ranked:
        if (len(reading) == len(word) and reading not in seen
                and all(syllable in codes["quanpin"] for syllable in reading)):
            seen.add(reading)
            yield word, reading
            if len(seen) == count:
                return


def probe_rows(readings, scheme, codes):
    for index, (word, reading) in enumerate(readings, 1):
        yield ("zh_common_words", str(index), scheme, pinyin_keys(reading, scheme, codes),
               word, "zh", "top1", "ranked", "", "0", "", "", "", "zh_lexicon", "")


def evaluate(cli, dictionary, output, scheme, path, probes):
    result = run(cli, output, "eval", "--set", path, "--scheme", scheme,
                 "--dict", "full", "--dict-dir", dictionary)
    record_path = Path(result.strip().splitlines()[-1].removeprefix("Run directory: "))
    record = json.loads((record_path / "run.json").read_text(encoding="utf-8"))
    return list(first_candidates(probes, record))


def compare(cli, before, after, lexicon, output, before_cli=None):
    codes = pinyin_codes()
    readings = list(common_readings(read_tsv(lexicon), codes))
    if len(readings) != PROBE_COUNT:
        raise ValueError(f"Expected {PROBE_COUNT} base readings, found {len(readings)}")
    changes = []
    for scheme in SCHEMES:
        probes = list(probe_rows(readings, scheme, codes))
        path = output / f"{scheme}-probes.tsv"
        write_tsv(path, EVAL_HEADER, probes)
        old = evaluate(before_cli or cli, before, output, scheme, path, probes)
        new = evaluate(cli, after, output, scheme, path, probes)
        old_hits = new_hits = lost = 0
        for (_, reading), probe, (old_first, old_rank), (new_first, new_rank) in zip(
                readings, probes, old, new, strict=True):
            old_hits += old_rank == 1
            new_hits += new_rank == 1
            lost += old_rank == 1 and new_rank != 1
            if old_first != new_first or (old_rank == 1) != (new_rank == 1):
                changes.append((scheme, probe[3], " ".join(reading),
                                probe[4], old_first, new_first, old_rank == 1, new_rank == 1))
        print(f"{scheme}: {old_hits}/{len(probes)} -> {new_hits}/{len(probes)}; {lost} lost", flush=True)
    write_tsv(output / "changes.tsv",
              ("scheme", "keys", "pinyin", "expected", "before", "after", "before_hit", "after_hit"),
              changes)
    return changes


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--lexicon", type=Path, default=cache_home() / "build/zh_lexicon.tsv")
    parser.add_argument("--before-cli", type=Path)
    args = parser.parse_args()
    changes = compare(args.cli.resolve(), args.before.resolve(), args.after.resolve(),
                      args.lexicon.resolve(), args.output.resolve(),
                      args.before_cli.resolve() if args.before_cli else None)
    raise SystemExit(any(old_hit and not new_hit for *_, old_hit, new_hit in changes))
