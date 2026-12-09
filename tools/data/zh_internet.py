"""Stage the project-authored internet lexicon without changing the live build."""

import csv
import json
import re
from collections import Counter, defaultdict
from dataclasses import dataclass

from .chinese import HAN_RUN
from .storage import ROOT, cache_home, read_tsv, write_json, write_tsv
from .zh_modern import HOMOPHONE_CAP

SOURCE = "fusion-ime-zh-internet-words"
WORDS = ROOT / "data/zh_internet_words.tsv"
HEADER = ("word", "pinyin", "year", "category", "tier", "input_kind", "expansion", "source")
LEXICON_HEADER = ("word", "pinyin", "frequency", "source")
LEXICON = "zh_lexicon_merged.tsv"
LEXICON_NEXT = "zh_lexicon_merged.next.tsv"
BIGRAM = "zh_bigram.tsv"
VERIFICATION = "t05g-verification"
WEIGHTS = {"常用": 5e-6, "一般": 1e-6, "少见": 2e-7}
COMMON_BASE_WEIGHT = 2e-6
AOSP_COMMON_BASE_WEIGHT = 1e-6
COMMON_HOMOPHONE_CAP = 0.45
COMMON_EFFECTIVE_CAP = 0.8
DIRECT_CHARACTERS = re.compile(r"[a-z0-9]+")
ABBREVIATION = re.compile(r"(?=[a-z0-9]*[a-z])[a-z0-9]{2,}")
# Established homophonic spellings reviewed against the literal pinyin initials.
REVIEWED_INITIALS = {("u1s1", "有一说一", "yysy"), ("y1s1", "有一说一", "yysy")}


@dataclass(frozen=True)
class InternetWord:
    word: str
    reading: str
    year: int
    category: str
    tier: str
    kind: str
    source: str
    expansion: str = ""


def read_words(path):
    with path.open(encoding="utf-8", newline="") as stream:
        yield from parse_words(stream, path)


def parse_words(stream, label):
    rows = csv.reader(stream, delimiter="\t", quoting=csv.QUOTE_NONE)
    if tuple(next(rows, ())) != HEADER:
        raise ValueError(f"{label}: unexpected header")
    syllables = {row["syllable"] for row in json.loads(
        (ROOT / "data/pinyin_syllables.json").read_text("utf-8"))}
    seen = set()
    for line, row in enumerate(rows, 2):
        try:
            word, reading, year, category, tier, kind, expansion, source = row
            if not word or word in seen or not category or tier not in WEIGHTS or source != SOURCE:
                raise ValueError("empty, duplicate or invalid entry")
            if not 2010 <= int(year) <= 2026:
                raise ValueError("year outside 2010–2026")
            if kind == "pinyin":
                if expansion:
                    raise ValueError("only direct abbreviations may have an expansion")
                parts = reading.split(" ")
                if (not HAN_RUN.fullmatch(word) or len(parts) != len(word)
                        or not set(parts) <= syllables):
                    raise ValueError("expected one supported pinyin syllable per Han character")
            elif (kind != "direct" or not DIRECT_CHARACTERS.search(word)
                  or any(not (HAN_RUN.fullmatch(char) or DIRECT_CHARACTERS.fullmatch(char))
                         for char in word)):
                raise ValueError("expected a direct entry with a lowercase letter or digit")
            elif expansion:
                parts = reading.split(" ")
                if (category != "字母缩写" or not ABBREVIATION.fullmatch(word)
                        or not HAN_RUN.fullmatch(expansion) or len(parts) != len(expansion)
                        or not set(parts) <= syllables):
                    raise ValueError("expected a Han expansion and one pinyin syllable per character")
                initials = "".join(part[0] for part in parts)
                if word != initials and (word, expansion, initials) not in REVIEWED_INITIALS:
                    raise ValueError(f"review {word!r}: expansion {expansion!r} has initials {initials!r}")
            elif reading:
                raise ValueError("direct entries without an expansion must leave pinyin empty")
        except ValueError as error:
            raise ValueError(f"{label}:{line}: {error}") from error
        seen.add(word)
        yield InternetWord(word, reading, int(year), category, tier, kind, source, expansion)


