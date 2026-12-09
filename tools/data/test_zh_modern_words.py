import unittest

from tools.eval.encoding import pinyin_codes, pinyin_keys, reading_syllables

from tools.data.zh_modern_words import LEAD_WORDS, SOURCE, additions, read_words


class ModernWordsTests(unittest.TestCase):
    def test_regression_words_have_valid_keys_in_both_schemes(self):
        words = list(read_words())
        self.assertEqual(len(words), 300)
        self.assertLessEqual(LEAD_WORDS, {word for word, _, _ in words})
        codes = pinyin_codes()
        for word, reading, _ in words:
            for scheme in ("quanpin", "xiaohe"):
                with self.subTest(word=word, scheme=scheme):
                    self.assertTrue(pinyin_keys(reading_syllables(reading), scheme, codes))

    def test_additions_keep_existing_entries_and_guard_common_homophones(self):
        base = [
            ("四化", "si hua", "1.53e-6", "jieba-dict+phrase"),
            ("屏体", "ping ti", "3e-6", "jieba-dict+phrase"),
            ("通透", "tong tou", "2e-6", "jieba-dict+phrase"),
        ]
        words = [("丝滑", "si hua", "触感"), ("平替", "ping ti", "消费"), ("通透", "tong tou", "观感")]
        pair_counts = {("平", "替"): 4}
        added = list(additions(base, words, pair_counts))
        weights = {word: float(weight) for word, _, weight, source in added if source == SOURCE}
        self.assertEqual(set(weights), {"丝滑", "平替"})
        self.assertGreater(weights["丝滑"], float(base[0][2]))
        self.assertLess(weights["平替"] * 5, float(base[1][2]))
        self.assertEqual(list(additions([*base, *added], words, pair_counts)), [])
