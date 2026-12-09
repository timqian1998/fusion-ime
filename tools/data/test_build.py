"""Parser and storage tests using hand-written data only."""

import base64
import bz2
import gzip
import io
import json
import shutil
import unittest
from unittest.mock import patch
from urllib.error import URLError
from uuid import uuid4

from tools.data.chinese import (annotate_jieba, english_lexicon_counts, english_tokens, longest_match, merge_zh, normalize_weights,
                                parse_aosp, sentence_bigrams, tatoeba_sentences, toneless)
from tools.data.compare_zh import reading_audit
from tools.data.japanese import (compound_forms, display_surface, han_variant_rows, hiragana, kanji_readings,
                                 mandarin_index, opencc_pairs, parse_radical_table, partition_kanji_readings,
                                 project_kanji_readings, radical_rows, sudachi_rows, unihan_properties)
from tools.data.loanwords import infer_language, jmdict_rows, unidic_rows, wold_language_index, wold_rows
from tools.data.storage import Asset, Output, Sources, cache_home, read_tsv


class ChineseTests(unittest.TestCase):
    def test_pinyin_removes_tone_and_preserves_umlaut(self):
        self.assertEqual([toneless(val) for val in ("lǜ", "nu:e4", "lu", "Ń", "shuō", "123")],
                         ["lv", "nve", "lu", "n", "shuo", ""])

    def test_aosp_utf16_and_weight_normalization(self):
        text = "读 6 0 dú\r\n读 2 0 dòu\r\n读 1 0 du\r\n中国 2 0 zhōng guó\r\n"
        rows = list(normalize_weights(parse_aosp(base64.b64encode(text.encode("utf-16")))))
        self.assertEqual(rows[0], ("读", "du", "0.6", "aosp-pinyinime"))
        self.assertEqual(sum(float(row[2]) for row in rows), 1)

    def test_jieba_uses_phrase_context_without_cartesian_product(self):
        chars = ["U+94F6: yín", "U+884C: xíng,háng", "U+957F: cháng,zhǎng"]
        phrases = ["# comment", "银行: yín háng # comment", "行长: háng zhǎng", "行长: háng zhǎng"]
        rows = list(annotate_jieba(["银行 8 n", "行长 4 n", "行 6 n", "银长 1 n", "未录 1 n",
                                    "B超 3 n"], chars, phrases))
        self.assertEqual(rows, [
            ("银行", "yin hang", 8, "jieba-dict+phrase"),
            ("行长", "hang zhang", 4, "jieba-dict+phrase"),
            ("行", "xing", 3, "jieba-dict+character"),
            ("行", "hang", 3, "jieba-dict+character"),
            ("银长", "yin chang", 1, "jieba-dict+fallback"),
        ])

    def test_merge_keeps_aosp_and_calibrates_only_eligible_additions(self):
        aosp = [("甲", "jia", "0.2", "aosp"), ("甲", "ga", "0.1", "aosp"),
                ("乙", "yi", "0.6", "aosp")]
        jieba = [("甲", "ga", "0.03", "jieba-dict+character"),
                 ("乙", "yi", "0.06", "jieba-dict+character"),
                 ("甲乙", "jia yi", "0.005", "jieba-dict+phrase"),
                 ("甲乙", "ga yi", "0.005", "jieba-dict+phrase"),
                 ("行", "xing", "0.002", "jieba-dict+character"),
                 ("行", "hang", "0.001", "jieba-dict+character"),
                 ("甲行", "jia xing", "0.09", "jieba-dict+fallback")]
        merged, fit = merge_zh(aosp, jieba, {"行": ("xing", "hang")})
        self.assertEqual(fit["overlap_words"], 2)
        self.assertEqual(merged, [aosp[2], aosp[0], aosp[1],
                                 ("甲乙", "ga yi", "0.05", "jieba-dict+phrase"),
                                 ("甲乙", "jia yi", "0.05", "jieba-dict+phrase"),
                                 ("行", "xing", "0.03", "jieba-dict+character")])

    def test_prefer_longest_and_do_not_cross_boundaries(self):
        vocabulary = {"中国", "中国人", "吃饭"}
        self.assertEqual(list(longest_match("中国人吃饭", vocabulary, 3)), ["中国人", "吃饭"])
        self.assertEqual(list(sentence_bigrams("甲中国人。吃饭了x不见", vocabulary, 3)),
                         [("甲", "中国人"), ("吃饭", "了"), ("不", "见")])

    def test_tatoeba_rows_and_english_tokenization(self):
        lines = ["7\teng\t\"IT’S a 'test'.\"\tDana\tdate\n",
                 "8\teng\tLook!\t\\N\tdate\n"]
        self.assertEqual(list(tatoeba_sentences(lines, "eng")),
                         [("7", "\"IT’S a 'test'.\"", "Dana"), ("8", "Look!", "")])
        self.assertEqual(list(english_tokens("'Don't' re-open we’re café H2O 3rd James'")),
                         ["don't", "re", "open", "we're", "james"])
        with self.assertRaises(ValueError):
            list(tatoeba_sentences(lines, "cmn"))

    def test_audit_counts_missing_and_rank_separately(self):
        counts, _ = reading_audit({"行长": ["xing zhang", "hang zhang"], "折本": ["zhe ben"]},
                                  [("行长", "hang zhang"), ("折本", "she ben"), ("读书", "du shu")])
        self.assertEqual(counts, {"alternative_only": 1, "incorrect": 1, "absent": 1})

    def test_excludes_attested_nonsense_without_dropping_rare_words(self):
        self.assertEqual(list(english_lexicon_counts({"xnopyt": 1, "rare": 1, "common": 30})),
                         [("common", 30), ("rare", 1)])


