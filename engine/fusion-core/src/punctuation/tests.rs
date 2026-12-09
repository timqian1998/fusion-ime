use super::*;
use crate::{CandidateSource, Engine, Query, ranking::RankingOptions};

use CompositionAction::*;
use Language::*;

#[test]
fn complete_mapping_table() {
    let cases = [
        (',', "，", "，"),
        ('.', "。", "。"),
        ('?', "？", "？"),
        ('!', "！", "！"),
        (':', "：", "："),
        (';', "；", "；"),
        ('\\', "、", "\\"),
        ('(', "（", "（"),
        (')', "）", "）"),
        ('<', "《", "<"),
        ('>', "》", ">"),
        ('[', "【", "「"),
        (']', "】", "」"),
        ('{', "{", "『"),
        ('}', "}", "』"),
        ('"', "“", "“"),
        ('\'', "‘", "‘"),
        ('^', "……", "^"),
        ('_', "——", "_"),
        ('$', "￥", "$"),
        ('~', "～", "〜"),
        ('\u{60}', "·", "\u{60}"),
        ('/', "/", "・"),
        ('-', "-", "ー"),
        ('@', "@", "@"),
        ('#', "#", "#"),
        ('%', "%", "%"),
        ('&', "&", "&"),
        ('*', "*", "*"),
        ('+', "+", "+"),
        ('=', "=", "="),
        ('|', "|", "|"),
    ];
    let settings = Settings::default();
    for (key, zh, ja) in cases {
        let en = key.to_string();
        for (before, language, expected) in [
            ("我", Chinese, zh),
            ("あ", Japanese, ja),
            ("a", English, &en),
        ] {
            let actual = punctuate(
                key,
                Context {
                    before: Some(before),
                    ..Context::default()
                },
                &settings,
                State::default(),
            );
            assert_eq!(
                (actual.language, actual.text.as_str()),
                (language, expected),
                "{key:?}"
            );
        }
    }
}

fn at(before: &str) -> Context<'_> {
    Context {
        before: Some(before),
        ..Context::default()
    }
}

