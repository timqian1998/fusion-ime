"""Apply T81 to the T80 build inputs and compile an isolated dictionary."""

import argparse
import json
import math
from collections import Counter, defaultdict
from pathlib import Path

from tools.eval.encoding import pinyin_codes, reading_syllables

from .chinese import HAN_RUN
from .storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from .verify_zh_internet import run, stage_build
from .zh_common_frequency import WHOLE_INPUT_ONLY, character_bonuses
from .zh_internet import BIGRAM, LEXICON, LEXICON_HEADER, SOURCE as HOT_SOURCE, WORDS, read_words
from .zh_modern_words import SOURCE as MODERN_SOURCE

DAILY = "fusion-ime-zh-daily-words"
DATA = ROOT / "data"
DAILY_WORDS = DATA / "zh_daily_words.tsv"
HOMOPHONES = DATA / "zh_daily_homophones.tsv"
REVIEWED_WORDS = DATA / "zh_daily_existing_words.tsv"
DAILY_WEIGHTS = {"常用": 2.4e-6, "一般": 1.1e-6, "少见": 2.8e-7, "短句": 3.5e-7}
HOT_WEIGHTS = {"常用": 8.5e-6, "一般": 1.7e-6, "少见": 3.4e-7}
HOT_FLOOR = 5.2e-7
HOT_COMMON_CAP = 0.72
HOT_EFFECTIVE_CAP = 0.92
# These T80 entries belong to the modern table, or hit the same homophone cap.
MODERN_FLOOR = set("趁手 低脂 干皮 烂番 跳关 误触 哑光".split())
PROTECTED = set("传达 塌方 大爷 真相 报数 福建 北京".split())


def read_daily(path, inventory, tiers=DAILY_WEIGHTS):
    seen = set()
    for word, raw, category, tier, *_ in read_tsv(path):
        reading = reading_syllables(raw)
        if (word in seen or not category or tier not in tiers or len(word) < 2
                or not HAN_RUN.fullmatch(word) or len(word) != len(reading)
                or not inventory.issuperset(reading) or raw != " ".join(reading)):
            raise ValueError(f"Invalid daily word in {path}: {word!r} {raw!r}")
        seen.add(word)
        yield word, reading, tier


def read_pairs(path, inventory):
    seen = set()
    for preferred, other, raw, action, reason in read_tsv(path):
        reading = reading_syllables(raw)
        key = preferred, other, reading
        if (key in seen or preferred == other or not reason.strip() or not inventory.issuperset(reading)
                or any(len(text) != len(reading) or not HAN_RUN.fullmatch(text)
                       for text in (preferred, other))
                or action not in {"prefer", "name", "protect"}):
            raise ValueError(f"Invalid homophone review in {path}: {key}")
        seen.add(key)
        yield preferred, other, reading, action, reason


def reweight(base, daily, hot, external, pairs, bonuses, reviewed=()):
    rows = [list(row) for row in base]
    groups = defaultdict(dict)
    existing = set()
    for index, (word, raw, _, _) in enumerate(rows):
        groups[reading_syllables(raw)][word] = index
        existing.add(word)
    changes = []

    def priority(index):
        word, _, value, _ = rows[index]
        return float(value) * bonuses.get(word, 1)

    def update(index, weight, reason):
        row = rows[index]
        if not math.isclose(float(row[2]), weight, rel_tol=1e-10):
            changes.append((row[0], row[1], row[2], f"{weight:.12g}", reason))
            row[2] = f"{weight:.12g}"

    def add(word, reading, weight, source):
        groups[reading][word] = len(rows)
        changes.append((word, " ".join(reading), "", f"{weight:.12g}", source))
        rows.append([word, " ".join(reading), f"{weight:.12g}", source])

    def cap(word, reading, weight, unigram_ratio, priority_ratio):
        others = (index for text, index in groups[reading].items() if text != word)
        maximum, effective = 0.0, 0.0
        for index in others:
            _, _, value, source = rows[index]
            if source.endswith(WHOLE_INPUT_ONLY) or source == "wikidata-famous-people":
                continue
            maximum = max(maximum, float(value))
            effective = max(effective, priority(index))
        if maximum:
            return min(weight, maximum * unigram_ratio,
                       effective * priority_ratio / bonuses.get(word, 1))
        return weight

    for term in hot:
        if term.kind != "pinyin":
            continue
        word, reading = term.word, reading_syllables(term.reading)
        index = groups[reading].get(word)
        target = cap(word, reading, HOT_WEIGHTS[term.tier], HOT_COMMON_CAP, HOT_EFFECTIVE_CAP)
        if term.tier != "少见":
            target = max(HOT_FLOOR, target)
        if index is None:
            add(word, reading, target, HOT_SOURCE)
        elif word not in PROTECTED and (rows[index][3] == HOT_SOURCE or term.tier != "少见"):
            floor = target if rows[index][3] == HOT_SOURCE else HOT_FLOOR
            update(index, max(float(rows[index][2]), floor), f"网络词·{term.tier}")

    for reading, peers in groups.items():
        for word in MODERN_FLOOR.intersection(peers):
            index = peers[word]
            if rows[index][3] in {HOT_SOURCE, MODERN_SOURCE}:
                update(index, max(float(rows[index][2]), HOT_FLOOR), "T80 同音上限复核")

    for word, reading, tier in daily:
        if word in existing or word in groups[reading]:
            raise ValueError(f"The daily word is already in the T80 lexicon: {word}")
        weight = cap(word, reading, DAILY_WEIGHTS[tier], 1.5, 0.78)
        if tier in {"常用", "一般"}:
            weight = max(HOT_FLOOR, weight)
        source = DAILY + (WHOLE_INPUT_ONLY if tier in {"少见", "短句"} else "")
        add(word, reading, weight, source)
        existing.add(word)

    for word, reading, source in external:
        if word not in existing and word not in groups[reading]:
            add(word, reading, cap(word, reading, 3.5e-7, 1.25, 0.68), source + WHOLE_INPUT_ONLY)
            existing.add(word)

    for word, reading, strength in reviewed:
        peers = groups[reading]
        if word not in existing and word not in peers:
            raise ValueError(f"Expected an existing surface to review: {word}")
        index = peers.get(word)
        priority_order = sorted((priority(other) for text, other in peers.items() if text != word),
                                reverse=True)
        rank = 3 if strength in {"前三", "普通词"} else 6
        rival = priority_order[rank - 1] if len(priority_order) >= rank else 0.0
        weight = max(HOT_FLOOR, rival * 1.02 / bonuses.get(word, 1))
        if index is None:
            add(word, reading, weight, DAILY)
        else:
            update(index, max(float(rows[index][2]), weight), "日常词读音和首页复核")
            if rows[index][3].endswith(WHOLE_INPUT_ONLY):
                rows[index][3] = rows[index][3].removesuffix(WHOLE_INPUT_ONLY)
            if strength == "普通词":
                sources = [source for source in rows[index][3].split("+")
                           if source != "wikidata-famous-people"]
                if not sources:
                    raise ValueError(f"Expected a general lexicon source for {word}")
                rows[index][3] = "+".join(sources)

    for preferred, other, reading, action, reason in pairs:
        group = groups[reading]
        if preferred not in group or other not in group:
            raise ValueError(f"Homophone pair is missing from the lexicon: {preferred}, {other}")
        first, second = group[preferred], group[other]
        if action == "prefer" and priority(first) <= priority(second):
            update(first, priority(second) * 1.04 / bonuses.get(preferred, 1), reason)
        elif action in {"name", "protect"} and priority(second) >= priority(first) * 0.92:
            update(second, priority(first) * 0.82 / bonuses.get(other, 1), reason)
    return rows, changes


