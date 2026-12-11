import unittest
from collections import Counter

from tools.eval.encoding import pinyin_codes, pinyin_keys, SCHEMES

from tools.data.verify_verb_objects import CASES, load_cases
from tools.data.zh_word_roles import render


class WordRoleTests(unittest.TestCase):
    def test_role_tables_are_sorted_and_fixed_width(self):
        _, short_verbs, long_verbs, short_nouns, long_nouns = render([
            "读 60 v", "查 20 v", "查 40 v", "视察 25 vn", "资料 20 n", "差 20 a",
            "志愿者 10 n", "人 40 n", "去 25 v", "USB 20 n",
            "太极 30 ns", "王伟 30 nr", "星舰 30 nz", "信联 30 nt", "相声 30 d",
        ]).splitlines()
        self.assertIn("查", short_verbs)
        self.assertNotIn("差", short_verbs)
        self.assertNotIn("去", short_verbs)
        self.assertIn("人", short_nouns)
        self.assertIn("视察", long_verbs)
        self.assertIn("资料", long_nouns)
        self.assertIn("视察", long_nouns)
        for noun in ("太极", "王伟", "星舰", "信联", "相声"):
            self.assertIn(noun, long_nouns)
        for text, width in [(short_verbs, 1), (long_verbs, 2), (short_nouns, 1), (long_nouns, 2)]:
            self.assertEqual(len(text) % width, 0)
            words = [text[i:i + width] for i in range(0, len(text), width)]
            self.assertEqual(words, sorted(set(words)))

    def test_phrase_fixture_has_disjoint_complete_spellings(self):
        codes = pinyin_codes()
        cases = list(load_cases(CASES, codes))
        by_split = Counter(split for split, *_ in cases)
        self.assertGreaterEqual(by_split["dev"], 300)
        self.assertGreaterEqual(by_split["holdout"], 100)
        for scheme in SCHEMES:
            keys = [pinyin_keys(reading, scheme, codes) for *_, reading in cases]
            self.assertEqual(len(keys), len(set(keys)), scheme)
