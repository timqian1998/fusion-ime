import unittest

from tools.eval.daily import CONTEXT_READINGS, READINGS, clauses, test_inputs, tokens_to_keys
from tools.eval.encoding import pinyin_codes


class DailyTests(unittest.TestCase):
    def test_tokens_and_clauses_keep_mixed_input(self):
        self.assertEqual(clauses("我 得 请假 ， 用 AA制 ？"), [["我", "得", "请假"], ["用", "AA制"]])
        codes = pinyin_codes()

        def lookup(word, following):
            return CONTEXT_READINGS.get((word, following), READINGS.get(word, {
                "我": "wo", "请假": "qing jia", "用": "yong", "制": "zhi", "早": "zao",
                "安": "an",
            }.get(word))).split()

        self.assertEqual(tokens_to_keys(["我", "得", "请假"], lookup, "quanpin", codes), "wodeiqingjia")
        self.assertEqual(tokens_to_keys(["早", "安"], lookup, "quanpin", codes), "zao'an")
        self.assertEqual(tokens_to_keys(["用", "AA制"], lookup, "quanpin", codes), "yongAAzhi")
        self.assertEqual(tokens_to_keys(["我", "得", "请假"], lookup, "weiruan", codes), "wodzq;jw")

    def test_fixed_sets_preserve_occurrences_and_line_numbers(self):
        words = ["# 分组", "早安 早安"]
        texts = ["# 分组", "早安 ， 我 在呢 ！"]
        self.assertEqual(list(test_inputs(words, texts)), [
            ("word_list", "2.1", ("早安",)), ("word_list", "2.2", ("早安",)),
            ("clauses", "2.1", ["早安"]), ("text_words", "2.1.1", ("早安",)),
            ("clauses", "2.2", ["我", "在呢"]), ("text_words", "2.2.2", ("在呢",)),
        ])
