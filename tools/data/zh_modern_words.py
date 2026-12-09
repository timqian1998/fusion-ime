"""Stage a Chinese lexicon with project-authored modern words."""

import argparse
import csv
import json
from pathlib import Path

from .chinese import HAN_RUN
from .storage import ROOT, read_tsv, write_json, write_tsv
from .verify_zh_internet import hardlink
from .zh_internet import BIGRAM, LEXICON, LEXICON_HEADER, WEIGHTS, weighted_additions

SOURCE = "fusion-ime-zh-modern-words"
WORDS = ROOT / "data/zh_modern_words.tsv"
HEADER = ("word", "pinyin", "category")
# These three reported gaps should lead on their exact keys. In particular,
# the new everyday sense of 丝滑 should precede the existing 四化.
LEAD_WORDS = {"炫酷", "丝滑", "高级感"}
LEAD_WEIGHT = 1.2e-5


def read_words(path=WORDS):
    syllables = {row["syllable"] for row in json.loads(
        (ROOT / "data/pinyin_syllables.json").read_text(encoding="utf-8"))}
    with path.open(encoding="utf-8", newline="") as stream:
        rows = csv.reader(stream, delimiter="\t", quoting=csv.QUOTE_NONE)
        if tuple(next(rows, ())) != HEADER:
            raise ValueError(f"{path}: unexpected header")
        seen = set()
        for line, row in enumerate(rows, 2):
            if len(row) != 3:
                raise ValueError(f"{path}:{line}: expected word, pinyin and category")
            word, reading, category = row
            parts = reading.split(" ")
            if (not HAN_RUN.fullmatch(word) or len(word) != len(parts)
                    or not set(parts) <= syllables or not category or word in seen):
                raise ValueError(f"{path}:{line}: invalid or duplicate word {word!r}")
            seen.add(word)
            yield word, reading, category


def additions(base, words, pair_counts):
    words = list(words)
    yield from weighted_additions(
        base,
        ((word, reading, WEIGHTS["常用"], SOURCE)
         for word, reading, _ in words if word not in LEAD_WORDS),
        pair_counts,
        preserve_homophones=True,
    )
    existing = {(word, reading) for word, reading, _, _ in base}
    for word, reading, _ in words:
        if word in LEAD_WORDS and (word, reading) not in existing:
            yield word, reading, repr(LEAD_WEIGHT), SOURCE


def stage(source, destination):
    build = destination / "build"
    if build.resolve() == source.resolve() or build.resolve().is_relative_to(ROOT):
        raise ValueError("The staged build must be outside the project and the source build")

    lexicon = source / LEXICON
    meta = json.loads(lexicon.with_suffix(".meta.json").read_text(encoding="utf-8"))
    base = list(read_tsv(lexicon))
    if meta["bundle_ok"] is not True or meta["entry_count"] != len(base):
        raise ValueError(f"{lexicon}: baseline provenance or row count is invalid")
    pair_counts = {(left, right): int(count) for left, right, count in read_tsv(source / BIGRAM)
                   if len(left) == len(right) == 1}
    words = list(read_words())
    added = list(additions(base, words, pair_counts))
    license_info = next(item for item in json.loads((ROOT / "data/sources.json").read_text("utf-8"))
                        if item["id"] == SOURCE)
    output = build / LEXICON
    total = write_tsv(output, LEXICON_HEADER, [*base, *added])
    meta["source_ids"] = list(dict.fromkeys([*meta["source_ids"], SOURCE]))
    meta["license"][SOURCE] = license_info["license"]
    meta["entry_count"] = total
    meta["modern_words"] = {"version": license_info["version"], "regression_words": len(words),
                            "added_rows": sum(row[3] == SOURCE for row in [*base, *added])}
    write_json(output.with_suffix(".meta.json"), meta)
    for path in sorted(source.glob("*.tsv")):
        if path == lexicon or not path.with_suffix(".meta.json").is_file():
            continue
        for entry in (path, path.with_suffix(".meta.json")):
            hardlink(entry, build / entry.name)
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Existing build directory with lexicon and metadata")
    parser.add_argument("destination", type=Path, help="Isolated FUSION_IME_HOME for build-dict")
    args = parser.parse_args()
    stage(args.source.resolve(), args.destination.resolve())
