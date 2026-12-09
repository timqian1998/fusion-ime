"""Regression tests for T05e lexicon cleanup."""

import unittest
from importlib.util import find_spec

from tools.data.cleanup_data import complete_single_readings, load_whitelist, supplement_readings
from tools.data.japanese import kanji_readings, partition_kanji_readings
from tools.data.storage import ROOT
from tools.data.zh_modern import cap_homophones, occurrence_upper_bounds, validated_corpus_counts


class DataCleanupTests(unittest.TestCase):
    def test_common_and_rare_readings_preserve_sources_and_opencc_mapping(self):
        mandarin = {"創": {"chuang": "kMandarin", "qiang": "kHanyuPinyin"},
                    "氏": {"shi": "kMandarin", "zhi": "kTGHZ2013", "jing": "kXHC1983"},
                    "讀": {"du": "kMandarin", "dou": "kHanyuPinyin"},
                    "長": {"zhang": "kMandarin", "chang": "kHanyuPinlu"},
                    "乗": {"cheng": "kMandarin"}, "乘": {"sheng": "kXHC1983"},
                    "兒": {"r": "kHanyuPinlu"}}
        rows = kanji_readings({"創", "氏", "読", "長", "乗", "兒", "畑"}, mandarin,
                             [("讀", "読")], [])
        overrides = {"長": {"chang": "長"}, "乗": {"sheng": "乘"}}
        common, rare = partition_kanji_readings(rows, mandarin, overrides)
        self.assertIn(("創", "chuang", "kMandarin"), common)
        self.assertIn(("氏", "shi zhi", "kMandarin kTGHZ2013"), common)
        self.assertIn(("読", "du", "OpenCC:読>讀:kMandarin"), common)
        self.assertIn(("長", "zhang chang", "kMandarin kHanyuPinlu"), common)
        self.assertIn(("乗", "cheng sheng", "kMandarin Whitelist:乗>乘:kXHC1983"), common)
        self.assertIn(("畑", "", ""), common)
        self.assertIn(("兒", "", ""), common)
        self.assertEqual(rare, [("兒", "r", "kHanyuPinlu"), ("創", "qiang", "kHanyuPinyin"),
                                ("氏", "jing", "kXHC1983"), ("読", "dou", "OpenCC:読>讀:kHanyuPinyin")])
        with self.assertRaisesRegex(ValueError, "No Mandarin evidence"):
            partition_kanji_readings([("創", "chuang", "kMandarin")], mandarin,
                                     {"創": {"zhong": "創"}})

    def test_repository_whitelist_records_requested_overrides(self):
        rows = load_whitelist(ROOT / "tools/data/ja_mandarin_whitelist.tsv")
        self.assertEqual(rows["長"]["chang"], "長")
        self.assertEqual(rows["楽"]["yue"], "乐")
        self.assertEqual(rows["乗"]["sheng"], "乘")

    def test_single_readings_fill_missing_pairs_at_the_bottom(self):
        base = [("好", "hao", "0.7", "original"), ("行", "xing", "0.02", "original")]
        readings = supplement_readings({"行": {"xing": "kMandarin", "hang": "kTGHZ2013"},
                                        "嘸": {"fu": "kMandarin"}, "呒": {"m": "kMandarin"}},
                                       {"行": ("xing",), "骉": ("biao",)}, {("嘸", "呒")})
        rows, count = complete_single_readings(base, readings)
        self.assertEqual(rows[:2], base)
        self.assertEqual(count, 5)
        self.assertEqual({(word, pinyin, frequency) for word, pinyin, frequency, _ in rows[2:]},
                         {(word, pinyin, "0.002") for word, pinyin in
                          (("行", "hang"), ("骉", "biao"), ("嘸", "fu"), ("呒", "fu"), ("呒", "m"))})
        self.assertEqual(complete_single_readings(rows, readings), (rows, 0))

    def test_homophone_cap_does_not_change_original_weights(self):
        base = [("小四", "xiao si", "0.001", "old"), ("笑死", "xiao si", "0.002", "old")]
        other = [("效死", "xiao si", "0.01", "new"), ("中国", "zhong guo", "0.01", "new")]
        self.assertEqual(cap_homophones(base + other, base),
                         base + [("效死", "xiao si", "0.0025", "new"), other[1]])

    @unittest.skipUnless(find_spec("jieba"), "install tools/requirements.txt for jieba integration")
    def test_context_filters_bad_boundaries_and_tallies_legitimate_tokens(self):
        sentences = ["抢救无效死亡", "医治无效死亡", "无效死亡", "正在点赞", "谢谢点赞", "一起点赞"]
        bounds = occurrence_upper_bounds(sentences, {"效死", "点赞", "点赞数"})
        self.assertEqual(bounds, {"效死": 3, "点赞": 3})
        trusted = {"无效": 0.01, "死亡": 0.05, "无": 0.001, "亡": 0.002,
                   "点": 0.0005, "赞": 0.0002}
        counts = validated_corpus_counts(sentences, trusted, {"效死": 0.001, "点赞": 0.00005})
        self.assertEqual(counts, {"点赞": 3})
