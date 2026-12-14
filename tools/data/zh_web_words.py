"""Review web-corpus proposals and rebuild the T81 Chinese lexicon in isolation."""

import argparse
import json
import math
from collections import Counter, defaultdict
from pathlib import Path

from tools.eval.encoding import pinyin_codes, reading_syllables

from .chinese import character_readings, fit_zh_frequency, parse_pinyin_data
from .storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from .verify_zh_internet import run, stage_build
from .verify_zh_web_readings import common_reading, references
from .zh_common_frequency import WHOLE_INPUT_ONLY, character_bonuses, lexical_form
from .zh_daily import DAILY, DAILY_WORDS
from .zh_internet import BIGRAM, LEXICON, LEXICON_HEADER
from .zh_web_sample import SOURCE

DATA = ROOT / "data"
WEB_WORDS = DATA / "zh_web_words.tsv"
EXCEPTIONS = DATA / "zh_daily_exceptions.tsv"
READINGS = DATA / "zh_web_readings.tsv"
RANK_REVIEW = DATA / "zh_web_rank_review.tsv"
DAILY_HEADER = ("word", "pinyin", "category", "tier", "documents")
WEB_HEADER = ("word", "pinyin", "kind", "documents")
EXCEPTION_HEADER = ("word", "reason")
REVIEW_HEADER = ("word", "pinyin", "documents", "per_million_han", "left_entropy",
                 "right_entropy", "cohesion", "existing_t81", "decision")
COMMON = 4e-7


def best_readings(rows, raw, inventory):
    known = references(rows)
    best = {word: common_reading(readings) for word, readings in known.items()
            if len(word) <= 6 and readings}
    with (raw / "mozillazg-kmandarin.txt").open(encoding="utf-8") as stream:
        for char, syllables in character_readings(stream).items():
            reading = next((syllable for syllable in syllables if syllable in inventory), None)
            if reading:
                best.setdefault(char, (reading,))
    with (raw / "mozillazg-phrase-pinyin.txt").open(encoding="utf-8") as stream:
        for word, syllables in parse_pinyin_data(stream):
            reading = reading_syllables(syllables)
            if 2 <= len(word) <= 6 and len(reading) == len(word) and inventory.issuperset(reading):
                best.setdefault(word, reading)
    return best


def override_reading(word, reading, overrides):
    result = list(reading)
    occupied = set()
    for length in range(len(word), 0, -1):
        for offset in range(len(word) - length + 1):
            positions = set(range(offset, offset + length))
            part = word[offset:offset + length]
            if part in overrides and not occupied.intersection(positions):
                result[offset:offset + length] = overrides[part]
                occupied.update(positions)
    return tuple(result)


def suggest_reading(word, known, overrides, original=()):
    if original:
        reading = original
    else:
        reading, start = (), 0
        while start < len(word):
            for end in range(len(word), start, -1):
                part = word[start:end]
                if value := overrides.get(part, known.get(part)):
                    reading += value
                    start = end
                    break
            else:
                return ()
    return override_reading(word, reading, overrides)


def count_table(path):
    return {word: int(count) for word, count, *_ in read_tsv(path)}


def traditional_characters(path):
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            old, _, new = line.strip().partition("\t")
            if len(old) == 1 and new and old not in new.split():
                yield old


def frequency_fit(rows, counts, characters):
    anchors = defaultdict(float)
    for word, _, weight, source in rows:
        if 2 <= len(word) <= 4 and source.split("+")[0] == "aosp-pinyinime":
            anchors[word] += float(weight)
    evidence = {word: count / characters for word, count in counts.items() if count >= 20}
    fit = fit_zh_frequency(anchors, evidence)
    if fit["overlap_words"] < 100 or not 0 < fit["slope"] < 2:
        raise ValueError(f"Inadequate frequency anchors: {fit}")
    return fit


def daily_slice(rows, metadata):
    original = metadata["t81"]
    first = original["baseline_rows"]
    last = first + original["authored_rows"]
    if (len(rows) != metadata["entry_count"] or last > len(rows)
            or any(source.removesuffix(WHOLE_INPUT_ONLY) != DAILY for _, _, _, source in rows[first:last])):
        raise ValueError("Expected the T81 baseline and its original daily-word block")
    return rows[:first], rows[first:last], rows[last:]


