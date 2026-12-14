use std::{path::PathBuf, process::Command, sync::OnceLock};

use fusion_cli::DictionaryPack;
use fusion_core::{
    Candidate, CandidateSource, Engine, FuzzyPair, InputMode, Language, Query, SelectionFeedback,
    Settings,
    candidates::page_range,
    dictionary::{DictionarySet, Kind},
    ranking::{
        ForeignTieBreak, PlacementReason, RankedCandidates, RankingOptions, SignalKind,
        WinnerReason,
    },
};

fn engine(settings: Settings) -> Engine<'static> {
    static PACK: OnceLock<DictionaryPack> = OnceLock::new();
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(
        PACK.get_or_init(|| DictionaryPack::fixtures().unwrap())
            .views(),
    );
    engine
}

fn query<'a>(keys: &'a str, context: &'a str) -> Query<'a> {
    Query {
        keys,
        context_before_cursor: context,
        limit: 9,
    }
}

fn top(candidates: &[Candidate], count: usize) -> Vec<&str> {
    candidates
        .iter()
        .take(count)
        .map(|c| c.text.as_str())
        .collect()
}

#[test]
fn foreign_context_reserves_full_chinese_readings_after_the_first_choice() {
    for (scheme, keys, context, expected) in [
        ("quanpin", "si", "これは", &["し", "死", "四", "思"][..]),
        ("xiaohe", "si", "東京に", &["し", "死", "四", "思"][..]),
        ("weiruan", "si", "ありがとう", &["し", "死", "四", "思"][..]),
        ("quanpin", "you", "I think", &["you", "有", "又", "由"][..]),
        (
            "quanpin",
            "nihaoshijie",
            "これは",
            &["にはおしじえ", "你好世界"][..],
        ),
    ] {
        let engine = engine(Settings {
            input_mode: if scheme == "quanpin" {
                InputMode::FullPinyin
            } else {
                InputMode::Shuangpin {
                    scheme_id: scheme.into(),
                }
            },
            ..Settings::default()
        });
        let options = RankingOptions::default();
        for list in [
            engine.ranked_candidates(query(keys, context), options),
            engine.candidate_page_with_prefix(keys, context, options, "", 0),
            engine.candidate_list(keys, context, options),
        ] {
            assert_eq!(top(&list.candidates, expected.len()), expected, "{keys}");
            assert!(list.candidates[1..expected.len()].iter().all(|entry| {
                entry.language == Language::Chinese && entry.covered_keys == keys.len()
            }));
            for text in expected {
                assert_eq!(
                    list.candidates
                        .iter()
                        .filter(|entry| entry.text == *text)
                        .count(),
                    1,
                    "{keys}: {text}"
                );
            }
        }
        let limited = engine.ranked_candidates(
            Query {
                limit: 2,
                ..query(keys, context)
            },
            options,
        );
        assert_eq!(top(&limited.candidates, 2), expected[..2], "{keys}");
    }
}

#[test]
fn only_standard_romaji_gets_the_japanese_context_score() {
    let engine = engine(Settings::default());
    for (keys, gets_context) in [("ci", false), ("cika", false), ("si", true), ("shi", true)] {
        let result = engine.ranked_candidates(query(keys, "これは"), RankingOptions::default());
        let japanese = result
            .explanation
            .languages
            .iter()
            .find(|entry| entry.language == Language::Japanese)
            .unwrap();
        assert!(japanese.available, "{keys}");
        assert_eq!(
            japanese
                .signals
                .iter()
                .any(|signal| signal.kind == SignalKind::Context),
            gets_context,
            "{keys}"
        );
        if gets_context {
            assert_eq!(result.candidates[0].language, Language::Japanese, "{keys}");
        }
    }
}

#[test]
fn foreign_context_does_not_reserve_for_inexact_or_unsupported_readings() {
    let engine = engine(Settings {
        fuzzy_pairs: vec![FuzzyPair::from_name("z-zh").unwrap()],
        ..Settings::default()
    });
    for (keys, context, first) in [
        ("bj", "OK", "比较"),
        ("zhogn", "OK", "中"),
        ("zongguo", "OK", "中国"),
        ("nihongo", "これは", "日本語"),
    ] {
        let list = engine.ranked_candidates(query(keys, context), RankingOptions::default());
        assert_eq!(list.candidates[0].text, first, "{keys}");
        assert!(
            !list
                .explanation
                .placements
                .contains(&PlacementReason::ChineseHead),
            "{keys}"
        );
    }
}

#[test]
fn english_context_reserves_rare_pinyin_spellings_without_promoting_them() {
    use fusion_core::dictionary::{Dictionary, DictionarySet, Kind, format::encode};

    let pack = DictionaryPack::fixtures().unwrap();
    let views = pack.views();
    let mut pool = Vec::new();
    let mut keys = Vec::new();
    for (text, frequency) in [
        ("beijing", 162_u32),
        ("shanghai", 83),
        ("sushi", 169),
        ("zhongguo", 1),
    ] {
        keys.extend_from_slice(&(pool.len() as u32).to_le_bytes());
        keys.extend_from_slice(&frequency.to_le_bytes());
        pool.extend_from_slice(&(text.len() as u16).to_le_bytes());
        pool.extend_from_slice(text.as_bytes());
    }
    let english = encode(Kind::English, 0, [b"{}", &pool, &keys, &[], &[], &[], &[]]).unwrap();
    let dictionaries = DictionarySet::new(
        Kind::ALL
            .into_iter()
            .filter(|&kind| kind != Kind::English)
            .filter_map(|kind| views.get(kind))
            .chain([Dictionary::from_bytes(&english).unwrap()]),
    )
    .unwrap();
    let mut rare_words = Engine::new(Settings::default());
    rare_words.attach_dictionaries(dictionaries);
    for (keys, expected) in [
        ("zhongguo", "中国"),
        ("beijing", "北京"),
        ("shanghai", "上海"),
    ] {
        for context in ["", "computer "] {
            let ranked = rare_words.candidate_list(keys, context, RankingOptions::default());
            assert_eq!(ranked.candidates[0].text, expected);
            let position = ranked
                .candidates
                .iter()
                .position(|entry| entry.text == keys)
                .unwrap();
            if context.is_empty() {
                assert!(position >= 3, "{keys}: {position}");
            } else {
                assert!(position < 3, "{keys}: {position}");
            }
            let english = ranked
                .explanation
                .languages
                .iter()
                .find(|confidence| confidence.language == Language::English)
                .unwrap();
            assert!(
                english
                    .signals
                    .iter()
                    .all(|signal| signal.kind != SignalKind::Context)
            );
        }
    }
    assert_eq!(
        rare_words.candidates(query("sushi", "I like "))[0].text,
        "sushi"
    );
    let engine = engine(Settings::default());
    for keys in ["made", "take", "women", "long"] {
        let ranked = engine.ranked_candidates(query(keys, "computer "), RankingOptions::default());
        assert_eq!(ranked.candidates[0].text, keys);
    }
    let women = engine.candidates(query("women", ""));
    assert_eq!(women[0].text, "我们");
    assert_eq!(women[3].text, "women");
}

