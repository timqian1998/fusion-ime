"""Rebuild or stage the Japanese place-name supplement for the Chinese lexicon."""

import argparse
import csv
import json
import unicodedata
from collections import Counter, defaultdict
from io import TextIOWrapper
from xml.etree import ElementTree as ET
from zipfile import ZipFile

from .build_all import JP_VARIANTS, SUDACHI, TS_CHARACTERS, Build
from .chinese import HAN_RUN
from .ja_modern import CORE
from .japanese import COMMON_MANDARIN_FIELDS, display_surface, hiragana, opencc_pairs
from .storage import ROOT, Asset, cache_home, read_tsv, write_json, write_tsv
from .zh_internet import (BIGRAM, LEXICON, LEXICON_HEADER, LEXICON_NEXT,
                          SOURCE as INTERNET_SOURCE, weighted_additions)

VERIFICATION = "t05h-verification"
PLACES = ROOT / "data/zh_japan_places.tsv"
OVERRIDES = ROOT / "tools/data/zh_japan_place_overrides.tsv"
AUTHORED = "fusion-ime-zh-japan-places"
SUDACHI_SOURCE = "sudachidict-core"
ADMIN = Asset("mic-municipality-codes", "t05h-000925835.xlsx")
HEADER = ("japanese", "chinese", "pinyin", "category", "tier", "source", "corpus_count")
WEIGHTS = {"常用": 5e-6, "一般": 8e-7, "少见": 1e-7}
ADMIN_CATEGORIES = {"市": "城市", "区": "区", "町": "町", "村": "村"}
SUFFIX_READINGS = {"都": ("都", "du"), "道": ("道", "dao"), "府": ("府", "fu"),
                   "県": ("县", "xian"), "市": ("市", "shi")}
PLACE_POS = ("名詞", "固有名詞", "地名")

# Reviewed choices for characters with more than one common Mandarin reading.
# Whole-name overrides take precedence, such as 朝霞 and 八重濑.
READING_OVERRIDES = {
    "万": "wan", "乐": "le", "会": "hui", "伯": "bo", "似": "si", "区": "qu",
    "南": "nan", "叶": "ye", "合": "he", "员": "yuan", "咋": "za", "和": "he",
    "地": "di", "大": "da", "宿": "su", "尾": "wei", "差": "cha", "度": "du",
    "得": "de", "折": "zhe", "摩": "mo", "曾": "zeng", "朝": "chao", "杉": "shan",
    "柏": "bai", "桧": "gui", "泊": "bo", "泷": "long", "洗": "xi", "洞": "dong",
    "涌": "yong", "牟": "mou", "町": "ting", "盛": "sheng", "石": "shi", "祭": "ji",
    "种": "zhong", "色": "se", "藏": "cang", "行": "xing", "见": "jian",
    "角": "jiao", "读": "du", "调": "diao", "迫": "po", "都": "du", "重": "zhong",
    "铫": "diao", "长": "chang", "阿": "a", "陆": "lu", "龟": "gui",
}


def syllables():
    return {row["syllable"] for row in json.loads(
        (ROOT / "data/pinyin_syllables.json").read_text("utf-8"))}


def read_places(path):
    supported = syllables()
    with path.open(encoding="utf-8", newline="") as stream:
        reader = csv.reader(stream, delimiter="\t", quoting=csv.QUOTE_NONE)
        if tuple(next(reader, ())) != HEADER:
            raise ValueError(f"{path}: unexpected header")
        seen = set()
        for number, row in enumerate(reader, 2):
            japanese, chinese, pinyin, category, tier, source, count = row
            parts = pinyin.split(" ")
            if (japanese in seen or not japanese or not HAN_RUN.fullmatch(chinese)
                    or len(parts) != len(chinese) or not set(parts) <= supported
                    or not category or tier not in WEIGHTS
                    or source not in (AUTHORED, SUDACHI_SOURCE) or not count.isascii()
                    or not count.isdecimal()):
                raise ValueError(f"{path}:{number}: invalid or duplicate place name")
            seen.add(japanese)
            yield tuple(row)


def simplify(japanese_variants, traditional):
    replacements = {}
    for old, new in traditional:
        replacements.setdefault(old, new)
    reverse = {}
    for old, new in japanese_variants:
        reverse.setdefault(new, old)

    def convert(name):
        common = (reverse.get(char, char) for char in unicodedata.normalize("NFKC", name))
        return "".join(replacements.get(char, char) for char in common)

    return convert


