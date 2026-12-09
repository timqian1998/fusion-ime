import unittest

from tools.eval.encoding import SCHEMES, pinyin_codes

from tools.data.famous_people import (
    FALLBACK_SOURCE, PEOPLE, SOURCE, chinese_rows, declaration, english_keys, japanese_fallback_rows,
    japanese_rows, mandarin, stage_chinese, stage_japanese,
)
from tools.data.fetch_famous_people import batch_queries, reading_queries
from tools.data.ja_name_readings import component_index, matched_readings
from tools.data.storage import read_tsv
from tools.data.verify_common_words import common_readings, probe_rows
from tools.data.verify_famous_people import CASES, HOLDOUT, case_rows


def binding(count=7, qid="Q123", **fields):
    return {"count": {"value": str(count)}, "person": {"value": f"http://www.wikidata.org/entity/{qid}"},
            **{key: {"value": value} for key, value in fields.items()}}


class FamousPeopleTest(unittest.TestCase):
    def test_snapshot_and_schemes(self):
        cases = {(lang, name) for lang, _, name, _ in read_tsv(CASES)}
        holdout = {(lang, name) for lang, _, name, _ in read_tsv(HOLDOUT)}
        self.assertEqual(len(cases), 347)
        self.assertEqual(len(holdout), 152)
        self.assertFalse(cases & holdout)
        snapshot = list(read_tsv(PEOPLE))
        self.assertEqual(len({tuple(row[:3]) for row in snapshot}), len(snapshot))
        thresholds = declaration()["thresholds"]
        for language, _, _, sitelinks, qid, _ in snapshot:
            self.assertGreaterEqual(int(sitelinks), thresholds[language])
            self.assertRegex(qid, r"^Q[1-9][0-9]*$")
        self.assertTrue({(row[0], row[1]) for row in snapshot} - (cases | holdout))
        for scheme in SCHEMES:
            probes = {row[4]: row[3] for row in case_rows(scheme)}
            self.assertEqual(probes["大谷翔平"], "ootanishouhei")
            self.assertEqual(probes["Taylor Swift"], "taylorswift")
            self.assertEqual(probes["王一博"], {"quanpin": "wangyibo",
                                                 "xiaohe": "whyibo", "weiruan": "whyibo"}[scheme])
            self.assertEqual(len(list(case_rows(scheme, HOLDOUT))), len(holdout))

    def test_surnames_and_middle_dot(self):
        chars = {"雄": ("xiong",), "信": ("xin",), "恭": ("gong",),
                 "勒": ("le", "lei"), "泰": ("tai",)}
        self.assertEqual(mandarin("单雄信", chars, {})[0], ("shan", "xiong", "xin"))
        self.assertEqual(mandarin("尉迟恭", chars, {})[0], ("yu", "chi", "gong"))
        self.assertEqual(mandarin("泰·勒", chars, {}),
                         (("tai", "le"), "kMandarin+polyphone-default"))
        self.assertEqual(mandarin("泰勒", chars, {"泰勒": {("tai", "lei")}}),
                         (("tai", "lei"), "phrase-pinyin-data"))
        self.assertEqual(english_keys("Beyoncé"), "beyonce")

    def test_language_priority_and_traditional_fallback(self):
        rows = [binding(label="關新"), binding(label="關善", qid="Q124"), binding(label="官善", qid="Q124")]
        for row, tag in zip(rows, ("zh", "zh", "zh-hans"), strict=True):
            row["label"]["xml:lang"] = tag
        chars = {"关": ("guan",), "官": ("guan",), "新": ("xin",), "善": ("shan",)}
        names = list(chinese_rows(rows, [], chars, {}, str.maketrans("關", "关")))
        self.assertEqual([row[1] for row in names], ["关新", "官善"])

    def test_component_reading_requires_name_alignment_and_unambiguous_kana(self):
        proper = binding(label="青木茂", family="青木", given="茂", familyKana="アオキ", givenKana="シゲル")
        mistaken = binding(label="青木正", family="青木", given="茂", familyKana="アオキ", givenKana="シゲル")
        direct = binding(label="青木茂", kana="あおきしげる")
        self.assertEqual(list(japanese_rows([], [proper, mistaken])),
                         [("ja", "青木茂", "あおきしげる", 7, "Q123", "P734/P735:P1814")])
        self.assertEqual(list(japanese_rows([direct], [proper]))[0][-1], "P1814")
        self.assertEqual(list(japanese_rows([direct, binding(label="青木茂", kana="あおきしげ")], [])), [])

    def test_snapshot_queries_apply_human_and_sitelink_rules(self):
        queries = list(batch_queries(declaration()))
        self.assertEqual(len({batch for batch, _ in queries}), len(queries))
        for _, query in queries:
            self.assertIn("wdt:P31 wd:Q5", query)
            self.assertIn("wikibase:sitelinks ?count", query)
            self.assertNotIn("$interval", query)

    def test_recovered_name_checks_hepburn_variants_and_component_roles(self):
        components = component_index([
            ("大谷", "おおたに", "名詞,固有名詞,人名,姓"),
            ("大谷", "おおや", "名詞,固有名詞,人名,姓"),
            ("大谷", "おうたに", "名詞,固有名詞,地名,一般"),
            ("翔平", "しょうへい", "名詞,固有名詞,人名,名"),
            ("翔平", "しょおへい", "名詞,固有名詞,人名,姓"),
        ], [("given", "翔平", "ショウヘイ", "")])
        for roman in ("Shohei Ohtani", "OO-TANI SHŌHEI", "Shōhei Ōtani", "Outani Shouhei"):
            self.assertEqual(matched_readings("大谷 翔平", [roman], components),
                             {"おおたにしょうへい": {"P1814", "SudachiDict"}})
        self.assertFalse(matched_readings("大谷翔兵", ["Shohei Ohtani"], components))
        self.assertFalse(matched_readings("大谷翔平", ["Shohei Otaki"], components))

    def test_recovered_name_skips_ambiguous_matches(self):
        components = component_index([], [
            ("family", "大谷", "おおたに", ""),
            ("family", "大谷", "おうたに", ""),
            ("given", "翔平", "しょうへい", ""),
        ])
        labels = [binding(label="大谷翔平")]
        results = japanese_fallback_rows(labels, [], [], [binding(label="Shohei Ohtani")],
                                         [], components, set())
        self.assertEqual(list(results), [])

    def test_recovered_native_name_has_separate_evidence_from_stage_name(self):
        parts = component_index([], [
            ("family", "北野", "", "Kitano"),
            ("given", "武", "たけし", ""),
            ("given", "武", "いさむ", ""),
            ("given", "武", "", "Tākeshi"),
        ])
        labels = [binding(label="ビートたけし")]
        native = [binding(label="北野 武")]
        wrong = binding(label="別名", roman="Isamu Kitano")
        correct = binding(label="北野武", roman="Takeshi Kitano")
        excluded = {("Q123", "ビートたけし")}
        self.assertEqual(list(japanese_fallback_rows(labels, native, [wrong], [], [], parts, excluded)), [])
        self.assertEqual(list(japanese_fallback_rows(labels, native, [wrong, correct], [], [], parts, excluded)),
                         [("ja", "北野武", "きたのたけし", 7, "Q123", FALLBACK_SOURCE + "P1814+P2125")])

    def test_fallback_query_groups_can_be_fetched_independently(self):
        queries = dict(reading_queries(declaration(), ["ja-fallback-label", "ja-fallback-native"]))
        self.assertEqual(set(queries), {"ja-fallback-label", "ja-fallback-native"})
        for query in queries.values():
            self.assertIn("wdt:P31 wd:Q5", query)
            self.assertIn("?count >= 5", query)

    def test_chinese_homophones_keep_ordinary_weights(self):
        base = [("素食", "su shi", "0.000010", "base")]
        people = [("zh", "苏轼", "su shi", "50", "Q1", "kMandarin")]
        rows = stage_chinese(base, people)
        self.assertEqual(rows[0], base[0])
        self.assertEqual(rows[1][-1], SOURCE)
        self.assertLess(float(rows[1][2]), float(base[0][2]))
        self.assertEqual(stage_chinese(rows, people), rows)

    def test_chinese_names_share_one_row_and_capped_weights_keep_popularity_order(self):
        base = [
            ("素食", "su shi", "0.000010", "base"),
            ("苏轼", "su shi", "0.000003", "base"),
            ("陶渊明", "tao yuan ming", "0.000001", "base"),
        ]
        names = [
            ("zh", "苏轼", "su shi", "42", "Q1", "kMandarin"),
            ("zh", "苏识", "su shi", "10", "Q2", "kMandarin"),
            ("zh", "苏石", "su shi", "60", "Q3", "kMandarin"),
            ("zh", "陶渊明", "tao yuan ming", "57", "Q4", "kMandarin"),
            ("zh", "苏时", "su shi", "220", "Q5", "kMandarin"),
            ("zh", "苏示", "su shi", "240", "Q6", "kMandarin"),
        ]
        rows = stage_chinese([*base, ("苏轼", "su shi", "0.000008", SOURCE)], names)
        self.assertEqual(len(rows), 7)
        self.assertEqual(rows[1], ("苏轼", "su shi", "0.000003", f"base+{SOURCE}"))
        self.assertEqual(rows[2], ("陶渊明", "tao yuan ming", "0.000001", f"base+{SOURCE}"))
        weights = [float(row[2]) for row in rows[3:]]
        self.assertEqual(weights, sorted(set(weights)))
        self.assertLessEqual(weights[-1], float(base[0][2]) * 0.8)
        self.assertEqual(stage_chinese(rows, names), rows)
        uncapped = stage_chinese([], names[-2:])
        self.assertLess(float(uncapped[0][2]), float(uncapped[1][2]))

    def test_common_word_probes_choose_readings_before_encoding_schemes(self):
        codes = pinyin_codes()
        rows = [
            ("离", "li", "90", "base"),
            ("例句", "li ju", "10", "base"),
            ("李明", "li ming", "8", "base"),
            ("啊啊", "unknown a", "95", "base"),
            ("黎明", "li ming", "9", "base"),
            ("离家", "li jia", "7", "base"),
        ]
        readings = list(common_readings(rows, codes, count=2))
        self.assertEqual(readings, [("例句", ("li", "ju")), ("黎明", ("li", "ming"))])
        self.assertEqual([list(probe_rows(readings, scheme, codes))[1][3] for scheme in SCHEMES],
                         ["liming", "limk", "lim;"])

    def test_japanese_frequency_rows_match_lexicon(self):
        lexicon = []
        frequency = []
        people = [("ja", "大谷翔平", "おおたにしょうへい", "43", "Q4391858", "P1814")]
        stage_japanese(lexicon, frequency, people)
        stage_japanese(lexicon, frequency, people)
        self.assertEqual(len(lexicon), 1)
        self.assertEqual(len(frequency), 1)
        self.assertEqual(lexicon[0], tuple(frequency[0][i] for i in (0, 1, 6, 7, 8, 2, 9)))
