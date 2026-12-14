import unittest

from tools.data.zh_release_suppressed import finalize_rows, lift_protected_homophones, released_rows


class ReleaseSuppressedWordsTest(unittest.TestCase):
    def test_release_requires_a_reviewed_reading_and_whole_input_source(self):
        review = {"团建": ("tuan jian", "4", "5", "团/建")}
        self.assertEqual(list(released_rows([
            ("团建", "tuan jian", "2e-7", "test;whole-input-only"),
        ], review)), [("团建", "tuan jian", "4e-06", "test")])
        for reading, source in (("tuan qian", "test;whole-input-only"), ("tuan jian", "test")):
            with self.subTest(reading=reading, source=source), self.assertRaises(ValueError):
                list(released_rows([("团建", reading, "2e-7", source)], review))

    def test_actual_counts_replace_estimates_and_restore_weak_words(self):
        rows = [("团建", "tuan jian", "2e-7", "test;whole-input-only"),
                ("老抽", "lao chou", "2e-7", "test;whole-input-only"),
                ("菜板", "cai ban", "2e-7", "test;whole-input-only")]
        review = {word: (reading, "4", "5", "/".join(word)) for word, reading, *_ in rows}
        result = list(finalize_rows(rows, review,
                                    {"团建": (3, 2_000_000), "老抽": (1, 2_000_000)},
                                    2_000_000, 1_000_000, set(), 0.25))
        self.assertEqual(result, [("团建", "tuan jian", "3e-06", "test"), *rows[1:]])

    def test_protected_words_only_rise_and_only_colliding_names_fall(self):
        rows = [
            ("打卡", "da ka", "4e-06", "base"),
            ("骑行", "qi xing", "4e-06", "base"),
            ("拖地", "tuo di", "2e-06", "base"),
            ("托蒂", "tuo di", "4e-06", "base+wikidata-famous-people"),
            ("陆原", "lu yuan", "4e-06", "wikidata-famous-people"),
        ]
        counts = {"打卡": 64, "骑行": 1, "拖地": 2, "托蒂": 1}
        han = 1_000_000
        evidence = {word: (count, han) for word, count in counts.items()}
        result = list(finalize_rows(rows, {}, evidence, han, han, {"打卡", "骑行"}, 0.25))
        self.assertEqual(result[:3], [("打卡", "da ka", "8e-06", "base"), *rows[1:3]])
        self.assertAlmostEqual(float(result[3][2]), 4e-6 * 0.25 ** 0.25)
        self.assertEqual(result[4], rows[4])

    def test_protected_word_corrects_an_attested_homophone_inversion(self):
        rows = [("骑行", "qi xing", "3e-06", "base"), ("七星", "qi xing", "7e-06", "base")]
        evidence = {"骑行": (9000, 2_000_000_000), "七星": (6000, 2_000_000_000)}
        self.assertEqual(list(lift_protected_homophones(rows, evidence, 1_000_000_000, {"骑行"})),
                         [("骑行", "qi xing", "9e-06", "base"), rows[1]])
        evidence["七星"] = 8000, 2_000_000_000
        self.assertEqual(list(lift_protected_homophones(rows, evidence, 1_000_000_000, {"骑行"})), rows)

    def test_released_word_with_more_evidence_stays_above_a_pure_name(self):
        rows = [("订位", "ding wei", "2e-7", "test;whole-input-only"),
                ("丁谓", "ding wei", "1e-04", "wikidata-famous-people")]
        review = {"订位": ("ding wei", "2", "5", "订/位")}
        observations = {"订位": (200, 100_000_000), "丁谓": (10, 100_000_000)}
        final = list(finalize_rows(rows, review, observations, 100_000_000, 50_000_000, set(), 0.25))
        self.assertEqual([row[2] for row in final], ["4e-06", "2e-07"])