def additions(base, words, pair_counts):
    rows = ((term.word, term.reading, WEIGHTS[term.tier], term.source)
            for term in words if term.kind == "pinyin")
    yield from weighted_additions(base, rows, pair_counts)


def weighted_additions(base, rows, pair_counts, *, preserve_homophones=False):
    # Match the aliases used by the dictionary compiler before comparing homophones.
    def canonical(reading):
        aliases = {"lue": "lve", "nue": "nve"}
        return tuple(aliases.get(part, part) for part in reading.split())

    # The default decoder multiplies a complete two-character word's unigram
    # weight by (1 + its character bigram count) when there is no prior context.
    def pair_factor(word):
        return 1 + pair_counts.get(tuple(word), 0) if len(word) == 2 else 1

    existing = set()
    maxima = defaultdict(float)
    common = defaultdict(float)
    common_floor = {}
    effective_maxima = defaultdict(float)
    for word, reading, weight, source in base:
        key = canonical(reading)
        weight = float(weight)
        existing.add((word, key))
        maxima[key] = max(maxima[key], weight)
        threshold = AOSP_COMMON_BASE_WEIGHT if source == "aosp-pinyinime" else COMMON_BASE_WEIGHT
        if preserve_homophones:
            effective = weight * pair_factor(word)
            effective_maxima[key] = max(effective_maxima[key], effective)
            if weight >= threshold:
                common_floor[key] = min(common_floor.get(key, effective), effective)
        if weight >= threshold:
            common[key] = max(common[key], weight * pair_factor(word))

    for word, reading, weight, source in rows:
        key = canonical(reading)
        if (word, key) in existing:
            continue
        maximum = maxima.get(key)
        if key in common:
            weight = min(weight, maximum * COMMON_HOMOPHONE_CAP,
                         common[key] * COMMON_EFFECTIVE_CAP / pair_factor(word))
        elif maximum is not None:
            weight = min(weight, maximum * HOMOPHONE_CAP)
        if preserve_homophones and maximum is not None:
            # Keep the best existing dictionary match and even the weakest
            # common homophone ahead of the supplement at the default weights.
            ceiling = common_floor.get(key, effective_maxima[key])
            weight = min(weight, ceiling * COMMON_EFFECTIVE_CAP / pair_factor(word))
        existing.add((word, key))
        yield word, reading, repr(weight), source


def stage(home):
    base_path = home / "build" / LEXICON
    meta = json.loads(base_path.with_suffix(".meta.json").read_text("utf-8"))
    base = list(read_tsv(base_path))
    if meta["bundle_ok"] is not True or meta["entry_count"] != len(base):
        raise ValueError(f"{base_path}: baseline provenance or row count is invalid")
    words = list(read_words(WORDS))
    pair_counts = {(left, right): int(count) for left, right, count in read_tsv(base_path.with_name(BIGRAM))
                   if len(left) == len(right) == 1}
    added = list(additions(base, words, pair_counts))
    # The existing rows and their order are preserved verbatim at the field level.
    path = home / VERIFICATION / LEXICON_NEXT
    total = write_tsv(path, LEXICON_HEADER, [*base, *added])
    license_info = next(item for item in json.loads((ROOT / "data/sources.json").read_text("utf-8"))
                        if item["id"] == SOURCE)
    write_json(path.with_suffix(".meta.json"), {
        **meta,
        "source_ids": [*meta["source_ids"], SOURCE],
        "license": {**meta["license"], SOURCE: license_info["license"]},
        "entry_count": total,
        "t05g": {
            "version": license_info["version"],
            "baseline_rows": len(base),
            "authored_entries": dict(Counter(term.kind for term in words)),
            "new_rows": len(added),
            "tier_weights": WEIGHTS,
            "homophone_cap": HOMOPHONE_CAP,
            "common_base_weight": COMMON_BASE_WEIGHT,
            "aosp_common_base_weight": AOSP_COMMON_BASE_WEIGHT,
            "common_homophone_cap": COMMON_HOMOPHONE_CAP,
            "common_effective_cap": COMMON_EFFECTIVE_CAP,
        },
    })
    return path


if __name__ == "__main__":
    stage(cache_home())
