import unittest

from tools.eval.web_coverage import coverage


class WebCoverageTests(unittest.TestCase):
    def test_same_independent_sample_used_for_all_versions(self):
        evidence = [
            ("网页", "30", "3", "2", "2", "3", "1"),
            ("分析的", "28", "2.8", "2", "0.1", "-1", "0"),
            ("场景", "26", "2.6", "2", "2", "3", "1"),
        ]
        dictionaries = [[("网页",)], [("网页",), ("场景",)], [("场景",)]]
        self.assertEqual(list(coverage(evidence, dictionaries, size=2)),
                         [("网页", 30, 1, 1, 0), ("场景", 26, 0, 1, 1)])
        with self.assertRaisesRegex(ValueError, "expected 3"):
            list(coverage(evidence, dictionaries, size=3))
