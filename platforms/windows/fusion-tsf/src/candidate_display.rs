use fusion_core::Language;
pub use fusion_session::composition_reading;
pub use fusion_session::{DisplayNote as Note, candidate_display_note as candidate_note};

pub fn forced_label(language: Option<Language>) -> &'static str {
    match language {
        Some(Language::Chinese) => "只看中文",
        Some(Language::Japanese) => "只看日语",
        Some(Language::English) => "只看英文",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_core::{Candidate, CandidateSource, Engine, InputMode, Settings};

    fn candidate(
        text: &str,
        language: Language,
        reading: &str,
        source: CandidateSource,
        annotation: Option<&str>,
    ) -> Candidate {
        Candidate {
            text: text.into(),
            language,
            reading: reading.into(),
            source,
            annotation: annotation.map(str::to_owned),
            score: 0.0,
            covered_keys: 0,
            alternate_origins: Vec::new(),
        }
    }

    #[test]
    fn japanese_words_containing_kanji_get_full_kana_notes() {
        use CandidateSource::Dictionary;
        use Language::*;
        for (text, reading) in [
            ("栄和", "えいわ"),
            ("中野", "なかの"),
            ("津波", "つなみ"),
            ("人々", "ひとびと"),
            ("食べる", "たべる"),
            ("高い", "たかい"),
            ("消しゴム", "けしごむ"),
            ("骨ｺﾂ", "ほねこつ"),
            ("中野2", "なかの"),
        ] {
            assert_eq!(
                candidate_note(&candidate(text, Japanese, reading, Dictionary, None)),
                Some(Note::Kana(reading))
            );
        }
        for (text, language, reading, source, annotation) in [
            ("なかの", Japanese, "なかの", Dictionary, None),
            (
                "コンピューター",
                Japanese,
                "こんぴゅうたあ",
                Dictionary,
                None,
            ),
            ("中野", Japanese, "", Dictionary, None),
            ("融合", Chinese, "rong he", Dictionary, Some("模糊音")),
            ("computer", English, "computer", Dictionary, None),
            ("rshe", Other, "rshe", CandidateSource::RawInput, None),
            (
                "convenience",
                English,
                "convenience",
                CandidateSource::LoanwordByOriginal,
                Some("convenience"),
            ),
            (
                "Convenience",
                Other,
                "convenience",
                CandidateSource::Loanword,
                Some("convenience"),
            ),
        ] {
            assert_eq!(
                candidate_note(&candidate(text, language, reading, source, annotation)),
                None
            );
        }
    }

    #[test]
    fn loanwords_show_the_engine_annotation_verbatim() {
        for (text, language, source, note) in [
            (
                "アルバイト",
                Language::Japanese,
                CandidateSource::Loanword,
                "〔德〕Arbeit",
            ),
            (
                "Arbeit",
                Language::Other,
                CandidateSource::Loanword,
                "〔德〕Arbeit",
            ),
            (
                "コンピューター",
                Language::Japanese,
                CandidateSource::LoanwordByOriginal,
                "computer",
            ),
            (
                "消しゴム",
                Language::Japanese,
                CandidateSource::Dictionary,
                "〔蘭〕gom",
            ),
        ] {
            assert_eq!(
                candidate_note(&candidate(text, language, "あるばいと", source, Some(note))),
                Some(Note::Loanword(note))
            );
        }
    }

    #[test]
    fn header_decodes_pinyin_but_preserves_romaji_and_partial_keys() {
        let quanpin = Engine::new(Settings::default());
        let xiaohe = Engine::new(Settings {
            input_mode: InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            ..Settings::default()
        });
        assert_eq!(
            composition_reading(&quanpin, "ronghe", Some(Language::Chinese), None),
            "rong he"
        );
        assert_eq!(
            composition_reading(&quanpin, "xi'an", Some(Language::Chinese), None),
            "xi an"
        );
        assert_eq!(
            composition_reading(&xiaohe, "rshe", Some(Language::Chinese), None),
            "rong he"
        );
        assert_eq!(
            composition_reading(&xiaohe, "rsh", Some(Language::Chinese), None),
            "rong h"
        );
        assert_eq!(
            composition_reading(&xiaohe, "Nakano", Some(Language::Japanese), None),
            "Nakano"
        );
        assert_eq!(
            composition_reading(&quanpin, "computer", Some(Language::English), None),
            "computer"
        );
        assert_eq!(forced_label(None), "");
        assert_eq!(forced_label(Some(Language::Japanese)), "只看日语");
    }

    #[test]
    fn header_uses_the_leading_words_pinyin_when_all_syllables_were_typed() {
        let quanpin = Engine::new(Settings::default());
        let mut xian = candidate(
            "西安",
            Language::Chinese,
            "xi an",
            CandidateSource::Dictionary,
            None,
        );
        xian.covered_keys = 4;
        assert_eq!(
            composition_reading(&quanpin, "xian", None, Some(&xian)),
            "xi an"
        );
        assert_eq!(composition_reading(&quanpin, "xi", None, Some(&xian)), "xi");
    }
}
