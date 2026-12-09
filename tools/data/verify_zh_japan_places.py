"""Measure T05h with release fusion-cli and hard-linked build inputs."""

import argparse
from collections import Counter
from hashlib import sha256
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

from .storage import cache_home, read_tsv, write_json, write_tsv
from .verify_zh_internet import (EVAL_HEADER, TATOEBA, compare, first_candidates, hardlink,
                                 ordinary_probes, probe, run, stage_build)
from .zh_japan_places import BIGRAM, LEXICON, PLACES, VERIFICATION, baseline, read_places, stage

REQUIRED = ("秋叶原", "涩谷", "新宿", "池袋", "心斋桥", "浅草", "岚山", "清水寺", "金阁寺", "富士山", "箱根")
CORPORA = ("zh_words", "zh_sentences_flores", "zh_sentences_tatoeba")


def sample_places(places):
    by_chinese = {}
    for row in sorted(places, key=lambda row: (-int(row[6]), row[0])):
        if len(row[1]) > 1:
            by_chinese.setdefault(row[1], row)
    sample = [by_chinese.pop(name) for name in REQUIRED]
    for tier, size in (("常用", 45 - len(REQUIRED)), ("一般", 35), ("少见", 20)):
        pool = sorted((row for row in by_chinese.values() if row[4] == tier),
                      key=lambda row: sha256(row[1].encode("utf-8")).digest())
        if len(pool) < size:
            raise ValueError(f"Not enough place names in tier {tier}")
        sample.extend(pool[:size])
    return sample


def place_results(cli, root, sample, scheme, codes, before, after):
    # The evaluator saves ranked candidates for failed assertions. An impossible
    # expected value requests those lists even when the real place name is first.
    cases = [probe("place_lists", str(i), scheme, pinyin_keys(reading_syllables(row[2]), scheme, codes),
                   f"__inspect_{i}__") for i, row in enumerate(sample)]
    cases = [(*row[:13], "T05h", "") for row in cases]
    path = root / f"{scheme}-place-probes.tsv"
    write_tsv(path, EVAL_HEADER, cases)
    runs = compare(cli, root, path, scheme, before, after)
    lists = [{failure["id"]: [c["text"] for c in failure["candidates"]]
              for failure in results["failures"]} for results in runs]
    hits = [Counter(), Counter()]
    rows = []
    for place, (_, identity, _, keys, *_) in zip(sample, cases, strict=True):
        expected = place[1]
        fields = [scheme, keys, place[0], expected, place[4], place[5]]
        for counts, result in zip(hits, lists, strict=True):
            texts = result[identity]
            rank = texts.index(expected) + 1 if expected in texts else None
            counts["top1"] += rank == 1
            counts["top3"] += rank is not None and rank <= 3
            fields.extend((rank or "", *([*texts[:3], "", "", ""][:3])))
        rows.append(fields)
    return rows, hits


def changed_first(cases, runs, scheme):
    old, new = (first_candidates(cases, record) for record in runs)
    for case, (before, _), (after, _) in zip(cases, old, new, strict=True):
        if before != after:
            group, identity, _, keys, expected = case[:5]
            yield scheme, keys, before, after, expected, group, identity


def verify(cli, home):
    root = home / VERIFICATION
    base_build = home / "build"
    base_lexicon, _ = baseline(home)
    staged = stage(home)
    holdout = home / "eval/holdout/build" / BIGRAM
    before, after, holdout_before, holdout_after = (root / tag for tag in (
        "before", "after", "tatoeba-before", "tatoeba-after"))
    for folder, lexicon, bigram in ((before, base_lexicon, base_build / BIGRAM),
                                   (after, staged, base_build / BIGRAM),
                                   (holdout_before, base_lexicon, holdout),
                                   (holdout_after, staged, holdout)):
        stage_build(base_build, folder, lexicon, bigram)
        print(run(cli, folder, "build-dict").splitlines()[-1], flush=True)

    public = root / "t09-public"
    sets = home / "eval/sets"
    for path in sorted(sets.glob("*.tsv")):
        if path.name not in (TATOEBA, "feedback.tsv"):
            hardlink(path, public / path.name)
    sample = sample_places(read_places(PLACES))
    codes = pinyin_codes()
    base_rows = list(read_tsv(base_lexicon))
    all_rows = list(read_tsv(staged))
    if all_rows[:len(base_rows)] != base_rows:
        raise ValueError("Staged lexicon changed baseline rows")
    new_rows = all_rows[len(base_rows):]

    results = {}
    changes = set()
    samples = []
    for scheme in SCHEMES:
        print(f"Evaluating {scheme}", flush=True)
        if scheme != "weiruan":
            rows, hits = place_results(cli, root, sample, scheme, codes, before, after)
            samples.extend(rows)
        else:
            hits = []
        ordinary = ordinary_probes(base_rows, new_rows, scheme, codes)
        ordinary = [(*row[:13], "T05h", "") for row in ordinary]
        ordinary_path = root / f"{scheme}-ordinary-probes.tsv"
        write_tsv(ordinary_path, EVAL_HEADER, ordinary)
        changes.update(changed_first(ordinary, compare(cli, root, ordinary_path, scheme, before, after), scheme))

        public_runs = compare(cli, root, public, scheme, before, after)
        holdout_runs = compare(cli, root, sets / TATOEBA, scheme, holdout_before, holdout_after)
        corpus_paths = [public / f"{name}.tsv" for name in CORPORA if name != CORPORA[-1]]
        for paths, runs in ((corpus_paths, public_runs), ([sets / TATOEBA], holdout_runs)):
            rows = [row for path in paths for row in read_tsv(path)
                    if row[2] == scheme and row[6:8] == ["top1", "ranked"]]
            changes.update(changed_first(rows, runs, scheme))
        results[scheme] = {
            "place_sample": hits,
            "ordinary_probe_count": len(ordinary),
            "t09": [record["sets"] for record in public_runs],
            "tatoeba_holdout": [record["sets"][CORPORA[-1]] for record in holdout_runs],
        }
        write_json(root / "metrics.json", results)
        write_tsv(root / "place-results.tsv", ("scheme", "keys", "japanese", "expected", "tier", "source",
                  "before_rank", "before_1", "before_2", "before_3",
                  "after_rank", "after_1", "after_2", "after_3"), samples)
        write_tsv(root / "ordinary-changes.tsv", ("scheme", "keys", "before", "after", "expected",
                  "set", "id"), sorted(changes))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="Path to a release fusion-cli executable")
    verify(parser.parse_args().cli.resolve(), cache_home())
