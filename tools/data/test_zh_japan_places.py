import json
import shutil
import unittest
from unittest.mock import patch
from uuid import uuid4

from tools.eval.encoding import pinyin_codes, pinyin_keys

from tools.data.storage import cache_home, read_tsv
from tools.data.verify_zh_japan_places import REQUIRED, sample_places
from tools.data.zh_internet import LEXICON_HEADER, weighted_additions
from tools.data.zh_japan_places import (AUTHORED, BIGRAM, LEXICON, LEXICON_NEXT, PLACES,
                                        SUDACHI_SOURCE, VERIFICATION, baseline, read_places,
                                        simplify, stage)


class JapanPlacesTests(unittest.TestCase):
    def test_opencc_goes_through_the_shared_traditional_form(self):
        convert = simplify([("澀", "渋"), ("齋", "斎"), ("葉", "叶")],
                           [("澀", "涩"), ("齋", "斋"), ("橋", "桥"), ("葉", "叶")])
        self.assertEqual(convert("渋谷"), "涩谷")
        self.assertEqual(convert("心斎橋"), "心斋桥")
        self.assertEqual(convert("秋葉原"), "秋叶原")

    def test_wordlist_and_sample(self):
        places = list(read_places(PLACES))
        self.assertGreaterEqual(len({row[1:3] for row in places}), 1000)
        self.assertEqual({row[5] for row in places}, {AUTHORED, SUDACHI_SOURCE})
        self.assertEqual(sum(row[3] == "区" for row in places), 23)
        self.assertEqual(sum(row[3] == "政令市" for row in places), 20)
        self.assertGreater(sum(int(row[6]) > 0 and row[5] == SUDACHI_SOURCE for row in places), 0)
        sample = sample_places(places)
        self.assertEqual(len({row[1] for row in sample}), 100)
        self.assertEqual([row[1] for row in sample[:len(REQUIRED)]], list(REQUIRED))
        by_japanese = {row[0]: row[1:3] for row in places}
        self.assertEqual(by_japanese["新宿"], ("新宿", "xin su"))
        self.assertEqual(by_japanese["池袋"], ("池袋", "chi dai"))
        self.assertEqual(by_japanese["金閣寺"], ("金阁寺", "jin ge si"))
        self.assertEqual(by_japanese["心斎橋"], ("心斋桥", "xin zhai qiao"))
        self.assertEqual(by_japanese["嵐山"], ("岚山", "lan shan"))
        self.assertEqual(by_japanese["三重県"], ("三重县", "san chong xian"))
        self.assertEqual(by_japanese["渋谷"], ("涩谷", "se gu"))
        reading = by_japanese["秋葉原"][1].split()
        codes = pinyin_codes()
        self.assertEqual(pinyin_keys(reading, "quanpin", codes), "qiuyeyuan")
        self.assertEqual(pinyin_keys(reading, "xiaohe", codes), "qqyeyr")

    def test_homophone_with_bigram_bonus_and_duplicate(self):
        base = [("信诉", "xin su", "5e-6", "aosp-pinyinime")]
        rows = [("信诉", "xin su", 6e-6, AUTHORED),
                ("新宿", "xin su", 5e-6, AUTHORED),
                ("新宿", "xin su", 4e-6, SUDACHI_SOURCE)]
        got = list(weighted_additions(base, rows, {("新", "宿"): 5}))
        self.assertEqual(len(got), 1)
        self.assertEqual(got[0][:2], ("新宿", "xin su"))
        self.assertLess(float(got[0][2]) * 6, 5e-6)

    def test_stage_keeps_unpromoted_t05g_and_leaves_live_files_intact(self):
        cache = cache_home().resolve()
        home = (cache / f"t05h-test-{uuid4().hex}").resolve()
        self.assertEqual(home.parent, cache)
        home.mkdir(parents=True)
        self.addCleanup(shutil.rmtree, home)
        build = home / "build"
        build.mkdir()
        live = build / LEXICON
        live.write_text("original", encoding="utf-8")
        (build / BIGRAM).write_text("previous\tnext\tcount\n", encoding="utf-8")
        previous = home / "t05g-verification" / LEXICON_NEXT
        previous.parent.mkdir()
        source = "fusion-ime-zh-internet-words"
        previous.write_text("\t".join(LEXICON_HEADER) + f"\n破防\tpo fang\t1e-5\t{source}\n",
                            encoding="utf-8")
        previous.with_suffix(".meta.json").write_text(json.dumps({
            "source_ids": [source], "license": {source: "project"}, "bundle_ok": True,
            "entry_count": 1, "t05g": {"new_rows": 1},
        }), encoding="utf-8")
        self.assertEqual(baseline(home)[0], previous)
        with patch("builtins.print"):
            result = stage(home)
        self.assertEqual(result, home / VERIFICATION / LEXICON_NEXT)
        self.assertEqual(next(read_tsv(result)), ["破防", "po fang", "1e-5", source])
        self.assertEqual(live.read_text("utf-8"), "original")
        meta = json.loads(result.with_suffix(".meta.json").read_text("utf-8"))
        self.assertEqual(meta["t05h"]["baseline"], f"t05g-verification/{LEXICON_NEXT}")
        self.assertEqual(meta["t05g"]["new_rows"], 1)


if __name__ == "__main__":
    unittest.main()
