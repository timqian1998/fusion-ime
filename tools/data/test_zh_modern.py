"""Tests for the staged Chinese data build and its evaluation."""

import unittest
from collections import Counter
from importlib.util import find_spec
from io import BytesIO

from tools.data.compare_zh_modern import MODERN_WORDS, PAIR_PROBES, best_pair
from tools.data.zh_modern import (aishell_utterances, eligible_word, make_tokenizer, merge_modern,
                                 project_examples, simplify_characters, tally_bigrams,
                                 wikinews_articles)


class ModernChineseTests(unittest.TestCase):
    def test_candidate_filter(self):
        self.assertTrue(eligible_word("二维码"))
        for word in ("2266", "三百六十", "三号线三期工程临时施工段", "中·文", "甲A", "甲", ""):
            with self.subTest(word=word):
                self.assertFalse(eligible_word(word))

    def test_merge_retains_weights_and_uses_phrase_pinyin_then_first_reading(self):
        base = [("甲乙", "jia yi", "0.04", "old"), ("乙甲", "yi jia", "0.16", "old")]
        counts = Counter({"甲乙": 2, "乙甲": 4, "乙丙": 3, "丙甲": 3, "丙乙": 2, "乙丁": 3})
        characters = {"甲": ("jia",), "乙": ("yi", "yi2"), "丙": ("bing", "jia"), "丁": ("din",)}
        phrases = ["乙丙: yǐ bǐng", "乙丙: yǐ jiǎ", "乙丙: yǐ unsupported"]
        rows, fits = merge_modern(base, [("new", counts, 3, counts)], characters, phrases,
                                  {"jia", "yi", "bing"})
        self.assertEqual(fits["new"]["overlap_words"], 2)
        self.assertAlmostEqual(fits["new"]["slope"], 2.0)
        self.assertEqual(rows, [
            base[1],
            ("丙甲", "bing jia", "0.09", "new+fallback"),
            ("乙丙", "yi bing", "0.045", "new+phrase"),
            ("乙丙", "yi jia", "0.045", "new+phrase"),
            base[0],
        ])

    def test_project_annotations_and_transcript_text_deduplication(self):
        sentences, counts = project_examples(["又被【气哭】了。\n", "\n", "别【气哭】了！"])
        self.assertEqual(sentences, ["又被气哭了。", "别气哭了！"])
        self.assertEqual(counts, {"气哭": 2})
        self.assertEqual(list(aishell_utterances(["a 车 站", "b 车站", "\n", "c 车 厢"])),
                         ["车站", "车厢"])
        with self.assertRaises(ValueError):
            project_examples(["这是【A123】。"])

    def test_wikinews_uses_attributable_body_and_discards_external_material(self):
        xml = """<mediawiki xmlns="urn:test">
          <page><title>第一篇</title><ns>0</ns><revision><id>42</id><text>
          {{Publish}} {{date|2020年|{{内部模板}}}}
          [[File:图片.jpg|缩图|标题]] [[高鐵|鐵路]]經過-{zh-hans:旧城; zh-hant:舊城}-。
          “引文内容”&lt;ref&gt;来源内容&lt;/ref&gt;
          ==資料來源==
          来源条目
          </text></revision></page>
          <page><title>重定向</title><ns>0</ns><redirect/><revision><id>43</id>
          <text>{{Publish}}重定向</text></revision></page>
          <page><title>转载</title><ns>0</ns><revision><id>44</id>
          <text>{{Publish}}{{VOA}}第三方文字</text></revision></page>
          <page><title>草稿</title><ns>0</ns><revision><id>45</id>
          <text>未发布内容</text></revision></page>
          </mediawiki>""".encode("utf-8")
        conversion = simplify_characters(["鐵\t铁\n", "經\t经\n", "過\t过\n", "乾\t干 乾\n"])
        articles = list(wikinews_articles(BytesIO(xml), conversion))
        self.assertEqual([(rid, title) for rid, title, _ in articles], [("42", "第一篇")])
        body = articles[0][2]
        self.assertIn("铁路经过旧城", body)
        for discarded in ("标题", "引文", "来源内容", "来源条目", "内部模板"):
            self.assertNotIn(discarded, body)
        self.assertEqual("乾".translate(conversion), "乾")

    def test_bigrams_respect_punctuation_and_exclude_unreadable_words(self):
        vocab = {"气", "哭", "气哭", "了", "想"}
        counts = Counter()
        split = {"想气哭": ["想", "气哭"], "哭了": ["哭", "了"],
                 "想噫哭": ["想", "噫", "哭"]}
        from tools.data.zh_modern import WordModelCounts

        word_model = WordModelCounts()
        tally_bigrams(counts, "想气哭。哭了！想噫哭", split.__getitem__, vocab, word_model)
        self.assertEqual(counts, {("想", "气哭"): 1, ("气", "哭"): 1, ("哭", "了"): 1})
        self.assertEqual(word_model.bigrams, {("想", "气哭"): 1, ("哭", "了"): 1})
        self.assertEqual(word_model.unigrams, {"想": 2, "气哭": 1, "哭": 2, "了": 1})
        self.assertIn(("想", "气哭", 1), list(word_model.rows()))

    @unittest.skipUnless(find_spec("jieba"), "install tools/requirements.txt for jieba integration")
    def test_jieba_uses_merged_words(self):
        weights = {"气哭": 0.0001, "气": 0.0002, "哭": 0.0003, "了": 0.01}
        tokenizer = make_tokenizer(weights)
        counts = Counter()
        tally_bigrams(counts, "气哭了", lambda run: tokenizer.cut(run, HMM=False), weights)
        self.assertEqual(counts, {("气哭", "了"): 1, ("气", "哭"): 1})

    def test_evaluation_samples_and_bigram_score(self):
        groups = [sample.split() for sample in MODERN_WORDS.values()]
        self.assertEqual([len(group) for group in groups], [25] * 4)
        self.assertEqual(len(set().union(*groups)), 100)
        self.assertEqual(len({word for word, _ in PAIR_PROBES}), len(PAIR_PROBES))
        letters = {"qi": {"其": 0.06, "气": 0.01}, "ku": {"哭": 0.002}}
        self.assertEqual(best_pair("qi ku", letters, {}), "其哭")
        self.assertEqual(best_pair("qi ku", letters, {("气", "哭"): 6}), "气哭")


if __name__ == "__main__":
    unittest.main()