def municipalities(path):
    # The first sheet includes prefectures, cities and the Tokyo special wards.
    # Sheet 2 lists the ordinance-designated cities and their administrative wards.
    with ZipFile(path) as archive:
        strings = ["".join(node.text or "" for node in item.findall("./{*}t")
                           + item.findall("./{*}r/{*}t"))
                   for item in ET.fromstring(archive.read("xl/sharedStrings.xml"))]
        first = ET.fromstring(archive.read("xl/worksheets/sheet1.xml"))
        second = ET.fromstring(archive.read("xl/worksheets/sheet2.xml"))

    def records(sheet):
        for row in sheet.find("{*}sheetData"):
            fields = {}
            for cell in row:
                if (value := cell.find("{*}v")) is not None:
                    fields[cell.get("r")[0]] = (
                        strings[int(value.text)] if cell.get("t") == "s" else value.text
                    )
            if fields.get("A", "").isdecimal():
                yield fields

    designated = {fields["C"] for fields in records(second) if fields.get("C", "").endswith("市")}
    for fields in records(first):
        if name := fields.get("C"):
            category = "政令市" if name in designated else ADMIN_CATEGORIES[name[-1]]
            yield name, hiragana(unicodedata.normalize("NFKC", fields["E"])), category
        else:
            yield fields["B"], hiragana(unicodedata.normalize("NFKC", fields["D"])), "都道府县"


def sudachi_matches(sources, wanted):
    """Read POS and kana from the two locked source CSVs that make up Core."""
    found = set()
    for asset, filename in ((SUDACHI, "small_lex.csv"), (CORE, "core_lex.csv")):
        with ZipFile(sources.get(asset)) as archive, \
                TextIOWrapper(archive.open(filename), encoding="utf-8", newline="") as stream:
            for row in csv.reader(stream):
                if tuple(row[5:8]) != PLACE_POS:
                    continue
                name = unicodedata.normalize("NFKC", display_surface(row[4]))
                if name in wanted:
                    found.add((name, hiragana(row[11])))
    return found


def corpus_counts(home, matches, authored):
    path = home / "build/ja_word_freq.tsv"
    meta = json.loads(path.with_suffix(".meta.json").read_text("utf-8"))
    if SUDACHI_SOURCE not in meta["source_ids"] or meta["tokenizer"]["SudachiDict-core"] != "20260723":
        raise ValueError(f"{path}: expected T05f SudachiDict Core evidence")
    counts = Counter()
    by_name = defaultdict(dict)
    for name, kana, _, direct, _, _, pos, *_ in read_tsv(path):
        name = unicodedata.normalize("NFKC", name)
        if direct != "0" and pos.split(",")[:3] == list(PLACE_POS):
            key = (name, kana)
            if key in matches:
                counts[key] = max(counts[key], int(direct))
            if name in authored:
                by_name[name][kana] = max(by_name[name].get(kana, 0), int(direct))
    return counts, {name: sum(entries.values()) for name, entries in by_name.items()}


def rebuild_wordlist(home):
    build = Build(home)
    with build.source_text(JP_VARIANTS) as jp, build.source_text(TS_CHARACTERS) as ts:
        convert = simplify(opencc_pairs(jp), opencc_pairs(ts))
    authored = {row[0]: tuple(row) for row in read_tsv(OVERRIDES)}
    places = list(municipalities(build.sources.get(ADMIN)))
    wanted = authored.keys() | {name for name, _, _ in places}
    wanted.update(name[:-1] for name, _, category in places if category in ("城市", "政令市"))
    matches = sudachi_matches(build.sources, wanted)
    counts, authored_counts = corpus_counts(home, matches, authored)
    mandarin, _ = build.readings
    supported = syllables()
    review = defaultdict(set)

    def mandarin_name(name):
        if not HAN_RUN.fullmatch(name):
            return ""
        parts = []
        for char in name:
            readings = mandarin.get(char, {})
            choices = [p for p in readings if p in supported]
            if len(choices) > 1:
                review[char].add(name)
                common = [p for p in choices if readings[p] in COMMON_MANDARIN_FIELDS]
                if len(common) > 1 and char not in READING_OVERRIDES:
                    raise ValueError(f"Review Mandarin reading of {char} in {name}: {common}")
            reading = READING_OVERRIDES.get(char, choices[0] if choices else "")
            if not reading:
                return ""
            parts.append(reading)
        return " ".join(parts)

    rows = {name: (*row, AUTHORED, authored_counts.get(name, 0))
            for name, row in authored.items()}
    for name, kana, category in places:
        core_key = (unicodedata.normalize("NFKC", name), kana)
        count = counts[core_key]
        if core_key in matches or category in ("都道府县", "政令市", "区"):
            tier = "常用" if category in ("都道府县", "政令市", "区") else (
                "一般" if count else "少见")
            suffix = SUFFIX_READINGS.get(name[-1])
            if suffix and (stem := authored.get(name[:-1])):
                chinese, pinyin = stem[1] + suffix[0], stem[2] + " " + suffix[1]
            else:
                chinese = convert(name)
                pinyin = mandarin_name(chinese)
            if pinyin:
                source = SUDACHI_SOURCE if core_key in matches else AUTHORED
                rows.setdefault(name, (name, chinese, pinyin, category, tier, source, count))

        if category in ("城市", "政令市") and len(name) > 2 and kana.endswith("し"):
            stem = name[:-1]
            short_count = counts[(unicodedata.normalize("NFKC", stem), kana[:-1])]
            if short_count:
                chinese = convert(stem)
                if pinyin := mandarin_name(chinese):
                    rows.setdefault(stem, (stem, chinese, pinyin, category, "一般",
                                           SUDACHI_SOURCE, short_count))

    # More than one administrative entity can have the same place name.
    distinct = {(row[1], row[2]) for row in rows.values()}
    if len(distinct) < 1000:
        raise ValueError(f"Expected at least 1000 distinct place names; found {len(distinct)}")
    write_tsv(PLACES, HEADER, sorted(rows.values(), key=lambda row: row[0]))
    write_tsv(home / VERIFICATION / "reading-review.tsv", ("character", "readings", "names"), (
        (char, " ".join(p for p in mandarin[char] if p in supported), " ".join(sorted(names)))
        for char, names in sorted(review.items())
    ))


