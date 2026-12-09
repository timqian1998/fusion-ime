use super::*;

const LOOSE_BUDGET: Budget = Budget {
    p95_ms: 10_000.0,
    max_ms: 10_000.0,
    per_key_p50_ms: 10_000.0,
};

#[test]
fn inputs_keep_spaces_context_and_scheme() {
    let inputs =
        parse_inputs("# sample\r\nall\ti like sushi\r\nquanpin\tzhongguo\t\"computer \"\r\n")
            .unwrap();
    assert_eq!(inputs[0].keys, "i like sushi");
    assert_eq!(inputs[1].context, "computer ");
    assert!(applies(&inputs[0], Scheme::Xiaohe));
    assert!(!applies(&inputs[1], Scheme::Xiaohe));
    assert!(parse_inputs("other\ttext").unwrap_err().contains(":1:"));
    assert!(parse_inputs("all\t").is_err());
    assert!(parse_inputs("all\tkeys\tnot-json").is_err());
    assert!(parse_inputs("all\tkeys\t42").is_err());
    assert!(parse_inputs("all\tkeys\nall\tkeys").is_err());
    assert!(parse_inputs("quanpin\tkeys").is_err());
    let defaults = parse_inputs(INPUTS).unwrap();
    for scheme in [Scheme::Quanpin, Scheme::Xiaohe] {
        assert!(defaults.iter().any(|input| {
            applies(input, scheme) && input.keys.len() > 30 && !input.keys.contains(' ')
        }));
    }
}

#[test]
fn percentiles_use_nearest_rank() {
    let values: Vec<_> = (1..=20).map(f64::from).collect();
    assert_eq!(nearest_rank(&values, 50), 10.0);
    assert_eq!(nearest_rank(&values, 95), 19.0);
    assert_eq!(nearest_rank(&values[..3], 50), 2.0);
    assert_eq!(nearest_rank(&values[..1], 95), 1.0);
}

#[test]
fn guard_includes_long_compositions_and_unfinished_quanpin() {
    let inputs = parse_inputs(INPUTS).unwrap();
    let engine = Engine::new(Settings::default());
    for length in [64, 96, 128] {
        let input = inputs
            .iter()
            .find(|input| input.scheme == Some(Scheme::Quanpin) && input.keys.len() == length)
            .unwrap();
        let lattice = engine.parse_pinyin(&input.keys).unwrap();
        assert!(lattice.top_paths(1)[0].cost > 0, "{}", input.keys);
    }
    for scheme in [Scheme::Xiaohe, Scheme::Weiruan] {
        assert!(
            inputs
                .iter()
                .any(|input| input.scheme == Some(scheme) && input.keys.len() == 128)
        );
    }
}

