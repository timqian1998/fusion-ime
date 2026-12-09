use crate::{
    dictionary::{Dictionary, JaWord},
    romaji::Reading,
};

#[derive(Clone, Copy)]
enum Connection {
    PlainPast,
    PlainTe,
    Voiced,
    Continuative,
    Negative,
    GodanPassive,
    IchidanPassive,
    GodanCausative,
    IchidanCausative,
    VolitionalYou,
    VolitionalU,
    Conditional,
    AdjectiveContinuative,
}

#[derive(Clone, Copy)]
pub(in crate::candidates) struct Suffix {
    pub text: &'static str,
    first_word: &'static str,
    connection: Connection,
}

use Connection::*;

// The build-time spelling flags share the conjugation-form field.
const VARIANT_FORM_SUFFIX: &str = "+variant";
const KANA_ALTERNATE_SUFFIX: &str = "+kana-alternate";

// The first token is the key used by the optional T18 surface bigram.
const SUFFIXES: &[(&str, &str, Connection)] = &[
    ("た", "た", PlainPast),
    ("たら", "たら", PlainPast),
    ("たり", "たり", PlainPast),
    ("て", "て", PlainTe),
    ("だ", "だ", Voiced),
    ("だら", "だら", Voiced),
    ("だり", "だり", Voiced),
    ("で", "で", Voiced),
    ("ます", "ます", Continuative),
    ("ました", "まし", Continuative),
    ("ません", "ませ", Continuative),
    ("ませんでした", "ませ", Continuative),
    ("たい", "たい", Continuative),
    ("たかった", "たかっ", Continuative),
    ("なさい", "なさい", Continuative),
    ("ながら", "ながら", Continuative),
    ("ない", "ない", Negative),
    ("なかった", "なかっ", Negative),
    ("なくて", "なく", Negative),
    ("れる", "れる", GodanPassive),
    ("られる", "られる", IchidanPassive),
    ("せる", "せる", GodanCausative),
    ("させる", "させる", IchidanCausative),
    ("よう", "よう", VolitionalYou),
    ("う", "う", VolitionalU),
    ("ば", "ば", Conditional),
    ("なる", "なる", AdjectiveContinuative),
    ("ている", "て", PlainTe),
    ("てる", "てる", PlainTe),
    ("ていた", "て", PlainTe),
    ("てた", "て", PlainTe),
    ("てしまう", "て", PlainTe),
    ("ちゃう", "ちゃう", PlainTe),
    ("でいる", "で", Voiced),
    ("でる", "でる", Voiced),
    ("でいた", "で", Voiced),
    ("でた", "で", Voiced),
    ("でしまう", "で", Voiced),
    ("じゃう", "じゃう", Voiced),
];

// Romaji aliases such as cha/tya and shi/si share these endings.
pub(super) fn possible_end(keys: &str) -> bool {
    let [.., before, last] = keys.as_bytes() else {
        return false;
    };
    match last.to_ascii_lowercase() {
        b'a' => matches!(before.to_ascii_lowercase(), b't' | b'd' | b'b' | b'r'),
        b'e' => matches!(before.to_ascii_lowercase(), b't' | b'd'),
        b'i' => matches!(before.to_ascii_lowercase(), b'a' | b'r'),
        b'u' => matches!(before.to_ascii_lowercase(), b'a' | b'o' | b'r' | b's'),
        b'n' | b'\'' => ["sen", "senn", "sen'"].iter().any(|suffix| {
            keys.get(keys.len().saturating_sub(suffix.len())..)
                .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix))
        }),
        _ => false,
    }
}

pub(in crate::candidates) fn splits(kana: &str) -> impl Iterator<Item = (&str, Suffix)> {
    SUFFIXES
        .iter()
        .filter_map(move |&(text, first_word, connection)| {
            kana.strip_suffix(text).map(|stem| {
                (
                    stem,
                    Suffix {
                        text,
                        first_word,
                        connection,
                    },
                )
            })
        })
}

impl Suffix {
    pub(in crate::candidates) fn strict_romaji(self, reading: &Reading) -> bool {
        // Romaji also accepts an unescaped final n as the ん preview in ません.
        reading.cost == 0 || self.text == "ません" && reading.incomplete.is_some()
    }