def baseline(home):
    live = home / "build" / LEXICON
    for candidate in (live, live.with_name(LEXICON_NEXT), home / "t05g-verification" / LEXICON_NEXT):
        meta_path = candidate.with_suffix(".meta.json")
        if candidate.is_file() and meta_path.is_file():
            meta = json.loads(meta_path.read_text("utf-8"))
            if INTERNET_SOURCE in meta["source_ids"] and "t05h" not in meta:
                return candidate, meta
    raise ValueError("T05g must be complete before staging T05h")


def stage(home):
    base_path, meta = baseline(home)
    base = list(read_tsv(base_path))
    if meta["bundle_ok"] is not True or meta["entry_count"] != len(base):
        raise ValueError(f"{base_path}: baseline provenance or row count is invalid")
    places = list(read_places(PLACES))
    if len({(row[1], row[2]) for row in places}) < 1000:
        raise ValueError(f"{PLACES}: expected at least 1000 distinct place names")
    pair_counts = {(left, right): int(count)
                   for left, right, count in read_tsv(home / "build" / BIGRAM)
                   if len(left) == len(right) == 1}
    # Curated spellings can have several Japanese aliases. Insert the strongest
    # weight once, without replacing an existing Chinese word and reading.
    weighted = sorted(((zh, pinyin, WEIGHTS[tier], source)
                       for _, zh, pinyin, _, tier, source, _ in places),
                      key=lambda row: (-row[2], row[3] != AUTHORED, row[0], row[1]))
    added = list(weighted_additions(base, weighted, pair_counts))
    path = home / VERIFICATION / LEXICON_NEXT
    total = write_tsv(path, LEXICON_HEADER, [*base, *added])
    manifest = {item["id"]: item for item in json.loads((ROOT / "data/sources.json").read_text("utf-8"))}
    sources = list(dict.fromkeys([*meta["source_ids"], AUTHORED, SUDACHI.source_id,
                                  SUDACHI_SOURCE, ADMIN.source_id, "tatoeba-jpn"]))
    write_json(path.with_suffix(".meta.json"), {
        **meta,
        "source_ids": sources,
        "license": {**meta["license"], **{source: manifest[source]["license"]
                                        for source in sources if source not in meta["license"]}},
        "entry_count": total,
        "notice_files": list(dict.fromkeys([*meta.get("notice_files", ()), "apache-2.0.txt",
                                           "sudachi-legal.txt", "tatoeba-ja-authors.txt"])),
        "t05h": {
            "baseline": base_path.relative_to(home).as_posix(),
            "baseline_rows": len(base),
            "place_rows": len(places),
            "rows_by_source": dict(Counter(row[5] for row in places)),
            "new_rows": len(added),
            "tier_weights": WEIGHTS,
        },
    })
    return path


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rebuild-wordlist", action="store_true",
                        help="Rebuild the checked-in place table from the locked sources")
    options = parser.parse_args()
    home = cache_home()
    if options.rebuild_wordlist:
        rebuild_wordlist(home)
    stage(home)
