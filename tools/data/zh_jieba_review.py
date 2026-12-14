"""Review Jieba-only Chinese frequencies and stage the authored word floor."""

import argparse
import codecs
import gzip
import json
import re
import zipfile
from collections import defaultdict
from pathlib import Path

from tools.eval.encoding import pinyin_codes, reading_syllables

from .build_all import JIEBA, UNIHAN, ZH_HEADER
from .chinese import HAN_RUN
from .famous_people import SOURCE as PERSON_SOURCE
from .japanese import unihan_properties
from .storage import ROOT, Sources, cache_home, read_tsv, write_json, write_tsv
from .verify_zh_internet import hardlink
from .zh_common_frequency import (EDITORIAL_PATH, GOOGLE, LEXICON, WHOLE_INPUT_ONLY,
                                  character_bonuses, google_counts, read_editorial)
from .zh_internet import BIGRAM, SOURCE as INTERNET, WORDS, read_words, weighted_additions
from .zh_modern_words import SOURCE as MODERN, read_words as modern_words

COMMON_CHARACTER = 2e-6
DEMOTED_CHARACTER = 1.9e-6
BOOK_VOLUMES = 20
WORD_FLOOR = 5e-7
PAIR_MARGIN = 0.99999  # Keep a strict order after f32 rounding and dictionary flag packing.


def jieba_only(source):
    # The suffixes describe spelling and input restrictions, not a second frequency source.
    return source.startswith("jieba-dict+") and source.removesuffix(WHOLE_INPUT_ONLY).split("+")[1:] in (
        ["character"], ["phrase"], ["fallback"], ["unihan-mandarin"],
        ["mozillazg-pinyin-data"], ["mozillazg-phrase-pinyin-data"],
    )


def encoding_images(originals):
    matches = defaultdict(set)
    for word in originals:
        data = word.encode("utf-8")
        try:
            if len(word) == 1:
                image = data[:2].decode("gbk")
            else:
                # final=False discards only an incomplete final GBK lead byte.
                image = codecs.getincrementaldecoder("gbk")().decode(data, final=False)
        except UnicodeDecodeError:
            continue
        if HAN_RUN.fullmatch(image) and image != word:
            matches[image].add(word)
    return matches


def review_jieba(rows, books, standard, traditional, raw_jieba):
    established = {word for word, _, _, source in rows
                   if "aosp-pinyinime" in source.split("+")}
    evidenced = {word for word, (_, volumes) in books.items() if volumes >= BOOK_VOLUMES}
    independent = established | evidenced
    char_images = encoding_images({word for word, _, weight, _ in rows
                                   if len(word) == 1 and word in independent
                                   and float(weight) >= COMMON_CHARACTER})
    # A complete multi-character round trip must point to an independently
    # attested Chinese form. An isolated matching character is insufficient.
    word_images = encoding_images(word for word in independent if len(word) > 1 and HAN_RUN.fullmatch(word))
    other_words = {word for word, _, _, source in rows if len(word) > 1 and not jieba_only(source)}
    removed_words = (word_images.keys() & raw_jieba) - independent - other_words
    kept, lowered, crosscheck, removed, multiword = [], [], [], [], []
    for word, reading, weight, source in rows:
        row = word, reading, weight, source
        if jieba_only(source):
            if len(word) > 1 and word in removed_words:
                removed.append((*row, " ".join(sorted(word_images[word]))))
                continue
            if len(word) == 1 and float(weight) >= COMMON_CHARACTER:
                reason = ("traditional" if word in traditional else "aosp" if word in established else
                          "standard" if word in standard else "books" if word in evidenced else "")
                image = " ".join(sorted(char_images.get(word, ())))
                if not reason:
                    row = word, reading, repr(DEMOTED_CHARACTER), source
                    lowered.append((word, reading, weight, row[2], image))
                if bool(reason) == bool(image):
                    crosscheck.append((word, reading, weight, reason or "no-evidence", image))
        kept.append(row)
    for word in sorted(word_images.keys() & raw_jieba):
        multiword.append((word, " ".join(sorted(word_images[word])),
                          "unsupported" if word in removed_words else "attested"))
    return kept, lowered, crosscheck, removed, multiword


def lift_authored_words(rows, authored, bonuses):
    # The authored stages cap against the input that preceded their additions.
    # Keep that cohort separate from later T66/T72 rows when reusing the caps.
    starts = {}
    for i, (_, _, _, source) in enumerate(rows):
        if source in (INTERNET, MODERN):
            starts.setdefault(source, i)

    targets = {reading for _, reading in authored}
    groups = defaultdict(list)
    for index, (word, reading, weight, source) in enumerate(rows):
        key = reading_syllables(reading)
        if key in targets:
            groups[key].append((index, word, reading, float(weight), source))

    def effective(word, weight, source):
        return weight * (1 if source == PERSON_SOURCE else bonuses.get(word, 1))

    result, audit = list(rows), []
    for key, group in groups.items():
        for index, word, reading, weight, source in group:
            if (word, key) not in authored or weight >= WORD_FLOOR or source == PERSON_SOURCE:
                continue
            target = WORD_FLOOR
            reasons = []
            prior_index = starts.get(source)
            if prior_index is not None:
                prior = (rows[peer] for peer, *_ in group if peer < prior_index)
                pairs = {tuple(term): bonus - 1 for _, term, *_ in group
                         if (bonus := bonuses.get(term, 1)) > 1}
                proposal = next(weighted_additions(prior, [(word, reading, target, source)], pairs,
                                                   preserve_homophones=source == MODERN), None)
                capped = float(proposal[2]) if proposal else weight
                if capped < target:
                    target = capped
                    reasons.append("existing-cap")

            own_effective = effective(word, weight, source)
            for peer, other, _, other_weight, other_source in group:
                if peer == index or other == word:
                    continue
                if other_weight >= weight and other_weight * PAIR_MARGIN < target:
                    target = other_weight * PAIR_MARGIN
                    reasons.append(other)
                other_effective = effective(other, other_weight, other_source)
                if other_effective >= own_effective:
                    ceiling = other_effective / effective(word, 1, source) * PAIR_MARGIN
                    if ceiling < target:
                        target = ceiling
                        reasons.append(other)

            # Preserve the original serialization when the cap binds (including
            # fitted weights rounded to 12 significant digits).
            if target > weight * (1 + 1e-10):
                result[index] = word, reading, repr(target), source
            audit.append((word, reading, rows[index][2], result[index][2], source,
                          " ".join(dict.fromkeys(reasons))))
    return result, audit


