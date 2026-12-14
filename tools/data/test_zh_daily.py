import unittest

from tools.eval.encoding import pinyin_codes

from tools.data.zh_daily import DAILY, DAILY_WORDS, HOMOPHONES, HOT_FLOOR, read_daily, read_pairs, reweight
from tools.data.zh_internet import SOURCE, InternetWord
from tools.data.storage import read_tsv
from tools.data.zh_web_words import EXCEPTIONS


class DailyWordsTests(unittest.TestCase):
    def test_authored_data(self):
        inventory = set(pinyin_codes()["quanpin"])
        words = {word: (reading, tier) for word, reading, tier in read_daily(DAILY_WORDS, inventory)}
        self.assertEqual(words["降重"][0], ("jiang", "chong"))
        self.assertEqual(words["路上小心"][1], "短句")
        self.assertEqual(words["库迪咖啡"][0], ("ku", "di", "ka", "fei"))
        self.assertEqual(words["番茄鱼"][0], ("fan", "qie", "yu"))
        self.assertNotIn("复合肥小包", words)
        self.assertNotIn("宠物洗脚杯", words)
        exceptions = {word for word, _ in read_tsv(EXCEPTIONS)}
        self.assertTrue(exceptions.issubset(words))
        for word, _, _, _, docs in read_tsv(DAILY_WORDS):
            self.assertTrue(int(docs) > 0 or word in exceptions, word)
        self.assertGreaterEqual(len(list(read_pairs(HOMOPHONES, inventory))), 10)

    def test_weights_use_effective_homophones_and_preserve_sources(self):
        base = [
            ("报数", "bao shu", "3e-6", "ordinary"),
            ("保熟", "bao shu", "2e-7", SOURCE),
            ("要命", "yao ming", "2e-6", "ordinary"),
            ("姚明", "yao ming", "2e-5", "source+wikidata-famous-people"),
        ]
        hot = [InternetWord("保熟", "bao shu", 2021, "口语", "一般", "pinyin", SOURCE)]
        daily = [("爆薯", ("bao", "shu"), "一般"), ("吃了吗", ("chi", "le", "ma"), "短句")]
        pairs = [("要命", "姚明", ("yao", "ming"), "name", "优先普通用语")]
        rows, _ = reweight(base, daily, hot, [], pairs, {"姚明": 5, "报数": 5})
        values = {word: (float(weight), source) for word, _, weight, source in rows}
        self.assertGreater(values["保熟"][0], HOT_FLOOR)
        self.assertLess(values["姚明"][0] * 5, values["要命"][0])
        self.assertEqual(values["姚明"][1], "source+wikidata-famous-people")
        self.assertEqual(values["吃了吗"][1], DAILY + ";whole-input-only")
        self.assertLess(values["吃了吗"][0], HOT_FLOOR)
        self.assertEqual(base[1][2], "2e-7")
