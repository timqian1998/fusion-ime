use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use fusion_core::dictionary::{DictionarySet, Kind};

use super::*;

const WORD: &str = "融合输入法";
const READING: &str = "rong he shu ru fa";
const SCHEMES: [(&str, &str, &str); 2] = [
    ("quanpin", "ronghe", "shurufa"),
    ("xiaohe", "rshe", "uurufa"),
];

fn settings(scheme: &str) -> Settings {
    if scheme == "quanpin" {
        Settings::default()
    } else {
        with_scheme(scheme)
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "fusion-auto-word-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn query(engine: &Engine<'_>, keys: &str) -> Vec<Candidate> {
    engine.candidates(Query {
        keys,
        context_before_cursor: "",
        limit: PAGE_SIZE,
    })
}

fn reopen(scheme: &str, path: &Path) -> Typist {
    let input = Typist::new(settings(scheme));
    input.engine.set_memory_file(Some(path)).unwrap();
    input
}

fn insert(input: &mut Typist, keys: &str, word: &str, document: &mut String) {
    input.type_keys(keys, Some(document));
    let index = input.index(word, keys.len());
    let view = input.key(
        Key::Character(char::from(b'1' + u8::try_from(index).unwrap())),
        Some(document),
    );
    assert_eq!(view.commit, word);
    document.push_str(view.commit);
}

#[test]
fn automatic_words_appear_on_the_second_occurrence_survive_reload_and_can_be_forgotten() {
    for (scheme, first, second) in SCHEMES {
        let scratch = Scratch::new();
        let path = scratch.0.join("memory.log");
        let keys = format!("{first}{second}");
        let mut document = String::new();
        let mut input = reopen(scheme, &path);
        insert(&mut input, first, "融合", &mut document);
        insert(&mut input, second, "输入法", &mut document);
        let exported = scratch.0.join("words.tsv");
        input.engine.export_memory(&exported).unwrap();
        let first_export = fs::read_to_string(&exported).unwrap();
        assert!(first_export.contains("pending_word\t"), "{first_export}");
        drop(input);

        // The fixture's sentence decoder can already compose this text.
        // An engine with only the journal lets the learned entry be observed alone.
        let only_memory = Engine::new(settings(scheme));
        only_memory.set_memory_file(Some(&path)).unwrap();
        assert!(
            !query(&only_memory, &keys)
                .iter()
                .any(|word| word.text == WORD)
        );

        let mut input = reopen(scheme, &path);
        insert(&mut input, first, "融合", &mut document);
        insert(&mut input, second, "输入法", &mut document);
        input.engine.export_memory(&exported).unwrap();
        let second_export = fs::read_to_string(&exported).unwrap();
        assert!(
            second_export
                .lines()
                .any(|line| line.starts_with("word\t") && line.contains(WORD)),
            "{second_export}"
        );
        drop(input);

        let mut input = reopen(scheme, &path);
        input.type_keys(&keys, Some(&document));
        assert!(input.index(WORD, keys.len()) < 3);
        input.clear();
        let without_chinese = DictionarySet::new(fixtures().views().get(Kind::English)).unwrap();
        input.engine.attach_dictionaries(without_chinese);
        input.type_keys(&keys, Some(&document));
        let index = input.index(WORD, keys.len());
        assert!(index < 3);
        assert_eq!(input.candidates()[index].reading, READING);
        assert_eq!(
            input.candidates()[index].source,
            CandidateSource::UserDictionary
        );
        let view = input.session.key(
            &mut input.engine,
            Key::Character(char::from(b'1' + u8::try_from(index).unwrap())),
            Modifiers {
                control: true,
                shift: true,
                ..Modifiers::default()
            },
            Context {
                before: Some(&document),
                allow_learning: true,
            },
        );
        assert!(view.handled && view.candidates.iter().all(|word| word.text != WORD));
        let reloaded = Engine::new(settings(scheme));
        reloaded.set_memory_file(Some(&path)).unwrap();
        assert!(!query(&reloaded, &keys).iter().any(|word| word.text == WORD));
    }
}

#[test]
fn intervening_keys_host_edits_and_english_mode_break_the_sequence() {
    for (scheme, first, second) in SCHEMES {
        for interrupt in [
            Some(Key::Character(' ')),
            Some(Key::Character('.')),
            Some(Key::Backspace),
            Some(Key::Enter),
            Some(Key::Right),
            Some(Key::Escape),
            Some(Key::Tab),
            None,
        ] {
            let mut input = Typist::new(settings(scheme));
            for _ in 0..2 {
                commit_word(&mut input, first, "融合");
                if let Some(key) = interrupt {
                    input.key(key, None);
                } else {
                    input.session.interrupt();
                }
                commit_word(&mut input, second, "输入法");
                input.clear();
            }
            input.engine.attach_dictionaries(DictionarySet::default());
            assert!(
                !query(&input.engine, &format!("{first}{second}"))
                    .iter()
                    .any(|word| word.text == WORD),
                "{scheme} {interrupt:?}",
            );
        }
        for mode_switch in [false, true] {
            let mut input = Typist::new(settings(scheme));
            for _ in 0..2 {
                commit_word(&mut input, first, "融合");
                if mode_switch {
                    input.session.set_english_mode(&input.engine, true);
                    input.session.set_english_mode(&input.engine, false);
                    commit_word(&mut input, second, "输入法");
                } else {
                    insert(&mut input, second, "输入法", &mut "另一段文字".into());
                }
                input.clear();
            }
            input.engine.attach_dictionaries(DictionarySet::default());
            assert!(
                !query(&input.engine, &format!("{first}{second}"))
                    .iter()
                    .any(|word| word.text == WORD)
            );
        }
    }
}

#[test]
fn prediction_and_private_commits_do_not_create_words() {
    for (scheme, first, second) in SCHEMES {
        let mut input = Typist::new(Settings {
            input_mode: settings(scheme).input_mode,
            ..prediction_settings()
        });
        let (women, de) = if scheme == "quanpin" {
            ("women", "de")
        } else {
            ("womf", "de")
        };
        for _ in 0..2 {
            let view = commit_word(&mut input, women, "我们");
            assert!(view.predicting);
            let index = input.index("的", 0);
            assert_eq!(input.select(index, None).unwrap().commit, "的");
            commit_word(&mut input, second, "输入法");
            input.clear();
        }
        input.engine.attach_dictionaries(DictionarySet::default());
        for keys in [
            format!("{women}{second}"),
            format!("{women}{de}{second}"),
            format!("{de}{second}"),
        ] {
            assert!(
                query(&input.engine, &keys)
                    .iter()
                    .all(|word| word.source != CandidateSource::UserDictionary)
            );
        }

        for incognito in [true, false] {
            let scratch = Scratch::new();
            let path = scratch.0.join("memory.log");
            let mut input = reopen(scheme, &path);
            input.engine.set_incognito(incognito);
            input.allow_learning = incognito;
            for _ in 0..2 {
                commit_word(&mut input, first, "融合");
                commit_word(&mut input, second, "输入法");
                input.clear();
            }
            assert!(!path.exists());
        }
    }
}

#[test]
fn a_three_commit_word_can_include_a_completed_split_selection() {
    for (scheme, first, second) in SCHEMES {
        let mut input = Typist::new(settings(scheme));
        for _ in 0..2 {
            commit_word(&mut input, "wo", "我");
            commit_word(&mut input, first, "融合");
            input.type_keys(second, None);
            let prefix = input.index("输入", second.len() - 2);
            assert!(input.select(prefix, None).unwrap().commit.is_empty());
            let last = input.index("法", 2);
            assert_eq!(input.select(last, None).unwrap().commit, "输入法");
            input.clear();
        }
        input.engine.attach_dictionaries(DictionarySet::default());
        assert!(
            query(&input.engine, &format!("wo{first}{second}"))
                .iter()
                .take(3)
                .any(|word| {
                    word.text == "我融合输入法" && word.reading == format!("wo {READING}")
                })
        );
    }
}

#[test]
fn singles_and_existing_lexemes_do_not_create_user_words() {
    for (scheme, _, _) in SCHEMES {
        let (china, person) = if scheme == "quanpin" {
            ("zhongguo", "ren")
        } else {
            ("vsgo", "rf")
        };
        let mut input = Typist::new(settings(scheme));
        for parts in [
            &[("wo", "我"), ("ni", "你")][..],
            &[("wo", "我"), ("ni", "你"), ("de", "的")][..],
            &[(china, "中国"), (person, "人")][..],
        ] {
            for _ in 0..2 {
                for (keys, word) in parts {
                    commit_word(&mut input, keys, word);
                }
                input.clear();
            }
        }
        input.engine.attach_dictionaries(DictionarySet::default());
        for keys in ["woni".into(), "wonide".into(), format!("{china}{person}")] {
            assert!(
                query(&input.engine, &keys)
                    .iter()
                    .all(|word| word.source != CandidateSource::UserDictionary)
            );
        }
    }
}

#[test]
fn only_accepted_composition_commits_can_join_a_word() {
    let mut input = Typist::new(Settings::default());
    for _ in 0..2 {
        commit_word(&mut input, "ronghe", "融合");
        input.type_keys("women", None);
        let index = input.index("我们", 5);
        assert!(input.session.prepare_select(
            &input.engine,
            index,
            Context {
                before: None,
                allow_learning: true
            },
        ));
        assert_eq!(input.session.view(&input.engine, true).commit, "我们");
        // The host rejected this insertion, so it did not call learn.
        commit_word(&mut input, "shurufa", "输入法");
        input.clear();
    }
    for (keys, non_chinese) in [("thank", "thank"), ("ka", "か"), ("www.a", "www.a")] {
        for _ in 0..2 {
            commit_word(&mut input, "ronghe", "融合");
            commit_word(&mut input, keys, non_chinese);
            commit_word(&mut input, "shurufa", "输入法");
            input.clear();
        }
    }
    input.engine.attach_dictionaries(DictionarySet::default());
    assert!(
        !query(&input.engine, "rongheshurufa")
            .iter()
            .any(|word| word.text == WORD)
    );
}
