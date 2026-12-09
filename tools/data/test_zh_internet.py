import unittest
from collections import Counter
from io import StringIO

from tools.data.verify_zh_internet import sample_words
from tools.data.zh_internet import HEADER, SOURCE, WORDS, InternetWord, additions, parse_words, read_words


class InternetLexiconTests(unittest.TestCase):
    def test_curated_inventory_and_polyphones(self):
        words = {term.word: term for term in read_words(WORDS)}
        self.assertGreaterEqual(len(words), 1500)
        self.assertEqual({term.year for term in words.values()}, set(range(2010, 2027)))
        self.assertGreaterEqual(sum(term.kind == "pinyin" for term in words.values()), 1500)
        for word in ("yyds", "xswl", "nsdd", "awsl", "233", "city不city"):
            self.assertEqual(words[word].kind, "direct")
        for word in ("lol", "orz", "gg", "mm", "233", "city不city"):
            self.assertEqual((words[word].reading, words[word].expansion), ("", ""))
        for word, expansion in {
            "yyds": "永远的神", "xswl": "笑死我了", "nsdd": "你说得对", "awsl": "啊我死了",
            "yysy": "有一说一", "u1s1": "有一说一", "y1s1": "有一说一", "dbq": "对不起",
            "bhys": "不好意思", "zqsg": "真情实感", "xjj": "小姐姐", "xgg": "小哥哥",
            "pyq": "朋友圈", "bdjw": "不懂就问", "yjsl": "一键三连",
        }.items():
            self.assertEqual(words[word].expansion, expansion)
        for word, reading in {
            "吃瓜": "chi gua", "内卷": "nei juan", "破防": "po fang", "社死": "she si",
            "干饭": "gan fan", "种草": "zhong cao", "拔草": "ba cao", "长草": "zhang cao",
            "弹幕": "dan mu", "蚌埠住了": "beng bu zhu le", "躺平": "tang ping",
            "打工人": "da gong ren", "凡尔赛": "fan er sai", "摆烂": "bai lan",
            "绝绝子": "jue jue zi", "水灵灵地": "shui ling ling de", "夯爆了": "hang bao le",
        }.items():
            self.assertEqual(words[word].reading, reading)
        sample = sample_words(words.values())
        self.assertEqual(len({term.word for term in sample}), 100)
        self.assertEqual(Counter(term.tier for term in sample), {"常用": 55, "一般": 35, "少见": 10})

    def test_rejects_bad_readings_and_duplicate_forms(self):
        valid = ("社死", "she si", "2021", "流行语", "常用", "pinyin", "", SOURCE)
        for rows in ([valid, valid], [("社死", "she zzz", *valid[2:])],
                     [("yyds", "she si", *valid[2:5], "direct", "", SOURCE)],
                     [(*valid[:-2], "社死", SOURCE)]):
            stream = StringIO("\n".join("\t".join(row) for row in [HEADER, *rows]))
            with self.assertRaises(ValueError):
                list(parse_words(stream, "test input"))

    def test_expansion_must_have_an_eligible_key_and_matching_initials(self):
        for word, reading, expansion, message in [
            ("abc", "dui bu qi", "对不起", "review 'abc'.*'dbq'"),
            ("dbq", "dui bu", "对不起", "expected a Han expansion"),
            ("dbq", "dui bu qi", "对不Q", "expected a Han expansion"),
            ("123", "yi er san", "一二三", "expected a Han expansion"),
        ]:
            with self.subTest(word=word, expansion=expansion):
                row = (word, reading, "2021", "字母缩写", "常用", "direct", expansion, SOURCE)
                stream = StringIO("\n".join("\t".join(line) for line in [HEADER, row]))
                with self.assertRaisesRegex(ValueError, message):
                    list(parse_words(stream, "test input"))

    def test_weights_preserve_existing_rows_and_cap_homophones(self):
        def word(text, reading, tier="常用", kind="pinyin"):
            return InternetWord(text, reading, 2021, "流行语", tier, kind, SOURCE)

        base = [("史诗", "shi shi", "4e-6", "old"), ("史事", "shi shi", "2e-6", "old"),
                ("内眷", "nei juan", "1e-6", "old"), ("虐剧", "nue ju", "4e-6", "old"),
                ("长条", "chang tiao", "1.4e-6", "aosp-pinyinime")]
        terms = [word("试试", "shi shi"), word("内卷", "nei juan"), word("干饭", "gan fan"),
                 word("夺笋", "duo sun", "少见"), word("虐剧", "nve ju"),
                 word("史诗", "shi shi"), word("yyds", "", kind="direct"), word("唱跳", "chang tiao")]
        weights = {text: float(weight) for text, _, weight, _ in additions(base, terms, {("唱", "跳"): 3})}
        self.assertEqual(set(weights), {"试试", "内卷", "干饭", "夺笋", "唱跳"})
        self.assertAlmostEqual(weights["试试"], 1.8e-6, delta=1e-14)
        self.assertAlmostEqual(weights["内卷"], 1.25e-6, delta=1e-14)
        self.assertEqual(weights["干饭"], 5e-6)
        self.assertEqual(weights["夺笋"], 2e-7)
        self.assertAlmostEqual(weights["唱跳"], 2.8e-7, delta=1e-14)


if __name__ == "__main__":
    unittest.main()