fn assert_nihongo_top_three(engine: &Engine<'_>) {
    let keys = "nihongo";
    let result = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
    assert!(
        result.candidates.iter().take(3).any(|entry| {
            entry.text == "日本語"
                && entry.language == Language::Japanese
                && entry.covered_keys == keys.len()
        }),
        "{:?}",
        top(&result.candidates, 9)
    );
}

#[test]
fn nihongo_stays_in_the_top_three_with_fixtures() {
    assert_nihongo_top_three(&engine(Settings::default()));
}

#[test]
fn nihongo_stays_in_the_top_three_with_full_dictionary() {
    let Some(dir) = std::env::var_os("FUSION_IME_HOME")
        .map(PathBuf::from)
        .map(|home| home.join("dict"))
        .filter(|dir| dir.is_dir())
    else {
        eprintln!("Full dictionaries unavailable. Load scripts/env before running this test.");
        return;
    };
    let pack = DictionaryPack::load(&dir).unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(pack.views());
    assert_nihongo_top_three(&engine);
}

#[test]
fn simplified_first_page_keeps_standard_characters_with_full_dictionary() {
    let Some(dir) = std::env::var_os("FUSION_IME_HOME")
        .map(PathBuf::from)
        .map(|home| home.join("dict"))
        .filter(|dir| dir.join(Kind::Chinese.file_name()).is_file())
    else {
        eprintln!("Skipping standard character regression: full dictionaries unavailable");
        return;
    };
    let pack = DictionaryPack::load(&dir).unwrap();
    let settings = Settings::default();
    let page_size = settings.ranking.page_size;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(pack.views());

    for (keys, expected) in [
        ("daban", "大阪"),
        ("dabanshao", "大阪烧"),
        ("songbanniu", "松阪牛"),
        ("nezha", "哪吒"),
        ("yaoezi", "幺蛾子"),
        ("manao", "玛瑙"),
    ] {
        let ranked = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        let page = &ranked.candidates[page_range(&ranked.candidates, 0, page_size)];
        assert!(
            page.iter().any(|entry| {
                entry.text == expected
                    && entry.language == Language::Chinese
                    && entry.covered_keys == keys.len()
            }),
            "{keys} is missing {expected}: {:?}",
            top(page, page_size)
        );
    }

    for (keys, simplified, traditional) in [
        ("women", "我们", "們"),
        ("zhongguo", "中国", "國"),
        ("shuohua", "说话", "說話"),
    ] {
        let ranked = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        let page = &ranked.candidates[page_range(&ranked.candidates, 0, page_size)];
        assert!(page.iter().any(|entry| entry.text == simplified));
        assert!(
            page.iter()
                .all(|entry| !entry.text.contains(|ch| traditional.contains(ch))),
            "{keys} includes a traditional character: {:?}",
            top(page, page_size)
        );
    }

    for keys in ["duiyu", "guanyu", "yuyu"] {
        let ranked = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        let page = &ranked.candidates[page_range(&ranked.candidates, 0, page_size)];
        assert!(
            !page.is_empty() && page.iter().all(|entry| !entry.text.contains('於')),
            "{keys} needs candidates without 於: {:?}",
            top(page, page_size)
        );
    }
}

#[test]
fn complete_pinyin_keeps_three_chinese_candidates_until_a_foreign_signal() {
    for (mode, keys) in [
        (InputMode::FullPinyin, "you"),
        (
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            "ta",
        ),
        (
            InputMode::Shuangpin {
                scheme_id: "weiruan".into(),
            },
            "ta",
        ),
    ] {
        let engine = engine(Settings {
            input_mode: mode,
            ..Settings::default()
        });
        let ranked = engine.candidates(query(keys, ""));
        assert!(
            ranked[..3]
                .iter()
                .all(|entry| entry.language == Language::Chinese)
        );
        let page = engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
        assert_eq!(top(&page.candidates, 3), top(&ranked, 3), "{keys}");
    }

    let mut engine = engine(Settings::default());
    assert_eq!(engine.candidates(query("you", "I like "))[0].text, "you");
    assert_eq!(engine.candidates(query("ku", "これは"))[0].text, "く");
    let english = RankingOptions {
        forced_language: Some(Language::English),
        ..RankingOptions::default()
    };
    let forced = engine.candidate_page_with_prefix("you", "", english, "", 0);
    assert_eq!(forced.candidates[0].text, "you");
    engine.record_selection(SelectionFeedback {
        keys: "you",
        candidate: &forced.candidates[0],
        allow_learning: true,
    });
    assert_eq!(engine.candidates(query("you", ""))[0].text, "you");
}

#[test]
fn internet_abbreviations_match_the_full_keys_in_every_scheme() {
    for scheme in ["quanpin", "xiaohe", "weiruan"] {
        let mut settings = Settings::default();
        if scheme != "quanpin" {
            settings.input_mode = InputMode::Shuangpin {
                scheme_id: scheme.into(),
            };
        }
        let engine = engine(settings);
        let list = |keys| engine.candidate_list(keys, "", RankingOptions::default());
        for (keys, expected) in [
            ("yyds", "永远的神"),
            ("YYDS", "永远的神"),
            ("xSwL", "笑死我了"),
            ("yysy", "有一说一"),
            ("nsdd", "你说得对"),
            ("awsl", "啊我死了"),
            ("U1S1", "有一说一"),
        ] {
            let result = list(keys);
            let word_first = scheme == "xiaohe" && keys == "yyds";
            if word_first {
                assert_eq!(result.candidates[0].text, "运动");
                assert_eq!(result.candidates[0].source, CandidateSource::Dictionary);
                assert_eq!(result.lanes.zh[0].text, "运动");
            }
            let position = usize::from(word_first);
            let abbreviation = &result.candidates[position];
            assert_eq!(abbreviation.text, expected, "{scheme}: {keys}");
            assert_eq!(abbreviation.language, Language::Chinese);
            assert_eq!(abbreviation.source, CandidateSource::Abbreviation);
            assert_eq!(abbreviation.covered_keys, keys.len());
            assert_eq!(result.lanes.zh[position].text, expected);
            assert_eq!(result.candidates.len(), result.explanation.placements.len());
            assert_eq!(
                top(&result.candidates, 9)
                    .iter()
                    .filter(|&&text| text == keys)
                    .count(),
                1
            );
            assert_eq!(engine.raw_input_candidate(keys).unwrap().text, keys);
        }

        for (keys, limit) in [("lol", 3), ("orz", 3), ("gg", 9), ("mm", 9)] {
            assert!(
                top(&list(keys).candidates, limit).contains(&keys),
                "{scheme}: {keys}"
            );
        }
        for keys in [
            "yyd",
            "yydsa",
            "yydsnihao",
            "nihaoyyds",
            "233",
            "city不city",
        ] {
            assert!(
                list(keys)
                    .candidates
                    .iter()
                    .all(|entry| entry.source != CandidateSource::Abbreviation)
            );
        }
        let after_partial_selection =
            engine.candidate_list_with_prefix("yyds", "", RankingOptions::default(), "你");
        assert!(
            after_partial_selection
                .candidates
                .iter()
                .all(|entry| entry.source != CandidateSource::Abbreviation)
        );
    }
}

