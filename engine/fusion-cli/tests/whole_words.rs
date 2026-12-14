use std::{
    collections::HashSet,
    env, fs,
    io::{BufRead, BufReader, BufWriter, Write},
    path::PathBuf,
    time::Instant,
};

use fusion_cli::DictionaryPack;
use fusion_core::{
    CandidateSource, Engine, InputMode, Language, LanguageOptions, Settings, candidates::page_range,
};
use fusion_session::{Context, Key, Modifiers, Session};

#[test]
#[ignore = "batch driver for tools.data.verify_whole_words"]
fn whole_word_probe() {
    let path = |name| PathBuf::from(env::var_os(name).expect(name));
    let requests = BufReader::new(fs::File::open(path("FUSION_WORD_PROBE_INPUT")).unwrap());
    let mut output = BufWriter::new(fs::File::create(path("FUSION_WORD_PROBE_OUTPUT")).unwrap());
    let pack = DictionaryPack::load(&path("FUSION_WORD_PROBE_DICT")).unwrap();
    let mut engines = ["quanpin", "xiaohe", "weiruan"].map(|scheme| {
        [false, true].map(|all| {
            let mut engine = Engine::new(Settings {
                input_mode: if scheme == "quanpin" {
                    InputMode::FullPinyin
                } else {
                    InputMode::Shuangpin {
                        scheme_id: scheme.into(),
                    }
                },
                languages: LanguageOptions {
                    japanese: all,
                    english: all,
                },
                ..Settings::default()
            });
            engine.attach_dictionaries(pack.views());
            engine
        })
    });
    for request in requests.lines() {
        let request = request.unwrap();
        let [scheme, keys, languages, mode]: [&str; 4] =
            request.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let scheme = ["quanpin", "xiaohe", "weiruan"]
            .iter()
            .position(|&name| name == scheme)
            .unwrap();
        let engine = &mut engines[scheme][usize::from(languages == "all")];
        let options = Default::default();
        let value = if mode == "paging" {
            serde_json::json!(page_turn_times(engine, keys))
        } else if mode == "sample" {
            let full = engine.candidate_list(keys, "", options).candidates;
            let page_size = engine.settings().ranking.page_size;
            let pages: Vec<_> = (0..2)
                .map(|page| &full[page_range(&full, page, page_size)])
                .collect();
            serde_json::json!({"pages": pages, "candidates": full})
        } else {
            let full = engine.candidate_list(keys, "", options).candidates;
            serde_json::json!(full.iter().map(|entry| &entry.text).collect::<Vec<_>>())
        };
        serde_json::to_writer(&mut output, &value).unwrap();
        writeln!(output).unwrap();
    }
    output.flush().unwrap();
}

fn page_turn_times(engine: &mut Engine<'_>, keys: &str) -> Vec<u64> {
    let mut session = Session::default();
    let context = Context {
        before: Some(""),
        allow_learning: false,
    };
    let mut press = |key| {
        let start = Instant::now();
        let view = session.key(engine, key, Modifiers::default(), context);
        assert!(view.handled);
        start.elapsed().as_nanos() as u64
    };
    for c in keys.chars() {
        press(Key::Character(c));
    }
    let mut timings = Vec::new();
    for _ in 0..40 {
        timings.push(press(Key::PageDown));
        timings.push(press(Key::PageUp));
    }
    timings.drain(..4);
    timings
}

