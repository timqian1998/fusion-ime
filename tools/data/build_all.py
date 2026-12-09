#!/usr/bin/env python3
"""Build offline lexicon TSVs. Run from the repo root with --help for steps."""

import argparse
import bz2
import csv
import gzip
import io
import json
import sys
import tarfile
import zipfile
from collections import Counter
from functools import cached_property
from itertools import islice, pairwise
from pathlib import Path

if __package__ in (None, ""):
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(Path(__file__).resolve().parents[2]))

from tools.data.chinese import (HAN_CHAR, HAN_RUN, annotate_jieba, character_readings, english_lexicon_counts, english_tokens, longest_match, merge_zh,
                                normalize_weights, parse_aosp, sorted_counts,
                                tatoeba_sentences)
from tools.data.ja_frequency import TATOEBA_JA, build_frequencies, write_fixture
from tools.data.prediction import build_chinese_holdout, build_predictions
from tools.data.japanese import (CORE_FIXTURE_WORDS, JA_SURFACE, JA_WORDS, VERBS, compound_forms,
                                 han_variant_rows, kanji_readings, lexicon_rows, mandarin_index, opencc_pairs,
                                 parse_radical_table, project_kanji_readings, radical_rows, unihan_properties)
from tools.data.loanwords import KATAKANA, jmdict_rows, unidic_rows, wold_language_index, wold_rows
from tools.data.storage import (ROOT, Asset, Output, Sources, atomic_open, cache_home, read_tsv,
                                write_tsv)
from tools.data.zh_modern import (LEGACY_BIGRAM_MINIMUM, NGRAM_HEADER, WORD_MODEL,
                                  WORD_MODEL_MINIMUM, WordModelCounts, build_modern)

AOSP = Asset("aosp-pinyinime", "aosp.b64")
JIEBA = Asset("jieba-dict", "jieba-dict.txt")
CHARACTERS = Asset("mozillazg-pinyin-data", "mozillazg-kmandarin.txt")
PHRASES = Asset("mozillazg-phrase-pinyin-data", "mozillazg-phrase-pinyin.txt")
SUDACHI = Asset("sudachidict-small", "sudachi-small.zip")
UNIHAN = Asset("unihan-mandarin", "unihan.zip")
RADICALS = Asset("unicode-cjk-radicals", "cjk-radicals.txt")
WOLD = Asset("wold-japanese", "wold-v4.zip")
UNIDIC = Asset("unidic-loanwords", "unidic.tar.gz")
UNIDIC_ROOT = "unidic-mecab-2.1.2/"
JMDICT = Asset("jmdict-loanwords", "jmdict.gz", rolling=True)
FLORES = Asset("flores-200", "flores200.tar.gz")
OPENCC_ROOT = "https://raw.githubusercontent.com/BYVoid/OpenCC/ver.1.1.9/"
JP_VARIANTS = Asset("opencc-japanese-variants", "JPVariants.txt",
                    OPENCC_ROOT + "data/dictionary/JPVariants.txt")
TS_CHARACTERS = Asset("opencc-japanese-variants", "TSCharacters.txt",
                      OPENCC_ROOT + "data/dictionary/TSCharacters.txt")
# Restricted forms with a different spelling in ordinary Chinese, per the 2013 standard list.
RESTRICTED_STANDARD_CHARS = {
    "於",  # Surname and 於菟; use 于 as the preposition.
    "釐",  # xī in names; use 厘 for lí.
    "麽",  # mó as in 幺麽; use 么 in ordinary words such as 什么.
    "剋",  # kēi when scolding or hitting someone; use 克 in ordinary words.
    "苧",  # Place-name usage; use 苎 for zhù as in 苎麻.
    "昇",  # Personal names such as 毕昇; use 升 for rising.
    "陞",  # Personal and place names; use 升 in ordinary words.
    "氾",  # fán in names; use 泛 for fàn.
    "甦",  # Personal names; use 苏 as in 苏醒.
    "甯",  # Personal names; use 宁 as in 安宁.
    "祕",  # Personal names; use 秘 as in 秘密.
    "脩",  # Dried meat as in 束脩; use 修 for other senses.
    "蒐",  # A plant name or a spring hunt; use 搜 for other senses.
}
TATOEBA = {
    lang: Asset(f"tatoeba-{lang}", f"tatoeba-{lang}-detailed.tsv.bz2",
                f"https://downloads.tatoeba.org/exports/per_language/{lang}/{lang}_sentences_detailed.tsv.bz2",
                use_ranges=lang == "eng", rolling=True)
    for lang in ("cmn", "eng")
}
SUDACHI_LEGAL = Asset(SUDACHI.source_id, "sudachi-legal.txt",
                      "https://raw.githubusercontent.com/WorksApplications/SudachiDict/v20260723/LEGAL")
