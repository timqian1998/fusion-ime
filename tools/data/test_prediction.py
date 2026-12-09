import unittest
from types import SimpleNamespace

from tools.data.prediction import english, is_holdout, japanese, pairs, rows


class PredictionDataTests(unittest.TestCase):
    def test_english_boundaries_names_digits_and_contractions(self):
        text = "Thank you! Tom said don’t worry 123 again. I can trust Mary now."
        self.assertEqual(list(pairs(english(text))), [
            ("thank", "you"), ("said", "don't"), ("don't", "worry"),
            ("i", "can"), ("can", "trust"),
        ])
        self.assertEqual(list(pairs(english("go-home go_1 home no, thanks"))), [("home", "no")])
        self.assertEqual(list(pairs(english("Tom’s reply: 'thank you' aloud."))), [("thank", "you")])
        self.assertEqual(list(pairs(english("Don't worry. A friend said 'You're welcome.'"))),
                         [("don't", "worry"), ("a", "friend"), ("friend", "said"), ("you're", "welcome")])

    def test_japanese_preserves_surface_and_joins_polite_form(self):
        def token(surface, pos=("名詞", "普通名詞", "*"), oov=False):
            return SimpleNamespace(surface=lambda: surface, part_of_speech=lambda: pos,
                                   is_oov=lambda: oov)
        tokens = [token("ありがとう"), token("ござい"), token("ます"), token("。", ("補助記号", "*", "*")),
                  token("太郎", ("名詞", "固有名詞", "人名")), token("は"), token("３", ("名詞", "数詞", "*")),
                  token("いい"), token("おＸＸ", oov=True), token("天気"), token("です")]
        surfaces = {item.surface() for item in tokens} - {"おＸＸ"}
        self.assertEqual(list(pairs(japanese(tokens, surfaces))),
                         [("ありがとう", "ございます"), ("天気", "です")])

    def test_split_is_stable_and_rare_pairs_are_dropped(self):
        self.assertEqual(
            [is_holdout(f"Ｄｏｎ’ｔ  worry {i}") for i in range(100)],
            [is_holdout(f"don't worry {i}") for i in range(100)],
        )
        self.assertIn(True, [is_holdout(str(i)) for i in range(100)])
        self.assertEqual(list(rows({("a", "b"): 2, ("a", "c"): 3}, 3)), [("a", "c", 3)])