#[test]
fn abbreviation_ranking_respects_short_pages_and_selection_history() {
    let mut engine = engine(Settings::default());
    for (keys, first) in [("gg", "广告"), ("mm", "妈妈")] {
        assert_eq!(engine.candidates(query(keys, ""))[0].text, first);
    }
    let short = Query {
        limit: 2,
        ..query("yyds", "")
    };
    assert_eq!(top(&engine.candidates(short), 2), ["永远的神", "yyds"]);
    let first = engine.candidate_list("yyds", "", RankingOptions::default());
    let literal = first
        .candidates
        .iter()
        .find(|entry| entry.text == "yyds")
        .unwrap();
    engine.record_selection(SelectionFeedback {
        keys: "yyds",
        candidate: literal,
        allow_learning: true,
    });
    let remembered = engine.candidate_list("yyds", "", RankingOptions::default());
    assert_eq!(top(&remembered.candidates, 2), ["yyds", "永远的神"]);
    assert_eq!(
        remembered.explanation.winner_reason,
        WinnerReason::SelectionHistory
    );
}

#[test]
fn bounded_pages_preserve_selection_order_and_next_page() {
    use fusion_core::candidates::page_range;

    let settings = Settings::default();
    let page_size = settings.ranking.page_size;
    let engine = engine(settings);
    for (keys, prefix) in [
        ("e", ""),
        ("nihao", ""),
        ("zhonghua", ""),
        ("zhognguo", ""),
        ("com", ""),
        ("ts", ""),
        ("xian", ""),
        ("qiuyeyuan", ""),
        ("rangwo", ""),
        ("he", "小"),
        ("computer", ""),
    ] {
        for forced_language in [
            None,
            Some(Language::Chinese),
            Some(Language::Japanese),
            Some(Language::English),
        ] {
            let options = RankingOptions {
                forced_language,
                ..RankingOptions::default()
            };
            let full = engine.candidate_list_with_prefix(keys, "", options, prefix);
            for page in 0..3 {
                let bounded = engine.candidate_page_with_prefix(keys, "", options, prefix, page);
                let show = |entries: &[Candidate]| {
                    let range = page_range(entries, page, page_size);
                    let has_next = range.end < entries.len();
                    let items = entries[range]
                        .iter()
                        .map(|entry| {
                            (
                                entry.text.clone(),
                                entry.language,
                                entry.reading.clone(),
                                entry.source,
                                entry.covered_keys,
                            )
                        })
                        .collect::<Vec<_>>();
                    (items, has_next)
                };
                assert_eq!(
                    show(&bounded.candidates),
                    show(&full.candidates),
                    "{keys} {forced_language:?} page {page}"
                );
            }
        }
    }
}

#[test]
fn japanese_prefix_pages_preserve_full_candidates_and_origins() {
    use fusion_core::candidates::page_range;

    let settings = Settings::default();
    let size = settings.ranking.page_size;
    let engine = engine(settings);
    let japanese = RankingOptions {
        forced_language: Some(Language::Japanese),
        ..RankingOptions::default()
    };
    for keys in ["ko", "co", "nihongo", "konpyuu", "qiangjing"] {
        let full = engine.candidate_list(keys, "", japanese).candidates;
        if keys == "ko" {
            assert!(full.len() > size, "{full:?}");
        }
        for page in 0..=full.len().div_ceil(size) + 1 {
            let bounded = engine.candidate_page_with_prefix(keys, "", japanese, "", page);
            let expected = page_range(&full, page, size);
            let actual = page_range(&bounded.candidates, page, size);
            assert_eq!(
                bounded.candidates[actual.clone()],
                full[expected.clone()],
                "{keys} page {page}"
            );
            assert_eq!(
                actual.end < bounded.candidates.len(),
                expected.end < full.len()
            );
        }
    }
}

#[test]
fn single_pinyin_vowels_keep_chinese_and_kana_on_first_page() {
    let engine = engine(Settings::default());
    for (keys, word, kana) in [("e", "额", "え"), ("o", "哦", "お")] {
        let result = engine.ranked_candidates(query(keys, ""), RankingOptions::default());
        assert_eq!(result.candidates[0].text, word);
        assert_eq!(result.candidates[0].language, Language::Chinese);
        assert!(
            result.candidates[1..]
                .iter()
                .any(|entry| entry.text == kana && entry.language == Language::Japanese)
        );
        for signal in [SignalKind::DictionaryWord, SignalKind::FullPinyin] {
            assert!(
                result.explanation.languages[0]
                    .signals
                    .iter()
                    .any(|entry| entry.kind == signal)
            );
        }
    }
}

#[test]
fn full_pinyin_prioritizes_literals_and_completions() {
    let engine = engine(Settings::default());
    for (keys, expected) in [("xian", "先"), ("xi'an", "西安"), ("tian", "天")] {
        assert_eq!(
            engine.candidates(query(keys, ""))[0].text,
            expected,
            "{keys}"
        );
    }
    let initials = engine.candidates(query("bj", ""));
    assert!(top(&initials, 3).contains(&"北京"));
    assert!(initials.iter().all(|entry| entry.text != "bj"));
    let xian = engine.candidate_page_with_prefix("xian", "", RankingOptions::default(), "", 0);
    let split = xian
        .candidates
        .iter()
        .position(|entry| entry.text == "西安");
    assert!(split.is_some_and(|index| (3..9).contains(&index)));
    let zhon = engine.candidate_list("zhon", "", RankingOptions::default());
    assert_eq!(top(&zhon.candidates, 3), ["中", "种", "重"]);
    assert!(
        zhon.candidates[..3].iter().all(|entry| {
            entry.reading == "zhong" && entry.source != CandidateSource::Autocorrect
        })
    );
    assert!(
        zhon.candidates[..9].iter().all(|entry| {
            !matches!(entry.text.as_str(), "中哦你" | "这哦你" | "中噢你")
        })
    );
}

#[test]
fn unsupported_sentence_variants_are_removed_from_all_pages() {
    for (mode, keys) in [
        (InputMode::FullPinyin, "rangwo"),
        (
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            "rhwo",
        ),
    ] {
        let engine = engine(Settings {
            input_mode: mode,
            ..Settings::default()
        });
        let list = engine.candidate_list(keys, "", RankingOptions::default());
        assert_eq!(top(&list.candidates, 2), ["让我", "让"]);
        assert!(
            list.lanes.zh.iter().all(|entry| {
                !matches!(
                    entry.text.as_str(),
                    "让喔" | "让窝" | "壤我" | "嚷我" | "让握" | "让卧"
                )
            }),
            "{keys}: {:?}",
            top(&list.lanes.zh, 20)
        );
    }
}

