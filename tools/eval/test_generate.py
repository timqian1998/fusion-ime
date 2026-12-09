import json
import tempfile
import unittest
from collections import Counter
from pathlib import Path

from tools.data.storage import ROOT, cache_home
from tools.eval.corpus import choose, fragments, lexicon, simplified_forms
from tools.eval.encoding import (
    SCHEMES, mixed_keys, mixed_parts, pinyin_codes, pinyin_keys, romaji_codes, romaji_keys,
)
from tools.eval.generate import Case, FEEDBACK_HEADER, english, feedback_cases, loanword_checks


class EncodingTests(unittest.TestCase):
    def test_pinyin_uses_canonical_shuangpin_keys(self):
        codes = pinyin_codes()
        vectors = json.loads((ROOT / "data/fixtures/shuangpin_vectors.json").read_text(encoding="utf-8"))
        for scheme in SCHEMES[1:]:
            self.assertEqual(codes[scheme], {syl: keys[0] for syl, keys in vectors[scheme].items()})
        self.assertEqual(pinyin_keys(("xi", "an"), "quanpin", codes), "xi'an")
        self.assertEqual(pinyin_keys(("xing", "qi"), "weiruan", codes), "x;qi")

    def test_romaji_special_morae_and_mixed_spelling(self):
        kana = romaji_codes()
        for reading, expected in (
            ("コンピューター", "konpyu-ta-"), ("かんゆう", "kan'yuu"),
            ("ざっし", "zasshi"), ("じん", "jinn"), ("ティッシュ", "thisshu"),
        ):
            self.assertEqual(romaji_keys(reading, kana), expected)
        self.assertIsNone(romaji_keys("東京", kana))
        parts = mixed_parts("笑う", {"笑": "xiao"}, kana)
        for scheme, expected in zip(SCHEMES, ("xiaou", "xnu", "xcu"), strict=True):
            self.assertEqual(mixed_keys(parts, scheme, pinyin_codes()), expected)
        self.assertIsNone(mixed_parts("笑う", {}, kana))


class CorpusTests(unittest.TestCase):
    def test_english_eval_excludes_single_letters_and_checks_loanword_pairs(self):
        lexicon = ["i", "idea", "a"]
        self.assertEqual([(case.id, case.keys) for case in english(lexicon)], [("2", "idea")])
        self.assertEqual([case.keys for case in english(lexicon, include_single_letters=True)], lexicon)
        loans = [
            Case("loanwords_english", "1", "*", "idea", "アイデア", "ja"),
            Case("loanwords_english", "2", "*", "idea", "イデア", "ja"),
            Case("loanwords_english", "3", "*", "taoru", "タオル", "ja"),
            Case("loanwords_romaji", "4", "*", "aidea", "アイデア", "ja"),
        ]
        self.assertEqual(
            [(case.id, case.expected, case.check) for case in loanword_checks(loans, lexicon)],
            [("english-1", "idea", "top1"), ("1", "アイデア", "top3"),
             ("2", "イデア", "top3"), ("3", "タオル", "top3"), ("4", "アイデア", "top1")],
        )

    def test_opencc_filters_traditional_and_only_converts_unambiguous_forms(self):
        traditional, conversion = simplified_forms(["國\t国", "乾\t干 乾", "著\t着 著"])
        self.assertEqual(traditional, {"國"})
        self.assertEqual("中國乾著".translate(conversion), "中国乾著")

    def test_annotated_word_supersedes_ambiguous_characters_but_not_unknown_readings(self):
        rows = [("行", "hang"), ("行", "xing"), ("去", "qu"), ("银行", "yin hang"),
                ("营业", "ying ye"), ("音乐", "yin yue")]
        readings = lexicon(rows, {"hang", "xing", "qu", "yin", "ying", "ye", "yue"}, {"去"})
        stats = Counter()
        self.assertEqual(list(fragments("银行营业，行行行去", readings, 2, stats)),
                         [("银行营业", ("yin", "hang", "ying", "ye"))])
        self.assertIsNone(readings["去"])
        self.assertGreater(stats["ambiguous_or_missing_boundaries"], 0)

    def test_selection_is_order_independent_and_filters_training_overlap(self):
        readings = {"晚上": ("wan", "shang"), "散步": ("san", "bu"), "跑步": ("pao", "bu")}
        rows = [("1", "晚上散步"), ("2", "晚上跑步"), ("3", "晚上跑步")]
        select = lambda records: choose(records, readings, 2, set(), Counter(),
                                        lambda text: text != "晚上散步")
        self.assertEqual(select(rows), select(reversed(rows)))
        self.assertEqual([item[1] for item in select(rows)], ["晚上跑步"])


class FeedbackTests(unittest.TestCase):
    def test_preserves_settings_and_escaped_context_and_skips_invalid_records(self):
        record = {
            "version": 1, "keys": "vsgo", "context": "前文\t\n", "expected": "中国",
            "settings": {"scheme": "xiaohe", "fuzzy": ["z-zh", "n-l"], "aux": True,
                         "force": "zh", "dict": "full", "effective_dict": "fixtures"},
            "candidates": [{"text": "中国", "language": "zh"}], "note": "not copied",
        }
        old = {**record, "expected": "中野", "candidates": [],
               "settings": {"scheme": "weiruan", "fuzzy": [], "aux": False, "dict": "full"}}
        home = cache_home()
        home.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(mode="w", dir=home, delete=False, encoding="utf-8") as stream:
            file = Path(stream.name)
            self.addCleanup(file.unlink, missing_ok=True)
            stream.write(json.dumps(record) + "\n" + json.dumps(old) + "\n{}\n{")
        self.assertEqual(feedback_cases(file.with_suffix(".missing"), SCHEMES), ([], 0))
        rows, invalid = feedback_cases(file, SCHEMES)
        self.assertEqual(invalid, 2)
        item = dict(zip(FEEDBACK_HEADER, rows[0], strict=True))
        self.assertEqual(item["context"], r"前文\t\n")
        self.assertEqual(item["fuzzy"], "n-l,z-zh")
        self.assertEqual(item["feedback_dict"], "fixtures")
        self.assertEqual(item["autocorrect"], "1")
        self.assertEqual((item["scheme"], item["force"], item["aux"], item["language"]),
                         ("xiaohe", "zh", "1", "zh"))
        self.assertEqual(dict(zip(FEEDBACK_HEADER, rows[1]))["language"], "")
        self.assertNotIn("not copied", "".join(rows[0]))


if __name__ == "__main__":
    unittest.main()