#[test]
fn context_rules_and_reasons() {
    use Reason::*;
    let cases = [
        (Some("ひらがな\t "), None, ',', "，", Japanese, Kana),
        (Some("カナ"), None, '.', "。", Japanese, Kana),
        (Some("ー"), None, '/', "・", Japanese, Kana),
        (Some("ｶﾅ"), None, '-', "ー", Japanese, Kana),
        (
            Some("「"),
            Some(Chinese),
            '[',
            "「",
            Japanese,
            JapanesePunctuation,
        ),
        (
            Some("」"),
            Some(Chinese),
            ',',
            "，",
            Japanese,
            JapanesePunctuation,
        ),
        (
            Some("『"),
            Some(Chinese),
            '[',
            "「",
            Japanese,
            JapanesePunctuation,
        ),
        (
            Some("』"),
            Some(Chinese),
            ',',
            "，",
            Japanese,
            JapanesePunctuation,
        ),
        (
            Some("、"),
            Some(Chinese),
            '[',
            "「",
            Japanese,
            JapanesePunctuation,
        ),
        (
            Some("，"),
            Some(Japanese),
            ',',
            "，",
            Chinese,
            ChinesePunctuation,
        ),
        (
            Some("；"),
            Some(Japanese),
            ':',
            "：",
            Chinese,
            ChinesePunctuation,
        ),
        (
            Some("："),
            Some(Japanese),
            '[',
            "【",
            Chinese,
            ChinesePunctuation,
        ),
        (
            Some("？"),
            Some(Japanese),
            '[',
            "【",
            Chinese,
            ChinesePunctuation,
        ),
        (
            Some("！"),
            Some(Japanese),
            '[',
            "【",
            Chinese,
            ChinesePunctuation,
        ),
        (
            Some("“"),
            Some(Japanese),
            '[',
            "【",
            Chinese,
            ChinesePunctuation,
        ),
        (
            Some("”"),
            Some(Japanese),
            '[',
            "【",
            Chinese,
            ChinesePunctuation,
        ),
        (
            Some("東京"),
            Some(Japanese),
            ',',
            "，",
            Japanese,
            PreviousJapaneseCommit,
        ),
        (Some("東京"), Some(Chinese), ',', "，", Chinese, Han),
        (Some("東京"), Some(English), ',', "，", Chinese, Han),
        (
            Some("の東京"),
            Some(Chinese),
            ',',
            "，",
            Japanese,
            NearbyKana,
        ),
        (
            Some("東京。"),
            Some(Japanese),
            ',',
            "，",
            Japanese,
            PreviousJapaneseCommit,
        ),
        (Some("我们。 。\n"), None, ',', "，", Chinese, Han),
        (Some("です。"), None, ',', "，", Japanese, Kana),
        (Some("café"), Some(Chinese), ',', ",", English, Latin),
        (Some("like, ! "), Some(Chinese), ',', ",", English, Latin),
        (Some("你好,[ "), Some(English), ',', "，", Chinese, Han),
        (Some("です, "), Some(Chinese), ',', "，", Japanese, Kana),
        (Some("Ｚ"), Some(Chinese), '[', "[", English, Latin),
        (Some("共3"), None, '.', ".", English, NumericSeparator),
        (Some("共3"), None, '？', "？", Chinese, Han),
        (Some("共3"), None, ',', ",", English, NumericSeparator),
        (Some("共３"), None, ':', ":", English, NumericSeparator),
        (Some("共1,000"), None, '?', "？", Chinese, Han),
        (Some("時刻は12:30"), None, '!', "！", Japanese, Kana),
        (
            Some("chapter 3.14"),
            Some(Chinese),
            '?',
            "?",
            English,
            Latin,
        ),
        (Some("3"), Some(Japanese), '[', "「", Japanese, LastCommit),
        (Some(""), None, ',', "，", Chinese, DefaultChinese),
        (Some("\t "), Some(English), ',', ",", English, LastCommit),
        (Some("。"), Some(Japanese), '[', "「", Japanese, LastCommit),
        (None, Some(Japanese), ',', "，", Japanese, LastCommit),
        (None, None, ',', "，", Chinese, DefaultChinese),
    ];
    for (before, last_language, key, text, language, reason) in cases {
        let result = punctuate(
            key,
            Context {
                before,
                last_language,
                candidate_language: None,
            },
            &Settings::default(),
            State::default(),
        );
        assert_eq!(
            (result.text.as_str(), result.language, result.reason),
            (text, language, reason),
            "{before:?} {key:?}"
        );
    }
    for (count, expected) in [(20, NearbyKana), (21, Han)] {
        let before = format!("の{}", "𠮷".repeat(count));
        assert_eq!(
            punctuate(',', at(&before), &Settings::default(), State::default()).reason,
            expected
        );
    }
}

#[test]
fn comma_cycles_through_fullwidth_ideographic_and_ascii_forms() {
    let settings = Settings::default();
    let state = State {
        double_quote_open: true,
        automatic_space: true,
        ..State::default()
    };
    let fullwidth = ["，", "、", ",", "，"];
    let halfwidth = [",", "，", "、", ","];
    for (context, key, expected, first_delete) in [
        (at("你好"), ',', fullwidth, 0),
        (
            Context {
                last_language: Some(Japanese),
                ..at("死")
            },
            ',',
            fullwidth,
            0,
        ),
        (at("これは死"), ',', fullwidth, 0),
        (at("これは"), ',', fullwidth, 0),
        (at("です"), '，', fullwidth, 0),
        (
            Context {
                candidate_language: Some(Japanese),
                ..at("hello")
            },
            ',',
            fullwidth,
            0,
        ),
        (at("hello "), ',', halfwidth, 1),
    ] {
        let mut result = punctuate(key, context, &settings, state);
        for (press, expected) in expected.into_iter().enumerate() {
            if press > 0 {
                result = alternate_punctuation(key, context, &settings, state, &result).unwrap();
                assert_eq!(result.reason, Reason::RepeatToggle);
            }
            assert_eq!(result.text, expected, "{context:?} press {press}");
            assert_eq!(
                result.delete_before,
                if press == 0 { first_delete } else { 1 }
            );
            assert!(result.next_state.double_quote_open);
            assert!(!result.next_state.automatic_space);
        }
    }
}

