"""Retrain the T83 Chinese model with reviewed whole-input-only words."""

import argparse
import json
import subprocess
from collections import defaultdict
from pathlib import Path

from tools.eval.encoding import pinyin_codes

from .chinese import HAN_RUN
from .storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from .verify_zh_internet import hardlink, run
from .zh_common_frequency import WHOLE_INPUT_ONLY
from .zh_daily import MODERN_FLOOR, PROTECTED
from .zh_debris_words import FLOOR, simplified_form
from .zh_internet import LEXICON, LEXICON_HEADER, WORDS as HOT_WORDS
from .zh_modern import WORD_MODEL
from .zh_modern_words import WORDS as MODERN_WORDS
from .zh_phrase_model import (DEFAULT_CORPUS_WEIGHT, MAX_MODEL_BYTES, corpus_frequencies,
                              protected_words, stage_lexicon, train, train_legacy)
from .zh_reading_fixes import canonical
from .zh_web_sample import SOURCE
from .zh_web_words import traditional_characters

REVIEW = ROOT / "data/zh_released_words.tsv"
REVIEW_HEADER = ("word", "pinyin", "estimated_ppm", "pmi", "segments")
NAME = "wikidata-famous-people"
OBSERVE_NAME = ";observe-name"
MIN_ESTIMATED_PPM = 0.15
MIN_PMI = 3
MIN_ESTIMATE_SHARE = 0.45
MIN_NAME_FREQUENCY = 1e-9


def released_rows(rows, review):
    available = defaultdict(set)
    for word, reading, _, source in rows:
        if word in review:
            available[word].add((canonical(reading), source.endswith(WHOLE_INPUT_ONLY)))
    for word, (reading, *_) in review.items():
        if available[word] != {(reading, True)}:
            raise ValueError(f"Unexpected source or reading for released word: {word} {available[word]}")
    for word, reading, value, source in rows:
        if word in review:
            value = f"{float(review[word][1]) * 1e-6:.12g}"
            source = source.removesuffix(WHOLE_INPUT_ONLY)
        yield word, reading, value, source


def load_review(path, home):
    inventory = set.intersection(*(set(codes) for codes in pinyin_codes().values()))
    traditional = set(traditional_characters(home / "raw/TSCharacters.txt"))
    reviewed = {}
    for word, reading, estimated, pmi, segments in read_tsv(path):
        syllables = reading.split()
        parts = segments.split("/")
        if (word in reviewed or len(word) < 2 or not HAN_RUN.fullmatch(word)
                or not simplified_form(word, traditional) or "著" in word
                or len(syllables) != len(word) or not inventory.issuperset(syllables)
                or not 2 <= len(parts) <= 3 or not all(parts) or "".join(parts) != word
                or not MIN_ESTIMATED_PPM <= float(estimated) < float("inf")
                or not MIN_PMI <= float(pmi) < float("inf")):
            raise ValueError(f"Invalid or duplicate release: {word} {reading}")
        reviewed[word] = (reading, estimated, pmi, segments)
    return reviewed


def name_homophones(rows):
    ordinary = defaultdict(set)
    for word, reading, frequency, source in rows:
        if (len(word) >= 2 and float(frequency) >= FLOOR and not source.endswith(WHOLE_INPUT_ONLY)
                and NAME not in source.split(";", 1)[0].split("+")):
            ordinary[canonical(reading)].add(word)
    return {(word, reading) for word, reading, _, source in rows
            if NAME in source.split(";", 1)[0].split("+") and HAN_RUN.fullmatch(word)
            and ordinary.get(canonical(reading), set()) - {word}}


def stage(home, baseline, output, reviewed):
    stage_lexicon(home, baseline, output)
    lexicon = output / "training" / LEXICON
    original = output / "training" / "original.tsv"
    lexicon.replace(original)
    rows = list(released_rows(list(read_tsv(original)), reviewed))
    collisions = name_homophones(rows)
    write_tsv(lexicon, LEXICON_HEADER, (
        (word, reading, value, source + OBSERVE_NAME)
        if source == NAME and (word, reading) in collisions else (word, reading, value, source)
        for word, reading, value, source in rows
    ))


def token_total(rows, observations):
    segmentable = {word for word, _, _, source in rows
                   if source != NAME and not source.endswith(WHOLE_INPUT_ONLY)}
    return sum(count for word, (count, _) in observations.items() if word in segmentable)


