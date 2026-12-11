import json
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.data.famous_people import SOURCE as PERSON_SOURCE
from tools.data.verify_common_coverage import book_rows, outcome, rime_rows, sample, standard_readings
from tools.data.zh_common_frequency import (
    EDITORIAL, WHOLE_INPUT_ONLY, calibrate, foreign_page_readings, google_counts, spelling_guard,
)
from tools.eval.encoding import pinyin_codes


class CommonCoverageTest(unittest.TestCase):
    def test_google_counts_require_untagged_modern_tokens(self):
        self.assertEqual(dict(google_counts([
            "样本\t1989,40,4\t1990,12,6\t2019,5,4\t2020,13,5\n",
            "样本_NOUN\t2019,4,1\n",
            "无效\t1980,10,10\n",
        ], {"样本", "无效"})), {"样本": (17, 10)})

    def test_reference_needs_a_lexical_word_and_a_standard_reading(self):
        readings = standard_readings(
            [("熟悉", "shu xi", "0.1", "aosp")], {"熟悉": (12, "v"), "演习": (4, "v")},
            {}, {"演": ("yan",), "习": ("xi",)}, {"shu", "xi", "yan", "shou", "you", "bu"},
        )
        found = list(rime_rows(["熟悉\tshou xi\t30\n", "有不\tyou bu\t20\n",
                                "熟悉\tshu xi\t10\n", "演习\tyan xi\t5\n"], readings))
        self.assertEqual(found, [("熟悉", ("shu", "xi"), 10), ("演习", ("yan", "xi"), 5)])
        self.assertEqual(list(book_rows([("熟悉", (15, 9)), ("演习", (60, 25))], readings)),
                         [("演习", ("yan", "xi"), 60)])

    def test_sample_is_stable_and_keeps_the_highest_weight_per_reading(self):
        rows = [("旧", ("jiu",), 1), ("就", ("jiu",), 10), ("电", ("dian",), 7),
                ("定", ("ding",), 5), ("懂", ("dong",), 3)]
        result = sample(rows, top=1, mid_end=4, mid_size=2)
        self.assertEqual(result, sample(reversed(rows), top=1, mid_end=4, mid_size=2))
        self.assertEqual(result["top"], [("就", ("jiu",))])
        self.assertEqual(len(result["mid"]), 2)
        self.assertNotIn(("旧", ("jiu",)), result["mid"])

    def test_page_misses_distinguish_missing_word_and_missing_reading(self):
        known = {"演习": {("yan", "xi")}, "熟悉": {("shu", "xi")}}
        self.assertEqual(outcome(9, known, "演习", ("yan", "xi")), "other_page1")
        self.assertEqual(outcome(10, known, "演习", ("yan", "xi")), "outside_page1")
        self.assertEqual(outcome(None, known, "熟悉", ("shou", "xi")), "missing_reading")
        self.assertEqual(outcome(None, known, "作业", ("zuo", "ye")), "missing_word")


