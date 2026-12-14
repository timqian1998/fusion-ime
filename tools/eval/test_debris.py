import unittest

from tools.eval.debris import sample, score


class DebrisCoverageTests(unittest.TestCase):
    def test_sampling_does_not_need_dictionary_membership(self):
        statistics = [("豆乳", "10", ""), ("原味", "9", ""), ("豆汁", "8", "豆汁儿")]
        rows = sample(statistics, size=2, pool_size=2)
        self.assertEqual({r[1] for r in rows}, {"豆乳", "原味"})
        annotations = [(*row[:3], "词语" if row[1] == "豆乳" else "片段") for row in rows]
        self.assertEqual(score(rows, annotations, [{"原味"}, {"豆乳"}]), [("豆乳", 0, 1)])
        with self.assertRaises(ValueError):
            score(rows, list(reversed(annotations)), [{"豆乳"}])