#[test]
fn alternate_punctuation_replaces_only_the_inserted_form() {
    let settings = Settings::default();
    for (before, key, first, second) in [
        ("你好", '\\', "、", "\\"),
        ("です", '.', "。", "."),
        ("hello", '?', "?", "？"),
        ("你好", '^', "……", "^"),
        ("です", '[', "「", "["),
        ("你好", ')', "）", ")"),
        ("你好", '"', "“", "\""),
        ("你好“话", '"', "”", "\""),
        ("你好‘话", '\'', "’", "'"),
    ] {
        let state = State::default();
        let original = punctuate(key, at(before), &settings, state);
        let other = alternate_punctuation(key, at(before), &settings, state, &original).unwrap();
        assert_eq!((&*original.text, &*other.text), (first, second));
        assert_eq!(other.delete_before, first.chars().count());
        let back = alternate_punctuation(key, at(before), &settings, state, &other).unwrap();
        assert_eq!(back.text, first);
        assert_eq!(back.delete_before, second.chars().count());
        assert_eq!(back.next_state, original.next_state);
        assert_eq!(
            alternate_punctuation(key, at(before), &settings, state, &back)
                .unwrap()
                .text,
            second
        );
    }

    for (key, context, closes, still_open) in [
        (
            '"',
            at("“like"),
            "”",
            State {
                double_quote_open: true,
                ..State::default()
            },
        ),
        (
            '\'',
            at("‘like"),
            "’",
            State {
                single_quote_open: true,
                ..State::default()
            },
        ),
    ] {
        let initial = punctuate(key, context, &settings, State::default());
        assert_eq!(initial.next_state, still_open);
        let other =
            alternate_punctuation(key, context, &settings, State::default(), &initial).unwrap();
        assert_eq!(other.text, closes);
        assert_eq!(other.next_state, State::default());
        assert_eq!(
            alternate_punctuation(key, context, &settings, State::default(), &other)
                .unwrap()
                .next_state,
            still_open
        );
    }
}

#[test]
fn alternate_punctuation_keeps_numeric_separators_and_only_changes_distinct_forms() {
    let settings = Settings::default();
    for (before, key) in [
        ("3", '.'),
        ("3.14", ':'),
        ("1,000", ','),
        ("你好", '/'),
        ("like", '@'),
    ] {
        let state = State::default();
        let initial = punctuate(key, at(before), &settings, state);
        assert_eq!(initial.text, key.to_string());
        assert!(alternate_punctuation(key, at(before), &settings, state, &initial).is_none());
    }
    let settings = Settings {
        punctuation_mode: PunctuationMode::AlwaysHalfwidth,
        ..settings
    };
    let initial = punctuate(',', at("你好"), &settings, State::default());
    assert_eq!(initial.text, ",");
    assert!(
        alternate_punctuation(',', at("你好"), &settings, State::default(), &initial).is_none()
    );
}

#[test]
fn quotes_use_the_current_paragraph_or_the_supplied_state() {
    let settings = Settings::default();
    for (key, open, close) in [('"', "“", "”"), ('\'', "‘", "’")] {
        for (before, expected) in [
            (format!("{open}字"), close),
            (format!("{open}字{close}字"), open),
            (format!("{close}{open}{open}字"), close),
            (format!("{open}字\n字"), open),
            (format!("{open}字\r字"), open),
            (format!("{open}{}", "字".repeat(499)), close),
            (format!("{open}{}", "字".repeat(500)), open),
        ] {
            let result = punctuate(key, at(&before), &settings, State::default());
            assert_eq!(result.text, expected);
        }
        let first = punctuate(key, Context::default(), &settings, State::default());
        assert_eq!(first.text, open);
        let second = punctuate(key, Context::default(), &settings, first.next_state);
        assert_eq!(second.text, close);
        let empty = punctuate(key, at(""), &settings, first.next_state);
        assert_eq!(empty.text, open);
    }
    let double = punctuate('"', Context::default(), &settings, State::default());
    let single = punctuate('\'', Context::default(), &settings, double.next_state);
    assert_eq!(single.text, "‘");
    assert!(single.next_state.double_quote_open && single.next_state.single_quote_open);
}