#[test]
#[ignore = "requires the complete dictionaries under FUSION_IME_HOME/dict"]
fn full_dictionary_whole_words_and_pages() {
    let home = PathBuf::from(env::var_os("FUSION_IME_HOME").expect("load scripts/env first"));
    let pack = DictionaryPack::load(&home.join("dict")).unwrap();
    let examples: [([&str; 3], &[&str]); 4] = [
        (
            ["jishi", "jiui", "jiui"],
            &[
                "即时", "既是", "即是", "计时", "几时", "纪实", "急事", "基石", "技师", "集市",
                "记事",
            ],
        ),
        (
            ["shishi", "uiui", "uiui"],
            &["实时", "十时", "适时", "逝世", "史诗", "时事", "史实"],
        ),
        (
            ["yishi", "yiui", "yiui"],
            &["一时", "已是", "医师", "遗失", "以示"],
        ),
        (
            ["xiaoshu", "xnuu", "xcuu"],
            &["小鼠", "小数", "小树", "笑鼠"],
        ),
    ];
    let words_with_name_evidence: [([&str; 3], &[&str]); 6] = [
        (["anli", "anli", "ojli"], &["案例", "安利"]),
        (["gezi", "gezi", "gezi"], &["鸽子"]),
        (["jiaozi", "jnzi", "jczi"], &["饺子"]),
        (["zhoumo", "vzmo", "vbmo"], &["周末"]),
        (["gaoxing", "gcxk", "gkx;"], &["高兴"]),
        (["fanqie", "fjqp", "fjqx"], &["番茄"]),
    ];
    let context = Context {
        before: Some(""),
        allow_learning: false,
    };
    for (index, scheme) in ["quanpin", "xiaohe", "weiruan"].into_iter().enumerate() {
        for all in [false, true] {
            let mut engine = Engine::new(Settings {
                input_mode: if index == 0 {
                    InputMode::FullPinyin
                } else {
                    InputMode::Shuangpin {
                        scheme_id: scheme.into(),
                    }
                },
                languages: LanguageOptions {
                    japanese: all,
                    english: all,
                },
                ..Settings::default()
            });
            engine.attach_dictionaries(pack.views());
            for (keys, wanted) in words_with_name_evidence {
                let keys = keys[index];
                let list = engine
                    .candidate_list(keys, "", Default::default())
                    .candidates;
                let first_character = list
                    .iter()
                    .position(|entry| {
                        entry.language == Language::Chinese && entry.text.chars().count() == 1
                    })
                    .unwrap();
                for word in wanted {
                    assert!(
                        list[..first_character]
                            .iter()
                            .any(|entry| entry.text == *word),
                        "{scheme}/{keys}/{all}/{word}"
                    );
                    assert_eq!(list.iter().filter(|entry| entry.text == *word).count(), 1);
                }
            }
            if index < 2 {
                let list = engine
                    .candidate_list("yyds", "", Default::default())
                    .candidates;
                if index == 0 {
                    assert_eq!(list[0].text, "永远的神");
                } else {
                    assert_eq!(list[0].text, "运动");
                    assert_eq!(list[1].text, "永远的神");
                }
            }
            for (case, (keys, wanted)) in examples.iter().enumerate() {
                let keys = keys[index];
                let list = engine
                    .candidate_list(keys, "", Default::default())
                    .candidates;
                assert_eq!(
                    list.len(),
                    list.iter()
                        .map(|entry| &entry.text)
                        .collect::<HashSet<_>>()
                        .len(),
                    "{scheme}/{keys}/{all}"
                );
                let first = &list[page_range(&list, 0, 9)];
                let chinese = list
                    .iter()
                    .filter(|entry| entry.language == Language::Chinese)
                    .collect::<Vec<_>>();
                if !all {
                    let first_character = chinese
                        .iter()
                        .position(|entry| entry.text.chars().count() == 1)
                        .unwrap();
                    for word in *wanted {
                        assert!(
                            chinese[..first_character]
                                .iter()
                                .any(|entry| entry.text == *word),
                            "{scheme}/{keys}/{word}"
                        );
                    }
                    if case == 3 {
                        // Corpus calibration can reorder these dictionary
                        // words. A composed pair still cannot take their head.
                        assert_eq!(chinese[0].text, wanted[0]);
                        assert!(
                            chinese[..4]
                                .iter()
                                .all(|entry| wanted.contains(&entry.text.as_str())),
                            "{scheme}/{keys}"
                        );
                    }
                }
                if case < 3 {
                    assert!(list.iter().all(|entry| entry.source
                        != CandidateSource::LongWordPrediction
                        || !matches!(
                            entry.text.as_str(),
                            "基施戈斯·拉图" | "时师孥之婆罗摩笈多" | "伊什特万·塞切尼"
                        )));
                }
                if all {
                    assert!(
                        first[..3]
                            .iter()
                            .all(|entry| entry.language == Language::Chinese)
                    );
                    assert!(
                        first
                            .iter()
                            .all(|entry| !matches!(entry.text.as_str(), "基师" | "石世"))
                    );
                    if case == 3 {
                        assert!(
                            first.iter().any(|entry| entry.text == "笑鼠"),
                            "{scheme}/{keys}"
                        );
                    }
                }
                let mut session = Session::default();
                for c in keys.chars() {
                    session.key(
                        &mut engine,
                        Key::Character(c),
                        Modifiers::default(),
                        context,
                    );
                }
                let pages = if index == 1 && (case < 2 || case == 3) {
                    usize::MAX
                } else {
                    2
                };
                for page in 0..pages {
                    let expected = &list[page_range(&list, page, 9)];
                    if expected.is_empty() {
                        break;
                    }
                    let actual = session.candidates();
                    assert_eq!(
                        actual.iter().map(|entry| &entry.text).collect::<Vec<_>>(),
                        expected.iter().map(|entry| &entry.text).collect::<Vec<_>>(),
                        "{scheme}/{keys}/{all}/page {}",
                        page + 1
                    );
                    session.key(&mut engine, Key::PageDown, Modifiers::default(), context);
                }
            }
        }
    }
}
