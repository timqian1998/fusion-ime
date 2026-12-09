import unittest
from collections import Counter

from tools.data.zh_modern import AISHELL, PROJECT, WIKINEWS, tally_bigrams
from tools.eval.holdout import authored_sentences, filtered_records


class HoldoutTests(unittest.TestCase):
    def test_excludes_both_flores_partitions_and_tatoeba_across_all_sources(self):
        fragments = {
            "tatoeba-cmn": {"1": "已经到家"},
            "flores-200:dev": {"2": "中国新闻"},
            "flores-200:devtest": {"3": "北京消息"},
        }
        conversion = {ord("國"): "国"}
        rows = [("4", "他已经到家了"), ("5", "中國新闻报道"), ("6", "北京消息传开"),
                ("7", "中国，新闻"), ("1", "今天回来")]
        for source in (PROJECT, AISHELL.source_id, WIKINEWS.source_id, "tatoeba-cmn"):
            with self.subTest(source=source):
                sample = {"中国新闻": {"production": Counter()}}
                stats = Counter()
                retained = list(filtered_records(rows, source, fragments, conversion, sample, stats))
                expected = ["中国，新闻"] if source == "tatoeba-cmn" else ["中国，新闻", "今天回来"]
                self.assertEqual(retained, expected)
                self.assertEqual(stats["excluded_sentences"], len(rows) - len(expected))
                self.assertEqual(stats["training_sentences"], len(expected))
                self.assertEqual(sample["中国新闻"]["production"], {source: 1})

    def test_wikinews_keeps_surrounding_sentences_and_preserves_bigram_boundaries(self):
        fragments = {"tatoeba-cmn": {}, "flores-200:dev": {"2": "中国新闻"}}
        stats = Counter()
        article = "今天晴朗。中国新闻报道。明天天晴！"
        retained = list(filtered_records([("42", article)], WIKINEWS.source_id, fragments, {}, {}, stats))
        self.assertEqual(retained, ["今天晴朗", "明天天晴"])
        self.assertEqual(stats, {"original_records": 1, "records_with_exclusions": 1,
                                 "excluded_sentences": 1, "training_sentences": 2})
        counts = Counter()
        for text in retained:
            tally_bigrams(counts, text, iter, set(article))
        expected = Counter()
        tally_bigrams(expected, "今天晴朗。明天天晴！", iter, set(article))
        self.assertEqual(counts, expected)
        self.assertNotIn(("朗", "明"), counts)

    def test_replays_the_installed_authored_snapshot(self):
        self.assertEqual(len(authored_sentences(79)), 79)
        with self.assertRaisesRegex(ValueError, "Project sentence count"):
            authored_sentences(1)