#[test]
fn automatic_space_deletion_depends_on_provenance_and_english_output() {
    for (context, automatic_space, deleted) in [
        (at("hello "), true, 1),
        (at("hello "), false, 0),
        (at("hello"), true, 0),
        (at("hello\t"), true, 0),
        (at("中文 "), true, 0),
        (
            Context {
                last_language: Some(English),
                ..Context::default()
            },
            true,
            1,
        ),
    ] {
        let result = punctuate(
            ',',
            context,
            &Settings::default(),
            State {
                automatic_space,
                ..State::default()
            },
        );
        assert_eq!(result.delete_before, deleted);
        assert!(!result.next_state.automatic_space);
    }
}

#[test]
fn committed_candidate_overrides_context_and_halfwidth_overrides_both() {
    let context = Context {
        candidate_language: Some(Japanese),
        ..at("English 3")
    };
    let settings = Settings::default();
    let result = punctuate(',', context, &settings, State::default());
    assert_eq!(
        (result.text.as_str(), result.reason),
        ("，", Reason::Candidate)
    );
    let settings = Settings {
        punctuation_mode: PunctuationMode::AlwaysHalfwidth,
        ..settings
    };
    for (key, expected) in [('[', "["), ('^', "^"), ('"', "\""), ('？', "?")] {
        let result = punctuate(key, context, &settings, State::default());
        assert_eq!(
            (result.text.as_str(), result.language, result.reason),
            (expected, English, Reason::HalfwidthMode)
        );
        assert_eq!(result.next_state, State::default());
    }
}

#[test]
fn fullwidth_mode_uses_chinese_marks_in_english_context() {
    let settings = Settings {
        punctuation_mode: PunctuationMode::AlwaysFullwidth,
        ..Settings::default()
    };
    for (context, reason) in [
        (at("hello"), Reason::Latin),
        (
            Context {
                candidate_language: Some(English),
                ..at("です")
            },
            Reason::Candidate,
        ),
        (
            Context {
                last_language: Some(English),
                ..Context::default()
            },
            Reason::LastCommit,
        ),
    ] {
        let result = punctuate(',', context, &settings, State::default());
        assert_eq!(
            (result.text.as_str(), result.language, result.reason),
            ("，", Chinese, reason)
        );
    }
}

#[test]
fn fullwidth_mode_preserves_japanese_mappings_and_numeric_separators() {
    let settings = Settings {
        punctuation_mode: PunctuationMode::AlwaysFullwidth,
        ..Settings::default()
    };
    let state = State::default();
    for (key, before, expected) in [
        ('[', "です", "「"),
        ('<', "です", "《"),
        ('@', "hello", "＠"),
        ('!', "3", "！"),
        ('"', "hello", "“"),
        ('"', "“hello", "”"),
    ] {
        let context = at(before);
        let initial = punctuate(key, context, &settings, state);
        assert_eq!(initial.text, expected);
        let alternate = alternate_punctuation(key, context, &settings, state, &initial).unwrap();
        assert_eq!(alternate.text, key.to_string());
        let restored = alternate_punctuation(key, context, &settings, state, &alternate).unwrap();
        assert_eq!(restored.text, expected);
        assert_eq!(restored.next_state, initial.next_state);
    }
    for (key, before) in [('.', "3"), (',', "1"), (':', "12"), ('.', "３")] {
        let context = at(before);
        let result = punctuate(key, context, &settings, state);
        assert_eq!(result.text, key.to_string());
        assert_eq!(result.reason, Reason::NumericSeparator);
        assert!(alternate_punctuation(key, context, &settings, state, &result).is_none());
    }
}

