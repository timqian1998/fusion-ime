import gzip
import importlib.util
import unittest
from uuid import uuid4

from tools.data.storage import cache_home
from tools.data.verify_zh_web_readings import audit, references, sample
from tools.data.zh_web_frequency import fitted_stats, prose
from tools.data.zh_web_words import frequency_weight, suggest_reading


class WebWordsTests(unittest.TestCase):
    def test_substrings_and_character_default_are_checked_independently(self):
        reference = references([
            ("咖啡", "ka fei", "0.0001", "dictionary"),
            ("咖", "ga", "0.001", "dictionary"),
            ("尾", "wei", "0.001", "dictionary"),
        ])
        entries = [("咖啡尾", ("ga", "fei", "yi")), ("咖啡", ("ka", "fei"))]
        conflicts = list(audit(entries, reference, {"ka", "ga", "fei", "yi", "wei"}))
        self.assertEqual([(record[2], record[4]) for record in conflicts],
                         [("substring", "咖啡"), ("character", "尾"), ("character", "咖")])
        self.assertEqual(sample(entries, 2), sample(list(reversed(entries)), 2))

    def test_word_context_precedes_character_override(self):
        known = {"咖": ("ga",), "啡": ("fei",), "豆": ("dou",)}
        overrides = {"咖啡": ("ka", "fei"), "咖": ("ga",)}
        self.assertEqual(suggest_reading("咖啡豆", known, overrides), ("ka", "fei", "dou"))
        self.assertEqual(suggest_reading("咖啡豆", known, overrides, ("ga", "fei", "dou")),
                         ("ka", "fei", "dou"))
        self.assertEqual(suggest_reading("咖啡无关", known, overrides), ())

    def test_frequency_gate_at_point_four_per_million(self):
        fit = {"intercept": -0.5, "slope": 1.0}
        self.assertLess(frequency_weight(39, 100_000_000, fit), 4e-7)
        self.assertGreater(frequency_weight(40, 100_000_000, fit), 4e-7)
        self.assertGreater(frequency_weight(4000, 100_000_000, fit),
                           frequency_weight(40, 100_000_000, fit))

    def test_cleaning_retains_boundaries_and_drops_navigation(self):
        self.assertEqual(prose("友情链接：网站首页注册登录联系我们\n"
                               "我们今天讨论输入法，看看网页语料中的普通话词汇。",
                               str.maketrans({})),
                         [("我们今天讨论输入法 看看网页语料中的普通话词汇", 22)])

    @unittest.skipUnless(importlib.util.find_spec("numpy"), "offline web-corpus environment")
    def test_document_frequency_counts_repetitions_once_and_keeps_span_boundaries(self):
        directory = cache_home() / "rebuild-t81b"
        directory.mkdir(parents=True, exist_ok=True)
        path = directory / f"test-{uuid4().hex}.jsonl.gz"
        try:
            with gzip.open(path, "wt", encoding="utf-8") as stream:
                stream.write('[true,"咖啡 咖啡"]\n[true,"一杯咖啡 意思"]\n')
            counts, _, _ = fitted_stats([path], ["咖啡", "啡咖", "杯咖啡", "啡意", "杯咖"], 1)
            self.assertEqual(counts.tolist(), [2, 0, 1, 0, 1])
        finally:
            path.unlink(missing_ok=True)