def lift_protected_homophones(rows, observations, tokens, protected):
    # Use the observed rate when a strongly attested protected word would
    # still lose an inverted homophone comparison after the geometric blend.
    verified = {word for word in protected if len(word) >= 2 and observations.get(word, (0, 0))[0] >= 1000}
    readings = {canonical(reading) for word, reading, _, _ in rows if word in verified}
    leaders = {}
    peaks = defaultdict(float)
    for word, reading, frequency, source in rows:
        reading = canonical(reading)
        if (reading in readings and not source.endswith(WHOLE_INPUT_ONLY)
                and NAME not in source.split(";", 1)[0].split("+")):
            score = float(frequency)
            if word in verified:
                peaks[word] = max(peaks[word], score)
            if score > leaders.get(reading, (0, ""))[0]:
                leaders[reading] = score, word
    scales = defaultdict(lambda: 1.0)
    for word, reading, frequency, source in rows:
        if (word not in verified or source.endswith(WHOLE_INPUT_ONLY)
                or NAME in source.split(";", 1)[0].split("+")):
            continue
        leading_score, leader = leaders.get(canonical(reading), (0, word))
        count, _ = observations[word]
        other_count, _ = observations.get(leader, (0, 0))
        score = float(frequency)
        observed = count / tokens
        if 0 < score == peaks[word] < leading_score < observed and 0 < other_count * 1.4 <= count:
            scales[word] = max(scales[word], observed / score)
    for word, reading, frequency, source in rows:
        scale = scales.get(word)
        if scale and not source.endswith(WHOLE_INPUT_ONLY) and NAME not in source.split(";", 1)[0].split("+"):
            frequency = f"{float(frequency) * scale:.12g}"
        yield word, reading, frequency, source


def finalize_rows(rows, reviewed, observations, han, tokens, protected, corpus_weight):
    keep = {}
    for word, (reading, estimated, pmi, segments) in reviewed.items():
        count, _ = observations.get(word, (0, 0))
        actual = count / tokens * 1e6
        if actual >= float(estimated) * MIN_ESTIMATE_SHARE:
            keep[word] = (reading, f"{actual:.9g}", pmi, segments)
    collisions = name_homophones(list(released_rows(rows, keep)))
    ordinary_on_release = defaultdict(float)
    for word, (reading, ppm, _, _) in keep.items():
        ordinary_on_release[reading] = max(ordinary_on_release[reading], float(ppm) * 1e-6)
    calibrated = corpus_frequencies(rows, observations, protected, corpus_weight, protected_increase=True)
    for (word, reading, value, source), (_, _, adjusted, _) in zip(rows, calibrated, strict=True):
        if word in keep:
            adjusted = f"{observations[word][0] / tokens:.12g}"
            source = source.removesuffix(WHOLE_INPUT_ONLY)
        elif word in reviewed or source.endswith(WHOLE_INPUT_ONLY):
            adjusted = value
        elif NAME in source.split(";", 1)[0].split("+"):
            adjusted = value
            if (word, reading) in collisions:
                count, _ = observations.get(word, (0, han))
                observed = max(count / han, MIN_NAME_FREQUENCY)
                if observed < float(value):
                    weight = float(value) * (observed / float(value)) ** corpus_weight
                    # Even raw substring counts must not justify a name leading
                    # a newly observed ordinary word with triple the evidence.
                    raw_rate = max(count / tokens, MIN_NAME_FREQUENCY)
                    if raw_rate * 3 <= ordinary_on_release[canonical(reading)] < weight:
                        weight = raw_rate
                    adjusted = f"{weight:.12g}"
        yield (word, reading, adjusted, source)


