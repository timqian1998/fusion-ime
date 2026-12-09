"""Stage the T56 Chinese lexicon in FUSION_IME_HOME/rebuild-t56/build."""

import argparse
import bz2
import csv
import json
from collections import Counter
from math import exp, log
from pathlib import Path

from tools.eval.holdout import (OPTIONAL_INPUTS, REQUIRED_INPUTS, evaluation_fragments,
                                filtered_records, local_source)

from .build_all import CHARACTERS, PHRASES, TATOEBA, TS_CHARACTERS
from .chinese import (HAN_RUN, character_readings, fit_zh_frequency, longest_match,
                      parse_pinyin_data, tatoeba_sentences, toneless, word_weights)
from .storage import ROOT, Sources, cache_home, read_tsv, write_json, write_tsv
from .verify_zh_internet import hardlink
from .zh_internet import BIGRAM, LEXICON, LEXICON_HEADER, weighted_additions
from .zh_japan_places import WEIGHTS, syllables
from .zh_modern import WIKINEWS, WORD_MODEL, simplify_characters, wikinews_articles

SOURCE = "fusion-ime-zh-japan-life-words"
REBUILD = "rebuild-t56"
DATA = ROOT / "tools/data"
WORDS = DATA / "zh_japan_life_words.tsv"
OVERRIDES = DATA / "zh_japan_life_overrides.tsv"
HEADER = ("word", "category", "tier", "note")
OVERRIDE_HEADER = ("word", "pinyin", "reason")
CATEGORIES = ("饮食", "生活", "文化和娱乐", "购物和品牌")
MANDARIN = TATOEBA["cmn"]
CORPORA = (MANDARIN.source_id, WIKINEWS.source_id)


def rows(stream, header, label, *, optional_tail=False):
    reader = csv.reader(stream, delimiter="\t", quoting=csv.QUOTE_NONE)
    if tuple(next(reader, ())) != header:
        raise ValueError(f"{label}: unexpected header")
    seen = set()
    for line, row in enumerate(reader, 2):
        if optional_tail and len(row) == len(header) - 1:
            row.append("")
        if (len(row) != len(header) or not HAN_RUN.fullmatch(row[0])
                or len(row[0]) < 2 or row[0] in seen or any(field.strip() != field for field in row)):
            raise ValueError(f"{label}:{line}: invalid or duplicate entry")
        seen.add(row[0])
        yield row


def read_words(path=WORDS):
    with path.open(encoding="utf-8", newline="") as stream:
        yield from parse_words(stream, path)


def parse_words(stream, label):
    for word, category, tier, note in rows(stream, HEADER, label, optional_tail=True):
        if category not in CATEGORIES or tier not in WEIGHTS:
            raise ValueError(f"{label}: invalid category or tier for {word}")
        yield word, category, tier, note


def read_overrides(path, words, supported):
    overrides = {}
    with path.open(encoding="utf-8", newline="") as stream:
        for word, pinyin, reason in rows(stream, OVERRIDE_HEADER, path):
            parts = tuple(pinyin.split(" "))
            if word not in words or not reason or len(word) != len(parts) or not supported.issuperset(parts):
                raise ValueError(f"{path}: invalid reading override for {word}")
            overrides[word] = parts
    return overrides


def phrase_readings(lines, supported):
    phrases = {}
    for word, value in parse_pinyin_data(lines):
        parts = tuple(map(toneless, value.split()))
        if len(parts) == len(word) and len(word) >= 2 and supported.issuperset(parts):
            phrases.setdefault(word, parts)
    return phrases


def reading_for(word, characters, phrases, overrides, supported):
    if word in overrides:
        return " ".join(overrides[word])
    parts = []
    for token in longest_match(word, phrases, len(word)):
        if len(token) > 1:
            parts.extend(phrases[token])
        else:
            reading = next((p for p in characters.get(token, ()) if p in supported), None)
            if reading is None:
                raise ValueError(f"{word}: no supported Mandarin reading for {token}")
            parts.append(reading)
    return " ".join(parts)


def load_readings(sources, words):
    supported = syllables()
    overrides = read_overrides(OVERRIDES, words, supported)
    with local_source(sources, CHARACTERS).open(encoding="utf-8") as stream:
        # The cached kMandarin table also separates alternative readings with spaces.
        characters = character_readings(
            f"{key}: {','.join(values.replace(',', ' ').split())}"
            for key, values in parse_pinyin_data(stream)
        )
    with local_source(sources, PHRASES).open(encoding="utf-8") as stream:
        phrases = phrase_readings(stream, supported)
    return {word: reading_for(word, characters, phrases, overrides, supported) for word in words}


def count_words(texts, vocabulary, maximum):
    counts = Counter()
    for text in texts:
        for run in HAN_RUN.findall(text):
            counts.update(word for word in longest_match(run, vocabulary, maximum) if len(word) > 1)
    return counts


