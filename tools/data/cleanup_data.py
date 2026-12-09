"""Rebuild the T05e tables and fixtures using the cached source snapshots."""

import argparse
import json
from collections import defaultdict

from .build_all import (CHARACTERS, JP_VARIANTS, KANJI_EXTRAS_ID, KANJI_HEADER, PHRASES, READING_REQUIRED, SUDACHI,
                        TS_CHARACTERS, UNIHAN, ZH_HEADER, ZH_REQUIRED, Build, take_with_required)
from .chinese import HAN_CHAR, character_readings
from .fixture_notice import write_notice
from .ja_frequency import build_frequencies
from .japanese import kanji_readings, opencc_pairs, partition_kanji_readings
from .storage import ROOT, atomic_open, cache_home, read_tsv, write_tsv
from .zh_modern import AISHELL, HOMOPHONE_CAP, MINIMUM_COUNT, PROJECT, THUOCL, modern_lexicon

COMMON_KANJI = "ja_kanji_mandarin.tsv"
RARE_KANJI = "ja_kanji_mandarin_rare.tsv"
MODERN_PROBES = set("气哭 笑哭 打卡 点赞 外卖 二维码 高铁 吐槽 靠谱 笑死 小四".split())
RARE_PROBES = set("骉鱻呒")


def load_whitelist(path):
    overrides = defaultdict(dict)
    for char, reading, reference, reason in read_tsv(path):
        if len(char) != 1 or len(reference) != 1 or not reading or not reason.strip():
            raise ValueError(f"Incomplete kanji whitelist row: {char} {reading}")
        if reading in overrides[char]:
            raise ValueError(f"Duplicate kanji whitelist row: {char} {reading}")
        overrides[char][reading] = reference
    return overrides


def kanji_groups(build, lexicon):
    chars = set(READING_REQUIRED)
    for surface, _, _, _, _, lemma, _ in read_tsv(lexicon):
        chars.update(HAN_CHAR.findall(surface + lemma))
    whitelist = load_whitelist(ROOT / "tools/data/ja_mandarin_whitelist.tsv")
    mandarin, _ = build.readings
    with build.source_text(JP_VARIANTS) as jp, build.source_text(TS_CHARACTERS) as ts:
        rows = kanji_readings(chars, mandarin, opencc_pairs(jp), opencc_pairs(ts), build.kanji_extras)
        common, rare = partition_kanji_readings(rows, mandarin, whitelist)
    return (
        (COMMON_KANJI, common, "kMandarin, kTGHZ2013, documented overrides and project readings"),
        (RARE_KANJI, rare, "Other kHanyuPinyin, kXHC1983 and legacy kHanyuPinlu readings"),
    ), whitelist


def write_kanji_groups(build, groups, lexicon_ids, suffix=""):
    ids = (UNIHAN.source_id, JP_VARIANTS.source_id, *lexicon_ids)
    for name, rows, description in groups:
        sources = (*ids, KANJI_EXTRAS_ID) if name == COMMON_KANJI else ids
        build.output.tsv(name.removesuffix(".tsv") + suffix + ".tsv", KANJI_HEADER, rows, sources,
                         reading_group=description,
                         reading_count=sum(len(pinyin.split()) for _, pinyin, _ in rows),
                         whitelist="tools/data/ja_mandarin_whitelist.tsv")


def build_kanji(build, fixtures):
    lexicon = build.output.root / "ja_lexicon.tsv"
    if not lexicon.is_file():
        build.ja()
    groups, whitelist = kanji_groups(build, lexicon)
    write_kanji_groups(build, groups, (SUDACHI.source_id,))
    fixture_chars = build.fixture_ja_chars | READING_REQUIRED.keys() | whitelist.keys() | set("創氏笑踊")
    for name, rows, _ in groups:
        write_tsv(fixtures / name, KANJI_HEADER, (row for row in rows if row[0] in fixture_chars))


def complete_single_readings(rows, readings):
    existing = {(word, pinyin) for word, pinyin, _, _ in rows if len(word) == 1}
    floor = f"{min(float(weight) for _, _, weight, _ in rows) / 10:.12g}"
    additions = [(char, pinyin, floor, source) for char, readings_by_char in sorted(readings.items())
                 for pinyin, source in sorted(readings_by_char.items()) if (char, pinyin) not in existing]
    return [*rows, *additions], len(additions)


