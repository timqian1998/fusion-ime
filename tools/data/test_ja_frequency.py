"""Tests for Japanese frequency counts and the fixture contract."""

import unittest
from collections import Counter
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from tools.data.compare_ja_frequency import PAIRS, pair_results
from tools.data.ja_frequency import HEADER, CorpusCounts, FILENAME, frequency_rows, rank_cost, write_fixture
from tools.data.japanese import CORE_FIXTURE_WORDS, VERBS, lexicon_rows, variant_spelling_reason
from tools.data.storage import ROOT, read_tsv


def token(surface, reading, lemma, pos="動詞", conjugation="五段-ラ行", *, unknown=False):
    return SimpleNamespace(surface=lambda: surface, reading_form=lambda: reading,
                           dictionary_form=lambda: lemma, is_oov=lambda: unknown,
                           part_of_speech=lambda: (pos, "*", "*", "*", conjugation, "*"))


class JapaneseFrequencyTests(unittest.TestCase):
    def test_core_dictionary_form_ids_follow_small_rows(self):
        def record(surface, reading, lemma="*", conjugation="*", form="*", unit="A", split="*"):
            return [surface, "0", "0", "1", surface, "動詞", "一般", "*", "*",
                    conjugation, form, reading, surface, lemma, unit, split, "*", "*", "*"]

        small = [record(verb, reading, conjugation=conjugation, form="終止形-一般")
                 for verb, (reading, conjugation) in VERBS.items()]
        core = [
            record("ググる", "ググル"), record("ググり", "ググリ", str(len(small))),
            record("日本語", "ニホンゴ", unit="B", split="1/2"),
            record("東京大学", "トウキョウダイガク", unit="C", split="3/4"),
        ]
        rows = list(lexicon_rows(lambda: iter(small + core)))
        self.assertEqual(rows[len(small) + 1][5], "ググる")
        self.assertEqual([row[0] for row in rows[len(small) + 2:len(small) + 4]], ["日本語", "東京大学"])
        self.assertTrue(any(row[:2] == ("承った", "うけたまわった") for row in rows))

    def test_variant_tags_compare_dictionary_forms_with_matching_reading_and_type(self):
        def row(surface, reading, normalized, kind, form="終止形-一般", lemma="*", pos="動詞"):
            return [surface, "0", "0", "1", surface, pos, "一般", "*", "*",
                    kind, form, reading, normalized, lemma, "A", "*", "*", "*"]

        ichidan, godan = "下一段-カ行", "五段-カ行"
        continuative = "連用形-一般"
        records = [
            row("開ける", "ヒラケル", "開ける", ichidan),
            row("開け", "ヒラケ", "開ける", ichidan, continuative, "0"),
            row("開る", "ヒラケル", "開ける", ichidan),
            row("開", "ヒラケ", "開ける", ichidan, continuative, "2"),
            row("ひらける", "ヒラケル", "開ける", ichidan),
            row("ひらけ", "ヒラケ", "開ける", ichidan, continuative, "4"),
            row("開く", "ヒラク", "開く", godan),
            row("開ける", "アケル", "開く", ichidan),
            row("開け", "アケ", "開く", ichidan, continuative, "7"),
            row("受付", "ウケツケ", "受け付け", "*", "*", pos="名詞"),
            row("明ける", "アケル", "明ける", ichidan),
            row("明", "アケ", "明ける", ichidan, continuative, "10"),
            row("見る", "ミル", "見る", "上一段-マ行"),
            row("見", "ミ", "見る", "上一段-マ行", continuative, "12"),
            row("見付ける", "ミツケル", "見付ける", ichidan),
            row("見つける", "ミツケル", "見付ける", ichidan),
            row("見つけれ", "ミツケレ", "見付ける", ichidan, "仮定形-一般", "15"),
            row("高い", "タカイ", "高い", "形容詞", pos="形容詞"),
            row("高価い", "タカイ", "高い", "形容詞", pos="形容詞"),
            row("高価かっ", "タカカッ", "高い", "形容詞", "連用形-促音便", "18", pos="形容詞"),
            row("高かい", "タカイ", "高い", "形容詞", pos="形容詞"),
            row("高かかっ", "タカカッ", "高い", "形容詞", "連用形-促音便", "20", pos="形容詞"),
            row("開る", "アケル", "開ける", ichidan),
            row("書き進める", "カキススメル", "書き進める", "下一段-マ行"),
            row("書きすすめる", "カキススメル", "書き進める", "下一段-マ行"),
            row("書きすすめ", "カキススメ", "書き進める", "下一段-マ行", continuative, "24"),
        ]
        records.extend(row(verb, reading, verb, kind) for verb, (reading, kind) in VERBS.items())
        forms = list(lexicon_rows(lambda: iter(records)))
        self.assertEqual([entry[4] for entry in forms[:14]], [
            "終止形-一般", continuative, "終止形-一般+variant", continuative + "+variant",
            "終止形-一般", continuative, "終止形-一般", "終止形-一般", continuative, "*",
            "終止形-一般", continuative + "+variant", "終止形-一般", continuative,
        ])
        self.assertEqual((forms[3][0], forms[3][5]), ("開", "開る"))
        self.assertEqual({entry[0]: entry[4] for entry in forms[14:23]}, {
            "見付ける": "終止形-一般", "見つける": "終止形-一般", "見つけれ": "仮定形-一般",
            "高い": "終止形-一般", "高価い": "終止形-一般+variant", "高価かっ": "連用形-促音便+variant",
            "高かい": "終止形-一般+variant", "高かかっ": "連用形-促音便+variant",
            "開る": "終止形-一般",
        })
        self.assertEqual([entry[4] for entry in forms[23:26]], [
            "終止形-一般", "終止形-一般+kana-alternate", continuative + "+kana-alternate",
        ])

    def test_variant_spelling_rule_preserves_common_alternatives(self):
        for surface, normalized, reading, kind in (
            ("見つける", "見付ける", "みつける", "下一段-カ行"),
            ("降りる", "下りる", "おりる", "上一段-ラ行"),
            ("気づく", "気付く", "きづく", "五段-カ行"),
            ("生れる", "生まれる", "うまれる", "下一段-ラ行"),
            ("終る", "終わる", "おわる", "五段-ラ行"),
            ("行なう", "行う", "おこなう", "五段-ワア行"),
            ("ふさわしい", "相応しい", "ふさわしい", "形容詞"),
        ):
            with self.subTest(surface=surface):
                self.assertIsNone(variant_spelling_reason(surface, normalized, reading, kind))

    def test_small_frequency_rebuild_retains_core_fixture(self):
        fixtures = ROOT / "data/fixtures"
        lexicon = list(read_tsv(fixtures / "ja_lexicon.tsv"))
        original = list(read_tsv(fixtures / FILENAME))
        small = [row for row in original if row[0] not in CORE_FIXTURE_WORDS]
        self.assertEqual({row[0] for row in original} & CORE_FIXTURE_WORDS, CORE_FIXTURE_WORDS)
        with patch("tools.data.ja_frequency.read_tsv", side_effect=[iter(lexicon), iter(small), iter(original)]), \
                patch("tools.data.ja_frequency.write_tsv") as write:
            write_fixture(fixtures / "small.tsv", fixtures)
        path, header, rows = write.call_args.args
        self.assertEqual((path, header, list(rows)), (fixtures / FILENAME, HEADER, original))

    def test_core_shares_partial_evidence_across_readings_of_the_same_lemma(self):
        rows = [
            ("日本", "にっぽん", "名詞", "*", "*", "日本", "100"),
            ("日本", "にほん", "名詞", "*", "*", "日本", "200"),
            ("日本", "じっぽん", "名詞,固有名詞", "*", "*", "日本", "300"),
            ("日本", "ヤマト", "名詞", "*", "*", "大和", "400"),
            ("日本", "にほん", "名詞", "*", "*", "日本", "500"),
        ]
        counts = CorpusCounts(share_readings=True)
        counts.add([token("日本", "ニッポン", "日本", "名詞", "*")] * 8)
        with patch("tools.data.ja_frequency.read_tsv", side_effect=lambda _: iter(rows)):
            result = list(frequency_rows(Path("core.tsv"), counts, Counter()))
        # The repeated entry does not add a distinct reading or extra tokens.
        self.assertEqual([row[3:6] for row in result],
                         [(8, 8, -10240), (0, 8, -2048), (0, 0, 33068), (0, 0, 33168), (0, 8, -2048)])

    def test_token_counts_skip_symbols_and_count_unknowns_in_denominator(self):
        counts = CorpusCounts()
        counts.add([
            token("承り", "ウケタマワリ", "承る"),
            token("承る", "ウケタマワル", "承る"),
            token("。", "。", "。", "補助記号", "*"),
            token("未知語", "ミチゴ", "未知語", "名詞", "*", unknown=True),
        ])
        counts.add([token("承り", "ウケタマワリ", "承る")])
        self.assertEqual((counts.sentences, counts.tokens), (2, 4))
        self.assertEqual(counts.forms["承り", "うけたまわり", "承る"], 2)
        self.assertEqual(counts.lemmas["承る", "五段-ラ行"], 3)
        self.assertEqual(len(counts.forms), 2)

    def test_smoothing_preserves_lexicon_rows_without_promoting_other_homographs(self):
        rows = [
            ("承る", "うけたまわる", "動詞", "五段-ラ行", "終止形", "承る", "9225"),
            ("承り", "うけたまわり", "動詞", "五段-ラ行", "連用形", "承る", "9225"),
            ("承り", "うけたまわり", "動詞", "五段-ラ行", "連用形", "承る", "9226"),
            ("瞠り", "みはり", "動詞", "五段-ラ行", "連用形", "瞠る", "8167"),
            ("生", "なま", "名詞", "*", "*", "生", "1"),
            ("生", "せい", "名詞", "*", "*", "生", "2"),
        ]
        counts = CorpusCounts()
        counts.add([token("承る", "ウケタマワル", "承る")] * 4
                   + [token("生", "ナマ", "生", "名詞", "*")])
        coverage = Counter()
        with patch("tools.data.ja_frequency.read_tsv", side_effect=lambda _: iter(rows)):
            result = list(frequency_rows(Path("sample.tsv"), counts, coverage))
        self.assertEqual(len(result), len(rows))
        self.assertEqual([row[3:6] for row in result],
                         [(4, 4, -5120), (0, 4, -1024), (0, 4, -1024), (0, 0, 40935),
                          (1, 1, -1024), (0, 0, 32770)])
        self.assertEqual(coverage, {"matched_rows": 2, "matched_tokens": 5, "rows_with_evidence": 4})

    def test_evidence_always_precedes_fallback_and_unseen_cost_order_is_preserved(self):
        self.assertEqual(rank_cost(0, 1, 9999, 32767), -1)
        self.assertEqual(rank_cost(0, 1, 9999, 0), -1)
        self.assertEqual(rank_cost(2, 2, 0, -100), -2048)
        self.assertLess(rank_cost(0, 0, 0, 1), rank_cost(0, 0, 0, 32767))
        for cost in (0, -1, -32768):
            self.assertEqual(rank_cost(0, 0, 0, cost), 65536)

    def test_committed_fixture_matches_the_japanese_lexicon_row_for_row(self):
        fixtures = ROOT / "data/fixtures"
        fixture_rows = list(read_tsv(fixtures / FILENAME))
        expected = list(read_tsv(fixtures / "ja_lexicon.tsv"))
        actual = [[surface, reading, pos, conjugation, form, lemma, cost]
                  for surface, reading, lemma, _, _, _, pos, conjugation, form, cost in fixture_rows]
        self.assertEqual(actual, expected)
        self.assertTrue(any(int(row[3]) == 0 and int(row[4]) > 0 for row in fixture_rows))
        self.assertTrue(any(int(row[5]) >= 0 for row in fixture_rows))

    def test_word_pair_ties_count_as_misses_and_missing_entries_fail(self):
        example = [("食べる", "喰べる", "たべる", "日常表记")]
        ranks = {("食べる", "たべる"): (10, -100), ("喰べる", "たべる"): (10, 0)}
        self.assertEqual(list(pair_results(example, ranks)), [("食べる", "喰べる", False, True)])
        with self.assertRaisesRegex(ValueError, "Missing word pair"):
            list(pair_results(example, {}))
        pairs = list(read_tsv(PAIRS))
        self.assertEqual(len({tuple(row[:3]) for row in pairs}), 40)
        self.assertTrue(all(common != rare and reading and reason for common, rare, reading, reason in pairs))


if __name__ == "__main__":
    unittest.main()