#[test]
fn exact_japanese_word_overtakes_partly_supported_chinese_sentence() {
    let mut settings = Settings {
        input_mode: InputMode::Shuangpin {
            scheme_id: "xiaohe".into(),
        },
        ..Settings::default()
    };
    settings.ranking.chinese_margin = 100;
    let mut engine = engine(settings);
    for keys in ["connbini", "konnbini"] {
        let result = engine.ranked_candidates(query(keys, ""), RankingOptions::default());
        assert_eq!(result.candidates[0].text, "コンビニ");
        assert_eq!(
            result.explanation.winner_reason,
            WinnerReason::ExactForeignOverWeakChinese
        );
        assert!(
            result.explanation.languages[0]
                .signals
                .iter()
                .any(|signal| { signal.kind == SignalKind::WeakChineseComposition })
        );
    }
    let mut settings = Settings {
        input_mode: InputMode::Shuangpin {
            scheme_id: "xiaohe".into(),
        },
        ..Settings::default()
    };
    settings.ranking.chinese_margin = 100;
    settings.ranking.chinese_composition_min_coverage = 50;
    settings.ranking.chinese_composition_max_isolated = 2;
    engine.update_settings(settings);
    let result = engine.ranked_candidates(query("connbini", ""), RankingOptions::default());
    assert_eq!(result.candidates[0].text, "错鸟比你");
    assert_eq!(
        result.explanation.languages[0].signals[0].kind,
        SignalKind::SupportedChineseComposition
    );
}

#[test]
fn japanese_place_name_follows_the_simplified_chinese_word() {
    for (mode, keys) in [
        (InputMode::FullPinyin, "qiuyeyuan"),
        (
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            "qqyeyr",
        ),
    ] {
        let engine = engine(Settings {
            input_mode: mode,
            ..Settings::default()
        });
        let result = engine.candidate_list(keys, "", RankingOptions::default());
        assert_eq!(top(&result.candidates, 2), ["秋叶原", "秋葉原"]);
        assert_eq!(
            result.explanation.placements[1],
            PlacementReason::JapaneseVariant
        );
        assert!(
            !result.explanation.languages[1]
                .signals
                .iter()
                .any(|signal| {
                    matches!(
                        signal.kind,
                        SignalKind::DictionaryWord | SignalKind::MixedReading
                    )
                })
        );
    }
}

#[test]
fn a_vowel_inside_a_dictionary_word_counts_as_word_evidence() {
    let engine = engine(Settings::default());
    for (keys, word, signal) in [
        ("exin", "恶心", SignalKind::DictionaryWord),
        ("jine", "金额", SignalKind::DictionaryWord),
        ("ouer", "偶尔", SignalKind::DictionaryWord),
        ("ehuo", "额或", SignalKind::WeakVowel),
        ("ohao", "哦好", SignalKind::WeakVowel),
    ] {
        let result = engine.ranked_candidates(query(keys, ""), RankingOptions::default());
        assert!(
            result.lanes.zh.iter().any(|entry| entry.text == word),
            "{keys}"
        );
        assert_eq!(
            result.explanation.languages[0].signals[0].kind, signal,
            "{keys}"
        );
    }
}

#[test]
fn a_foreign_winner_keeps_a_chinese_word_when_normal_reserve_is_full() {
    let mut settings = Settings::default();
    settings.ranking.page_size = 2;
    settings.ranking.reserve_slots = 1;
    let engine = engine(settings);
    for (keys, language) in [("ku", Language::Japanese), ("you", Language::English)] {
        let result = engine.ranked_candidates(
            Query {
                limit: 2,
                ..query(keys, "")
            },
            RankingOptions {
                forced_language: Some(language),
                ..RankingOptions::default()
            },
        );
        assert_eq!(result.candidates[0].language, language);
        assert_eq!(result.candidates[1].language, Language::Chinese);
        assert_eq!(
            result.explanation.placements[1],
            PlacementReason::DictionaryReserve
        );
    }
    let result = engine.ranked_candidates(
        Query {
            limit: 2,
            ..query("taberu", "")
        },
        RankingOptions::default(),
    );
    assert_eq!(result.candidates[0].text, "食べる");
    assert_eq!(result.candidates[1].language, Language::Japanese);
    assert!(
        !result
            .explanation
            .exact_match_lanes
            .contains(&Language::Chinese)
    );
}

#[test]
fn autocorrect_keeps_the_original_evidence_and_corrected_reading() {
    let enabled = engine(Settings::default());
    let disabled = engine(Settings {
        autocorrect: false,
        ..Settings::default()
    });
    for (keys, text, reading, max_rank) in [
        ("zhognguo", "中国", "zhong guo", 1),
        ("zhngguo", "中国", "zhong guo", 3),
        ("zhognguuo", "中国", "zhong guo", 1),
        ("shneme", "什么", "shen me", 1),
        ("shhi", "是", "shi", 3),
        ("nihoa", "你好", "ni hao", 1),
        ("dueibuqi", "对不起", "dui bu qi", 1),
        ("woxiangquchifna", "我想去吃饭", "wo xiang qu chi fan", 1),
    ] {
        let options = RankingOptions::default();
        let result = enabled.ranked_candidates(query(keys, ""), options);
        let original = disabled.ranked_candidates(query(keys, ""), options);
        let (rank, entry) = result
            .candidates
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.text == text)
            .unwrap_or_else(|| panic!("{keys}: {:?}", result.candidates));
        assert!(rank < max_rank, "{keys}: {rank}");
        assert_eq!(entry.source, CandidateSource::Autocorrect, "{keys}");
        assert_eq!(entry.reading, reading, "{keys}");
        assert_eq!(entry.covered_keys, keys.len(), "{keys}");
        assert_eq!(
            result.explanation.placements[rank],
            PlacementReason::Autocorrect
        );
        assert_eq!(
            serde_json::to_value(&result.explanation.languages).unwrap(),
            serde_json::to_value(&original.explanation.languages).unwrap(),
            "{keys}"
        );
        assert_eq!(
            result.explanation.exact_match_lanes, original.explanation.exact_match_lanes,
            "{keys}"
        );
        assert!(
            original
                .candidates
                .iter()
                .all(|entry| entry.source != CandidateSource::Autocorrect)
        );
    }
    let wide = Query {
        limit: 128,
        ..query("xihuna", "")
    };
    let result = enabled.candidates(wide);
    let original = disabled.candidates(wide);
    assert_eq!(result[0], original[0]);
    let word = result.iter().find(|entry| entry.text == "喜欢").unwrap();
    assert_eq!(
        word,
        original.iter().find(|entry| entry.text == "喜欢").unwrap()
    );
    assert_eq!(word.source, CandidateSource::Dictionary);
    for keys in [
        "tsunami",
        "taberu",
        "konpyuuta",
        "internal",
        "computer",
        "made",
        "nakano",
    ] {
        assert_eq!(
            enabled.candidates(query(keys, ""))[0].text,
            disabled.candidates(query(keys, ""))[0].text,
            "{keys}"
        );
    }
}

