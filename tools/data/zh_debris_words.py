"""Prepare review decks and compile only explicitly accepted T81c vocabulary."""

import argparse
import json
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from itertools import islice
from pathlib import Path

from tools.eval.encoding import pinyin_codes, pinyin_keys, reading_syllables

from .chinese import HAN_RUN
from .storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from .verify_common_words import evaluate
from .verify_zh_internet import EVAL_HEADER, run, stage_build
from .zh_common_frequency import WHOLE_INPUT_ONLY, character_bonuses, lexical_form
from .zh_daily import DAILY
from .zh_debris import HEADER
from .zh_internet import BIGRAM, LEXICON, LEXICON_HEADER
from .zh_reading_fixes import apply as apply_readings, load as load_readings
from .zh_web_sample import SOURCE
from .zh_web_words import READINGS, WEB_WORDS, best_readings, override_reading, suggest_reading, traditional_characters

DATA = ROOT / "data"
ACCEPTED = DATA / "zh_debris_words.tsv"
SCENES = DATA / "zh_debris_scenes.tsv"
LIMITS = DATA / "zh_debris_weights.tsv"
KINDS = {"日常", "普通"}
FLOOR = 0.5e-6
RESTORE = {"三十九度", "占个座", "健身搭子", "一眼丁真", "鼠鼠我啊", "香迷糊了"}
ENTRY_HEADER = ("word", "pinyin", "kind", "origin", "note")
SCHEMES = ("quanpin", "xiaohe")
VARIANT_FORMS = frozenset("於麽夥擡陜冇暱")
AUTHOR_FORMS = ("著作", "著名", "名著", "著述", "编著", "专著", "著称", "巨著", "译著", "原著")


def simplified_form(word, traditional):
    return (traditional.isdisjoint(word) and VARIANT_FORMS.isdisjoint(word)
            and ("瞭" not in word or "瞭望" in word)
            and ("著" not in word or any(part in word for part in AUTHOR_FORMS))
            and ("乾" not in word or any(part in word for part in ("乾坤", "乾卦", "乾隆"))))


def word_inputs(baseline, raw):
    codes = pinyin_codes()
    inventory = set.intersection(*(set(scheme) for scheme in codes.values()))
    known = best_readings(read_tsv(baseline), raw, inventory)
    overrides = {word: reading_syllables(reading) for word, reading, _ in read_tsv(READINGS)}
    traditional = set(traditional_characters(raw / "TSCharacters.txt"))
    return codes, inventory, known, overrides, traditional


def editor_inputs(stats, baseline, original, output, raw):
    _, inventory, known, overrides, traditional = word_inputs(baseline, raw)
    current = {word for word, *_ in read_tsv(baseline)}

    def records():
        seen = set()
        for scene, words in read_tsv(SCENES):
            for word in words.split():
                if (not lexical_form(word) or not simplified_form(word, traditional)
                        or word in seen or word in current):
                    continue
                seen.add(word)
                reading = suggest_reading(word, known, overrides)
                yield word, " ".join(reading) if inventory.issuperset(reading) else "", "日常", "场景", scene

    write_tsv(output / "scene-missing.tsv", ENTRY_HEADER, records())
    write_tsv(output / "restore-review.tsv", (*ENTRY_HEADER, "decision"), (
        (word, " ".join(override_reading(word, reading_syllables(reading), overrides)),
         "日常", "恢复", category, "")
        for word, reading, category, _ in read_tsv(original) if word not in current
    ))
    if stats.is_file():
        write_tsv(output / "corpus-review-input.tsv", (*HEADER, "pinyin"), (
            (*row, " ".join(suggest_reading(row[0], known, overrides)))
            for row in read_tsv(stats) if not row[-1] and lexical_form(row[0])
            and simplified_form(row[0], traditional)
        ))


def first_candidates(cli, dictionary, output, entries, codes, label, schemes=SCHEMES):
    def compare(scheme):
        rows = []
        for identity, word, reading in entries:
            if reading and all(syllable in codes[scheme] for syllable in reading):
                key = pinyin_keys(reading, scheme, codes)
                rows.append((label, identity, scheme, key, word, "zh", "top1", "ranked",
                             "", "0", "", "", "", "T81c", ""))
        folder = output / scheme
        path = folder / f"{label}.tsv"
        write_tsv(path, EVAL_HEADER, rows)
        if not rows:
            return {}
        return dict(zip((row[1] for row in rows), evaluate(cli, dictionary, folder, scheme, path, rows),
                        strict=True))

    with ThreadPoolExecutor(max_workers=len(schemes)) as pool:
        return list(pool.map(compare, schemes))