def review_deck(baseline, daily, frequencies, output, raw):
    rows = list(read_tsv(baseline / LEXICON))
    meta = json.loads((baseline / LEXICON).with_suffix(".meta.json").read_text("utf-8"))
    base, _, trailing = daily_slice(rows, meta)
    existing = {row[0] for row in (*base, *trailing)}
    t81 = {row[0]: reading_syllables(row[1]) for row in read_tsv(daily)}
    inventory = set.intersection(*(set(mapping) for mapping in pinyin_codes().values()))
    known = best_readings(base, raw, inventory)
    overrides = {word: reading_syllables(reading) for word, reading, _ in read_tsv(READINGS)}
    traditional = set(traditional_characters(raw / "TSCharacters.txt"))

    def entries():
        for word, count, ppm, left, right, cohesion, plausible in read_tsv(frequencies):
            old = word in t81
            short = (2 <= len(word) <= 4 and min(float(left), float(right)) >= 0.65
                     and max(float(left), float(right)) >= 1.2 and float(cohesion) >= -1.1)
            novel = (float(ppm) >= 0.025 and 2 <= len(word) <= 6 and lexical_form(word)
                     and traditional.isdisjoint(word) and (short or plausible == "1"))
            if word in existing or not (old or novel):
                continue
            reading = suggest_reading(word, known, overrides, t81.get(word, ()))
            if len(word) == len(reading) and inventory.issuperset(reading):
                yield word, " ".join(reading), count, ppm, left, right, cohesion, int(old), ""

    write_tsv(output, REVIEW_HEADER, entries())


def reviewed_tables(deck, original, exceptions):
    daily = {word: (reading, category, tier) for word, reading, category, tier, *_ in original}
    keep = {word for word, _ in exceptions}
    overrides = {word: reading_syllables(reading) for word, reading, _ in read_tsv(READINGS)}
    retained, additions = [], []
    accepted = set()
    for word, reading, documents, _, _, _, _, legacy, decision in deck:
        if not decision or decision == "移除":
            continue
        if word in accepted:
            raise ValueError(f"Duplicated editorial decision: {word}")
        accepted.add(word)
        if legacy == "1" and decision == "保留":
            _, category, tier = daily[word]
            retained.append((word, reading, category, tier, documents))
        elif legacy == "0" and decision in {"词语", "口语", "口语整句", "整词限用"}:
            additions.append((word, reading, decision, documents))
        else:
            raise ValueError(f"Invalid editorial decision: {word} {decision}")
    for word in sorted(keep - accepted):
        reading, category, tier = daily[word]
        pinyin = override_reading(word, reading_syllables(reading), overrides)
        retained.append((word, " ".join(pinyin), category, tier, "0"))
    return retained, additions


def frequency_weight(count, characters, fit):
    if not count:
        return 1.5e-7
    rate = count / characters
    weight = math.exp(fit["intercept"] + fit["slope"] * math.log(rate))
    return max(COMMON + 1e-9, weight) if rate >= COMMON else weight