class CommonFrequencyTest(unittest.TestCase):
    def test_novel_reading_with_kana_suffix_is_deferred(self):
        overlaps = spelling_guard(pinyin_codes(), {"milk"})
        self.assertTrue(overlaps(("du", "mu")))
        self.assertTrue(overlaps(("mi", "ling")))
        self.assertFalse(overlaps(("zhu", "su", "ji")))

    def test_spelling_probe_uses_real_foreign_matches_and_checks_all_schemes(self):
        def record(source):
            return json.dumps({"failures": [{"id": "0", "candidates": [{"language": "ja", "source": source}]}]})

        codes = pinyin_codes()
        with (
            patch("tools.data.zh_common_frequency.write_tsv", side_effect=lambda _, __, rows: list(rows)),
            patch("tools.data.zh_common_frequency.run", return_value="Run directory: output") as invoke,
            patch.object(Path, "read_text", side_effect=[record("KanaFallback"), record("MixedReading")]),
        ):
            reading = ("du", "mu")
            self.assertEqual(foreign_page_readings(Path("cli"), Path("dict"), Path("output"),
                                                   {reading}, codes), {reading})
            self.assertEqual(invoke.call_count, 2)

    def test_reviewed_word_caps_a_name_but_keeps_its_full_spelling(self):
        sources = {
            "动宾": (3, "n"), "一切": (100, "r"), "全部": (200, "n"),
            "刀马": (100, "n"), "原作": (20, "n"),
        }
        base = [
            ("一切", "yi qie", "0.001", "aosp-pinyinime"),
            ("全部", "quan bu", "0.002", "aosp-pinyinime"),
            ("洞宾", "dong bin", "0.001", PERSON_SOURCE),
            ("董斌", "dong bin", "0.001", PERSON_SOURCE),
            ("吕洞宾", "lv dong bin", "0.001", PERSON_SOURCE),
        ]
        chars = {"刀": ("dao",), "马": ("ma",), "原": ("yuan",), "作": ("zuo",)}
        rows, stats = calibrate(
            base, set("dong bin lv yi qie quan bu dao ma yuan zuo".split()), sources,
            {}, chars, chars,
            {"一切": (100, 20), "全部": (300, 30), "刀马": (500, 25), "原作": (50, 20)},
            {("动宾", ("dong", "bin")): "add", ("洞宾", ("dong", "bin")): "alias"},
            {}, {}, {}, lambda reading: reading[-1] == "ma", set,
        )
        entries = {word: (float(weight), source) for word, _, weight, source in rows}
        self.assertEqual(entries["动宾"][1], EDITORIAL)
        self.assertGreater(entries["动宾"][0], entries["董斌"][0])
        self.assertNotIn("洞宾", entries)
        self.assertIn("吕洞宾", entries)
        self.assertNotIn("刀马", entries)
        self.assertIn("原作", entries)
        self.assertEqual(stats["deferred_ambiguous_rows"], 1)

    def test_rare_single_reading_words_use_the_full_inventory_and_have_no_length_cutoff(self):
        base = [("一起", "yi qi", "0.001", "aosp-pinyinime"),
                ("全部", "quan bu", "0.002", "aosp-pinyinime"),
                ("新人", "xin ren", "0.003", "aosp-pinyinime")]
        jieba = {"一起": (100, "d"), "全部": (200, "n"), "新词": (1, "n"),
                 "新词新词新": (1, "n"), "词行": (1, "n"), "新新": (1, "nr")}
        main = {"新": ("xin",), "词": ("ci",), "行": ("xing",)}
        full = {**main, "行": ("xing", "hang")}
        rows, stats = calibrate(
            base, set("yi qi quan bu xin ren ci xing hang".split()), jieba, {}, main, full,
            {"一起": (100, 20), "全部": (200, 30)}, {}, {}, {}, {}, lambda _: False, set,
        )
        additions = {word: (reading, source) for word, reading, _, source in rows[len(base):]}
        self.assertEqual(additions, {
            "新词": ("xin ci", "jieba-dict+unihan-mandarin" + WHOLE_INPUT_ONLY),
            "新词新词新": ("xin ci xin ci xin", "jieba-dict+unihan-mandarin" + WHOLE_INPUT_ONLY),
        })
        self.assertEqual(stats["single_reading_added_rows"], 2)
        self.assertEqual(stats["whole_input_only_rows"], 2)

    def test_fallback_weight_respects_the_raw_and_effective_incumbent(self):
        base = [("一起", "yi qi", "0.001", "aosp-pinyinime"),
                ("全部", "quan bu", "0.002", "aosp-pinyinime"),
                ("机场", "ji chang", "0.00001", "aosp-pinyinime")]
        jieba = {"一起": (100, "d"), "全部": (200, "n"), "机厂": (500, "n")}
        chars = {"机": ("ji",), "厂": ("chang", "an")}
        books = {"一起": (100, 20), "全部": (200, 30), "机厂": (500, 250)}
        rows, _ = calibrate(
            base, set("yi qi quan bu ji chang an".split()), jieba, {}, chars, chars,
            books, {}, {}, {}, {"机场": 2, "机厂": 100}, lambda _: False, set,
        )
        self.assertEqual(rows[:len(base)], base)
        self.assertEqual(rows[-1][:2], ("机厂", "ji chang"))
        self.assertAlmostEqual(float(rows[-1][2]), 5e-8)
        self.assertFalse(rows[-1][3].endswith(WHOLE_INPUT_ONLY))

    def test_modest_agreement_does_not_reverse_two_established_words(self):
        base = [("同意", "tong yi", "0.001", "aosp-pinyinime"),
                ("统一", "tong yi", "0.0011", "aosp-pinyinime")]
        jieba = {"同意": (1000, "v"), "统一": (2600, "v")}
        books = {"同意": (3000, 500), "统一": (11700, 2000)}
        rows, stats = calibrate(
            base, {"tong", "yi"}, jieba, {}, {}, {}, books, {}, {},
            {("tong", "yi"): "统一"}, {"同意": 2}, lambda _: False, set,
        )
        self.assertEqual(rows, base)
        self.assertNotIn("adjusted_rows", stats)


if __name__ == "__main__":
    unittest.main()