APACHE = Asset(SUDACHI.source_id, "apache-2.0.txt",
               "https://raw.githubusercontent.com/WorksApplications/SudachiDict/v20260723/LICENSE-2.0.txt")
UNICODE_LICENSE = Asset(UNIHAN.source_id, "unicode-license.txt", "https://www.unicode.org/license.txt")

ZH_HEADER = ("word", "pinyin", "frequency", "source")
JA_HEADER = ("surface", "reading", "pos", "conjugation_type", "conjugation_form", "lemma", "cost")
KANJI_HEADER = ("kanji", "mandarin", "reading_source")
KANJI_EXTRAS = "data/ja_kanji_extra_readings.tsv"
KANJI_EXTRAS_ID = "fusion-ime-ja-kanji-extra-readings"
RADICAL_HEADER = ("hanzi", "radical_number", "radical", "aux_code")
LOAN_HEADER = ("katakana", "language", "original", "wasei_eigo", "source")
UNIDIC_HEADER = ("katakana", "variants", "original", "original_note", "pos",
                 "language", "wasei_eigo", "language_evidence")
UNIDIC_SAMPLE = set(
    "コンピューター アルバイト パソコン テレビ コーヒー サラリーマン パン イクラ "
    "コンセント エアコン オーブン カメラ クロワッサン コート サッカー タクシー "
    "チーズ テーブル ニュース バス ピアノ ホテル ボサノバ ラジオ レストラン インターナル".split()
)
EN_HEADER = ("word", "frequency")
ZH_REQUIRED = set("中国 输入法 成日 哭 是 有 龙 钥 账号 欢心 涌入 笑死 小四 解构 國".split())
EN_REQUIRED = set("tsunami made you computer internal diversity".split())
READING_REQUIRED = {"承": "cheng", "食": "shi", "読": "du", "気": "qi", "込": "ru"}


