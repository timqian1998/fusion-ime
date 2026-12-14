import unittest

from tools.data.audit_zh_readings import audit
from tools.data.zh_phrase_model import calibrated_frequencies, corpus_frequencies
from tools.data.zh_reading_fixes import REPLACE, apply
from tools.eval.zh_phrase_model import violations


class PhraseModelTest(unittest.TestCase):
    def test_reading_corrections_can_follow_an_earlier_replacement(self):
        rows = [("伽马校正", "qie ma jiao zheng", "0.1", "test")]
        fixes = {
            ("伽马校正", "qie ma jiao zheng"): ("jia ma jiao zheng", REPLACE),
            ("伽马校正", "jia ma jiao zheng"): ("ga ma jiao zheng", REPLACE),
        }
        self.assertEqual(list(apply(rows, fixes)), [
            ("伽马校正", "ga ma jiao zheng", "0.1", "test"),
        ])

    def test_audit_measures_conflicting_positions_and_respects_alternatives(self):
        rows = [
            ("乐", "le", "0.001", "aosp-pinyinime"),
            ("乐", "yue", "0.001", "aosp-pinyinime"),
            ("乐器", "yue qi", "0.001", "aosp-pinyinime"),
            ("木管乐器", "mu guan le qi", "0.0000002", "test"),
            ("弦乐器", "xian le qi", "0.0000001", "test"),
            ("学乐器", "xue le qi", "0.000001", "aosp-pinyinime"),
        ]
        grouped, conflicts = audit(rows)
        self.assertEqual([row[:4] for row in grouped], [("乐", "le", "木管乐器", 3)])
        self.assertEqual([row[7:] for row in conflicts], [("乐器", 3, "le qi", "yue qi")])
        rows.append(("乐器", "le qi", "0.000001", "test"))
        self.assertFalse(audit(rows)[1])

    def test_reweight_protects_names_and_preserves_reading_shares_and_sources(self):
        rows = [
            ("银行", "yin hang", "0.00001", "aosp-pinyinime"),
            ("银行", "yin xing", "0.000001", "aosp-pinyinime"),
            ("北京", "bei jing", "0.00001", "aosp-pinyinime"),
            ("红豆", "hong dou", "0.00001", "aosp-pinyinime"),
            ("红豆", "hong dou", "0.000001", "wikidata-famous-people"),
            ("奶茶", "nai cha", "0.000001", "daily"),
        ]
        evidence = {word: (800, 1_000_000) for word, *_ in rows}
        result = calibrated_frequencies(rows, evidence, {"北京"})
        self.assertEqual([row[2] for row in result[:2]], ["1.6e-05", "1.6e-06"])
        self.assertEqual(result[2:], rows[2:])

    def test_direct_homophone_count_detects_a_threefold_inversion(self):
        rows = [
            ("四级", "si ji", "0.000012", "aosp-pinyinime"),
            ("斯基", "si ji", "0.000003", "test"),
            ("四季", "si ji", "0.000009", "test"),
        ]
        self.assertEqual(list(violations(rows, {"斯基": 8}, 1)), [
            ("si ji", "斯基", "四级", 3e-6, 12e-6),
        ])
        self.assertFalse(list(violations(rows, {"斯基": 8}, 0)))

    def test_corpus_blend_updates_observed_long_words_and_small_disagreements(self):
        rows = [
            ("银行职员", "yin hang zhi yuan", "0.001", "base"),
            ("银行职员", "yin xing zhi yuan", "0.0001", "base"),
            ("顺手", "shun shou", "0.001", "base"),
            ("北站", "bei zhan", "0.001", "base"),
            ("新宿", "xin su", "0.001", "fusion-ime-zh-japan-places"),
            ("小红", "xiao hong", "0.001", "wikidata-famous-people"),
            ("热词", "re ci", "0.001", "fusion-ime-zh-internet-words"),
            ("好", "hao", "0.001", "base"),
            ("动宾", "dong bin", "0.000001", "fusion-ime-zh-common-words"),
        ]
        observations = {word: (2, 1000) for word, *_ in rows if word != "顺手"}
        observations["动宾"] = 1, 10_000_000
        result = list(corpus_frequencies(rows, observations, {"北站"}, 0.5))
        self.assertAlmostEqual(float(result[0][2]), (0.001 * 0.002) ** 0.5)
        self.assertAlmostEqual(float(result[0][2]) / float(result[1][2]), 10)
        self.assertEqual(result[2:-1], rows[2:-1])
        self.assertEqual(float(result[-1][2]), 0.0000005)