#[test]
fn english_typo_visibility_depends_on_the_other_readings() {
    let engine = engine(Settings::default());
    for (keys, expected, position) in [
        ("becuase", "because", 0),
        ("recieve", "receive", 0),
        ("teh", "the", 8),
    ] {
        let result = engine.candidate_list(keys, "", RankingOptions::default());
        let entry = &result.candidates[position];
        assert_eq!(entry.text, expected, "{keys}");
        assert_eq!(entry.source, CandidateSource::Autocorrect);
        assert!(
            !result
                .explanation
                .exact_match_lanes
                .contains(&Language::English)
        );
    }
    let automatic = engine.candidate_list("houme", "", RankingOptions::default());
    assert!(!top(&automatic.candidates, 9).contains(&"home"));
    let english = engine.candidate_list(
        "houme",
        "",
        RankingOptions {
            forced_language: Some(Language::English),
            ..RankingOptions::default()
        },
    );
    assert_eq!(english.candidates[0].text, "home");
    assert_eq!(english.candidates[0].source, CandidateSource::Autocorrect);
    let uppercase = engine.candidate_list("Becuase", "", RankingOptions::default());
    assert_eq!(uppercase.candidates[0].text, "Becuase");
    assert!(
        uppercase
            .lanes
            .en
            .iter()
            .all(|entry| entry.source != CandidateSource::Autocorrect)
    );
}

#[test]
fn kana_fallback_fills_the_tail_even_when_correction_is_disabled() {
    for (mode, keys, kana) in [
        (InputMode::FullPinyin, "sumako", ["すまこ", "スマコ"]),
        (
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            "nihonngu",
            ["にほんぐ", "ニホング"],
        ),
    ] {
        let engine = engine(Settings {
            input_mode: mode,
            autocorrect: false,
            ..Settings::default()
        });
        let result = engine.candidate_list(keys, "", RankingOptions::default());
        assert_eq!(result.candidates[0].language, Language::Chinese);
        let tail = result.candidates.len().min(9) - 2;
        assert_eq!(top(&result.candidates[tail..], 2), kana);
        assert_eq!(
            result.explanation.placements[tail..tail + 2],
            [PlacementReason::KanaFallback; 2]
        );
    }
}

#[test]
fn task_cases_improve_over_t07_merge() {
    let exact = engine(Settings::default());
    let fuzzy = engine(Settings {
        fuzzy_pairs: FuzzyPair::all().collect(),
        ..Settings::default()
    });
    let ja = "これは日本語です。";
    let en = "I have just ";
    let mut passes = [0; 2];
    for (keys, context, first, second, reserve) in [
        ("ku", "", "哭", "", &["く"][..]),
        ("ku", ja, "く", "", &[][..]),
        ("made", "", "吗的", "", &["まで", "made"][..]),
        ("made", ja, "まで", "", &[][..]),
        ("made", en, "made", "", &[][..]),
        ("chengri", "", "", "", &["承り"][..]),
        ("chengri", ja, "承り", "", &[][..]),
        ("shiberu", "", "食べる", "", &[][..]),
        ("tsunami", "", "津波", "tsunami", &[][..]),
        ("Tokyo", "", "Tokyo", "", &[][..]),
        ("you", "", "有", "", &["you"][..]),
        ("zhongguo", "", "中国", "", &[][..]),
        ("women", "", "我们", "", &[][..]),
        ("nihao", "", "你好", "", &[][..]),
    ] {
        let lookup = exact.ranked_candidates(query(keys, context), RankingOptions::default());
        let fuzzy_candidates = fuzzy.candidates(query(keys, context));
        for (index, candidates) in [&lookup.candidates, &fuzzy_candidates]
            .into_iter()
            .enumerate()
        {
            let head = top(candidates, 3);
            let reserve_count = match keys {
                "chengri" => 2,
                "ku" | "you" => 9,
                _ => 3,
            };
            let passes_case = (first.is_empty() || head[0] == first)
                && (second.is_empty() || head[1] == second)
                && reserve
                    .iter()
                    .all(|word| top(candidates, reserve_count).contains(word));
            passes[index] += usize::from(passes_case);
            assert!(passes_case, "{keys} {context}: {head:?}");
        }
    }
    assert_eq!(passes, [14, 14]);
}

#[test]
fn all_fuzzy_groups_keep_chinese_and_foreign_first_choices() {
    let engine = engine(Settings {
        fuzzy_pairs: FuzzyPair::all().collect(),
        ..Settings::default()
    });
    for (keys, text) in [
        ("zhongguo", "中国"),
        ("shijie", "世界"),
        ("nihao", "你好"),
        ("women", "我们"),
        ("taberu", "食べる"),
    ] {
        assert_eq!(engine.candidates(query(keys, ""))[0].text, text, "{keys}");
    }
}

#[test]
fn common_fuzzy_word_has_discounted_dictionary_evidence() {
    let engine = engine(Settings {
        fuzzy_pairs: vec![FuzzyPair::ZZh],
        ..Settings::default()
    });
    let result = engine.ranked_candidates(query("zongguo", ""), RankingOptions::default());
    assert_eq!(result.candidates[0].text, "中国");
    let chinese = &result.explanation.languages[0];
    for (kind, points) in [
        (SignalKind::DictionaryWord, 28),
        (SignalKind::CommonWord, 8),
        (SignalKind::FuzzyPinyin, -10),
    ] {
        assert!(
            chinese
                .signals
                .iter()
                .any(|s| s.kind == kind && s.points == points)
        );
    }
}

#[test]
fn chinese_subsequence_is_preserved_in_three_schemes() {
    for (scheme, codes) in [
        (
            "quanpin",
            ["zhongguo", "women", "nihao", "chengri", "shiberu"],
        ),
        ("xiaohe", ["vsgo", "womf", "nihc", "igri", "uiberu"]),
        ("weiruan", ["vsgo", "womf", "nihk", "igri", "uiberu"]),
    ] {
        let engine = engine(Settings {
            input_mode: if scheme == "quanpin" {
                InputMode::FullPinyin
            } else {
                InputMode::Shuangpin {
                    scheme_id: scheme.into(),
                }
            },
            ..Settings::default()
        });
        for (keys, text) in codes[..3].iter().zip(["中国", "我们", "你好"]) {
            let RankedCandidates {
                candidates, lanes, ..
            } = engine.ranked_candidates(query(keys, ""), RankingOptions::default());
            assert_eq!(candidates[0].text, text, "{scheme} {keys}");
            assert_eq!(
                candidates
                    .iter()
                    .filter(|c| c.language == Language::Chinese)
                    .zip(&lanes.zh)
                    .filter(|(actual, expected)| actual.text != expected.text)
                    .count(),
                0,
                "{scheme} {keys}"
            );
        }
        assert_eq!(engine.candidates(query("ku", ""))[0].text, "哭");
        assert!(top(&engine.candidates(query("ku", "")), 9).contains(&"く"));
        assert!(top(&engine.candidates(query(codes[3], "")), 2).contains(&"承り"));
        assert_eq!(engine.candidates(query(codes[3], "これは"))[0].text, "承り");
        assert_eq!(engine.candidates(query(codes[4], ""))[0].text, "食べる");
        assert_eq!(
            top(&engine.candidates(query("tsunami", "")), 2),
            ["津波", "tsunami"]
        );
    }
}