#[test]
fn budgets_are_inclusive_and_catch_a_single_repeated_slow_position() {
    let budget = parse_budget(BUDGET).unwrap();
    assert!(parse_budget(r#"{"p95_ms":0,"max_ms":80,"per_key_p50_ms":25}"#).is_err());
    assert!(parse_budget(r#"{"p95_ms":20,"max_ms":80}"#).is_err());
    let inputs = parse_inputs("all\tzhongguodezhongguodxyz").unwrap();
    let cases = [&inputs[0]];
    let mut samples = vec![vec![1.0; 12]; inputs[0].keys.len()];
    samples[8] = vec![31.7; 12];
    let attempt = summarize(&cases, vec![samples], budget);
    assert_eq!(attempt.stats.p95_ms, 1.0);
    assert_eq!(attempt.stats.max_ms, 31.7);
    assert_eq!(attempt.highest_key_p50.position, 9);
    assert_eq!(attempt.slowest_keys[0].position, 9);
    assert_eq!(attempt.violations, ["per-key P50 31.70 ms > 25.00 ms"]);

    let mut peak = attempt.highest_key_p50;
    peak.p50_ms = 25.0;
    let mut stats = Stats {
        p50_ms: 1.0,
        p95_ms: 20.0,
        max_ms: 80.0,
    };
    assert!(budget.violations(stats, &peak).is_empty());
    stats.p95_ms = 20.01;
    stats.max_ms = 80.01;
    assert_eq!(budget.violations(stats, &peak).len(), 2);
}

#[test]
fn retries_only_a_failed_combination_and_uses_the_second_result() {
    let inputs = parse_inputs("all\tco").unwrap();
    let cases = [&inputs[0]];
    for (times, expected_attempts, passes) in [
        ([1.0, 31.7], 1, true),
        ([31.7, 1.0], 2, true),
        ([31.7, 45.0], 2, false),
    ] {
        let mut times = times.into_iter();
        let attempts = measure_with_retry("quanpin/all", || {
            let ms = times.next().unwrap();
            summarize(
                &cases,
                vec![vec![vec![ms; 3]; 2]],
                parse_budget(BUDGET).unwrap(),
            )
        });
        assert_eq!(attempts.len(), expected_attempts);
        assert_eq!(attempts.last().unwrap().violations.is_empty(), passes);
    }
}

#[test]
fn fixtures_replay_each_position_and_exclude_warmups() {
    let pack = DictionaryPack::fixtures().unwrap();
    let inputs = parse_inputs("all\tco\nxiaohe\txnhe\nquanpin\tzhongguo\t\"computer \"").unwrap();
    for (scheme, expected_keys) in [(Scheme::Quanpin, 10), (Scheme::Xiaohe, 6)] {
        let combination = benchmark(&pack, &inputs, scheme, Languages::All, LOOSE_BUDGET);
        assert_eq!(combination.attempts.len(), 1);
        let attempt = combination.final_attempt();
        assert_eq!(attempt.samples, SAMPLES * expected_keys);
        assert_eq!(attempt.slowest_keys.len(), 5);
        assert!(attempt.violations.is_empty());
        assert!(attempt.stats.max_ms >= attempt.stats.p95_ms);
        for key in &attempt.slowest_keys {
            assert_eq!(char::from(key.input.as_bytes()[key.position - 1]), key.key);
        }
    }
}

#[test]
#[ignore = "release latency benchmark with the full dictionaries and a populated temporary journal"]
fn learned_phrases_pass_keystroke_budget() {
    use fusion_core::{
        Candidate, CandidateSource, Language, Query, SelectionFeedback, ranking::LearningKind,
    };

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            for name in ["memory.log", "memory.log.lock", "memory.log.tmp"] {
                let _ = fs::remove_file(self.0.join(name));
            }
            let _ = fs::remove_dir(&self.0);
        }
    }

    let home = PathBuf::from(env::var_os("FUSION_IME_HOME").expect("load scripts/env first"));
    let pack = DictionaryPack::load(&home.join("dict")).unwrap();
    let budget = parse_budget(BUDGET).unwrap();
    let mut inputs = parse_inputs(INPUTS).unwrap();
    const UNITS: [(&str, &str, &str); 7] = [
        ("中", "zhong", "vs"),
        ("国", "guo", "go"),
        ("人", "ren", "rf"),
        ("民", "min", "mb"),
        ("共", "gong", "gs"),
        ("和", "he", "he"),
        ("好", "hao", "hc"),
    ];
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    for (scheme, active_keys) in [
        (Scheme::Quanpin, "zhongguorenmin"),
        (Scheme::Xiaohe, "vsgorfmb"),
    ] {
        inputs.push(Input {
            scheme: Some(scheme),
            keys: active_keys.into(),
            context: String::new(),
        });
        let path = home.join(format!(
            ".phrase-latency-{timestamp}-{}-{}",
            std::process::id(),
            scheme.id()
        ));
        fs::create_dir(&path).unwrap();
        let scratch = Scratch(path);
        let journal = scratch.0.join("memory.log");
        let open = || {
            let mut engine = Engine::new(Settings {
                input_mode: scheme.input_mode(),
                ..Settings::default()
            });
            engine.attach_dictionaries(pack.views());
            engine.set_memory_file(Some(&journal)).unwrap();
            engine
        };
        let mut engine = open();
        for i in 0..320 {
            let n = UNITS.len();
            let parts = [UNITS[i / (n * n)], UNITS[i / n % n], UNITS[i % n]];
            let keys: String = parts
                .iter()
                .map(|&(_, full, xiaohe)| {
                    if scheme == Scheme::Quanpin {
                        full
                    } else {
                        xiaohe
                    }
                })
                .collect();
            let candidate = Candidate {
                text: parts.iter().map(|&(text, _, _)| text).collect(),
                reading: parts.map(|(_, full, _)| full).join(" "),
                language: Language::Chinese,
                source: CandidateSource::UserDictionary,
                score: 0.0,
                covered_keys: keys.len(),
                annotation: None,
                alternate_origins: Vec::new(),
            };
            engine
                .try_record_selection(
                    SelectionFeedback {
                        keys: &keys,
                        candidate: &candidate,
                        allow_learning: true,
                    },
                    None,
                )
                .unwrap();
        }
        drop(engine);
        let mut engine = open();
        let count = engine
            .ranking_memory()
            .learning_entries()
            .iter()
            .filter(|entry| matches!(entry.kind, LearningKind::Word))
            .count();
        assert_eq!(count, 320);
        let active = Query {
            keys: active_keys,
            context_before_cursor: "",
            limit: 9,
        };
        let cold = {
            let mut cold = Engine::new(Settings {
                input_mode: scheme.input_mode(),
                ..Settings::default()
            });
            cold.attach_dictionaries(pack.views());
            cold.candidates(active)
        };
        assert_ne!(
            engine.candidates(active),
            cold,
            "benchmark must exercise learned lattice paths"
        );
        let attempts = measure_with_retry(scheme.id(), || {
            measure(&mut engine, &inputs, scheme, budget)
        });
        let result = attempts.last().unwrap();
        println!(
            "{}: {count} words, {} samples, P50 {:.2} ms, P95 {:.2} ms, max {:.2} ms, highest key P50 {:.2} ms",
            scheme.id(),
            result.samples,
            result.stats.p50_ms,
            result.stats.p95_ms,
            result.stats.max_ms,
            result.highest_key_p50.p50_ms
        );
        assert!(result.violations.is_empty(), "{:?}", result.violations);
    }
}
