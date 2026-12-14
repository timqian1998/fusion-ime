import unittest
from collections import Counter

from tools.data.zh_debris import Segmenter, rank, windows
from tools.data.zh_debris_words import weights
from tools.data.zh_reading_fixes import ADD, REPLACE, apply, load


class DebrisTests(unittest.TestCase):
    def test_unigram_probability_and_whole_input_annotations(self):
        segmenter = Segmenter([
            ("研学", "yan xue", "0.1", "source;whole-input-only"),
            ("学生", "xue sheng", "0.02", "source"),
            ("研", "yan", "0.01", "source"),
            ("学", "xue", "0.01", "source"),
            ("生", "sheng", "0.01", "source"),
        ])
        self.assertEqual(segmenter.cut("研学生"), ("研", "学生"))

    def test_token_windows_and_dominant_neighbor(self):
        self.assertIn(("无济于事", 0, 3), windows(("无", "济", "于事")))
        self.assertNotIn(("无济的", 0, 3), windows(("无", "济", "的")))
        result, = rank({"无济": 3}, Counter({"无": 10, "济": 5, "于事": 6, "于": 4}),
                       {("无", "济"): 4}, {"无济": {"": 4}}, {"无济": {"于事": 4}}, 20)
        self.assertEqual(result[1:3], (3, 4))
        self.assertAlmostEqual(float(result[5]), 1.0)
        self.assertEqual(result[-1], "无济于事")

    def test_daily_floor_and_ordinary_observed_rate(self):
        entries = [("厚乳", "hou ru", "日常", "场景", "饮食"),
                   ("义诊", "yi zhen", "普通", "语料", "公益医疗")]
        new = list(weights([], entries, {"义诊": 0.15}, {}, {}, {"hou", "ru", "yi", "zhen"}, set()))
        self.assertEqual([float(row[2]) for row in new], [0.5e-6, 0.15e-6])
        with self.assertRaises(ValueError):
            list(weights([], entries, {}, {}, {}, {"hou", "ru", "yi", "zhen"}, set()))

    def test_reading_corrections_replace_or_add_once(self):
        rows = [("重置密码", "zhong zhi mi ma", "2e-7", "jieba"),
                ("鸡爪", "ji zhao", "2e-6", "aishell"),
                ("煲仔饭", "bao zi fan", "2e-7", "jieba"),
                ("煲仔饭", "bao zai fan", "5e-7", "food")]
        fixes = {("重置密码", "zhong zhi mi ma"): ("chong zhi mi ma", REPLACE),
                 ("鸡爪", "ji zhao"): ("ji zhua", ADD),
                 ("煲仔饭", "bao zi fan"): ("bao zai fan", REPLACE)}
        self.assertEqual([row[:2] for row in apply(rows, fixes)], [
            ("重置密码", "chong zhi mi ma"), ("鸡爪", "ji zhao"), ("鸡爪", "ji zhua"),
            ("煲仔饭", "bao zai fan"),
        ])
        with self.assertRaises(ValueError):
            list(apply(rows[1:], fixes))

    def test_committed_reading_corrections_are_valid(self):
        fixes = load()
        self.assertEqual(fixes["重置密码", "zhong zhi mi ma"], ("chong zhi mi ma", REPLACE))