#[test]
fn forced_language_history_and_app_habit() {
    let mut engine = engine(Settings::default());
    let made = query("made", "");
    let forced = RankingOptions {
        forced_language: Some(Language::Japanese),
        app_id: Some("notes"),
    };
    let ranked = engine.ranked_candidates(made, forced);
    assert_eq!(
        ranked.explanation.winner_reason,
        WinnerReason::ForcedLanguage
    );
    assert_eq!(ranked.candidates[0].text, "まで");
    let katakana = ranked.lanes.ja.iter().find(|c| c.text == "マデ").unwrap();
    let feedback = |allow_learning| SelectionFeedback {
        keys: made.keys,
        candidate: katakana,
        allow_learning,
    };
    engine.record_selection_for_app(feedback(false), forced.app_id);
    assert_eq!(engine.candidates(made)[0].text, "吗的");
    engine.record_selection_for_app(feedback(true), forced.app_id);
    let learned = engine.ranked_candidates(made, RankingOptions::default());
    assert_eq!(
        learned.explanation.winner_reason,
        WinnerReason::SelectionHistory
    );
    assert_eq!(learned.candidates[0].text, "マデ");
    assert_eq!(
        engine.candidates(Query { limit: 1, ..made })[0].text,
        "マデ"
    );
    let force_english = RankingOptions {
        forced_language: Some(Language::English),
        ..forced
    };
    assert_eq!(
        engine.ranked_candidates(made, force_english).candidates[0].text,
        "made"
    );
    let app = engine.ranked_candidates(
        query("tsunami", ""),
        RankingOptions {
            forced_language: None,
            ..forced
        },
    );
    assert!(
        app.explanation.languages[1]
            .signals
            .iter()
            .any(|s| s.kind == SignalKind::AppHabit)
    );
    assert!(
        engine
            .ranked_candidates(query("tsunami", ""), RankingOptions::default())
            .explanation
            .languages[1]
            .signals
            .iter()
            .all(|s| s.kind != SignalKind::AppHabit)
    );
    let mut settings = Settings::default();
    settings.languages.japanese = false;
    engine.update_settings(settings);
    assert_eq!(engine.candidates(made)[0].text, "吗的");
}

#[test]
fn adjusts_foreign_ties_and_chinese_margin() {
    let mut settings = Settings::default();
    settings.ranking.foreign_tie_break = ForeignTieBreak::EnglishFirst;
    settings.ranking.chinese_margin = 0;
    let engine = engine(settings);
    assert_eq!(engine.candidates(query("tsunami", ""))[0].text, "tsunami");
    assert_eq!(
        engine.candidates(query("tsunami", "これは"))[0].text,
        "津波"
    );
    assert_eq!(engine.candidates(query("made", ""))[0].text, "made");
    assert_eq!(engine.candidates(query("computer", ""))[0].text, "computer");
    assert!(top(&engine.candidates(query("konpyuuta", "")), 3).contains(&"computer"));
}

#[test]
fn respects_limits_and_languages_without_candidates() {
    let mut settings = Settings::default();
    settings.languages.english = false;
    let engine = engine(settings);
    let options = RankingOptions {
        forced_language: Some(Language::English),
        ..RankingOptions::default()
    };
    let mut input = query("ku", "これは");
    for limit in 0..=3 {
        input.limit = limit;
        let ranked = engine.ranked_candidates(input, options);
        assert_eq!(ranked.candidates.len(), limit);
        if limit != 0 {
            assert_eq!(ranked.candidates[0].text, "く");
            assert!(ranked.candidates.iter().all(|c| !c.is_english_word()));
            assert_ne!(
                ranked.explanation.winner_reason,
                WinnerReason::ForcedLanguage
            );
        }
    }
}

#[test]
fn language_switches_remove_candidates_evidence_and_remembered_origins() {
    let mut engine = engine(Settings::default());
    for (keys, text) in [
        ("shiberu", "食べる"),
        ("arubaito", "Arbeit"),
        ("konpyuuta", "コンピューター"),
    ] {
        let candidates = engine.candidates(query(keys, "これは"));
        let candidate = candidates.iter().find(|entry| entry.text == text).unwrap();
        engine.record_selection(SelectionFeedback {
            keys,
            candidate,
            allow_learning: true,
        });
    }
    for (japanese, english) in [(false, true), (true, false), (false, false)] {
        engine.update_settings(Settings {
            languages: fusion_core::LanguageOptions { japanese, english },
            ..Settings::default()
        });
        for keys in [
            "tsunami",
            "nihongo",
            "sumaho",
            "shiberu",
            "internal",
            "computer",
            "arubaito",
            "konpyuuta",
            "zhongguo",
        ] {
            let result = engine.candidate_list(keys, "これは", RankingOptions::default());
            assert_eq!(
                result.explanation.languages.len(),
                1 + usize::from(japanese) + usize::from(english)
            );
            if !japanese {
                assert!(result.lanes.ja.is_empty());
                assert_ne!(result.explanation.context_language, Language::Japanese);
            }
            if !english {
                assert!(result.lanes.en.is_empty());
            }
            for origin in result.candidates.iter().flat_map(Candidate::origins) {
                assert!(japanese || origin.language != Language::Japanese, "{keys}");
                assert!(
                    english || matches!(origin.language, Language::Chinese | Language::Japanese),
                    "{keys}"
                );
                if origin.language == Language::Japanese && !english {
                    assert!(origin.annotation.is_none(), "{keys}");
                }
            }
            if !japanese {
                assert!(
                    result
                        .candidates
                        .iter()
                        .all(|entry| !matches!(entry.text.as_str(), "食べる" | "Arbeit"))
                );
            }
        }
        assert_eq!(engine.candidates(query("zhongguo", ""))[0].text, "中国");
        for (keys, text) in [("yyds", "永远的神"), ("xswl", "笑死我了")] {
            let result =
                engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
            assert_eq!(result.candidates[0].text, text);
            assert_eq!(result.candidates[0].language, Language::Chinese);
        }
        if english {
            assert_eq!(engine.candidates(query("computer", ""))[0].text, "computer");
        } else {
            for keys in ["lol", "orz"] {
                let result =
                    engine.candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0);
                assert!(result.lanes.en.is_empty());
                assert!(result.candidates.iter().take(3).any(|entry| {
                    entry.text == keys
                        && entry.language == Language::Other
                        && entry.source == CandidateSource::Abbreviation
                }));
            }
        }
    }
}