class JapaneseTests(unittest.TestCase):
    def test_simplifies_japanese_forms_and_preserves_shared_chinese_characters(self):
        variants = [("國", "kSimplifiedVariant", "U+56FD"),
                    ("讀", "kSimplifiedVariant", "U+8BFB"),
                    ("乾", "kSimplifiedVariant", "U+4E7E U+5E72")]
        self.assertEqual(dict((source, (target, traditional)) for source, target, traditional in
                              han_variant_rows(variants, [("讀", "読")], [("乾", "干")])),
                         {"國": ("国", True), "讀": ("读", True), "読": ("读", False)})

    def test_sudachi_dictionary_form_uses_original_row_index(self):
        row = ["承り", 0, 0, "123", "承り", "動詞", "一般", "*", "*", "五段-ラ行",
               "連用形-一般", "ウケタマワリ", "別表記", "1", "A", "*", "*", "*", "*"]
        self.assertEqual(list(sudachi_rows([row], ["承り", "承る"], {}))[0],
                         ("承り", "うけたまわり", "動詞,一般", "五段-ラ行", "連用形-一般", "承る", 123))
        self.assertEqual(hiragana("ヴァイオリン"), "ゔぁいおりん")
        self.assertEqual(display_surface(r"\u0028字\u{29}"), "(字)")
        self.assertIn(("来た", "きた"), {(row[0], row[1]) for row in compound_forms("来る", "カ行変格", 1, "動詞")})

    def test_unihan_rank_and_reverse_opencc_paths(self):
        sample = ["# comment", "U+8B80\tkMandarin\tdú", "U+8B80\tkHanyuPinyin\t44234.030:dú,dòu",
                  "U+8BFB\tkTGHZ2013\tdú", "U+6C14\tkMandarin\tqì",
                  "U+884C\tkHanyuPinlu\tháng(11) xíng(100)"]
        mandarin, common = mandarin_index(unihan_properties(sample))
        self.assertEqual(common, {"读"})
        self.assertEqual(list(mandarin["行"]), ["xing", "hang"])
        rows = dict((char, (pinyin, source)) for char, pinyin, source in kanji_readings(
            {"読", "気", "畑"}, mandarin, opencc_pairs(["讀\t読", "氣\t気"]),
            opencc_pairs(["讀\t读", "# blank", "氣\t气"])))
        self.assertEqual(rows["読"], ("du dou", "OpenCC:読>讀:kMandarin OpenCC:読>讀:kHanyuPinyin"))
        self.assertEqual(rows["気"], ("qi", "OpenCC:気>氣>气:kMandarin"))
        self.assertEqual(rows["畑"], ("", ""))

    def test_radical_variant_uses_basic_name(self):
        table = parse_radical_table(["167; 2FA6; 91D1", "167'; 2ED0; 9485"])
        properties = unihan_properties(["U+94A5\tkRSUnicode\t167'.4 74.3"])
        self.assertEqual(list(radical_rows(properties, table, {"金": {"jin": "kMandarin"}}, {"钥"})),
                         [("钥", "167'", "钅", "J")])

    def test_project_readings_keep_unihan_and_join_the_common_group(self):
        extras = project_kanji_readings(io.StringIO(
            "kanji\tmandarin\tnote\n込\tru\t入\n畑\ttian\t田\n凧\tjin\t巾\n"
        ), {"ru", "tian", "jin"})
        mandarin = {"込": {"yu": "kMandarin", "zhe": "kHanyuPinyin"},
                    "畑": {"tian": "kMandarin"}}
        rows = kanji_readings({"込", "畑", "凧"}, mandarin, [], [], extras)
        common, rare = partition_kanji_readings(rows, mandarin, {})
        self.assertEqual(common, [("凧", "jin", "project"), ("畑", "tian", "kMandarin"),
                                  ("込", "yu ru", "kMandarin project")])
        self.assertEqual(rare, [("込", "zhe", "kHanyuPinyin")])

    def test_project_reading_validation(self):
        header = "kanji\tmandarin\tnote\n"
        for text in ("字\t拼音\t理由\n", header + "込\truuu\t入\n", header + "込\tru\t\n",
                     header + "込\tru\t入\n込\tru\t重复\n"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                project_kanji_readings(io.StringIO(text), {"ru"})


class LoanwordTests(unittest.TestCase):
    def test_unidic_aggregates_orthography_and_does_not_combine_homographs(self):
        def record(lemma, spelling, base, reading, language="外", pos="一般"):
            return [spelling, "0", "0", "42", "名詞", "普通名詞", pos, "*", "*", "*",
                    reading, lemma, spelling, reading, base, reading, language]

        rows = [
            record("コンピューター-computer", "コンピュータ", "コンピュータ", "コンピューター"),
            record("コンピューター-computer", "Ｃｏｍｐｕｔｅｒ", "コンピューター", "コンピューター", pos="サ変可能"),
            record("コンピューター-computer", "コンピュータ", "コンピュータ", "コンピューター"),
            record("パン-pan（鍋）", "パン", "パン", "パン"),
            record("パン-pao", "パン", "パン", "パン"),
            record("満漢-滿漢", "満漢", "満漢", "マンカン"),
            record("イクラ-икра", "イクラ", "イクラ", "イクラ"),
            record("エックス-ray-tube", "エックス", "エックス", "エックス"),
            record("幇", "幇", "幇", "パン"),
            record("テスト-fake", "テスト", "テスト", "テスト", language="和"),
        ]
        wold = wold_language_index([("パン", "Portuguese", "pão", "", "wold-japanese:1")])
        result = {(row[0], row[2]): row for row in unidic_rows(rows, wold)}
        self.assertEqual(len(result), 7)
        self.assertEqual(result["コンピューター", "computer"][1], "コンピュータ|コンピューター|Ｃｏｍｐｕｔｅｒ")
        self.assertEqual(result["コンピューター", "computer"][4], "名詞,普通名詞,サ変可能|名詞,普通名詞,一般")
        self.assertEqual(result["パン", "pan"][3:7], ("鍋", "名詞,普通名詞,一般", "eng?", ""))
        self.assertEqual(result["パン", "pao"][5:], ("por", "", "wold-japanese:1"))
        self.assertIn(("パン", ""), result)
        self.assertIn(("マンカン", "滿漢"), result)
        self.assertIn(("イクラ", "икра"), result)
        self.assertIn(("エックス", "ray-tube"), result)

    def test_loanword_language_uses_wold_before_spelling_and_leaves_ambiguous_cases_unconfirmed(self):
        wold = wold_language_index([
            ("クロワッサン", "English", "croissant", "", "wold-japanese:1"),
            ("ビール", "Dutch", "bier", "", "wold-japanese:2"),
            ("ブーツ", "English", "boot", "", "wold-japanese:3"),
            ("デュアル", "English", "dual", "", "wold-japanese:4"),
            ("デュアル", "French", "dual", "", "wold-japanese:5"),
        ])
        self.assertEqual(infer_language("croissant", {"クロワッサン"}, wold), ("eng", "wold-japanese:1"))
        self.assertEqual(infer_language("beer", {"ビール"}, wold), ("nld", "wold-japanese:2"))
        self.assertEqual(infer_language("veal", {"ビール"}, wold), ("eng?", ""))
        self.assertEqual(infer_language("boots", {"ブーツ"}, wold, "ブーツ"), ("eng", "wold-japanese:3"))
        self.assertEqual(infer_language("dual", {"デュアル"}, wold), ("eng?", ""))
        for original, expected in [("Arbeit", "deu"), ("Straße", "deu"), ("Bordeaux", "fra"),
                                   ("pão", "por"), ("bossa nova", "por"), ("mañana", "spa"),
                                   ("schwagerina", "eng?"), ("computer", "eng?"), ("икра", "eng?")]:
            with self.subTest(original=original):
                self.assertEqual(infer_language(original, set(), {})[0], expected)

    def test_wold_selects_direct_katakana_and_retains_unknown_wasei(self):
        forms = [{"ID": "j1", "Language_ID": "Japanese", "original_script": " パン "}]
        evidence = {"ID": "b1", "Target_Form_ID": "j1", "Source_relation": "immediate",
                    "Source_languoid": "Portuguese", "Source_word": "pão"}
        self.assertEqual(list(wold_rows(forms, [evidence, {**evidence, "Source_relation": "earlier"}])),
                         [("パン", "Portuguese", "pão", "", "wold-japanese:b1")])

    def test_jmdict_sense_restrictions_and_source_attributes(self):
        xml = """<JMdict><entry><ent_seq>10</ent_seq>
            <k_ele><keb>パン</keb></k_ele><k_ele><keb>バン</keb></k_ele>
            <r_ele><reb>パン</reb><re_restr>パン</re_restr></r_ele>
            <r_ele><reb>バン</reb><re_restr>バン</re_restr></r_ele>
            <sense><stagk>パン</stagk><lsource xml:lang="por">pão</lsource></sense>
            <sense><stagr>バン</stagr><lsource ls_wasei="y" ls_type="part"/></sense>
            </entry></JMdict>"""
        self.assertEqual(list(jmdict_rows(io.StringIO(xml))), [
            ("パン", "por", "pão", "false", "jmdict-loanwords:10:1"),
            ("バン", "eng", "", "true", "jmdict-loanwords:10:2:part"),
        ])


class StorageTests(unittest.TestCase):
    def test_large_download_accepts_contiguous_byte_ranges(self):
        def partial(body, interval):
            response = io.BytesIO(body)
            response.status = 206
            response.headers = {"Content-Range": interval}
            return response

        first = partial(b"sam", "bytes 0-2/6")
        second = partial(b"ple", "bytes 3-5/6")
        sources, asset = self.sample_workspace(use_ranges=True)
        with patch("tools.data.storage.urlopen", side_effect=[first, second]) as requests:
            self.assertEqual(sources.get(asset).read_bytes(), b"sample")
        self.assertEqual(requests.call_args_list[1].args[0].get_header("Range"), "bytes=3-4194306")

    def sample_workspace(self, use_ranges=False, filename="sample.txt", rolling=False):
        home = cache_home().resolve()
        root = (home / f"t05-test-{uuid4().hex}").resolve()
        if root.parent != home:
            raise ValueError(f"Invalid test directory: {root}")
        root.mkdir(parents=True)
        self.addCleanup(shutil.rmtree, root)
        raw = root / "raw"
        raw.mkdir()
        manifest = root / "sources.json"
        manifest.write_text('[{"id":"sample","url":"https://example.com/data","license":"MIT"}]', "utf-8")
        return (Sources(root, manifest, root / "sources.lock.json"),
                Asset("sample", filename, use_ranges=use_ranges, rolling=rolling))

    def test_rolling_source_warns_but_refresh_is_the_only_cache_switch(self):
        sources, asset = self.sample_workspace(filename="sample.gz", rolling=True)
        root = sources.lock_path.parent
        old = gzip.compress(b"old")
        new = gzip.compress(b"new")

        def response(body, **headers):
            data = io.BytesIO(body)
            data.headers = headers
            return data

        with patch("tools.data.storage.urlopen", return_value=response(old, ETag='"old"')):
            first_path = sources.get(asset)
        old_lock = sources.lock_path.read_bytes()

        def reopen():
            return Sources(root, root / "sources.json", sources.lock_path)

        # Both snapshots have the same size. An HTTP validator can still detect drift.
        with patch("tools.data.storage.urlopen", return_value=response(b"", ETag='"new"')) as request, \
                patch("builtins.print") as messages:
            self.assertEqual(reopen().get(asset).read_bytes(), old)
            self.assertEqual(request.call_args.args[0].get_method(), "HEAD")
            self.assertTrue(any("using locked cache" in call.args[0] for call in messages.call_args_list))
        self.assertEqual(sources.lock_path.read_bytes(), old_lock)

        with patch("tools.data.storage.urlopen", return_value=response(b"invalid")):
            with self.assertRaises(gzip.BadGzipFile):
                reopen().refresh(asset)
        with patch("tools.data.storage.urlopen", return_value=response(new, ETag='"new"')), \
                patch("tools.data.storage.write_json", side_effect=PermissionError):
            with self.assertRaises(PermissionError):
                reopen().refresh(asset)
        self.assertEqual(sources.lock_path.read_bytes(), old_lock)
        self.assertEqual(first_path.read_bytes(), old)

        with patch("tools.data.storage.urlopen", return_value=response(new, ETag='"new"')) as request:
            self.assertEqual(reopen().refresh(asset).read_bytes(), new)
            self.assertEqual(request.call_args.args[0].get_method(), "GET")
        self.assertNotEqual(sources.lock_path.read_bytes(), old_lock)
        self.assertEqual(first_path.read_bytes(), old)
        with patch("tools.data.storage.urlopen", side_effect=URLError("offline")):
            self.assertEqual(reopen().get(asset).read_bytes(), new)

    def test_rolling_bzip2_uses_legacy_cache_until_explicit_refresh(self):
        sources, asset = self.sample_workspace(filename="sample.tsv.bz2", rolling=True)
        legacy = sources.raw / asset.filename
        legacy.write_bytes(bz2.compress(b"old"))
        self.assertEqual(sources.get(asset), legacy)
        snapshot = bz2.compress(b"new contents")
        response = io.BytesIO(b"")
        response.headers = {"Content-Length": str(len(snapshot))}
        root = sources.lock_path.parent
        sources = Sources(root, root / "sources.json", sources.lock_path)
        with patch("tools.data.storage.urlopen", return_value=response), patch("builtins.print") as messages:
            self.assertEqual(sources.get(asset), legacy)
            self.assertTrue(any("using locked cache" in call.args[0] for call in messages.call_args_list))
        response = io.BytesIO(snapshot)
        response.headers = {}
        with patch("tools.data.storage.urlopen", return_value=response):
            self.assertEqual(sources.refresh(asset).read_bytes(), snapshot)
        self.assertEqual(bz2.decompress(legacy.read_bytes()), b"old")

    def test_locks_first_download_and_checks_cache_even_without_network(self):
        sources, asset = self.sample_workspace()
        lock = sources.lock_path
        root = lock.parent
        manifest = root / "sources.json"
        with patch("tools.data.storage.urlopen", return_value=io.BytesIO(b"sample")) as request:
            path = sources.get(asset)
            self.assertEqual(Sources(root, manifest, lock).get(asset).read_bytes(), b"sample")
            request.assert_called_once()
        record = json.loads(lock.read_text("utf-8"))[0]
        self.assertEqual(record["size"], 6)
        self.assertEqual(record["filename"], asset.filename)
        path.write_bytes(b"differ")
        with self.assertRaisesRegex(ValueError, "differs from sources.lock.json"):
            Sources(root, manifest, lock).get(asset)
        path.unlink()
        with patch("tools.data.storage.urlopen", return_value=io.BytesIO(b"differ")):
            with self.assertRaises(ValueError):
                Sources(root, manifest, lock).get(asset)
        self.assertFalse(path.exists())
        self.assertEqual(json.loads(lock.read_text("utf-8"))[0], record)

        output = Output(root, Sources(root, manifest, lock))
        path = output.tsv("sample.tsv", ("a", "b"), [('"字"', "x\ny")], ("sample",), bundle_ok=False)
        self.assertEqual(path.read_bytes(), 'a\tb\n"字"\tx y\n'.encode())
        self.assertEqual(list(read_tsv(path)), [['"字"', "x y"]])
        metadata = json.loads(path.with_suffix(".meta.json").read_text("utf-8"))
        self.assertEqual(metadata["entry_count"], 1)
        self.assertFalse(metadata["bundle_ok"])