def review_queue(cli, dictionary, output, limit, batch_size):
    path = output / "corpus-review-input.tsv"
    codes = pinyin_codes()

    def pending():
        rows = enumerate(read_tsv(path), 1)
        queued = 0
        while batch := list(islice(rows, batch_size)):
            entries = [(str(index), row[0], reading_syllables(row[-1])) for index, row in batch]
            full, xiaohe = first_candidates(cli, dictionary, output / "queue-queries", entries, codes,
                                           f"corpus-{batch[0][0]}")
            for index, row in batch:
                first_full, full_rank = full.get(str(index), ("", None))
                first_he, he_rank = xiaohe.get(str(index), ("", None))
                if full_rank == he_rank == 1:
                    continue
                queued += 1
                yield (queued, *row, first_full, first_he, "")
                if queued >= limit:
                    return

    count = write_tsv(output / "corpus-review.tsv",
                      ("id", *HEADER, "pinyin", "quanpin_first", "xiaohe_first", "decision"), pending())
    print(f"{count} entries for review")


def weights(rows, entries, frequencies, original, bonuses, inventory, traditional, limits=None):
    limits = limits or {}
    existing = {word for word, *_ in rows}
    leaders = defaultdict(float)
    for word, reading, weight, source in rows:
        if len(word) == 2 and float(weight) >= 5e-6 and not source.endswith(WHOLE_INPUT_ONLY):
            leaders[reading] = max(leaders[reading], float(weight) * bonuses.get(word, 1))
    seen = set()
    for word, reading, kind, origin, note in entries:
        valid_form = lexical_form(word) or (origin == "恢复" and word in original
                                             and len(word) >= 2 and HAN_RUN.fullmatch(word))
        if (word in existing or word in seen or not valid_form or kind not in KINDS
                or not simplified_form(word, traditional) or len(word) != len(reading.split())
                or not inventory.issuperset(reading.split()) or not note):
            raise ValueError(f"Invalid or duplicate T81c entry: {word} {reading}")
        seen.add(word)
        rate = frequencies.get(word, 0.0) * 1e-6
        if origin == "恢复" and word not in original:
            raise ValueError(f"Missing T81 original weight for {word}")
        if (origin == "场景" and kind != "日常") or (origin == "语料" and not rate):
            raise ValueError(f"Missing frequency or invalid classification for {word}")
        if origin not in {"场景", "语料", "恢复"} or (kind == "普通" and not rate):
            raise ValueError(f"Invalid provenance or missing evidence for {word}")
        value = rate if kind == "普通" else max(FLOOR, rate, original.get(word, 0.0))
        cap = 0.95 * leaders[reading] / bonuses.get(word, 1) if reading in leaders and len(word) == 2 else 0
        if cap:
            value = min(value, max(cap, FLOOR) if kind == "日常" else cap)
        if word in limits:
            limit, note = limits[word]
            if not note or limit <= 0 or (kind == "日常" and limit < FLOOR):
                raise ValueError(f"Invalid frequency cap for {word}")
            value = min(value, limit)
        source = SOURCE if origin == "语料" else DAILY
        yield (word, reading, f"{value:.12g}", source)
    if unused := limits.keys() - seen:
        raise ValueError(f"Frequency caps require a reviewed new word: {sorted(unused)}")