def corpus_counts(sources, vocabulary, holdout_sets):
    with local_source(sources, TS_CHARACTERS).open(encoding="utf-8") as stream:
        lines = list(stream)
    conversion = simplify_characters(lines)
    with bz2.open(local_source(sources, MANDARIN), "rt", encoding="utf-8") as stream:
        mandarin = [(identity, text) for identity, text, _ in tatoeba_sentences(stream, "cmn")]
    if holdout_sets is not None:
        from tools.eval.corpus import simplified_forms

        _, overlap_conversion = simplified_forms(lines)
        fragments, _ = evaluation_fragments(holdout_sets, mandarin, overlap_conversion)

    def texts(records, source):
        if holdout_sets is None:
            return (text for _, text in records)
        stats = dict.fromkeys(("original_records", "excluded_sentences",
                               "training_sentences", "records_with_exclusions"), 0)
        return filtered_records(records, source, fragments, overlap_conversion, {}, stats)

    maximum = max(map(len, vocabulary))
    records = ((identity, text.translate(conversion)) for identity, text in mandarin)
    counts = {MANDARIN.source_id: count_words(texts(records, MANDARIN.source_id), vocabulary, maximum)}
    with bz2.open(local_source(sources, WIKINEWS), "rb") as stream:
        records = ((revision, text) for revision, _, text in wikinews_articles(stream, conversion))
        counts[WIKINEWS.source_id] = count_words(texts(records, WIKINEWS.source_id), vocabulary, maximum)
    return counts


def frequencies(words, baseline, counts):
    calibration = {}
    evidence = {}
    for source, corpus in counts.items():
        shared = baseline.keys() & corpus.keys()
        fit = fit_zh_frequency(baseline, {word: corpus[word] for word in shared})
        ceiling = max(corpus[word] for word in shared)
        calibration[source] = fit
        for word in words.keys() & corpus.keys():
            fitted = exp(fit["intercept"] + fit["slope"] * log(min(corpus[word], ceiling)))
            evidence[word] = max(evidence.get(word, 0), fitted)
    return {word: evidence.get(word, WEIGHTS[tier])
            for word, (_, _, tier, _) in words.items()}, calibration


def stage(home, destination, *, base_build=None, holdout=False):
    base_build = base_build or home / "build"
    live_lexicon = base_build / LEXICON
    meta = json.loads(live_lexicon.with_suffix(".meta.json").read_text("utf-8"))
    base = list(read_tsv(live_lexicon))
    if (meta.get("bundle_ok") is not True or meta.get("entry_count") != len(base)
            or "t05h" not in meta or SOURCE in meta["source_ids"]):
        raise ValueError(f"{live_lexicon}: expected the approved T05h baseline without T56")

    words = {row[0]: row for row in read_words()}
    if not 800 <= len(words) <= 1500:
        raise ValueError(f"{WORDS}: expected 800 to 1500 entries")
    sources = Sources(home)
    readings = load_readings(sources, words)
    model_build = home / "eval/holdout/build" if holdout else base_build
    holdout_sets = home / "eval/sets" if holdout else None
    baseline = word_weights(base)
    counts = corpus_counts(sources, baseline.keys() | words.keys(), holdout_sets)
    weights, calibration = frequencies(words, baseline, counts)
    pair_counts = {(left, right): int(count)
                   for left, right, count in read_tsv(model_build / BIGRAM)
                   if len(left) == len(right) == 1}
    added = list(weighted_additions(base, ((word, readings[word], weights[word], SOURCE)
                                           for word in words), pair_counts, preserve_homophones=True))

    output = destination / "build"
    for name in (*REQUIRED_INPUTS, *OPTIONAL_INPUTS, BIGRAM, WORD_MODEL):
        if name == LEXICON:
            continue
        source = (model_build if name in (BIGRAM, WORD_MODEL) else base_build) / name
        if name in OPTIONAL_INPUTS and not source.is_file():
            continue
        for path in (source, source.with_suffix(".meta.json")):
            hardlink(path, output / path.name)
    if not holdout:
        for folder in (home / "build", base_build):
            for path in folder.glob("*attribution.tsv"):
                hardlink(path, output / path.name)

    lexicon = output / LEXICON
    total = write_tsv(lexicon, LEXICON_HEADER, [*base, *added])
    ids = list(dict.fromkeys([*meta["source_ids"], SOURCE, TS_CHARACTERS.source_id, *CORPORA]))
    write_json(lexicon.with_suffix(".meta.json"), {
        **meta,
        "source_ids": ids,
        "license": {**meta["license"], **{id_: sources.manifest[id_]["license"] for id_ in ids}},
        "entry_count": total,
        "t56": {
            "baseline_rows": len(base),
            "new_rows": len(added),
            "rows_by_category": dict(Counter(row[1] for row in words.values())),
            "tier_weights": WEIGHTS,
            "frequency_calibration": calibration,
            "holdout": holdout,
        },
    })
    added_weights = {word: weight for word, _, weight, _ in added}
    write_tsv(destination / "life-readings.tsv",
              (*HEADER, "pinyin", *CORPORA, "proposed_weight", "added_weight"),
              ((*row, readings[word], *(counts[source][word] for source in CORPORA),
                weights[word], added_weights.get(word, "")) for word, row in words.items()))
    return lexicon


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-build", type=Path,
                        help="TSV snapshot used to build the current release, if different from the live build cache")
    options = parser.parse_args()
    home = cache_home()
    print(stage(home, home / REBUILD, base_build=options.base_build))