def stage(baseline, output, external, *, minimum=6000):
    base = baseline / LEXICON
    meta = json.loads(base.with_suffix(".meta.json").read_text("utf-8"))
    rows = list(read_tsv(base))
    if not meta.get("t80") or meta.get("bundle_ok") is not True or meta["entry_count"] != len(rows):
        raise ValueError(f"Expected the validated T80 lexicon at {base}")
    inventory = set.intersection(*(set(keys) for keys in pinyin_codes().values()))
    daily = list(read_daily(DAILY_WORDS, inventory))
    if len(daily) < minimum:
        raise ValueError(f"Expected at least {minimum} new authored terms, got {len(daily)}")
    pairs = list(read_pairs(HOMOPHONES, inventory))
    reviewed = list(read_daily(REVIEWED_WORDS, inventory, tiers={"首页", "前三", "普通词"}))
    bigram = baseline / BIGRAM
    result, changes = reweight(rows, daily, list(read_words(WORDS)), external, pairs,
                               character_bonuses(bigram), reviewed)
    path = output / "lexicon" / LEXICON
    count = write_tsv(path, LEXICON_HEADER, result)
    manifest = {item["id"]: item for item in json.loads((DATA / "sources.json").read_text("utf-8"))}
    added_sources = sorted({row[3].removesuffix(WHOLE_INPUT_ONLY)
                            for row in result[len(rows):]} - set(meta["source_ids"]))
    if not all(manifest[source]["bundle_ok"] for source in added_sources):
        raise ValueError("T81 additions must have approved redistribution provenance")
    write_json(path.with_suffix(".meta.json"), {
        **meta, "entry_count": count, "source_ids": [*meta["source_ids"], *added_sources],
        "license": meta["license"] | {source: manifest[source]["license"] for source in added_sources},
        "t81": {"baseline_rows": len(rows), "authored_rows": len(daily),
                "added_by_source": dict(Counter(row[3].removesuffix(WHOLE_INPUT_ONLY)
                                                for row in result[len(rows):])),
                "daily_weights": DAILY_WEIGHTS, "hot_weights": HOT_WEIGHTS,
                "hot_floor": HOT_FLOOR, "hot_common_cap": HOT_COMMON_CAP,
                "hot_effective_cap": HOT_EFFECTIVE_CAP},
    })
    write_tsv(output / "weight-changes.tsv", ("word", "pinyin", "before", "after", "reason"), changes)
    stage_build(baseline, output, path, bigram)


if __name__ == "__main__":
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--baseline", type=Path, default=home / "rebuild-t80/build")
    parser.add_argument("--output", type=Path, default=home / "rebuild-t81")
    args = parser.parse_args()
    from .zh_daily_sources import external_rows

    output = args.output.resolve()
    baseline = args.baseline.resolve()
    if output == home.resolve() or output == baseline.parent or baseline.is_relative_to(output):
        parser.error("Output must be separate from the baseline and live dictionary")
    stage(baseline, output, external_rows(home))
    log = run(args.cli.resolve(), output, "build-dict")
    (output / "build.log").write_text(log, encoding="utf-8", newline="\n")
    print(log.strip().splitlines()[-1])