def stage(baseline, output, daily, web, exceptions, settings):
    path = baseline / LEXICON
    meta = json.loads(path.with_suffix(".meta.json").read_text("utf-8"))
    base, retired, trailing = daily_slice(list(read_tsv(path)), meta)
    old = {row[0]: row for row in retired}
    existing = {row[0] for row in (*base, *trailing)}
    kept = {word: reason for word, reason in read_tsv(exceptions)}
    caps = {word: (float(limit) * 1e-6, reason) for word, limit, reason in read_tsv(RANK_REVIEW)}
    inventory = set.intersection(*(set(mapping) for mapping in pinyin_codes().values()))
    fit, characters = settings["fit"], settings["train_han"]
    bonuses = character_bonuses(baseline / BIGRAM)
    rivals = defaultdict(list)
    for word, reading, weight, source in (*base, *trailing):
        if len(word) >= 2 and source.startswith("aosp-pinyinime") and not source.endswith(WHOLE_INPUT_ONLY):
            rivals[reading].append(float(weight) * bonuses.get(word, 1))
    changes, additions = [], []

    def add(word, reading, kind, documents, legacy):
        count = int(documents)
        if (word in existing or legacy != (word in old) or not lexical_form(word)
                or len(word) != len(reading.split()) or not inventory.issuperset(reading.split())
                or count < 0 or count > settings["train_documents"]
                or (not count and word not in kept)):
            raise ValueError(f"Invalid or unsupported reviewed entry: {word} {reading}")
        weight = frequency_weight(count, characters, fit)
        weak = count / characters < 2e-8 or kind in {"少见", "短句", "口语整句", "整词限用"}
        # Resist frequency inflation from the existing two-character bonus.
        # Compare with established effective scores before applying the common floor.
        leading = max(rivals[reading], default=0)
        if leading and count / characters < 2e-6:
            cap = leading * 0.95 / bonuses.get(word, 1)
            weight = min(weight, max(cap, COMMON + 1e-9) if count / characters >= COMMON else cap)
        reason = ""
        if word in caps:
            limit, reason = caps[word]
            weight = min(weight, limit)
        source = DAILY if legacy else SOURCE
        if weak:
            source += WHOLE_INPUT_ONLY
        existing.add(word)
        additions.append((word, reading, f"{weight:.12g}", source))
        changes.append((word, old[word][1] if legacy else "", reading, documents, f"{weight:.12g}",
                        "保留" if legacy else "增补", reason))

    for word, reading, _, tier, documents in read_tsv(daily):
        add(word, reading, tier, documents, True)
    for word, reading, kind, documents in read_tsv(web):
        if not 2 <= len(word) <= 6 or kind not in {"词语", "口语", "口语整句", "整词限用"}:
            raise ValueError(f"Invalid web vocabulary classification: {word}")
        add(word, reading, kind, documents, False)
    for word, reading, _, _ in retired:
        if word not in existing:
            changes.append((word, reading, "", "", "", "移除", ""))
    reviewed = kept.keys() | caps.keys()
    if unused := reviewed - {row[0] for row in additions}:
        raise ValueError(f"Unused editorial exceptions: {sorted(unused)}")
    merged = output / "lexicon" / LEXICON
    count = write_tsv(merged, LEXICON_HEADER, (*base, *additions, *trailing))
    manifest = {entry["id"]: entry for entry in json.loads((DATA / "sources.json").read_text("utf-8"))}
    source = manifest[SOURCE]
    if source["bundle_ok"] is not True or source["role"] != "frequency":
        raise ValueError("Expected approved aggregate corpus provenance")
    source_ids = sorted(set(meta["source_ids"]) | {SOURCE})
    write_json(merged.with_suffix(".meta.json"), {
        **meta, "entry_count": count, "source_ids": source_ids,
        "license": meta["license"] | {SOURCE: source["license"]},
        "t81b": {**settings, "decisions": dict(Counter(change[5] for change in changes))},
    })
    write_tsv(output / "weight-changes.tsv", ("word", "old_reading", "new_reading", "documents",
                                             "weight", "decision", "rank_review"), changes)
    stage_build(baseline, output, merged, baseline / BIGRAM)
    return merged


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, default=home / "rebuild-t81/build")
    parser.add_argument("--output", type=Path, default=home / "rebuild-t81b")
    parser.add_argument("--daily", type=Path, default=DAILY_WORDS)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("review")
    export = commands.add_parser("export")
    export.add_argument("--deck", type=Path)
    export.add_argument("--exceptions", type=Path, default=EXCEPTIONS)
    build = commands.add_parser("build")
    build.add_argument("cli", type=Path)
    build.add_argument("--web", type=Path, default=WEB_WORDS)
    build.add_argument("--exceptions", type=Path, default=EXCEPTIONS)
    args = parser.parse_args()
    output, baseline = args.output.resolve(), args.baseline.resolve()
    if not output.is_relative_to(home.resolve() / "rebuild-t81b") or baseline.is_relative_to(output):
        parser.error("Rebuild output must be under rebuild-t81b and separate from the baseline")
    if args.command == "review":
        review_deck(baseline, args.daily, output / "train-frequency.tsv",
                    output / "editorial-review.tsv", home / "raw")
    elif args.command == "export":
        paths = (args.deck or output / "editorial-review.tsv", args.daily, args.exceptions)
        retained, additions = reviewed_tables(*(read_tsv(path) for path in paths))
        write_tsv(output / DAILY_WORDS.name, DAILY_HEADER, retained)
        write_tsv(output / WEB_WORDS.name, WEB_HEADER, additions)
    else:
        source = next(entry for entry in json.loads((DATA / "sources.json").read_text("utf-8"))
                      if entry["id"] == SOURCE)
        merged = stage(baseline, output, args.daily, args.web, args.exceptions, source["calibration"])
        (output / "build.log").write_text(run(args.cli.resolve(), output, "build-dict"), encoding="utf-8")
        before_holdout = baseline.parent / "engine-holdout/build"
        holdout = output / "engine-holdout"
        stage_build(before_holdout, holdout, merged, before_holdout / BIGRAM)
        (holdout / "build.log").write_text(run(args.cli.resolve(), holdout, "build-dict"), encoding="utf-8")


if __name__ == "__main__":
    main()
