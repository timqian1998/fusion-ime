import unittest

from tools.eval.autocorrect import EDITS, mutations, typo_cases


class TypoTests(unittest.TestCase):
    def test_mutations(self):
        for kind, typo in zip(EDITS, ("zhogn", "zhonng", "zhng", "zhonh")):
            self.assertIn(typo, set(mutations("zhong", kind)))

    def test_chinese_swaps_stay_inside_one_syllable(self):
        rows = [("zh_words", "1", "quanpin", "nihao", "你好")]
        readings = {"你好": ("ni", "hao")}
        codes = {"quanpin": {"ni": "ni", "hao": "hao"}}
        cases = list(typo_cases(rows, readings, "zh", codes))
        self.assertEqual(cases, list(typo_cases(rows, readings, "zh", codes)))
        self.assertEqual(len(cases), 4)
        self.assertIn(cases[0].keys, ("inhao", "niaho", "nihoa"))
