use std::process::Command;

use fusion_cli::DictionaryPack;
use fusion_core::{
    CandidateSource, Engine, Language, Query, Settings,
    prediction::PredictionQuery,
    ranking::{PlacementReason, RankingOptions},
};

fn request(committed: &str, language: Language) -> PredictionQuery<'_> {
    PredictionQuery {
        committed,
        language,
        context_before_cursor: "",
        limit: 5,
        private_input: false,
    }
}

#[test]
fn predicts_only_in_the_commit_language_and_respects_context_boundaries() {
    let pack = DictionaryPack::fixtures().unwrap();
    let mut settings = Settings::default();
    settings.prediction.after_commit = true;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(pack.views());
    for (word, language, expected) in [
        ("我们", Language::Chinese, &["的", "是", "一起"][..]),
        ("人民", Language::Chinese, &["生活"]),
        ("ありがとう", Language::Japanese, &["ございます", "ね"]),
        ("おはよう", Language::Japanese, &["ございます"]),
        ("よろしく", Language::Japanese, &["お願いします"]),
        ("THANK", Language::English, &["you", "god"]),
        ("good", Language::English, &["morning", "luck"]),
        ("see", Language::English, &["you"]),
    ] {
        let predictions = engine.predict(request(word, language));
        assert_eq!(
            predictions
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(
            predictions
                .iter()
                .all(|p| p.language == language && p.memory_boost == 0.0)
        );
        assert!(
            (predictions
                .iter()
                .map(|p| p.bigram_probability)
                .sum::<f32>()
                - 1.0)
                .abs()
                < 1e-6
        );
    }
    let chinese = request("国", Language::Chinese);
    for context in ["前文。中", "前文。中国"] {
        assert_eq!(
            engine.predict(PredictionQuery {
                context_before_cursor: context,
                ..chinese
            })[0]
                .text,
            "人民"
        );
    }
    for context in ["中，", "中，国"] {
        assert!(
            engine
                .predict(PredictionQuery {
                    context_before_cursor: context,
                    ..chinese
                })
                .is_empty()
        );
    }
    for query in [
        request("thank.", Language::English),
        request("nonsenseword", Language::English),
        request("thanks2", Language::English),
        request("thank", Language::Japanese),
    ] {
        assert!(engine.predict(query).is_empty());
    }
}

#[test]
fn disabled_languages_do_not_predict_even_with_attached_bigrams() {
    let pack = DictionaryPack::fixtures().unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(pack.views());
    for (japanese, english) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut settings = Settings {
            languages: fusion_core::LanguageOptions { japanese, english },
            ..Settings::default()
        };
        settings.prediction.after_commit = true;
        engine.update_settings(settings);
        assert_eq!(
            !engine
                .predict(request("ありがとう", Language::Japanese))
                .is_empty(),
            japanese
        );
        assert_eq!(
            !engine
                .predict(request("thank", Language::English))
                .is_empty(),
            english
        );
        assert!(
            !engine
                .predict(request("我们", Language::Chinese))
                .is_empty()
        );
    }
}

#[test]
fn session_memory_reranks_across_the_result_limit_and_private_input_is_ignored() {
    let pack = DictionaryPack::fixtures().unwrap();
    let mut settings = Settings::default();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(pack.views());
    let good = PredictionQuery {
        limit: 1,
        ..request("good", Language::English)
    };
    assert!(engine.predict(good).is_empty());
    for _ in 0..20 {
        engine.record_prediction_selection(good, "luck", Language::English);
    }
    settings.prediction.after_commit = true;
    engine.update_settings(settings);
    let private = PredictionQuery {
        private_input: true,
        ..good
    };
    assert!(engine.predict(private).is_empty());
    for _ in 0..20 {
        engine.record_prediction_selection(private, "luck", Language::English);
        engine.record_prediction_selection(good, "luck", Language::Chinese);
    }
    assert_eq!(engine.predict(good)[0].text, "morning");
    for _ in 0..5 {
        engine.record_prediction_selection(good, "luck", Language::English);
    }
    let learned = &engine.predict(good)[0];
    assert_eq!(learned.text, "luck");
    assert!(learned.score() > learned.bigram_probability);
    let chinese = PredictionQuery {
        limit: 1,
        ..request("我们", Language::Chinese)
    };
    for _ in 0..32 {
        engine.record_prediction_selection(chinese, "一起", Language::Chinese);
    }
    assert_eq!(engine.predict(chinese)[0].text, "一起");

    let mut independent_settings = Settings::default();
    independent_settings.prediction.after_commit = true;
    let mut independent = Engine::new(independent_settings);
    independent.attach_dictionaries(pack.views());
    assert_eq!(independent.predict(good)[0].text, "morning");
    assert_eq!(independent.predict(chinese)[0].text, "的");
}

#[test]
fn long_words_use_the_last_first_page_slot_without_affecting_recognition() {
    let pack = DictionaryPack::fixtures().unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(pack.views());
    for (keys, expected) in [("zhonghua", "中华人民共和国"), ("yishengyi", "一生一世")] {
        let query = Query {
            keys,
            context_before_cursor: "",
            limit: 12,
        };
        engine.update_settings(Settings::default());
        let with = engine.ranked_candidates(query, RankingOptions::default());
        let long_words = with
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| c.source == CandidateSource::LongWordPrediction)
            .collect::<Vec<_>>();
        assert_eq!(long_words.len(), 1);
        let (position, candidate) = long_words[0];
        assert_eq!(position, 8);
        assert_eq!(candidate.text, expected);
        assert_eq!(
            with.explanation.placements[position],
            PlacementReason::LongWordPrediction
        );
        let mut settings = Settings::default();
        settings.prediction.long_word = false;
        engine.update_settings(settings);
        let without = engine.ranked_candidates(query, RankingOptions::default());
        assert_eq!(with.candidates[..8], without.candidates[..8]);
        assert_eq!(
            with.explanation.language_order,
            without.explanation.language_order
        );
        assert_eq!(
            with.explanation.winner_reason,
            without.explanation.winner_reason
        );
        assert_eq!(
            with.explanation.exact_match_lanes,
            without.explanation.exact_match_lanes
        );
    }

    engine.update_settings(Settings::default());
    for keys in ["zhong", "zhh", "zhongh", "ysyi"] {
        assert!(
            engine
                .candidates(Query {
                    keys,
                    context_before_cursor: "",
                    limit: 12
                })
                .iter()
                .all(|candidate| candidate.source != CandidateSource::LongWordPrediction),
            "{keys}"
        );
    }
    let mut strict = Settings::default();
    strict.prediction.long_word_min_frequency_ppb = 1_000_000;
    engine.update_settings(strict);
    assert!(
        engine
            .candidates(Query {
                keys: "zhonghua",
                context_before_cursor: "",
                limit: 12
            })
            .iter()
            .all(|candidate| candidate.source != CandidateSource::LongWordPrediction)
    );
}

#[test]
fn cli_displays_the_fixture_and_score_breakdown() {
    let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
        .args([
            "predict",
            "--after",
            "ありがとう",
            "--lang",
            "ja",
            "--limit",
            "1",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("bigram_probability\tmemory_boost\tcorpus_count"));
    assert!(text.contains("ございます\t"));
}