def build(cli, output, baseline, original, raw, entries_path, stats, fallback_stats=None):
    codes = pinyin_codes()
    inventory = set.intersection(*(set(value) for value in codes.values()))
    traditional = set(traditional_characters(raw / "TSCharacters.txt"))
    source = baseline / LEXICON
    meta = json.loads(source.with_suffix(".meta.json").read_text("utf-8"))
    rows = list(read_tsv(source))
    entries = list(read_tsv(entries_path))
    retained = [row for row in entries if row[3] == "沿用"]
    if retained:
        baseline_pairs = {(word, reading) for word, reading, _, source in rows
                          if source.removesuffix(WHOLE_INPUT_ONLY) == SOURCE}
        if (len({row[0] for row in retained}) != len(retained)
                or any((word, reading) not in baseline_pairs or kind != "普通" or not reason
                       for word, reading, kind, _, reason in retained)):
            raise ValueError("Retained ordinary words must match the T81b web lexicon")
    reviewed_ordinary = {row[0] for row in retained}
    legacy_classes = [(word, reading, "日常" if word not in reviewed_ordinary and
                       kind in {"口语", "口语整句"} else "普通", documents)
                      for word, reading, kind, documents in read_tsv(WEB_WORDS)]
    write_tsv(output / "t81b-classes.tsv", ("word", "pinyin", "kind", "documents"), legacy_classes)
    corrections = {word: (reading, note) for word, reading, kind, origin, note in entries
                   if origin == "复权" and kind == "日常"}
    if sum(row[3] == "复权" for row in entries) != len(corrections):
        raise ValueError("Duplicate or invalid T81 weight restoration")
    entries = [row for row in entries if row[3] not in {"沿用", "复权"}]
    if missing := RESTORE - {word for word, *_ in entries}:
        raise ValueError(f"Required T81 restorations missing: {sorted(missing)}")
    original_words = {word: (reading, float(value)) for word, reading, value, source in
                      read_tsv(original / LEXICON) if source.removesuffix(WHOLE_INPUT_ONLY) == DAILY}
    prior = {word: value for word, (_, value) in original_words.items()}
    restored_weights = []
    for index, (word, reading, weight, source) in enumerate(rows):
        if word not in corrections or source.removesuffix(WHOLE_INPUT_ONLY) != DAILY:
            continue
        prior_reading, prior_weight = original_words[word]
        expected, note = corrections[word]
        if not note or reading != expected or reading != prior_reading or float(weight) >= prior_weight:
            raise ValueError(f"Invalid T81 weight restoration for {word}")
        replacement = (word, reading, f"{prior_weight:.12g}", source)
        rows[index] = replacement
        restored_weights.append(replacement)
    if len(restored_weights) != len(corrections):
        raise ValueError("T81 weight restoration requires the same retained word and reading")
    freqs = ({row[0]: float(row[3]) for row in read_tsv(fallback_stats)}
             if fallback_stats else {})
    measured = {row[0]: float(row[3]) for row in read_tsv(stats)} if stats.exists() else {}
    fallback_words = sum(row[3] == "语料" and row[0] in freqs and row[0] not in measured
                         for row in entries)
    freqs.update(measured)
    limits = {word: (float(ppm) * 1e-6, note) for word, ppm, note in read_tsv(LIMITS)}
    new = list(weights(rows, entries, freqs, prior, character_bonuses(baseline / BIGRAM),
                       inventory, traditional, limits))
    merged = output / "lexicon" / LEXICON
    readings = load_readings()
    total = write_tsv(merged, LEXICON_HEADER, apply_readings((*rows, *new), readings))
    write_json(merged.with_suffix(".meta.json"), {
        **meta, "entry_count": total, "t81c": {"origins": dict(Counter(row[3] for row in entries)),
                                              "classes": dict(Counter(row[2] for row in entries)),
                                              "t81b_classes": dict(Counter(r[2] for r in legacy_classes)),
                                              "restored_weights": len(restored_weights),
                                              "fallback_frequency_count": fallback_words,
                                              "reading_corrections": len(readings)},
    })
    write_tsv(output / "weight-changes.tsv", LEXICON_HEADER, (*new, *restored_weights))
    for source, target in ((baseline, output), (baseline.parent / "engine-holdout/build",
                                                output / "engine-holdout")):
        stage_build(source, target, merged, source / BIGRAM)
        (target / "build.log").write_text(run(cli, target, "build-dict"), encoding="utf-8")


def main():
    home = cache_home()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=home / "rebuild-t81c")
    parser.add_argument("--baseline", type=Path, default=home / "rebuild-t81b/build")
    parser.add_argument("--stats", type=Path)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("inputs")
    queue = commands.add_parser("queue")
    queue.add_argument("cli", type=Path)
    queue.add_argument("--limit", type=int, default=40_000)
    queue.add_argument("--batch-size", type=int, default=5_000)
    compile_words = commands.add_parser("build")
    compile_words.add_argument("cli", type=Path)
    compile_words.add_argument("--entries", type=Path, default=ACCEPTED)
    compile_words.add_argument("--fallback-stats", type=Path,
                               help="Earlier training counts for reviewed words outside the larger ranking")
    args = parser.parse_args()
    output, baseline = args.output.resolve(), args.baseline.resolve()
    if not output.is_relative_to(home / "rebuild-t81c") or baseline.is_relative_to(output):
        parser.error("Use an isolated rebuild-t81c output separate from the baseline")
    stats = args.stats or output / "train-segments.tsv"
    if args.command == "inputs":
        editor_inputs(stats, baseline / LEXICON, baseline.parent / "t81-daily-original.tsv",
                      output, home / "raw")
    elif args.command == "queue":
        if min(args.limit, args.batch_size) < 1:
            parser.error("Queue size and query batch size must be positive")
        review_queue(args.cli.resolve(), baseline.parent / "dict", output, args.limit, args.batch_size)
    else:
        build(args.cli.resolve(), output, baseline, home / "rebuild-t81/build", home / "raw",
              args.entries, stats, args.fallback_stats)


if __name__ == "__main__":
    main()
