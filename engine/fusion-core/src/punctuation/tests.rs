use super::*;
use crate::{CandidateSource, Engine, Query, ranking::RankingOptions};

use CompositionAction::*;
use Language::*;

#[test]
fn punctuation_maps_chinese_and_japanese_text_the_same_way() {
    let cases = [
        (',', "，", "，"),
        ('.', "。", "。"),
        ('?', "？", "？"),
        ('!', "！", "！"),
        (':', "：", "："),
        (';', "；", "；"),
        ('\\', "、", "、"),
        ('(', "（", "（"),
        (')', "）", "）"),
        ('<', "《", "《"),
        ('>', "》", "》"),
        ('[', "【", "【"),
        (']', "】", "】"),
        ('{', "{", "｛"),
        ('}', "}", "｝"),
        ('"', "“", "“"),
        ('\'', "‘", "‘"),
        ('^', "……", "……"),
        ('_', "——", "——"),
        ('$', "￥", "￥"),
        ('~', "～", "～"),
        ('\u{60}', "·", "·"),
        ('/', "/", "／"),
        ('-', "-", "－"),
        ('@', "@", "＠"),
        ('#', "#", "＃"),
        ('%', "%", "％"),
        ('&', "&", "＆"),
        ('*', "*", "＊"),
        ('+', "+", "＋"),
        ('=', "=", "＝"),
        ('|', "|", "｜"),
    ];
    for (key, mapped, fullwidth) in cases {
        let halfwidth = key.to_string();
        for (before, last_language, follow, language) in [
            ("我", Some(Chinese), mapped, Chinese),
            ("です", Some(Japanese), mapped, Chinese),
            ("hello", None, &halfwidth, English),
        ] {
            for (punctuation_mode, text, language) in [
                (PunctuationMode::FollowLanguage, follow, language),
                (PunctuationMode::AlwaysFullwidth, fullwidth, Chinese),
            ] {
                let settings = Settings {
                    punctuation_mode,
                    ..Settings::default()
                };
                let context = Context {
                    last_language,
                    ..at(before)
                };
                let actual = punctuate(key, context, &settings, State::default());
                assert_eq!(
                    (actual.text.as_str(), actual.language),
                    (text, language),
                    "{punctuation_mode:?} {context:?} {key:?}"
                );
            }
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
fn context_rules_and_reasons_in_both_modes() {
    use Reason::*;

    let cases = [
        (Some("ひらがな\t "), None, ',', "，", "，", CjkContext),
        (Some("カナ"), Some(English), '.', "。", "。", CjkContext),
        (Some("ｶﾅ"), None, '[', "【", "【", CjkContext),
        (Some("東京"), Some(Japanese), '[', "【", "【", CjkContext),
        (Some("你好,[ "), Some(English), ',', "，", "，", CjkContext),
        (Some("です, "), None, ',', "，", "，", CjkContext),
        (Some("りんご、"), None, '[', "【", "【", CjkContext),
        (Some("ですか？"), Some(English), '[', "【", "【", CjkContext),
        (Some("「本」"), Some(Other), '[', "【", "【", CjkContext),
        (
            Some("iPhone、"),
            Some(Japanese),
            '[',
            "【",
            "【",
            CjkContext,
        ),
        (
            Some("iPhone。"),
            Some(English),
            '[',
            "[",
            "【",
            LatinContext,
        ),
        (Some("3。"), Some(English), '.', ".", "。", PreviousCommit),
        (Some("café"), Some(Chinese), ',', ",", "，", LatinContext),
        (
            Some("like, ! "),
            Some(Chinese),
            ',',
            ",",
            "，",
            LatinContext,
        ),
        (Some("hello,"), None, '.', ".", "。", LatinContext),
        (Some("Ｚ"), Some(Chinese), '[', "[", "【", LatinContext),
        (Some("共3"), None, '.', "。", "。", CjkContext),
        (Some("共3"), None, '？', "？", "？", CjkContext),
        (Some("共1,000"), None, '?', "？", "？", CjkContext),
        (Some("時刻は12:30"), None, '!', "！", "！", CjkContext),
        (
            Some("chapter 3.14"),
            Some(Chinese),
            '?',
            "?",
            "？",
            LatinContext,
        ),
        (Some("3"), Some(Japanese), '[', "【", "【", PreviousCommit),
        (Some(""), None, '[', "【", "【", DefaultChinese),
        (Some(""), Some(Chinese), '[', "【", "【", PreviousCommit),
        (Some(""), Some(Japanese), '[', "【", "【", PreviousCommit),
        (Some(""), Some(English), '[', "[", "【", PreviousCommit),
        (Some("\t "), Some(Other), ',', ",", "，", PreviousCommit),
        (None, Some(Japanese), '[', "【", "【", PreviousCommit),
    ];
    for (before, last_language, key, follow, fullwidth, reason) in cases {
        let context = Context {
            before,
            last_language,
            ..Context::default()
        };
        for (punctuation_mode, expected) in [
            (PunctuationMode::FollowLanguage, follow),
            (PunctuationMode::AlwaysFullwidth, fullwidth),
        ] {
            let settings = Settings {
                punctuation_mode,
                ..Settings::default()
            };
            let result = punctuate(key, context, &settings, State::default());
            assert_eq!(
                (result.text.as_str(), result.reason),
                (expected, reason),
                "{punctuation_mode:?} {context:?} {key:?}"
            );
        }
    }
}

#[test]
fn required_sentence_examples() {
    let settings = Settings::default();
    type Example = (
        &'static str,
        Option<Language>,
        &'static [(char, &'static str)],
    );
    let cases: &[Example] = &[
        ("我用 iPhone", None, &[('.', "。"), (',', "，")]),
        ("今天买了3", None, &[(',', "，"), ('.', "。"), (':', "：")]),
        ("时间是12", None, &[(':', "：")]),
        ("我的手机是 iPhone 17 Pro Max", None, &[('.', "。")]),
        ("iPhone 很好用", None, &[('.', "。")]),
        ("OK 我知道了", None, &[('.', "。")]),
        ("他说“hello", None, &[('"', "”")]),
        ("手机（iPhone", None, &[(')', "）")]),
        ("我见了 Mr. Smith", None, &[(',', "，")]),
        ("《Harry Potter》", None, &[(',', "，")]),
        ("です3", None, &[('.', "。")]),
        ("I bought 3", None, &[(',', ","), ('.', ".")]),
        ("I love 寿司", None, &[('.', "."), ('!', "!")]),
        ("The word 寿司 means sushi", None, &[('.', ".")]),
        ("Chapter 3", None, &[(':', ":")]),
        ("我同意。I agree", None, &[('.', ".")]),
        ("I agree. 我也同意", None, &[('.', "。")]),
        ("I agree.", None, &[('"', "\""), (')', ")")]),
        ("你好。", None, &[('"', "“")]),
        ("你好。3", None, &[('.', "。")]),
        ("3", None, &[(',', "，")]),
        ("3", Some(Chinese), &[(',', "，")]),
        ("3", Some(English), &[(',', ",")]),
        ("我们用的是 fusionime.com", None, &[(',', "，")]),
    ];
    for &(before, last_language, keys) in cases {
        let context = Context {
            last_language,
            ..at(before)
        };
        for &(key, expected) in keys {
            assert_eq!(
                punctuate(key, context, &settings, State::default()).text,
                expected,
                "{context:?} {key:?}"
            );
        }
    }
}

#[test]
fn sentence_boundaries_fallbacks_and_word_counts() {
    use Reason::*;

    let settings = Settings::default();
    for (before, expected, reason) in [
        ("你好！3！？ \n😀", "。", CjkContext),
        ("你好……I agree", ".", LatinContext),
        ("I agree… 寿司", ".", LatinContext),
        ("I agree? 3\n", ".", LatinContext),
        ("I agree!」 3\r\n", ".", LatinContext),
        ("I agree.） I love 寿司", ".", LatinContext),
        ("I agree。”’）」\") 3", ".", LatinContext),
        ("I agree.我同意", "。", CjkContext),
        ("I agree.\u{a0}We like 茶", ".", LatinContext),
        ("中文\nI agree", ".", LatinContext),
        ("😀　３ ١٢ 3.14", ".", PreviousCommit),
        ("I bought 3.14 寿司", ".", LatinContext),
        ("I love 寿司，", "。", CjkContext),
        ("I love 寿司弁当箱", "。", CjkContext),
        ("I love 寿司弁当", ".", LatinContext),
        ("I iPhone17Pro 寿司弁当箱", "。", CjkContext),
        ("I RX-7900XT 寿司弁当箱", "。", CjkContext),
        ("I fusionime.com 寿司弁当箱", "。", CjkContext),
        ("I info@example.com 寿司弁当箱", "。", CjkContext),
        ("I https://example.com/a?x=1 寿司弁当箱", "。", CjkContext),
        ("the@example.com lunch 寿司", "。", CjkContext),
        ("THE word 寿司", ".", LatinContext),
        ("I’m taking 寿司", ".", LatinContext),
        ("café 😀·—“‘…", ".", LatinContext),
    ] {
        let context = Context {
            last_language: Some(English),
            ..at(before)
        };
        let result = punctuate('.', context, &settings, State::default());
        assert_eq!(
            (result.text.as_str(), result.reason),
            (expected, reason),
            "{before:?}"
        );
    }
    for mark in "，、；：（）《》【】「」『』￥".chars() {
        let before = format!("I agree{mark}");
        let result = punctuate('.', at(&before), &settings, State::default());
        assert_eq!(
            (result.text.as_str(), result.reason),
            ("。", CjkContext),
            "{before:?}"
        );
    }
}

#[test]
fn mixed_sentence_corpus_exceeds_97_percent() {
    let settings = Settings::default();
    let mut total = 0;
    let mut errors = Vec::new();
    for line in include_str!("../../../../data/fixtures/punctuation_sentences.tsv").lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (expected, before) = line.split_once('\t').unwrap();
        assert!(matches!(expected, "." | "。"));
        total += 1;
        let result = punctuate('.', at(before), &settings, State::default());
        if result.text != expected {
            errors.push(format!(
                "{before}: expected {expected}, got {}",
                result.text
            ));
        }
    }
    assert!(total >= 150);
    let correct = total - errors.len();
    println!("{correct}/{total} mixed sentences correct");
    for error in &errors {
        println!("{error}");
    }
    assert!(correct * 100 > total * 97);
}