    pub(super) fn accepts(self, word: &JaWord<'_>) -> bool {
        let kind = word.conjugation_type;
        let form = word
            .conjugation_form
            .strip_suffix(VARIANT_FORM_SUFFIX)
            .or_else(|| word.conjugation_form.strip_suffix(KANA_ALTERNATE_SUFFIX))
            .unwrap_or(word.conjugation_form);
        if word.pos.starts_with("形容詞,") && kind == "形容詞" {
            return match form {
                "連用形-促音便" => matches!(self.text, "た" | "たら" | "たり"),
                "連用形-一般" => matches!(self.text, "て" | "ない" | "なる"),
                "仮定形-一般" => matches!(self.connection, Conditional),
                _ => false,
            };
        }
        let godan = kind.starts_with("五段-");
        let ichidan = kind.starts_with("上一段-") || kind.starts_with("下一段-");
        let kuru = kind == "カ行変格";
        let suru = kind == "サ行変格";
        if !word.pos.starts_with("動詞,") || !(godan || ichidan || kuru || suru) {
            return false;
        }
        // A godan entry can omit okurigana even with the ordinary continuative tag.
        if godan
            && !word
                .surface
                .chars()
                .next_back()
                .is_some_and(crate::ranking::is_kana)
        {
            return false;
        }
        let continuative = form == "連用形-一般";
        let irrealis = form == "未然形-一般";
        match self.connection {
            PlainPast | PlainTe => {
                continuative && (!godan || kind == "五段-サ行")
                    || godan && matches!(form, "連用形-促音便" | "連用形-ウ音便")
                    || godan && kind != "五段-ガ行" && form == "連用形-イ音便"
            }
            Voiced => {
                godan && (form == "連用形-撥音便" || kind == "五段-ガ行" && form == "連用形-イ音便")
            }
            Continuative => continuative,
            Negative => irrealis,
            VolitionalYou => irrealis && !godan,
            GodanPassive | GodanCausative => godan && irrealis || suru && form == "未然形-サ",
            IchidanPassive | IchidanCausative => (ichidan || kuru) && irrealis,
            VolitionalU => {
                form == "意志推量形"
                    && word
                        .reading
                        .ends_with(['こ', 'ご', 'そ', 'と', 'の', 'ぼ', 'も', 'よ', 'ろ', 'お'])
            }
            Conditional => form == "仮定形-一般",
            AdjectiveContinuative => false,
        }
    }

    pub(super) fn rank_cost(
        self,
        word: &JaWord<'_>,
        bigrams: Option<Dictionary<'_>>,
    ) -> Option<i32> {
        let variant = word.conjugation_form.ends_with(VARIANT_FORM_SUFFIX);
        let mut attested_stem = false;
        let count = bigrams
            .and_then(|dict| dict.bigram_followers(word.surface).ok())
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .find_map(|(next, count, _)| {
                if next == self.first_word {
                    return Some(count);
                }
                if variant && !attested_stem {
                    attested_stem = SUFFIXES.iter().any(|&(text, first_word, connection)| {
                        first_word == next
                            && Self {
                                text,
                                first_word,
                                connection,
                            }
                            .accepts(word)
                    });
                }
                None
            })
            .unwrap_or(0);
        // A compatible continuation attests the written stem, including
        // established alternatives such as 見つけ and 聴い.
        if count == 0 && variant && !attested_stem {
            return None;
        }
        if count == 0 && word.rank_cost >= 0 {
            // Sudachi lists unobserved phonetic variants such as ツカれ.
            // Require corpus support for this spelling before extending it.
            return (!word
                .surface
                .chars()
                .any(|ch| matches!(ch, 'ァ'..='ヺ' | 'ヽ'..='ヿ' | 'ｦ'..='ﾝ')))
            .then_some(word.rank_cost);
        }
        // rank_cost represents 1024 units per corpus occurrence.
        let occurrences = i32::try_from(count).unwrap_or(i32::MAX).saturating_add(1);
        Some(
            word.rank_cost
                .min(0)
                .saturating_sub(1024_i32.saturating_mul(occurrences)),
        )
    }
}

pub(super) fn is_compound_kana_alternate(word: &JaWord<'_>) -> bool {
    word.conjugation_form.ends_with(KANA_ALTERNATE_SUFFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variant_stem_frequency_does_not_authorize_a_new_combination() {
        let (_, past) = splits("たかかった").next().unwrap();
        let mut stem = JaWord {
            surface: "高価かっ",
            reading: "たかかっ",
            pos: "形容詞,一般",
            conjugation_type: "形容詞",
            conjugation_form: "連用形-促音便+variant",
            lemma: "高価い",
            cost: 9705,
            rank_cost: -1024,
        };
        assert!(past.accepts(&stem));
        assert_eq!(past.rank_cost(&stem, None), None);

        stem.surface = "高かっ";
        stem.lemma = "高い";
        stem.conjugation_form = "連用形-促音便";
        assert!(past.accepts(&stem));
        assert_eq!(past.rank_cost(&stem, None), Some(-2048));
    }

    #[test]
    fn katakana_stem_needs_corpus_support_for_its_spelling() {
        let (_, past) = splits("つかれた").next().unwrap();
        let mut stem = JaWord {
            surface: "ツカれ",
            reading: "つかれ",
            pos: "動詞,一般",
            conjugation_type: "下一段-ラ行",
            conjugation_form: "連用形-一般",
            lemma: "ツカれる",
            cost: 7144,
            rank_cost: 39_912,
        };
        assert!(past.accepts(&stem));
        assert_eq!(past.rank_cost(&stem, None), None);
        stem.rank_cost = -1024;
        assert_eq!(past.rank_cost(&stem, None), Some(-2048));

        stem.surface = "疲れ";
        stem.lemma = "疲れる";
        stem.rank_cost = 39_912;
        assert_eq!(past.rank_cost(&stem, None), Some(39_912));
    }

    #[test]
    fn compound_kana_alternate_keeps_the_underlying_connection_and_cost() {
        let (_, past) = splits("かきすすめた").next().unwrap();
        let stem = JaWord {
            surface: "書きすすめ",
            reading: "かきすすめ",
            pos: "動詞,一般",
            conjugation_type: "下一段-マ行",
            conjugation_form: "連用形-一般+kana-alternate",
            lemma: "書きすすめる",
            cost: 8853,
            rank_cost: 41_621,
        };
        assert!(is_compound_kana_alternate(&stem));
        assert!(past.accepts(&stem));
        assert_eq!(past.rank_cost(&stem, None), Some(41_621));
    }
}
