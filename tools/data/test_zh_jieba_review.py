import unittest

from tools.eval.encoding import reading_syllables

from tools.data.zh_internet import SOURCE as INTERNET
from tools.data.zh_jieba_review import (COMMON_CHARACTER, WORD_FLOOR, authored_readings,
                                        encoding_images, lift_authored_words, review_jieba)
from tools.data.zh_modern_words import SOURCE as MODERN


class JiebaReviewTests(unittest.TestCase):
    def test_single_readings_preserved_and_independent_evidence_protected(self):
        aosp, jieba = "aosp-pinyinime", "jieba-dict+character"
        rows = [
            ("前", "qian", "1e-4", aosp), ("在", "zai", "1e-4", aosp),
            ("囧", "jiong", "3e-5", aosp), ("祎", "yi", "5e-6", jieba),
            ("珰", "dang", "6e-6", jieba), ("啰", "luo", "4e-6", jieba),
            ("锜", "qi", "7e-6", jieba), ("鍦", "shi", "1.4e-5", jieba),
            ("鍓", "ji", "6e-6", jieba), ("鍓", "jie", "1e-7", "unihan-mandarin"),
            ("嗘", "ji", "7e-6", jieba), ("叓", "shi", "2e-6", jieba),
            ("已", "yi", "3e-5", "jieba-dict+aishell-1-transcript"),
        ]
        books = {"啰": (242, 158), "叓": (19, 19)}
        args = (books, set("祎珰锜"), {"鍦"}, set())
        corrected, demoted, disagreements, _, _ = review_jieba(rows, *args)
        self.assertEqual([row[:2] for row in corrected], [row[:2] for row in rows])
        self.assertEqual({row[0] for row in demoted}, set("鍓嗘叓"))
        self.assertTrue(all(float(after) < COMMON_CHARACTER for _, _, _, after, _ in demoted))
        self.assertEqual(encoding_images(["前"])["鍓"], {"前"})
        self.assertEqual(encoding_images(["一"])["涓"], {"一"})
        self.assertIn(("鍦", "shi", "1.4e-5", "traditional", "在"), disagreements)
        self.assertEqual(review_jieba(rows, *args)[0], corrected)
        self.assertEqual(review_jieba(corrected, *args)[0], corrected)

    def test_removes_only_attested_roundtrip_with_unsupported_jieba_surface(self):
        original = "前面"
        malformed = next(iter(encoding_images([original])))
        rows = [(original, "qian mian", "1e-4", "aosp-pinyinime"),
                (malformed, "ji ji ji", "3e-6", "jieba-dict+phrase;whole-input-only"),
                ("涓涓", "juan juan", "2e-6", "jieba-dict+phrase")]
        corrected, _, _, removed, scan = review_jieba(rows, {}, set(), set(), {malformed, "涓涓"})
        self.assertEqual(corrected, [rows[0], rows[2]])
        self.assertEqual(removed, [(*rows[1], original)])
        self.assertEqual(scan, [(malformed, original, "unsupported")])
        self.assertEqual(review_jieba(rows, {malformed: (100, 20)}, set(), set(), {malformed})[0], rows)

    def test_floor_preserves_source_flags_order_and_existing_ceiling(self):
        rows = [("称手", "cheng shou", "4.2e-7", "jieba-dict+phrase"),
                ("类目", "lei mu", "1.1e-6", "aosp-pinyinime"),
                ("条贯", "tiao guan", "3.2e-7", "jieba-dict+phrase"),
                ("泪目", "lei mu", "4.95e-7", INTERNET),
                ("称手", "chen shou", "4.2e-7", "jieba-dict+phrase"),
                ("趁手", "chen shou", "3.36e-7", MODERN),
                ("低糖", "di tang", "4e-7", "jieba-dict+unihan-mandarin;whole-input-only"),
                ("少油", "shao you", "2e-7", INTERNET),
                ("跳关", "tiao guan", "4e-7", INTERNET),
                ("棣棠", "di tang", "8e-7", "jieba-dict+phrase")]
        targets = {(word, reading_syllables(raw)) for word, raw, *_ in rows if word in {"泪目", "趁手", "低糖", "跳关"}}
        updated, audit = lift_authored_words(rows, targets, {"低糖": 2})
        self.assertEqual(updated[:6], rows[:6])
        self.assertEqual(updated[6][:2], rows[6][:2])
        self.assertLess(float(updated[6][2]), WORD_FLOOR)
        self.assertEqual(updated[6][3], rows[6][3])
        self.assertEqual(updated[7:], rows[7:])
        self.assertEqual(len(audit), 4)
        self.assertEqual(lift_authored_words(updated, targets, {"低糖": 2})[0], updated)
        self.assertEqual(lift_authored_words(rows[:8], targets, {})[0][6][2], repr(WORD_FLOOR))

    def test_authored_list_membership_respects_actual_tiers(self):
        targets = authored_readings()
        self.assertIn(("唱跳", ("chang", "tiao")), targets)
        self.assertIn(("低脂", ("di", "zhi")), targets)
        self.assertIn(("彳亍", ("chi", "chu")), targets)
        self.assertIn(("痛衣", ("tong", "yi")), targets)
        self.assertIn(("腐竹", ("fu", "zhu")), targets)
        self.assertNotIn(("猿媛", ("yuan", "yuan")), targets)


if __name__ == "__main__":
    unittest.main()