def supplement_readings(mandarin, pinyin_data, variants):
    readings = {char: dict.fromkeys(values, UNIHAN.source_id) for char, values in mandarin.items()}
    for char, values in pinyin_data.items():
        readings.setdefault(char, {}).update(dict.fromkeys(values, CHARACTERS.source_id))
    # Unihan lists the syllabic nasal for 呒. Its attested fǔ reading is indexed
    # on 嘸, which OpenCC maps back to 呒. Keep both readings in the TSV.
    if ("嘸", "呒") not in variants or "fu" not in mandarin.get("嘸", {}):
        raise ValueError("Missing the OpenCC/Unihan variant evidence for 呒 fu")
    readings["呒"].setdefault("fu", f"{UNIHAN.source_id}+opencc-variant")
    return readings


def build_chinese(build, fixtures):
    base = build.zh_lexicons[1]
    rows, calibration, _, aishell, thuocl_notice = modern_lexicon(build, base, CHARACTERS, PHRASES)
    mandarin, standard_chars = build.readings
    with build.source_text(CHARACTERS) as characters, build.source_text(TS_CHARACTERS) as ts:
        readings = supplement_readings(mandarin, character_readings(characters), set(opencc_pairs(ts)))
    rows, added = complete_single_readings(rows, readings)
    syllables = {entry["syllable"] for entry in json.loads((ROOT / "data/pinyin_syllables.json").read_text("utf-8"))}
    # The dictionary compiler also accepts lue/nue as aliases for lve/nve.
    syllables.update(("lue", "nue"))
    supported = {word for word, reading, _, _ in rows if len(word) == 1 and reading in syllables}
    if missing := standard_chars - supported:
        raise ValueError(f"Standard Chinese characters without an input syllable: {sorted(missing)}")
    ids = ("aosp-pinyinime", "jieba-dict", CHARACTERS.source_id, PHRASES.source_id,
           THUOCL.source_id, AISHELL.source_id, PROJECT, UNIHAN.source_id, TS_CHARACTERS.source_id)
    build.output.tsv("zh_lexicon_merged.tsv", ZH_HEADER, rows, ids, frequency_calibration=calibration,
                     baseline_rows=len(base), notice_files=[thuocl_notice], aishell_sentences=len(aishell),
                     aishell_minimum_count=MINIMUM_COUNT, aishell_tokenizer="jieba==0.42.1, HMM=False",
                     homophone_cap=HOMOPHONE_CAP, supplemental_single_readings=added,
                     standard_single_characters_with_supported_reading=len(standard_chars))
    sample = {(word, reading): (word, reading, weight, source)
              for word, reading, weight, source in take_with_required(build.zh_rows, 5000, ZH_REQUIRED)}
    probes = MODERN_PROBES | RARE_PROBES
    for word, reading, frequency, source in rows:
        if word in probes:
            sample[word, reading] = word, reading, frequency, source
    sample["中国", "zhong guo"] = ("中国", "zhong guo", "0.003", "aosp-pinyinime")
    if missing := probes - {word for word, _ in sample}:
        raise ValueError(f"Missing Chinese cleanup fixtures: {sorted(missing)}")
    write_tsv(fixtures / "zh_lexicon.tsv", ZH_HEADER,
              sorted(sample.values(), key=lambda row: (-float(row[2]), row[0], row[1])))
    license_text = (build.output.root / thuocl_notice).read_text(encoding="utf-8")
    with atomic_open(fixtures / "mit-zh-data.txt") as notice:
        notice.write(license_text.replace("Copyright (c) 2018 THUNLP\n",
                                         "Copyright (c) 2018 THUNLP\n"
                                         "Copyright (c) 2016 mozillazg (pinyin-data)\n"
                                         "Copyright (c) 2017 mozillazg (phrase-pinyin-data)\n"))
    write_notice(fixtures)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--step", choices=("ja", "zh"))
    step = parser.parse_args().step
    home = cache_home().resolve()
    if home.is_relative_to(ROOT):
        parser.error("FUSION_IME_HOME must be outside the project directory")
    build = Build(home)
    fixtures = ROOT / "data/fixtures"
    if step in (None, "ja"):
        build_kanji(build, fixtures)
        build_frequencies(build.output, fixtures)
    if step in (None, "zh"):
        build_chinese(build, fixtures)


if __name__ == "__main__":
    main()