#[test]
fn punctuation_keys_never_emit_japanese_marks() {
    let languages = [
        None,
        Some(Chinese),
        Some(Japanese),
        Some(English),
        Some(Other),
    ];
    let keys = ('!'..='~')
        .filter(char::is_ascii_punctuation)
        .flat_map(|key| [key, char::from_u32(u32::from(key) + 0xfee0).unwrap()]);
    for punctuation_mode in [
        PunctuationMode::FollowLanguage,
        PunctuationMode::AlwaysFullwidth,
        PunctuationMode::AlwaysHalfwidth,
    ] {
        let settings = Settings {
            punctuation_mode,
            ..Settings::default()
        };
        for before in [
            None,
            Some(""),
            Some("中文"),
            Some("です"),
            Some("東京"),
            Some("hello"),
            Some("3"),
            Some("iPhone､"),
        ] {
            for last_language in languages {
                for candidate_language in languages {
                    let context = Context {
                        before,
                        last_language,
                        candidate_language,
                    };
                    for key in keys.clone() {
                        let state = State::default();
                        let mut result = punctuate(key, context, &settings, state);
                        for _ in 0..3 {
                            assert!(
                                !result
                                    .text
                                    .contains(['「', '」', '『', '』', '・', '〜', 'ー']),
                                "{context:?} {key:?}: {result:?}"
                            );
                            assert!(matches!(result.language, Chinese | English));
                            let Some(alternate) =
                                alternate_punctuation(key, context, &settings, state, &result)
                            else {
                                break;
                            };
                            result = alternate;
                        }
                    }
                }
            }
        }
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
                result.language,
                if expected == "," { English } else { Chinese }
            );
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
        ("です", '[', "【", "["),
        ("です？", '[', "【", "["),
        ("苹果、", '[', "【", "["),
        ("你好", ')', "）", ")"),
        ("你好", '"', "“", "\""),
        ("你好“like", '"', "”", "\""),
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
fn alternate_punctuation_only_changes_distinct_forms() {
    let settings = Settings::default();
    for (before, key) in [("你好", '/'), ("like", '@')] {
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
fn committed_candidate_joins_the_current_sentence() {
    let settings = Settings::default();
    for (candidate, before, expected, language, reason) in [
        (Chinese, "English 3", "，", Chinese, Reason::CjkContext),
        (Japanese, "I love ", ",", English, Reason::LatinContext),
        (English, "我最近在用 ", "，", Chinese, Reason::CjkContext),
        (Other, "です", "，", Chinese, Reason::CjkContext),
        (English, "我说。123", ",", English, Reason::CandidateCommit),
        (Chinese, "I agree.", "，", Chinese, Reason::CandidateCommit),
        (Japanese, "，20", "，", Chinese, Reason::CandidateCommit),
        (Other, "", ",", English, Reason::CandidateCommit),
        (English, "I 寿司弁当", ",", English, Reason::LatinContext),
        (Japanese, "I 寿司弁当", "，", Chinese, Reason::CjkContext),
    ] {
        let context = Context {
            candidate_language: Some(candidate),
            ..at(before)
        };
        let result = punctuate(',', context, &settings, State::default());
        assert_eq!(
            (result.text.as_str(), result.language, result.reason),
            (expected, language, reason)
        );
    }
    let settings = Settings {
        punctuation_mode: PunctuationMode::AlwaysHalfwidth,
        ..settings
    };
    for (key, expected) in [('[', "["), ('^', "^"), ('"', "\""), ('？', "?")] {
        let context = Context {
            candidate_language: Some(Japanese),
            ..at("です")
        };
        let result = punctuate(key, context, &settings, State::default());
        assert_eq!(
            (result.text.as_str(), result.language, result.reason),
            (expected, English, Reason::ForcedHalfwidth)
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
        (at("hello"), Reason::LatinContext),
        (
            Context {
                candidate_language: Some(English),
                ..at("です")
            },
            Reason::CjkContext,
        ),
        (
            Context {
                last_language: Some(English),
                ..Context::default()
            },
            Reason::PreviousCommit,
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
fn punctuation_after_numbers_uses_the_same_repeat_cycle() {
    let settings = Settings {
        punctuation_mode: PunctuationMode::AlwaysFullwidth,
        ..Settings::default()
    };
    let state = State::default();
    for (key, before, expected) in [
        ('[', "です", "【"),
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
    for punctuation_mode in [
        PunctuationMode::FollowLanguage,
        PunctuationMode::AlwaysFullwidth,
    ] {
        let settings = Settings {
            punctuation_mode,
            ..Settings::default()
        };
        for before in ["3", "３ ", "价格是3"] {
            for (key, expected, alternate) in
                [('.', "。", "."), (',', "，", "、"), (':', "：", ":")]
            {
                let context = at(before);
                let result = punctuate(key, context, &settings, state);
                assert_eq!(result.text, expected);
                let other = alternate_punctuation(key, context, &settings, state, &result).unwrap();
                assert_eq!(other.text, alternate);
                assert_eq!(other.delete_before, 1);
            }
        }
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
fn only_the_english_switch_affects_punctuation_detection() {
    let mut settings = Settings::default();
    settings.languages.japanese = false;
    for (context, key) in [
        (at("です"), ','),
        (at("です、"), '['),
        (at("これは漢字"), '['),
        (at("computer"), ','),
        (
            Context {
                last_language: Some(Japanese),
                ..at("")
            },
            '[',
        ),
        (
            Context {
                candidate_language: Some(Japanese),
                ..at("hello")
            },
            '[',
        ),
    ] {
        let state = State::default();
        assert_eq!(
            punctuate(key, context, &settings, state),
            punctuate(key, context, &Settings::default(), state)
        );
    }
    assert_eq!(
        composition_action('-', "ko", &settings),
        CompositionAction::Punctuation
    );
    settings.languages.english = false;
    for (before, key, expected) in [
        ("computer", ',', "，"),
        ("computer，", '[', "【"),
        ("3", '.', "。"),
    ] {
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