def authored_readings():
    # A rare label is explicit even when the same word is present in another list.
    internet = list(read_words(WORDS))
    rare = {(term.word, reading_syllables(term.reading)) for term in internet if term.tier == "少见"}
    inventory = set.intersection(*(set(codes) for codes in pinyin_codes().values()))
    return ({(term.word, reading_syllables(term.reading)) for term in internet if term.kind == "pinyin"}
            | {(word, reading_syllables(reading)) for word, reading, _ in modern_words()}
            | {key for key, action in read_editorial(EDITORIAL_PATH, inventory).items() if action != "alias"}) - rare


def stage(source, destination, sources):
    source, destination = source.resolve(), destination.resolve()
    home = cache_home().resolve()
    if (not destination.is_relative_to(home / "rebuild-t80") or destination.is_relative_to(source)
            or source.is_relative_to(destination) or destination.is_relative_to(ROOT)):
        raise ValueError("Use an isolated destination under FUSION_IME_HOME/rebuild-t80")
    baseline = list(map(tuple, read_tsv(source / LEXICON)))
    meta_name = Path(LEXICON).with_suffix(".meta.json").name
    meta = json.loads((source / meta_name).read_text(encoding="utf-8"))
    if meta["bundle_ok"] is not True or meta["entry_count"] != len(baseline):
        raise ValueError(f"{source}: inconsistent lexicon metadata")

    with sources.get(JIEBA).open(encoding="utf-8") as stream:
        raw_jieba = {line.split()[0] for line in stream if line.strip()}
    with gzip.open(sources.get(GOOGLE), "rt", encoding="utf-8") as stream:
        books = dict(google_counts(stream, raw_jieba | {row[0] for row in baseline}))
    with zipfile.ZipFile(sources.get(UNIHAN)) as archive, archive.open("Unihan_OtherMappings.txt") as stream:
        standard = {char for char, field, _ in unihan_properties(line.decode("utf-8") for line in stream)
                    if field == "kTGH"}
    # Use the same traditional-only flags the engine actually applies.
    variants = (ROOT / "data/han_variants.rs").read_text(encoding="utf-8")
    traditional = set(re.findall(r"\('([^'])', '[^']', true\)", variants))
    rows, lowered, crosscheck, removed, multiword = review_jieba(baseline, books, standard, traditional, raw_jieba)
    rows, raised = lift_authored_words(rows, authored_readings(), character_bonuses(source / BIGRAM))
    build = destination / "build"
    for path in sorted(source.iterdir()):
        if path.is_file() and path.name not in (LEXICON, meta_name):
            hardlink(path, build / path.name)
    count = write_tsv(build / LEXICON, ZH_HEADER, rows)
    for asset in (JIEBA, GOOGLE, UNIHAN):
        if asset.source_id not in meta["source_ids"]:
            meta["source_ids"].append(asset.source_id)
        meta["license"][asset.source_id] = sources.manifest[asset.source_id]["license"]
    write_json(build / meta_name, {**meta, "entry_count": count, "t80": {
        "demoted_character_rows": len(lowered), "removed_word_rows": len(removed),
        "raised_authored_rows": sum(old != new for _, _, old, new, *_ in raised),
        "book_minimum_volume_sum": BOOK_VOLUMES, "authored_frequency_floor": WORD_FLOOR,
    }})
    audit = destination / "audit"
    write_tsv(audit / "lowered.tsv", ("word", "pinyin", "before", "after", "utf8_gbk_originals"),
              sorted(lowered, key=lambda row: (row[1], row[0])))
    write_tsv(audit / "encoding-disagreements.tsv", ("word", "pinyin", "before", "evidence", "utf8_gbk_originals"),
              sorted(crosscheck, key=lambda row: (row[1], row[0])))
    write_tsv(audit / "removed.tsv", (*ZH_HEADER, "utf8_gbk_originals"), sorted(removed))
    write_tsv(audit / "multiword-encoding.tsv", ("word", "utf8_gbk_originals", "evidence"), multiword)
    write_tsv(audit / "authored-floor.tsv", ("word", "pinyin", "before", "after", "source", "limits"),
              sorted(raised, key=lambda row: (row[1], row[0])))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="T74 build directory")
    parser.add_argument("destination", type=Path, help="T80 cache root")
    args = parser.parse_args()
    stage(args.source, args.destination, Sources(cache_home()))