def publish(home, baseline_build, output, cli, counter, reviewed, protected):
    training, model, build = (output / name for name in ("training", "model", "build"))
    model.mkdir(exist_ok=True)
    build.mkdir(exist_ok=True)
    lexicon = training / LEXICON
    frequencies = model / "unigrams.tsv"
    subprocess.run([counter, "export", lexicon, training / "train.counts", training / "legacy.counts",
                    "32", "12", "8200000", model / WORD_MODEL, frequencies], check=True)
    observations = {word: (int(count), int(han)) for word, count, han in read_tsv(frequencies)}
    han = next(iter(observations.values()))[1]
    originals = list(read_tsv(training / "original.tsv"))
    tokens = token_total(list(released_rows(originals, reviewed)), observations)
    initial = list(finalize_rows(originals, reviewed, observations, han, tokens, protected, DEFAULT_CORPUS_WEIGHT))
    everyday = PROTECTED | MODERN_FLOOR | {row[0] for path in (HOT_WORDS, MODERN_WORDS) for row in read_tsv(path)}
    final = list(lift_protected_homophones(initial, observations, tokens, everyday))
    retained = {word for word, _, _, source in final if word in reviewed and not source.endswith(WHOLE_INPUT_ONLY)}
    dropped = reviewed.keys() - retained
    for path in baseline_build.iterdir():
        if path.is_file() and path.name not in {LEXICON, WORD_MODEL, Path(LEXICON).with_suffix(".meta.json").name,
                                                Path(WORD_MODEL).with_suffix(".meta.json").name}:
            hardlink(path, build / path.name)
    write_tsv(build / LEXICON, LEXICON_HEADER, final)
    write_tsv(build / WORD_MODEL, ("previous", "next", "count"),
              (row for row in read_tsv(model / WORD_MODEL) if dropped.isdisjoint(row[:2])))
    for filename in (LEXICON, WORD_MODEL):
        meta_path = Path(filename).with_suffix(".meta.json")
        metadata = json.loads((baseline_build / meta_path).read_text("utf-8"))
        if filename == LEXICON:
            staged = json.loads((training / meta_path).read_text("utf-8"))
            metadata.update({key: staged[key] for key in ("entry_count", "scene_entries", "scene_additions")})
        metadata["t83c"] = {"released": len(retained), "restored": len(dropped),
                            "corpus_weight": DEFAULT_CORPUS_WEIGHT, "han": han, "tokens": tokens}
        metadata["t83c"]["minimum_estimate_share"] = MIN_ESTIMATE_SHARE
        if filename == WORD_MODEL:
            metadata["tokenizer"] = "T81c maximum-probability segmentation over T83c lexicon"
            metadata["corpus"].update({SOURCE: json.loads((training / "train.json").read_text("utf-8")),
                                       "legacy": json.loads((training / "legacy-sources.json").read_text("utf-8"))})
        write_json(build / meta_path, metadata)
    write_tsv(model / "release-review.tsv", (*REVIEW_HEADER, "count", "observed_ppm", "retained"),
              ((word, *row, count, f"{count / tokens * 1e6:.6f}", word in retained)
               for word, row in reviewed.items() for count, _ in [observations.get(word, (0, han))]))
    write_tsv(model / "frequency-changes.tsv", ("word", "pinyin", "before", "after", "source"),
              ((word, reading, value, adjusted, source) for (word, reading, value, source), (_, _, adjusted, _) in
               zip(originals, final, strict=True) if value != adjusted))
    print(run(cli, output, "build-dict"), end="")
    model_bytes = (output / "dict/zh_bigram.dict").stat().st_size
    if model_bytes > MAX_MODEL_BYTES:
        raise ValueError(f"Chinese bigram model: {model_bytes:,} bytes exceeds the limit")


def main():
    home = cache_home()
    output = home / "rebuild-t83c"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("stage", "train", "legacy", "publish"))
    parser.add_argument("--counter", type=Path)
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--workers", type=int, default=6)
    parser.add_argument("--t09-sets", type=Path, default=home / "eval/holdout/t27-sets")
    args = parser.parse_args()
    if args.command != "stage" and not args.counter:
        parser.error("--counter is required")
    if args.command == "publish" and not args.cli:
        parser.error("--cli is required")
    if args.workers < 1:
        parser.error("--workers must be positive")
    t83 = home / "rebuild-t83"
    if args.command == "stage":
        stage(home, home / "rebuild-t81c/build", output, load_review(REVIEW, home))
    elif args.command == "train":
        train(home, output, t83 / "full/prepared", args.counter.resolve(), args.workers, "train", args.t09_sets)
    elif args.command == "legacy":
        train_legacy(home, output, args.counter.resolve(), args.t09_sets)
    else:
        publish(home, home / "rebuild-t83b/build", output, args.cli.resolve(), args.counter.resolve(),
                load_review(REVIEW, home), protected_words(home))


if __name__ == "__main__":
    main()