class Build:
    def __init__(self, home):
        self.sources = Sources(home)
        self.output = Output(home / "build", self.sources)

    def source_text(self, asset):
        return self.sources.get(asset).open(encoding="utf-8")

    @cached_property
    def zh_rows(self):
        return list(normalize_weights(parse_aosp(self.sources.get(AOSP).read_bytes())))

    @cached_property
    def readings(self):
        with zipfile.ZipFile(self.sources.get(UNIHAN)) as archive:
            with io.TextIOWrapper(archive.open("Unihan_Readings.txt"), encoding="utf-8") as stream:
                return mandarin_index(unihan_properties(stream))

    @cached_property
    def kanji_extras(self):
        inventory = json.loads((ROOT / "data/pinyin_syllables.json").read_text(encoding="utf-8"))
        with (ROOT / KANJI_EXTRAS).open(encoding="utf-8", newline="") as rows:
            return project_kanji_readings(rows, {entry["syllable"] for entry in inventory})

    @cached_property
    def zh_lexicons(self):
        with self.source_text(JIEBA) as jieba, self.source_text(CHARACTERS) as characters, \
                self.source_text(PHRASES) as phrases:
            character_lines = list(characters)
            jieba_rows = list(normalize_weights(annotate_jieba(jieba, character_lines, phrases)))
        merged, calibration = merge_zh(self.zh_rows, jieba_rows, character_readings(character_lines))
        return jieba_rows, merged, calibration

    def zh(self):
        self.output.tsv("zh_lexicon.tsv", ZH_HEADER, self.zh_rows, (AOSP.source_id,))
        ids = (JIEBA.source_id, CHARACTERS.source_id, PHRASES.source_id)
        jieba_rows, merged, calibration = self.zh_lexicons
        self.output.tsv("zh_lexicon_jieba.tsv", ZH_HEADER, jieba_rows, ids)
        self.output.tsv("zh_lexicon_merged.tsv", ZH_HEADER, merged, (AOSP.source_id, *ids),
                        bundle_ok=True, frequency_calibration=calibration)
        words = {row[0] for row in self.zh_rows}
        maximum = max(map(len, words))
        counts = Counter()
        word_model = WordModelCounts()

        def tally(sentence):
            for run in HAN_RUN.findall(sentence):
                tokens = list(longest_match(run, words, maximum))
                counts.update(pairwise(tokens))
                word_model.update(tokens, words)

        self.tatoeba("cmn", "zh_bigram", tally)
        bigram_sources = (TATOEBA["cmn"].source_id, AOSP.source_id)
        self.output.tsv("zh_bigram.tsv", NGRAM_HEADER,
                        ((*pair, count) for pair, count in sorted_counts(counts, LEGACY_BIGRAM_MINIMUM)),
                        bigram_sources, attribution="zh_bigram.attribution.tsv",
                        minimum_count=LEGACY_BIGRAM_MINIMUM)
        self.output.tsv(WORD_MODEL, NGRAM_HEADER, word_model.rows(), bigram_sources,
                        attribution="zh_bigram.attribution.tsv", minimum_count=WORD_MODEL_MINIMUM,
                        tokenizer="AOSP longest match")

    def zh_modern(self):
        baseline = self.output.root / "zh_lexicon_merged.tsv"
        base = list(map(tuple, read_tsv(baseline))) if baseline.exists() else self.zh_lexicons[1]
        build_modern(self, base, ZH_HEADER, CHARACTERS, PHRASES, TS_CHARACTERS, TATOEBA["cmn"])

    def tatoeba(self, lang, name, tally):
        asset = TATOEBA[lang]

        def attribution():
            with bz2.open(self.sources.get(asset), "rt", encoding="utf-8") as stream:
                for sentence_id, sentence, author in tatoeba_sentences(stream, lang):
                    tally(sentence)
                    yield sentence_id, author

        self.output.tsv(name + ".attribution.tsv", ("sentence_id", "author"), attribution(),
                        (asset.source_id,), sentence_url_template="https://tatoeba.org/en/sentences/show/{sentence_id}")

    def en(self):
        counts = Counter()
        self.tatoeba("eng", "en_words", lambda sentence: counts.update(english_tokens(sentence)))
        self.output.tsv("en_words.tsv", EN_HEADER, english_lexicon_counts(counts), (TATOEBA["eng"].source_id,),
                        attribution="en_words.attribution.tsv")

    def ja_lexicon(self, filename, inputs, **details):
        def records():
            for asset, member in inputs:
                with zipfile.ZipFile(self.sources.get(asset)) as archive, \
                        io.TextIOWrapper(archive.open(member), encoding="utf-8", newline="") as stream:
                    yield from csv.reader(stream, strict=True)

        return self.output.tsv(filename, JA_HEADER, lexicon_rows(records),
                               tuple(asset.source_id for asset, _ in inputs),
                               project_additions="Six test verb paradigms, with form marked 複合形-*",
                               **details)

    def ja(self):
        lexicon = self.ja_lexicon("ja_lexicon.tsv", ((SUDACHI, "small_lex.csv"),))
        kanji = set(READING_REQUIRED)
        for surface, _, _, _, form, lemma, _ in read_tsv(lexicon):
            if not form.startswith("複合形-"):
                kanji.update(HAN_CHAR.findall(surface + lemma))
        with self.source_text(JP_VARIANTS) as jp, self.source_text(TS_CHARACTERS) as ts:
            self.output.tsv("ja_kanji_mandarin.tsv", KANJI_HEADER,
                            kanji_readings(kanji, self.readings[0], opencc_pairs(jp), opencc_pairs(ts),
                                           self.kanji_extras),
                            (UNIHAN.source_id, JP_VARIANTS.source_id, SUDACHI.source_id, KANJI_EXTRAS_ID))

    @cached_property
    def wold_loans(self):
        with zipfile.ZipFile(self.sources.get(WOLD)) as archive:
            with io.TextIOWrapper(archive.open("wold-4.0/cldf/forms.csv"), encoding="utf-8", newline="") as forms, \
                    io.TextIOWrapper(archive.open("wold-4.0/cldf/borrowings.csv"), encoding="utf-8", newline="") as origins:
                return sorted(set(wold_rows(csv.DictReader(forms), csv.DictReader(origins), katakana_only=False)))

    def unidic_loanwords(self):
        evidence = wold_language_index(self.wold_loans)
        with tarfile.open(self.sources.get(UNIDIC), "r:gz") as archive:
            with io.TextIOWrapper(archive.extractfile(UNIDIC_ROOT + "lex.csv"), encoding="utf-8", newline="") as stream:
                self.output.tsv("loanwords_unidic.tsv", UNIDIC_HEADER,
                                unidic_rows(csv.reader(stream, strict=True), evidence),
                                (UNIDIC.source_id, WOLD.source_id), bundle_ok=True,
                                version=self.sources.manifest[UNIDIC.source_id]["version"],
                                notice_files=["unidic-bsd.txt", "NOTICE.md"])

    def loanwords(self, include_jmdict=True):
        self.output.tsv("loanwords.tsv", LOAN_HEADER,
                        (row for row in self.wold_loans if KATAKANA.fullmatch(row[0])), (WOLD.source_id,))
        self.unidic_loanwords()
        if include_jmdict:
            with gzip.open(self.sources.get(JMDICT), "rb") as stream:
                self.output.tsv("loanwords_jmdict.tsv", LOAN_HEADER, sorted(set(jmdict_rows(stream))),
                                (JMDICT.source_id,), bundle_ok=False)

    def eval(self):
        languages = ("zho_Hans", "jpn_Jpan", "eng_Latn")
        counts = {"dev": 997, "devtest": 1012}
        with tarfile.open(self.sources.get(FLORES), "r:gz") as archive:
            for split, count in counts.items():
                for language in languages:
                    filename = f"{language}.{split}"
                    member = f"./flores200_dataset/{split}/{filename}"
                    with io.TextIOWrapper(archive.extractfile(member), encoding="utf-8") as stream:
                        lines = stream.read().splitlines()
                    if len(lines) != count or not all(lines):
                        raise ValueError(f"{filename}: expected {count} non-empty aligned sentences")
                    self.output.tsv(f"eval/{filename}.tsv", ("sentence_id", "text"),
                                    enumerate(lines, 1), (FLORES.source_id,), bundle_ok=False)

    @cached_property
    def fixture_zh(self):
        return take_with_required(self.zh_rows, 5000, ZH_REQUIRED)

    @cached_property
    def fixture_ja(self):
        # Sudachi costs favor some scripts over others, so sample each script
        # by cost and retain every source row of the requested lemmas.
        groups = {"kanji": {}, "kana": {}, "katakana": {}}
        selected = set()
        for row in map(tuple, read_tsv(self.output.root / "ja_lexicon.tsv")):
            surface, reading, pos, _, _, lemma, cost = row
            if surface in JA_WORDS or lemma in VERBS:
                selected.add(row)
            if not JA_SURFACE.fullmatch(surface) or pos.startswith(("補助記号", "記号", "空白", "名詞,固有名詞")):
                continue
            if HAN_CHAR.search(surface):
                group = groups["kanji"]
            elif KATAKANA.fullmatch(surface):
                group = groups["katakana"]
            else:
                group = groups["kana"]
            key = (surface, reading)
            ranked = (int(cost), row)
            if key not in group or ranked < group[key]:
                group[key] = ranked
        for group in groups.values():
            selected.update(row for _, row in sorted(group.values())[:250])
        return sorted(selected, key=lambda row: (int(row[-1]), row))

    @cached_property
    def fixture_ja_chars(self):
        return set(HAN_CHAR.findall("".join(row[0] + row[5] for row in self.fixture_ja)))

    def radicals(self):
        mandarin, common = self.readings
        zh_chars = set(HAN_CHAR.findall("".join(row[0] for row in self.fixture_zh)))
        needed = common | self.fixture_ja_chars | zh_chars | READING_REQUIRED.keys()
        with self.source_text(RADICALS) as table:
            radicals = parse_radical_table(table)
        with zipfile.ZipFile(self.sources.get(UNIHAN)) as archive:
            with io.TextIOWrapper(archive.open("Unihan_IRGSources.txt"), encoding="utf-8") as stream:
                self.output.tsv("radical_aux.tsv", RADICAL_HEADER,
                                radical_rows(unihan_properties(stream), radicals, mandarin, needed),
                                ("unihan-radicals", UNIHAN.source_id, RADICALS.source_id))

    def han_variants(self):
        with zipfile.ZipFile(self.sources.get(UNIHAN)) as archive, \
                io.TextIOWrapper(archive.open("Unihan_Variants.txt"), encoding="utf-8") as unihan, \
                io.TextIOWrapper(archive.open("Unihan_OtherMappings.txt"), encoding="utf-8") as mappings, \
                self.source_text(JP_VARIANTS) as jp, self.source_text(TS_CHARACTERS) as ts:
            standard_chars = {char for char, field, _ in unihan_properties(mappings) if field == "kTGH"}
            rows = han_variant_rows(unihan_properties(unihan), opencc_pairs(jp), opencc_pairs(ts))
        unrestricted_chars = standard_chars - RESTRICTED_STANDARD_CHARS
        with atomic_open(ROOT / "data/han_variants.rs") as stream:
            stream.write("// Generated by tools/data/build_all.py --step han-variants.\n"
                         "// Unihan 17.0.0 (Unicode-3.0) and OpenCC ver.1.1.9 (Apache-2.0).\n"
                         "// Omit Unihan kTGH standard characters except for restricted-use forms.\n"
                         "static HAN_VARIANTS: &[(char, char, bool)] = &[\n")
            for source, target, traditional in rows:
                if source in unrestricted_chars:
                    continue
                traditional = traditional or source in RESTRICTED_STANDARD_CHARS
                stream.write(f"    ('{source}', '{target}', {str(traditional).lower()}),\n")
            stream.write("];\n")

    def fixtures(self):
        fixtures = ROOT / "data/fixtures"
        build = self.output.root
        ja_chars = self.fixture_ja_chars | READING_REQUIRED.keys()
        all_chars = ja_chars | set(HAN_CHAR.findall("".join(row[0] for row in self.fixture_zh)))
        ja_readings = [row for row in read_tsv(build / "ja_kanji_mandarin.tsv") if row[0] in ja_chars]
        if {row[0] for row in ja_readings} != ja_chars:
            raise ValueError("Missing Japanese characters in readings fixture")
        for char, pinyin, _ in ja_readings:
            if char in READING_REQUIRED and READING_REQUIRED[char] not in pinyin.split():
                raise ValueError(f"Incorrect Mandarin reading for {char}: {pinyin}")
        radicals = [row for row in read_tsv(build / "radical_aux.tsv") if row[0] in all_chars]
        if {row[0] for row in radicals} != all_chars or next(row[3] for row in radicals if row[0] == "钥") != "J":
            raise ValueError("Missing fixture radicals or incorrect radical code for 钥")
        english = take_with_required(read_tsv(build / "en_words.tsv"), 3000, EN_REQUIRED)
        for verb, (reading, conjugation) in VERBS.items():
            forms = {row[4] for row in self.fixture_ja if row[5] == verb and row[3] == conjugation}
            compounds = {row[4] for row in compound_forms(verb, conjugation, 0, "")}
            if not compounds <= forms or (verb, reading) not in {(row[0], row[1]) for row in self.fixture_ja}:
                raise ValueError(f"Incomplete fixture paradigm for {verb}")
        if not JA_WORDS <= {row[0] for row in self.fixture_ja}:
            raise ValueError("Missing required Japanese fixture words")
        loanwords = [row for row in read_tsv(build / "loanwords_unidic.tsv") if row[0] in UNIDIC_SAMPLE]
        if missing := UNIDIC_SAMPLE - {row[0] for row in loanwords}:
            raise ValueError(f"Missing required UniDic fixture words: {sorted(missing)}")
        # Give T07's ambiguous acceptance examples a known winner in the fixture
        # profile. The complete dictionaries keep the published source weights.
        chinese_fixture = [
            (word, pinyin, "0.003", source) if (word, pinyin) == ("中国", "zhong guo")
            else (word, pinyin, frequency, source)
            for word, pinyin, frequency, source in self.fixture_zh
        ]
        english = [(word, "3200" if word == "computer" else frequency) for word, frequency in english]
        # The Small build has no full-table rows for the supplemental Core fixtures.
        ja_fixture = list(self.fixture_ja)
        existing = fixtures / "ja_lexicon.tsv"
        if existing.is_file():
            ja_fixture.extend(row for row in map(tuple, read_tsv(existing))
                              if row[0] in CORE_FIXTURE_WORDS and row not in ja_fixture)
        outputs = (
            ("zh_lexicon.tsv", ZH_HEADER, chinese_fixture),
            ("ja_lexicon.tsv", JA_HEADER, ja_fixture),
            ("ja_kanji_mandarin.tsv", KANJI_HEADER, ja_readings),
            ("loanwords.tsv", LOAN_HEADER, list(read_tsv(build / "loanwords.tsv"))),
            ("loanwords_unidic.tsv", UNIDIC_HEADER, loanwords),
            ("en_words.tsv", EN_HEADER, english),
            ("radical_aux.tsv", RADICAL_HEADER, radicals),
        )
        paths = []
        for filename, header, rows in outputs:
            path = fixtures / filename
            write_tsv(path, header, rows)
            paths.append(path)
        if (build / "ja_word_freq.tsv").is_file():
            write_fixture(build / "ja_word_freq.tsv", fixtures)
        if (fixtures / "loanwords_unidic.tsv").stat().st_size > 200_000:
            raise ValueError("UniDic fixture exceeds 0.2 MB")
        paths.extend(self.fixture_notice(fixtures))
        size = sum(path.stat().st_size for path in paths)
        if size > 1_500_000:
            raise ValueError(f"T05 fixtures exceed 1.5 MB: {size:,} bytes")
        print(f"T05 fixtures: {size:,} bytes. Required words, verb forms, kanji and 钥 → J verified.")

    def fixture_notice(self, fixtures):
        from tools.data.fixture_notice import make_notice

        with tarfile.open(self.sources.get(UNIDIC), "r:gz") as archive:
            path = fixtures / "unidic-bsd.txt"
            with io.TextIOWrapper(archive.extractfile(UNIDIC_ROOT + "BSD"), encoding="utf-8") as notice, \
                    atomic_open(path) as stream:
                stream.write(notice.read())
        return [path, *make_notice(fixtures, self.output.root, self.sources,
                                   APACHE, SUDACHI_LEGAL, UNICODE_LICENSE)]


