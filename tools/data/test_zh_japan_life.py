import unittest
from collections import Counter
from io import StringIO

from tools.eval.encoding import SCHEMES, pinyin_codes, pinyin_keys

from tools.data.verify_zh_japan_life import REPRESENTATIVE, assert_first_page
from tools.data.zh_internet import weighted_additions
from tools.data.zh_japan_life import (CATEGORIES, OVERRIDES, SOURCE, WEIGHTS, count_words, frequencies, parse_words,
                                     phrase_readings, read_overrides, read_words, reading_for, syllables)


class JapanLifeWordsTests(unittest.TestCase):
    def test_checked_in_data_covers_all_categories_and_tiers(self):
        words = {row[0]: row for row in read_words()}
        self.assertTrue(800 <= len(words) <= 1500)
        self.assertEqual({row[1] for row in words.values()}, set(CATEGORIES))
        self.assertEqual({row[2] for row in words.values()}, set(WEIGHTS))
        self.assertTrue(set(REPRESENTATIVE) <= words.keys())
        self.assertGreater(WEIGHTS[words["天妇罗"][2]], WEIGHTS[words["天麸罗"][2]])
        overrides = read_overrides(OVERRIDES, words, syllables())
        self.assertEqual(overrides["亲子丼"], ("qin", "zi", "dong"))
        self.assertEqual(overrides["跨行汇款"], ("kua", "hang", "hui", "kuan"))

    def test_rejects_invalid_rows(self):
        header = "word\tcategory\ttier\tnote\n"
        valid = "寿喜烧\t饮食\t常用\t\n"
        invalid = ("寿喜焼き\t饮食\t常用\t\n", "御守\t旅游\t常用\t\n",
                   "御守\t文化和娱乐\t较常见\t\n", valid)
        for row in invalid:
            with self.subTest(row=row), self.assertRaises(ValueError):
                list(parse_words(StringIO(header + valid + row), "test data"))

    def test_phrase_reading_precedes_fallback_and_override_precedes_phrase(self):
        supported = syllables()
        phrases = phrase_readings(["银行: yín háng\n", "银行账户: yín háng zhàng hù\n",
                                   "银行开户: yín háng kāi\n"], supported)
        characters = {"银": ("yin",), "行": ("xing", "hang"), "卡": ("ka",)}
        self.assertEqual(reading_for("银行卡", characters, phrases, {}, supported), "yin hang ka")
        self.assertEqual(reading_for("银行账户", {}, phrases, {}, supported), "yin hang zhang hu")
        self.assertEqual(reading_for("银行", characters, phrases, {"银行": ("yin", "xing")},
                                     supported), "yin xing")
        with self.assertRaises(ValueError):
            reading_for("行程", characters, phrases, {}, supported)

    def test_evidence_takes_precedence_over_tier(self):
        baseline = {"凉面": 2e-6, "寿司": 8e-6}
        words = {"寿喜烧": ("寿喜烧", "饮食", "少见", ""), "天麸罗": ("天麸罗", "饮食", "少见", "")}
        counts = {"public": Counter({"凉面": 1, "寿司": 4, "寿喜烧": 2})}
        weights, calibration = frequencies(words, baseline, counts)
        self.assertAlmostEqual(weights["寿喜烧"], 4e-6)
        self.assertEqual(weights["天麸罗"], WEIGHTS["少见"])
        self.assertEqual(calibration["public"]["overlap_words"], 2)
        self.assertEqual(count_words(["买关东煮，吃寿喜烧"], {"关东煮", "东煮", "寿喜烧"}, 3),
                         {"关东煮": 1, "寿喜烧": 1})

    def test_cap_protects_common_homophones_below_the_highest_weight(self):
        base = [("雨露", "yu lu", "2e-6", "aosp-pinyinime"),
                ("语录", "yu lu", "20e-6", "aosp-pinyinime"),
                ("一家", "yi jia", "1e-8", "aosp-pinyinime")]
        rows = [("玉露", "yu lu", 8e-6, SOURCE), ("衣架", "yi jia", 8e-6, SOURCE),
                ("雨露", "yu lu", 8e-6, SOURCE), ("寿喜烧", "shou xi shao", 5e-6, SOURCE)]
        pairs = {("玉", "露"): 39, ("语", "录"): 10}
        got = {word: float(weight) for word, _, weight, _ in
               weighted_additions(base, rows, pairs, preserve_homophones=True)}
        self.assertAlmostEqual(got["玉露"] * 40, 2e-6 * 0.8)
        self.assertAlmostEqual(got["衣架"], 1e-8 * 0.8)
        self.assertEqual(got["寿喜烧"], 5e-6)
        self.assertNotIn("雨露", got)

    def test_first_page_regression_checks_all_three_encodings(self):
        reading = ("shou", "xi", "shao")
        codes = pinyin_codes()
        for scheme, keys in zip(SCHEMES, ("shouxishao", "uzxiuc", "ubxiuk"), strict=True):
            self.assertEqual(pinyin_keys(reading, scheme, codes), keys)
            assert_first_page([(scheme, "寿喜烧", " ".join(reading), keys, None, 9)])
            with self.assertRaises(ValueError):
                assert_first_page([(scheme, "寿喜烧", " ".join(reading), keys, None, None)])
