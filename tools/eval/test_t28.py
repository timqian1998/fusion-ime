import io
import struct
import unittest
from collections import Counter

from tools.eval.t28 import count_ngrams, max_probability, write_table


class T28Tests(unittest.TestCase):
    def test_segmentation_uses_best_path_instead_of_greedy_longest_match(self):
        scores = {"甲乙": -9, "甲": -2, "乙丙": -1, "丙": -4}
        self.assertEqual(list(max_probability("甲乙丙丁", scores, 2)), ["甲", "乙丙", "丁"])

    def test_out_of_vocabulary_token_breaks_ngrams(self):
        counts = [Counter() for _ in range(3)]
        count_ngrams(counts, [4, 5, None, 6, 5, 4])
        self.assertEqual(counts[1], {(4, 5): 1, (6, 5): 1, (5, 4): 1})
        self.assertEqual(counts[2], {(6, 5, 4): 1})

    def test_pruned_counts_use_retained_mass_and_sorted_contexts(self):
        counts = {(4, 5, 1): 3, (1, 2, 3): 4, (1, 2, 4): 1, (4, 5, 3): 5}
        stream = io.BytesIO()
        self.assertEqual(write_table(stream, counts, 3, 3), 3)
        data = stream.getvalue()
        self.assertEqual(struct.unpack_from("<8sIII", data), (b"T28NGRAM", 3, 2, 3))
        self.assertEqual(struct.unpack_from("<8I", data, 20), (1, 2, 0, 4, 4, 5, 1, 8))
        self.assertEqual(struct.unpack_from("<6I", data, 52), (3, 4, 1, 3, 3, 5))


if __name__ == "__main__":
    unittest.main()
