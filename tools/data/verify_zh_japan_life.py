"""Compare the T56 build with its baseline using a release fusion-cli."""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from pathlib import Path

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys, reading_syllables

from .storage import cache_home, read_tsv, write_json, write_tsv
from .verify_zh_internet import (EVAL_HEADER, TATOEBA, compare, ordinary_probes, probe, run,
                                 stage_build)
from .verify_zh_japan_places import CORPORA, changed_first
from .zh_internet import AOSP_COMMON_BASE_WEIGHT, COMMON_BASE_WEIGHT
from .zh_japan_life import BIGRAM, LEXICON, REBUILD, SOURCE, stage

REPRESENTATIVE = (
    "寿喜烧", "关东煮", "章鱼烧", "大阪烧", "天妇罗", "天麸罗", "亲子丼", "牛丼", "味噌汤", "可尔必思",
    "西瓜卡", "町内会", "住民票", "在留卡", "个人番号卡", "确定申告", "御守", "红叶狩", "无印良品", "唐吉诃德",
)
PAGE_SIZE = 9  # fusion-session's default page size
RANK_HEADER = ("scheme", "word", "pinyin", "keys", "before_rank", "after_rank")


def strict_protection(base, added, scheme, codes):
    def code(reading):
        parts = reading_syllables(reading)
        return pinyin_keys(parts, scheme, codes) if all(p in codes[scheme] for p in parts) else None

    new = defaultdict(set)
    for word, reading, _, _ in added:
        if keys := code(reading):
            new[keys, reading_syllables(reading)].add(word)
    groups = defaultdict(lambda: (set(), set()))
    for word, reading, weight, source in base:
        parts = reading_syllables(reading)
        threshold = AOSP_COMMON_BASE_WEIGHT if source == "aosp-pinyinime" else COMMON_BASE_WEIGHT
        if len(parts) < 2 or float(weight) < threshold:
            continue
        if new_words := new.get((keys := code(reading), parts)):
            common, additions = groups[keys]
            common.add(word)
            additions.update(new_words)
    return groups


def candidate_lists(cli, root, before, after, scheme, keys):
    rows = [probe("t56_candidates", str(index), scheme, key, "__inspect__")
            for index, key in enumerate(sorted(set(keys)))]
    path = root / f"{scheme}-candidate-probes.tsv"
    write_tsv(path, EVAL_HEADER, ((*row[:13], "T56", "") for row in rows))
    return tuple({failure["keys"]: [candidate["text"] for candidate in failure["candidates"]]
                  for failure in result["failures"]}
                 for result in compare(cli, root, path, scheme, before, after))


def rank(word, candidates):
    return candidates.index(word) + 1 if word in candidates else None


def assert_first_page(ranks):
    for (scheme, word, _, keys, _, after) in ranks:
        if word == "寿喜烧" and not (after and after <= PAGE_SIZE):
            raise ValueError(f"{scheme} {keys}: 寿喜烧 is missing from the first page")