def take_with_required(rows, limit, required):
    iterator = iter(rows)
    selected = list(islice(iterator, limit))
    missing = required - {row[0] for row in selected}
    if missing:
        selected.extend(row for row in iterator if row[0] in missing)
    if not required <= {row[0] for row in selected}:
        raise ValueError(f"Missing fixture words: {required - {row[0] for row in selected}}")
    return selected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    steps = ("zh", "zh-modern", "ja", "ja-modern", "ja-frequency", "loanwords", "loanwords-unidic", "en", "radicals",
             "eval", "fixtures", "han-variants", "compare", "prediction", "prediction-zh-eval")
    parser.add_argument("--step", choices=steps, help="run a single step and its prerequisites")
    rolling = {asset.source_id: asset for asset in (*TATOEBA.values(), TATOEBA_JA, JMDICT)}
    parser.add_argument("--refresh", metavar="SOURCE_ID", choices=rolling, action="append",
                        help="refresh a rolling source (tatoeba-cmn, tatoeba-eng, tatoeba-jpn, jmdict-loanwords); "
                             "without --step, only refresh the source")
    args = parser.parse_args()
    home = cache_home().resolve()
    if home.is_relative_to(ROOT):
        parser.error("FUSION_IME_HOME must be outside the project directory")
    build = Build(home)
    step = args.step
    if args.refresh:
        for source_id in dict.fromkeys(args.refresh):
            build.sources.refresh(rolling[source_id])
        if step is None:
            return
    if step in (None, "zh", "compare"):
        build.zh()
    if step == "zh-modern":
        build.zh_modern()
    if step == "ja-modern":
        from tools.data.ja_modern import build_modern_japanese

        build_modern_japanese(build)
    if step in (None, "ja", "radicals", "fixtures"):
        build.ja()
    if step in (None, "loanwords", "fixtures"):
        build.loanwords(include_jmdict=step != "fixtures")
    if step == "loanwords-unidic":
        build.unidic_loanwords()
    if step in (None, "en", "fixtures"):
        build.en()
    if step in (None, "radicals", "fixtures"):
        build.radicals()
    if step in (None, "fixtures", "han-variants"):
        build.han_variants()
    if step in (None, "eval", "compare"):
        build.eval()
    if step in (None, "fixtures"):
        if step == "fixtures":
            build.output.tsv("zh_lexicon.tsv", ZH_HEADER, build.zh_rows, (AOSP.source_id,))
        build.fixtures()
    if step in (None, "ja-frequency"):
        if not (build.output.root / "ja_lexicon.tsv").is_file():
            build.ja()
        build_frequencies(build.output, ROOT / "data/fixtures")
    if step in (None, "prediction"):
        if not (build.output.root / "ja_lexicon.tsv").is_file():
            build.ja()
        build_predictions(build.output, TATOEBA["eng"])
    if step == "prediction-zh-eval":
        if not (build.output.root / "eval/zho_Hans.devtest.tsv").is_file():
            build.eval()
        if not (build.output.root / "zh_lexicon_merged.tsv").is_file():
            build.zh()
        build_chinese_holdout(build.output)
    if step in (None, "compare"):
        from tools.data.compare_zh import compare

        compare(build.output.root)


if __name__ == "__main__":
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="backslashreplace")
    try:
        main()
    except (EOFError, OSError, ValueError) as error:
        sys.exit(f"Data build failed: {error}")