#[test]
fn reports_distinctive_spelling_and_uppercase() {
    let engine = engine(Settings::default());
    for (keys, index, signal) in [
        ("zhongguo", 0, SignalKind::ChineseSpelling),
        ("kya", 1, SignalKind::JapaneseSpelling),
        ("katta", 1, SignalKind::JapaneseSpelling),
        ("night", 2, SignalKind::EnglishSpelling),
        ("Tokyo", 2, SignalKind::Uppercase),
    ] {
        let ranked = engine.ranked_candidates(query(keys, ""), RankingOptions::default());
        let language = &ranked.explanation.languages[index];
        assert_eq!(ranked.candidates[0].language, language.language, "{keys}");
        assert!(language.signals.iter().any(|s| s.kind == signal), "{keys}");
    }
}

#[test]
fn cli_explain_prints_order_and_serialized_signals() {
    let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
        .args([
            "candidates",
            "--context",
            "これは",
            "--explain",
            "--limit",
            "3",
            "made",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("Ranked candidates\n1. まで [Japanese]"));
    let (_, json) = stdout.split_once("\n{").unwrap();
    let explanation: serde_json::Value = serde_json::from_str(&format!("{{{json}")).unwrap();
    assert_eq!(explanation["context_language"], "ja");
    assert_eq!(explanation["language_order"][0], "ja");
    assert!(
        explanation["languages"][1]["signals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|signal| signal["kind"] == "context")
    );
    assert_eq!(explanation["placements"][0], "winning_language");
}

#[test]
fn ranking_feedback_for_mixed_japanese_and_common_chinese() {
    for (mode, keys) in [
        (
            InputMode::FullPinyin,
            ["yongru", "chengru", "xiaosi", "xiaou"],
        ),
        (
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            ["ysru", "igru", "xnsi", "xnu"],
        ),
    ] {
        let engine = engine(Settings {
            input_mode: mode,
            ..Settings::default()
        });
        let [yongru, chengru, xiaosi, xiaou] = keys.map(|keys| engine.candidates(query(keys, "")));
        assert_eq!(top(&yongru, 2), ["涌入", "踊る"]);
        assert_eq!(chengru[0].source, CandidateSource::MixedReading);
        assert_eq!(xiaosi[0].text, "笑死");
        assert!(top(&xiaosi, 3).contains(&"小四"));
        assert!(
            xiaosi
                .iter()
                .take(3)
                .all(|c| !matches!(c.text.as_str(), "姣麗" | "小祠"))
        );
        assert!(top(&xiaou, if keys[3] == "xnu" { 1 } else { 3 }).contains(&"笑う"));
        for list in [&yongru, &chengru, &xiaosi, &xiaou] {
            assert!(list.iter().all(|c| c.source != CandidateSource::RawInput));
        }
    }
    let engine = engine(Settings::default());
    for (keys, text) in [
        ("woxiang", "我想"),
        ("tashuo", "他说"),
        ("wozai", "我在"),
        ("haode", "好的"),
        ("nishi", "你是"),
        ("women", "我们"),
        ("zhongguo", "中国"),
        ("nihao", "你好"),
    ] {
        let ranked = engine.ranked_candidates(query(keys, ""), RankingOptions::default());
        assert_eq!(ranked.candidates[0].text, text);
        assert!(
            ranked
                .candidates
                .iter()
                .filter(|c| c.language == Language::Chinese)
                .zip(&ranked.lanes.zh)
                .all(|(actual, expected)| actual.text == expected.text)
        );
    }
}

#[test]
fn romaji_spelling_and_fallbacks_win_in_all_three_schemes() {
    for mode in [
        InputMode::FullPinyin,
        InputMode::Shuangpin {
            scheme_id: "xiaohe".into(),
        },
        InputMode::Shuangpin {
            scheme_id: "weiruan".into(),
        },
    ] {
        let engine = engine(Settings {
            input_mode: mode,
            ..Settings::default()
        });
        for (keys, first) in [
            ("nakano", "中野"),
            ("tanaka", "田中"),
            ("yamada", "山田"),
            ("shinjuku", "新宿"),
            ("ikebukuro", "池袋"),
            ("arigatou", "ありがとう"),
            ("nakerebanaranai", "なければならない"),
        ] {
            let ranked = engine.ranked_candidates(query(keys, ""), RankingOptions::default());
            assert_eq!(ranked.candidates[0].text, first, "{keys}");
            if keys == "yamada" {
                assert!(
                    ranked
                        .lanes
                        .ja
                        .iter()
                        .all(|c| !matches!(c.text.as_str(), "YAMADA" | "Yamada"))
                );
            } else if keys == "nakerebanaranai" {
                assert_eq!(
                    top(&ranked.candidates, 2),
                    ["なければならない", "ナケレバナラナイ"]
                );
            }
        }
    }
    let no_dict = Engine::new(Settings::default());
    assert_eq!(
        top(&no_dict.candidates(query("fa-", "")), 2),
        ["ファー", "ふぁー"]
    );
}

#[test]
fn chinese_sentences_and_english_words_rank_in_all_three_schemes() {
    for (mode, keys) in [
        (
            InputMode::FullPinyin,
            ["nihaoshijie", "woxiangquchifan", "jintiantianqihenhao"],
        ),
        (
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            ["nihcuijp", "woxlquiifj", "jbtmtmqihfhc"],
        ),
        (
            InputMode::Shuangpin {
                scheme_id: "weiruan".into(),
            },
            ["nihkuijx", "woxdquiifj", "jntmtmqihfhk"],
        ),
    ] {
        let engine = engine(Settings {
            input_mode: mode,
            ..Settings::default()
        });
        for (keys, text) in keys
            .into_iter()
            .zip(["你好世界", "我想去吃饭", "今天天气很好"])
        {
            let candidates = engine.candidates(query(keys, ""));
            assert_eq!(candidates[0].text, text, "{keys}");
            assert!(
                candidates.iter().all(|c| c.source != CandidateSource::Kana),
                "{keys}"
            );
        }
        let name = engine.candidates(query("name", ""));
        assert_eq!(name[0].text, "那么");
        assert_eq!(name[3].text, "name");
        for keys in [
            "some",
            "come",
            "home",
            "since",
            "who",
            "into",
            "time",
            "take",
            "same",
            "came",
            "more",
            "here",
            "are",
            "sure",
            "idea",
            "watch",
            "fire",
            "win",
            "one",
            "computer",
            "internal",
            "diversity",
        ] {
            let candidates = engine.candidates(query(keys, ""));
            assert_eq!(candidates[0].text, keys);
            assert_eq!(candidates[0].language, Language::English, "{keys}");
        }
        assert_eq!(
            top(&engine.candidates(query("idea", "")), 2),
            ["idea", "アイデア"]
        );
        for (keys, japanese) in [
            ("tsunami", "津波"),
            ("sushi", "寿司"),
            ("konpyuuta", "コンピューター"),
            ("arubaito", "アルバイト"),
        ] {
            assert_eq!(
                engine.candidates(query(keys, ""))[0].text,
                japanese,
                "{keys}"
            );
        }
        for keys in ["d", "a", "i"] {
            let candidates = engine.candidates(query(keys, ""));
            if keys == "d" {
                assert_eq!(candidates[0].text, "的");
            }
            assert!(
                candidates.iter().all(|c| c.language != Language::English),
                "{keys}"
            );
        }
        for keys in ["nakano", "tanaka", "yamada", "shinjuku", "ikebukuro"] {
            assert!(
                engine
                    .candidates(query(keys, ""))
                    .iter()
                    .all(|c| c.text != keys),
                "{keys}"
            );
        }
        assert_eq!(engine.candidates(query("Nakano", ""))[0].text, "Nakano");
        assert!(!top(&engine.candidates(query("comp", "")), 9).contains(&"computer"));
        assert!(top(&engine.candidate_lanes(query("comp", "")).en, 9).contains(&"computer"));
        let forced = engine.ranked_candidates(
            query("comp", ""),
            RankingOptions {
                forced_language: Some(Language::English),
                ..RankingOptions::default()
            },
        );
        assert!(top(&forced.candidates, 9).contains(&"computer"));
        for (keys, contraction) in [("dont", "don't"), ("im", "I'm"), ("don't", "don't")] {
            assert_eq!(engine.candidates(query(keys, ""))[0].text, contraction);
        }
    }

    let xiaohe = engine(Settings {
        input_mode: InputMode::Shuangpin {
            scheme_id: "xiaohe".into(),
        },
        ..Settings::default()
    });
    let why = xiaohe.candidates(query("wwufme", ""));
    assert_eq!(why[0].text, "为什么");
    assert!(why.iter().all(|c| c.language != Language::English));
}

#[test]
fn english_completions_activate_without_chinese_or_japanese_candidates() {
    let mut settings = Settings::default();
    settings.languages.japanese = false;
    let pack = DictionaryPack::fixtures().unwrap();
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(DictionarySet::new(pack.views().get(Kind::English)).unwrap());
    assert!(top(&engine.candidates(query("comp", "")), 9).contains(&"computer"));
    let words = engine.candidates(query("work", ""));
    assert_eq!(words[0].text, "work");
    assert!(
        words[1..]
            .iter()
            .any(|c| c.source == CandidateSource::DictionaryPrefix)
    );
    assert!(
        words[1..]
            .windows(2)
            .all(|pair| pair[0].score >= pair[1].score)
    );
}

#[test]
fn english_original_pairs_and_raw_input_respect_user_choice() {
    let mut engine = engine(Settings::default());
    for (keys, pair) in [
        ("internal", ["internal", "インターナル"]),
        ("computer", ["computer", "コンピューター"]),
        ("tsunami", ["津波", "tsunami"]),
        ("konpyuuta", ["コンピューター", "computer"]),
        ("arubaito", ["アルバイト", "Arbeit"]),
    ] {
        assert_eq!(top(&engine.candidates(query(keys, "")), 2), pair);
    }
    let in_japanese = engine.candidates(query("computer", "これは"));
    assert_eq!(in_japanese[0].text, "コンピューター");
    engine.record_selection(SelectionFeedback {
        keys: "computer",
        candidate: &in_japanese[0],
        allow_learning: true,
    });
    assert_eq!(
        engine.candidates(query("computer", ""))[0].text,
        "コンピューター"
    );

    assert_eq!(engine.candidates(query("Tokyo", ""))[0].text, "Tokyo");
    assert_eq!(
        Engine::new(Settings::default()).candidates(query("xyzxyz", ""))[0].source,
        CandidateSource::RawInput
    );
    assert!(
        !engine
            .candidates(query("yongru", ""))
            .iter()
            .any(|c| c.text == "yongru")
    );
    let forced = engine.ranked_candidates(
        query("yongru", ""),
        RankingOptions {
            forced_language: Some(Language::English),
            ..RankingOptions::default()
        },
    );
    assert_eq!(forced.candidates[0].source, CandidateSource::RawInput);
    assert_eq!(engine.raw_input_candidate("yongru").unwrap().text, "yongru");
    assert!(
        engine
            .candidate_lanes(query("xn", ""))
            .en
            .iter()
            .all(|c| c.source == CandidateSource::RawInput)
    );

    let mut settings = Settings::default();
    settings.ranking.english_before_original_loanword = false;
    engine.update_settings(settings);
    assert_eq!(
        engine.candidates(query("internal", ""))[0].text,
        "インターナル"
    );
}

#[test]
fn pinyin_only_variants_follow_chinese_and_identical_candidates_share_origins() {
    for (mode, structure, china) in [
        (InputMode::FullPinyin, "jiegou", "zhongguo"),
        (
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            "jpgz",
            "vsgo",
        ),
    ] {
        let mut engine = engine(Settings {
            input_mode: mode,
            ..Settings::default()
        });
        let ranked = engine.ranked_candidates(query(structure, ""), RankingOptions::default());
        assert_eq!(top(&ranked.candidates, 2), ["结构", "解构"]);
        assert_eq!(ranked.candidates[3].text, "結構");
        assert_eq!(
            ranked.explanation.placements[3],
            PlacementReason::JapaneseVariant
        );
        let forced = RankingOptions {
            forced_language: Some(Language::Japanese),
            ..RankingOptions::default()
        };
        assert_eq!(
            engine
                .ranked_candidates(query(structure, ""), forced)
                .candidates[0]
                .text,
            "結構"
        );
        assert_eq!(
            engine.candidates(query(structure, "これは"))[0].text,
            "結構"
        );

        let ranked = engine.ranked_candidates(query(china, ""), RankingOptions::default());
        assert_eq!(ranked.candidates[0].text, "中国");
        assert!(!ranked.candidates.iter().any(|c| c.text.contains('國')));
        assert_eq!(
            ranked
                .candidates
                .iter()
                .map(|c| &c.text)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            ranked.candidates.len()
        );
        assert!(
            ranked.candidates[0]
                .origins()
                .any(|origin| origin.language == Language::Japanese
                    && origin.reading == "ちゅうごく"
                    && origin.source == CandidateSource::PinyinOnly)
        );
        assert!(
            !ranked.explanation.languages[1]
                .signals
                .iter()
                .any(|signal| matches!(
                    signal.kind,
                    SignalKind::DictionaryWord | SignalKind::MixedReading
                ))
        );
        engine.record_selection(SelectionFeedback {
            keys: china,
            candidate: &ranked.candidates[0],
            allow_learning: true,
        });
        let learned = engine.ranked_candidates(query(china, "これは"), forced);
        assert_eq!(learned.candidates[0].text, "中国");
        for lane in &learned.explanation.languages[..2] {
            assert!(
                lane.signals
                    .iter()
                    .any(|signal| signal.kind == SignalKind::SelectionHistory)
            );
        }
    }
}