def verify(cli, home, base_build=None):
    root = home / REBUILD
    before = root / "before"
    held_after = root / "holdout-after"
    held_before = root / "holdout-before"
    if not (root / "dict/zh_lexicon.dict").is_file():
        raise ValueError(f"Build the T56 dictionaries in {root / 'dict'} before evaluation")
    base_build = base_build or home / "build"
    live_lexicon = base_build / LEXICON
    stage_build(root / "build", before, live_lexicon, base_build / BIGRAM)

    def build(folder):
        print(run(cli, folder, "build-dict").splitlines()[-1], flush=True)

    with ThreadPoolExecutor(max_workers=2) as executor:
        baseline = executor.submit(build, before)
        stage(home, held_after, base_build=base_build, holdout=True)
        stage_build(held_after / "build", held_before, live_lexicon, held_after / "build" / BIGRAM)
        held = executor.submit(build, held_before)
        build(held_after)
        baseline.result()
        held.result()

    base = list(read_tsv(live_lexicon))
    merged = list(read_tsv(root / "build" / LEXICON))
    if merged[:len(base)] != base or any(row[3] != SOURCE for row in merged[len(base):]):
        raise ValueError("T56 changed existing lexicon rows")
    added = merged[len(base):]
    readings = {row[0]: row[4] for row in read_tsv(root / "life-readings.tsv")}
    added_readings = {word: reading for word, reading, *_ in added}
    sample = sorted(added_readings, key=lambda word: sha256(word.encode()).digest())[:100]
    sets = home / "eval/sets"
    codes = pinyin_codes()
    metrics = {}
    ranks, sample_ranks, changes, protection, outranked = [], [], [], [], []
    for scheme in SCHEMES:
        print(f"Evaluating {scheme}", flush=True)
        keys = {word: pinyin_keys(reading_syllables(readings[word]), scheme, codes)
                for word in (*REPRESENTATIVE, *sample)}
        groups = strict_protection(base, added, scheme, codes)
        old, new = candidate_lists(cli, root, before, root, scheme, [*keys.values(), *groups])
        for selection, output in ((REPRESENTATIVE, ranks), (sample, sample_ranks)):
            for word in selection:
                key = keys[word]
                output.append((scheme, word, readings[word], key, rank(word, old[key]), rank(word, new[key])))
        for key, (common, additions) in sorted(groups.items()):
            for word in sorted(common):
                old_rank, new_rank = rank(word, old[key]), rank(word, new[key])
                if old_rank is None:
                    continue
                protection.append((scheme, key, word, old_rank, new_rank, old[key][0], new[key][0]))
                for addition in sorted(additions):
                    if (new_position := rank(addition, new[key])) and (new_rank is None or new_position < new_rank):
                        outranked.append((scheme, key, word, old_rank, new_rank, addition, new_position))

        ordinary = ordinary_probes(base, added, scheme, codes)
        path = root / f"{scheme}-ordinary-probes.tsv"
        write_tsv(path, EVAL_HEADER, ((*row[:13], "T56", "") for row in ordinary))
        changes.extend(changed_first(ordinary, compare(cli, root, path, scheme, before, root), scheme))

        corpora = {}
        for name in CORPORA:
            heldout = name + ".tsv" == TATOEBA
            test_set = sets / f"{name}.tsv"
            pair = (held_before, held_after) if heldout else (before, root)
            results = compare(cli, root, test_set, scheme, *pair)
            corpora[name] = [record["sets"][name] for record in results]
            cases = [row for row in read_tsv(test_set) if row[2] == scheme and row[6:8] == ["top1", "ranked"]]
            changes.extend(changed_first(cases, results, scheme))
        metrics[scheme] = {"ordinary_probe_count": len(ordinary), "corpora": corpora}

    write_json(root / "metrics.json", metrics)
    write_tsv(root / "representative-ranks.tsv", RANK_HEADER, ranks)
    write_tsv(root / "new-word-sample.tsv", RANK_HEADER, sample_ranks)
    write_tsv(root / "ordinary-changes.tsv", ("scheme", "keys", "before", "after", "expected", "set", "id"), changes)
    write_tsv(root / "common-homophones.tsv", ("scheme", "keys", "word", "before_rank", "after_rank",
                                              "before_first", "after_first"), protection)
    write_tsv(root / "outranked-homophones.tsv", ("scheme", "keys", "common", "before_rank",
                                                  "after_rank", "addition", "addition_rank"), outranked)
    assert_first_page(ranks)
    if outranked:
        raise ValueError(f"{len(outranked)} common homophone rank regressions; see outranked-homophones.tsv")
    for scheme, record in metrics.items():
        for name, (old, new) in record["corpora"].items():
            if (any(new[key] < old[key] for key in ("top1", "top3", "top5"))
                    or new["zh_interference"] > old["zh_interference"]):
                raise ValueError(f"{scheme} {name}: Chinese ranking regressed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path, help="Path to a release fusion-cli executable")
    parser.add_argument("--base-build", type=Path, help="Use the same TSV snapshot as the T56 build")
    options = parser.parse_args()
    verify(options.cli.resolve(), cache_home(), options.base_build)