#[test]
fn composition_arbitration_uses_the_selected_scheme_and_address_rules() {
    let full = Settings::default();
    let auxiliary = Settings {
        pinyin: pinyin::PinyinOptions {
            auxiliary: pinyin::AuxiliaryOptions {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Settings::default()
    };
    let shuangpin = |scheme: &str| Settings {
        input_mode: InputMode::Shuangpin {
            scheme_id: scheme.into(),
        },
        ..Settings::default()
    };
    let microsoft = shuangpin("weiruan");
    let xiaohe = shuangpin("xiaohe");
    let ziguang = shuangpin("ziguang");
    for (settings, keys, key, expected) in [
        (&microsoft, "n", ';', SchemeKey),
        (&ziguang, "n", ';', SchemeKey),
        (&xiaohe, "n", ';', Punctuation),
        (&full, "xi", '\'', PinyinSeparator),
        (&microsoft, "xi", '\'', Punctuation),
        (&auxiliary, "yao", '[', AuxiliaryGuide),
        (&full, "yao", '[', Punctuation),
        (&full, "ko", '-', RomajiLongVowel),
        (&full, "nihao", ',', Punctuation),
        (&full, "nihao", '.', Punctuation),
        (&full, "nihao", '3', CandidateSelection),
        (&microsoft, "", ';', Punctuation),
        (&full, "", '@', Punctuation),
        (&full, "www", '.', Verbatim),
        (&full, "www.", '/', Verbatim),
        (&full, "HTTP", ':', Verbatim),
        (&full, "https:", '/', Verbatim),
        (&full, "ftp", '_', Verbatim),
        (&full, "name", '@', Verbatim),
        (&full, "name@", '-', Verbatim),
        (&full, "name@example.com", ',', Punctuation),
        (&full, "abc.def", '.', Verbatim),
    ] {
        assert_eq!(
            composition_action(key, keys, settings),
            expected,
            "{keys:?} {key:?}"
        );
    }
}

#[test]
fn recognized_addresses_have_one_verbatim_candidate_even_with_english_disabled() {
    let mut settings = Settings::default();
    settings.languages.english = false;
    let engine = Engine::new(settings);
    for keys in [
        "www",
        "www.",
        "https://Example.com/a_b",
        "ftp:",
        "name@",
        "a.b",
        "1a.b",
    ] {
        let query = Query {
            keys,
            context_before_cursor: "中文",
            limit: 9,
        };
        let ranked = engine.ranked_candidates(
            query,
            RankingOptions {
                forced_language: Some(Japanese),
                app_id: None,
            },
        );
        assert_eq!(ranked.candidates.len(), 1);
        assert_eq!(ranked.candidates[0].text, keys);
        assert_eq!(ranked.candidates[0].source, CandidateSource::RawInput);
        for lanes in [ranked.lanes, engine.candidate_lanes(query)] {
            assert!(lanes.zh.is_empty() && lanes.ja.is_empty() && lanes.en.is_empty());
        }
        assert!(engine.candidates(Query { limit: 0, ..query }).is_empty());
    }
    for keys in ["", "nihao", "httpx", "abc.", "abc.1", "ko-"] {
        assert!(!is_verbatim_composition(keys), "{keys:?}");
    }
}
#[test]
fn language_switches_change_punctuation_detection_without_affecting_numeric_separators() {
    let mut settings = Settings::default();
    settings.languages.japanese = false;
    for (before, expected, language) in [
        ("です", "，", Language::Chinese),
        ("です、", "，", Language::Chinese),
        ("これは漢字", "，", Language::Chinese),
        ("computer", ",", Language::English),
    ] {
        let result = punctuate(
            ',',
            Context {
                before: Some(before),
                ..Context::default()
            },
            &settings,
            State::default(),
        );
        assert_eq!(result.text, expected);
        assert_eq!(result.language, language);
    }
    assert_eq!(
        composition_action('-', "ko", &settings),
        CompositionAction::Punctuation
    );
    settings.languages.english = false;
    for (before, key, expected) in [("computer", ',', "，"), ("3", '.', ".")] {
        let result = punctuate(
            key,
            Context {
                before: Some(before),
                ..Context::default()
            },
            &settings,
            State::default(),
        );
        assert_eq!(result.text, expected);
        assert_eq!(result.language, Language::Chinese);
    }
}
