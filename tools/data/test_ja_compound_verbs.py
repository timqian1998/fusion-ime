import unittest

from tools.eval.encoding import SCHEMES

from tools.data.verify_ja_compound_verbs import FAMILIES, cases


class CompoundVerbCasesTest(unittest.TestCase):
    def test_all_schemes_have_four_input_families_and_five_forms(self):
        for scheme in SCHEMES:
            rows = list(cases(scheme))
            identities = {(row[0], row[1]) for row in rows}
            words = {row[1].partition("/")[0] for row in rows}
            self.assertGreaterEqual(len(words), 200)
            self.assertEqual(len(rows), len(words) * len(FAMILIES) * 5)
            self.assertEqual(len(identities), len(rows))

    def test_mixed_boundaries_and_inflection(self):
        rows = {(row[0], row[1]): row[3:5] for row in cases("xiaohe")}
        self.assertEqual(rows["mandarin-romaji", "間に合う/dictionary"], ("jmniau", "間に合う"))
        self.assertEqual(rows["mandarin-romaji", "差し込む/past"], ("iashikonda", "差し込んだ"))
        self.assertEqual(rows["romaji-mandarin", "引っ越す/dictionary"], ("hixtuytsu", "引っ越す"))
