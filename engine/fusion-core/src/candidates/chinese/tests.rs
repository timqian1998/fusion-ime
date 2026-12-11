use std::collections::BTreeMap;

use crate::{
    CandidateSource, Engine, InputMode, Language, LanguageOptions, Query, SelectionFeedback,
    Settings,
    candidates::candidate,
    composition::{Composition, Selection},
    dictionary::{Dictionary, DictionarySet, Kind, format},
    pinyin::SyllableId,
    ranking::{CommittedWord, Learning, RankingOptions},
};

use super::{CompositionLimit, Opening, Phonetics, is_deferred_chinese_character};

fn lexicon(direct: bool, frequency_scale: f32) -> Vec<u8> {
    let mut words = vec![
        ("吃", "chi", 0.10f32),
        ("好", "hao", 0.12),
        ("好吃", "hao chi", 0.30),
        ("犯", "fan", 0.04),
        ("米", "mi", 0.10),
        ("米饭", "mi fan", 0.30),
        ("赤", "chi", 0.04),
        ("迷", "mi", 0.08),
        ("郝", "hao", 0.04),
        ("饭", "fan", 0.15),
        ("收", "shou", 0.01),
        ("狩", "shou", 0.000_000_5),
        ("収", "shou", 0.02),
        ("扌", "shou", 0.03),
    ];
    if direct {
        words.push(("郝吃米饭", "hao chi mi fan", 0.90));
    }
    encode_lexicon(&mut words, frequency_scale)
}

fn encode_lexicon(words: &mut [(&str, &str, f32)], frequency_scale: f32) -> Vec<u8> {
    words.sort_unstable_by_key(|entry| entry.0);

    let mut pool = Vec::new();
    let mut intern = |value: &[u8]| {
        let offset = pool.len() as u32;
        pool.extend((value.len() as u16).to_le_bytes());
        pool.extend(value);
        offset.to_le_bytes()
    };
    let mut vocabulary = Vec::new();
    let mut readings = BTreeMap::<_, Vec<_>>::new();
    for (id, &(text, reading, frequency)) in words.iter().enumerate() {
        vocabulary.extend(intern(text.as_bytes()));
        let reading = reading
            .split_ascii_whitespace()
            .flat_map(|part| SyllableId::from_spelling(part).unwrap().raw().to_le_bytes())
            .collect::<Vec<_>>();
        readings
            .entry(reading)
            .or_default()
            .push([id as u32, (frequency * frequency_scale).to_bits()]);
    }
    let mut index = Vec::new();
    let mut rows = Vec::new();
    for (reading, entries) in readings {
        index.extend(intern(&reading));
        index.extend(((rows.len() / 8) as u32).to_le_bytes());
        rows.extend(entries.into_iter().flatten().flat_map(u32::to_le_bytes));
    }
    format::encode(
        Kind::Chinese,
        0,
        [b"{}", &pool, &index, &rows, &[], &[], &vocabulary],
    )
    .unwrap()
}

#[test]
fn short_verb_object_prior_leaves_adjectives_and_longer_sentences_to_their_models() {
    let bytes = encode_lexicon(
        &mut [
            ("查", "cha", 0.000_14),
            ("差", "cha", 0.000_18),
            ("资料", "zi liao", 0.000_21),
            ("听", "ting", 0.001),
            ("评述", "ping shu", 0.000_3),
            ("评书", "ping shu", 0.000_2),
            ("很", "hen", 0.001_8),
            ("不多", "bu duo", 0.000_09),
            ("现在", "xian zai", 0.000_9),
        ],
        1.0,
    );
    let bigram = format::encode(
        Kind::ChineseBigram,
        0,
        [b"{}", &[], &[], &[], &[], &[], &[]],
    )
    .unwrap();
    let dictionaries = DictionarySet::new([
        Dictionary::from_bytes(&bytes).unwrap(),
        Dictionary::from_bytes(&bigram).unwrap(),
    ])
    .unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(dictionaries);
    for (keys, expected) in [
        ("cha", "差"),
        ("hencha", "很差"),
        ("chabuduo", "差不多"),
        ("chaziliao", "查资料"),
        ("tingpingshu", "听评述"),
        ("xianzaichaziliao", "现在差资料"),
    ] {
        let candidates = engine.ranked_candidates(
            Query {
                keys,
                context_before_cursor: "",
                limit: 9,
            },
            RankingOptions::default(),
        );
        assert_eq!(candidates.candidates[0].text, expected, "{keys}");
    }
}

#[test]
fn long_decode_refreshes_learning_while_composing() {
    let dir = std::env::temp_dir().join(format!("fusion-cache-journal-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let journal = dir.join("memory.log");
    let next_journal = dir.join("other.log");
    let import = dir.join("words.tsv");
    std::fs::write(
        &import,
        concat!(
            "# fusion-ime-memory-tsv\t1\n",
            "kind\tscheme\tkeys\ttext\treading\tcount\tlast_used_unix\tlanguage\tapp\torigins\n",
            "word\t\"quanpin\"\t\"haochi\"\t\"郝赤\"\t\"hao chi\"\t1\t4000000000\t\"zh\"\t\t\n",
        ),
    )
    .unwrap();
    let bytes = lexicon(false, 0.001);
    let dictionary = DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(dictionary);
    engine.set_memory_file(Some(&journal)).unwrap();
    let writer = Engine::new(Settings::default());
    writer.set_memory_file(Some(&journal)).unwrap();
    let query = |keys| {
        engine
            .candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0)
            .candidates
    };
    let input = "haochimifan".repeat(8);
    let offset = 79;
    let warm = || query(&input[..offset]);
    let next = |expect_learned| {
        // Advance within the same composition, then explicitly decode
        // the same key without any checkpoint from previous keys.
        let offset = offset + 1;
        let cold = crate::ranking::at_same_learning_time(|| {
            let cached = query(&input[..offset]);
            engine.clear_composition_cache();
            let cold = query(&input[..offset]);
            assert_eq!(cached, cold, "key {offset}");
            cold
        });
        if let Some(expect_learned) = expect_learned {
            assert_eq!(cold[0].text.contains("郝赤"), expect_learned);
        }
    };

    warm();
    writer.import_memory(&import).unwrap();
    let revision = engine.memory.content_revision();
    next(Some(true));
    assert_ne!(engine.memory.content_revision(), revision);

    // Merging the same word changes its weight without changing its count
    // in the status view. An idle journal refresh leaves the version alone.
    let status = engine.memory.status_revision();
    let revision = engine.memory.content_revision();
    warm();
    writer.import_memory(&import).unwrap();
    next(Some(true));
    assert_eq!(engine.memory.status_revision(), status);
    assert_ne!(engine.memory.content_revision(), revision);
    let revision = engine.memory.content_revision();
    engine.memory.refresh();
    assert_eq!(engine.memory.content_revision(), revision);

    // A separate writer can also append to the currently loaded generation.
    warm();
    let mut learning = Learning::new();
    learning.word(
        &InputMode::FullPinyin,
        "haochi",
        "郝赤".into(),
        "hao chi".into(),
    );
    writer.memory.learn(learning).unwrap();
    next(Some(true));
    assert_ne!(engine.memory.content_revision(), revision);

    warm();
    engine.set_incognito(true);
    next(None);
    warm();
    engine.set_incognito(false);
    next(None);
    let learned = candidate(
        "郝赤",
        Language::Chinese,
        "hao chi",
        CandidateSource::UserDictionary,
        1.0,
        6,
    );
    warm();
    assert!(engine.delete_learning("haochi", &learned).unwrap());
    next(Some(false));
    warm();
    engine.import_memory(&import).unwrap();
    next(Some(true));
    warm();
    engine.set_memory_file(Some(&next_journal)).unwrap();
    next(Some(false));
    warm();
    engine.import_memory(&import).unwrap();
    next(Some(true));
    warm();
    engine.clear_memory().unwrap();
    next(Some(false));
    drop(writer);
    drop(engine);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn long_decode_keeps_revision_and_matches_cold_after_local_journal_learning() {
    use crate::ranking::{CHECK_INTERVAL, at_same_learning_time};

    let dir = std::env::temp_dir().join(format!("fusion-cache-local-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let journal = dir.join("memory.log");
    let bytes = lexicon(false, 0.001);
    let dictionary = DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap();
    let mut observations = Vec::new();
    for (mode, file, learn) in [
        ("blank", false, false),
        ("learned", false, true),
        ("file-blank", true, false),
        ("file-learned", true, true),
    ] {
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(dictionary);
        if file {
            engine.set_memory_file(Some(&journal)).unwrap();
        }
        if learn {
            for _ in 0..3 {
                let mut learning = Learning::new();
                for (keys, text, reading) in [
                    ("haochi", "郝赤", "hao chi"),
                    ("chimi", "赤迷", "chi mi"),
                    ("mifan", "迷犯", "mi fan"),
                ] {
                    learning.word(&InputMode::FullPinyin, keys, text.into(), reading.into());
                }
                engine.memory.learn(learning).unwrap();
            }
        }
        assert_eq!(journal.is_file(), file && learn);
        let mut cold = Engine::with_ranking_memory(Settings::default(), engine.ranking_memory());
        cold.attach_dictionaries(dictionary);
        let input = "haochimifan".repeat(8);
        let query = |engine: &Engine<'_>, length| {
            engine.candidates(Query {
                keys: &input[..length],
                context_before_cursor: "",
                limit: 10,
            })
        };
        query(&engine, 24);
        let memory = engine.memory.content_revision();
        let decoder = engine.decoder_revision;
        let invalidations = engine.sentence_cache.lock().unwrap().invalidations;
        let io_before = engine.memory.refresh_io();
        let started = std::time::Instant::now();
        let mut revision_changes = 0;
        for length in 25..=input.len() {
            if matches!(length, 47 | 69) {
                std::thread::sleep(CHECK_INTERVAL);
            }
            at_same_learning_time(|| {
                let cached = query(&engine, length);
                revision_changes += usize::from(memory != engine.memory.content_revision());
                cold.clear_composition_cache();
                let reference = query(&cold, length);
                assert_eq!(cached, reference, "{mode} key {length}");
            });
        }
        let (stats, reads) = engine.memory.refresh_io();
        let (stats, reads) = (stats - io_before.0, reads - io_before.1);
        let invalidations = engine.sentence_cache.lock().unwrap().invalidations - invalidations;
        let decoder_changed = usize::from(engine.decoder_revision != decoder);
        eprintln!(
            "{mode}: keys={} memory_revision={revision_changes} decoder_revision={decoder_changed} invalidations={invalidations} stat={stats} read={reads}",
            input.len() - 24,
        );
        let elapsed = started.elapsed();
        assert!(elapsed >= 2 * CHECK_INTERVAL);
        observations.push((
            mode,
            revision_changes,
            decoder_changed,
            invalidations,
            stats,
            reads,
            elapsed,
            file,
        ));
    }
    std::fs::remove_dir_all(dir).unwrap();
    for (mode, changes, decoder_changed, invalidations, stats, reads, elapsed, file) in observations
    {
        assert_eq!(
            (changes, decoder_changed, invalidations),
            (0, 0, 0),
            "{mode}"
        );
        if file {
            // Two queries per key share the same journal polling window.
            assert!(
                stats >= 2
                    && stats <= (elapsed.as_millis() / CHECK_INTERVAL.as_millis()) as usize + 1
            );
        } else {
            assert_eq!(stats, 0);
        }
        assert_eq!(reads, 0);
    }
}

#[test]
fn learned_phrase_can_cover_any_position_in_a_new_sentence() {
    let bytes = lexicon(false, 0.001);
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(
        DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap(),
    );
    for (scheme, parts, opening, middle, ending) in [
        (
            "quanpin",
            ["hao", "chi"],
            "haochimifan",
            "mihaochifan",
            "mifanhaochi",
        ),
        ("xiaohe", ["hc", "ii"], "hciimifj", "mihciifj", "mifjhcii"),
        ("weiruan", ["hk", "ii"], "hkiimifj", "mihkiifj", "mifjhkii"),
    ] {
        let settings = Settings {
            input_mode: if scheme == "quanpin" {
                InputMode::FullPinyin
            } else {
                InputMode::Shuangpin {
                    scheme_id: scheme.into(),
                }
            },
            ..Settings::default()
        };
        engine.update_settings(settings);
        let query = |engine: &Engine<'_>, keys| {
            engine
                .candidate_page_with_prefix(keys, "", RankingOptions::default(), "", 0)
                .candidates
        };
        let target = [
            (opening, "郝赤米饭"),
            (middle, "米郝赤饭"),
            (ending, "米饭郝赤"),
        ];
        let cold = query(&engine, middle);
        assert!(
            target
                .iter()
                .all(|(keys, expected)| query(&engine, keys)[0].text != *expected)
        );

        let mut composition = Composition::default();
        for key in parts.concat().chars() {
            composition.push(key);
        }
        let pick = |text, reading, part: &str| {
            candidate(
                text,
                Language::Chinese,
                reading,
                CandidateSource::Dictionary,
                0.0,
                part.len(),
            )
        };
        assert!(matches!(
            composition.select(pick("郝", "hao", parts[0])),
            Some(Selection::Continue)
        ));
        let Some(Selection::Commit(commit)) = composition.select(pick("赤", "chi", parts[1]))
        else {
            panic!("expected complete phrase");
        };
        engine.record_composition(&commit, true);
        for (keys, expected) in target {
            let candidates = query(&engine, keys);
            assert_eq!(candidates[0].text, expected, "{scheme}: {keys}");
            assert_eq!(candidates[0].covered_keys, keys.len());
        }
        if scheme == "quanpin" {
            assert!(query(&engine, "mi'haochi'fan").iter().any(|entry| {
                entry.text == "米郝赤饭" && entry.covered_keys == "mi'haochi'fan".len()
            }));
            // The prefix ends in the middle of zhao, not at a syllable boundary.
            assert!(
                !query(&engine, "mizhaochifan")
                    .iter()
                    .any(|entry| entry.text.contains("郝赤"))
            );
        }
        let selected = pick("郝赤", "hao chi", &parts.concat());
        assert!(engine.delete_learning(&parts.concat(), &selected).unwrap());
        assert_eq!(query(&engine, middle), cold);
    }
}

#[test]
fn pending_phrases_and_inexact_selection_readings_do_not_enter_the_lattice() {
    let engine = Engine::new(Settings::default());
    let settings = engine.settings();
    let first = CommittedWord::new("haochi", "郝赤".into(), "hao chi".into()).unwrap();
    let last = CommittedWord::new("mi", "迷".into(), "mi".into()).unwrap();
    let phrases = |keys| {
        let lattice = engine.parse_pinyin(keys).unwrap();
        super::learned::Phrase::matching(&lattice, settings, &engine.memory)
    };
    let train = || {
        let mut learning = Learning::new();
        learning.consecutive_word(&settings.input_mode, &[&first, &last], None);
        engine.memory.learn(learning).unwrap();
    };
    train();
    assert!(phrases("haochimifan").is_empty());
    train();
    assert_eq!(phrases("haochimifan")[0].text.as_ref(), "郝赤迷");
    assert!(phrases("aohaochim").is_empty());

    engine.clear_memory().unwrap();
    let record = |reading| {
        let choice = candidate(
            "西安",
            Language::Chinese,
            reading,
            CandidateSource::Dictionary,
            0.0,
            4,
        );
        engine
            .memory
            .learn({
                let mut batch = Learning::new();
                batch.selection(
                    &settings.input_mode,
                    SelectionFeedback {
                        keys: "xian",
                        candidate: &choice,
                        allow_learning: true,
                    },
                    None,
                );
                batch
            })
            .unwrap();
    };
    record("xian");
    assert!(phrases("xianren").is_empty());
    record("xi an");
    assert_eq!(phrases("xianren")[0].text.as_ref(), "西安");
    assert_eq!(phrases("lixian")[0].text.as_ref(), "西安");
    assert!(phrases("jiaxianr").is_empty());
    assert!(phrases("xian").is_empty());
}

#[test]
fn first_page_has_distinct_sentences_and_opening_words() {
    let keys = "haochimifan";
    for direct in [false, true] {
        let bytes = lexicon(direct, 1.0);
        let mut engine = Engine::new(Settings {
            languages: LanguageOptions {
                english: false,
                japanese: false,
            },
            ..Settings::default()
        });
        engine.attach_dictionaries(
            DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap(),
        );
        let result = engine.ranked_candidates(
            Query {
                keys,
                context_before_cursor: "",
                limit: 9,
            },
            RankingOptions::default(),
        );
        let candidates = &result.candidates;
        if direct {
            assert_eq!(candidates[0].text, "郝吃米饭");
            continue;
        }
        assert_eq!(candidates[0].text, "好吃米饭");
        // The alternate has common singles and fits the score gap even without a bigram.
        assert_eq!(
            candidates
                .iter()
                .filter(|c| c.covered_keys == keys.len())
                .count(),
            2
        );
        assert_eq!(candidates[1].text, "好吃迷饭");
        assert_eq!(candidates[2].text, "好吃");
        assert_eq!(candidates[3].text, "好");
    }
}

#[test]
fn composition_limit_preserves_one_fallback_and_bounds_eligible_alternatives() {
    let mut config = Settings::default().ranking;
    config.chinese_composition_max_log_gap = 2048;
    config.chinese_composition_limit = 100;
    let mut limit = CompositionLimit::new(&config);
    assert!(limit.accept(-10.0, false));
    assert!(!limit.accept(-10.1, false));
    assert!(!limit.accept(-12.1, true));
    assert!(limit.accept(-12.0, true));
    assert!(limit.accept(-11.0, true));
    assert!(!limit.accept(-10.5, true));

    config.chinese_composition_limit = 0;
    assert!(!CompositionLimit::new(&config).accept(-10.0, true));
}

#[test]
fn alternatives_need_common_singles_and_short_ones_still_need_attestation() {
    let config = Settings::default().ranking;
    let mut path = Opening {
        text: "首席",
        reading: &[0; 4],
        phonetics: Phonetics::default(),
        end: 4,
        auxiliary: false,
        score: -10.0,
        frequency: 0.001,
        common_character: false,
        nonstandard_character: false,
    }
    .as_path();
    path.words = 2;
    assert!(path.eligible_alternative(&config));
    path.rarest_single = 0.000_01;
    assert!(!path.eligible_alternative(&config));
    path.strongest_bigram = config.chinese_composition_min_bigram - 1;
    assert!(!path.eligible_alternative(&config));
    path.reading = std::borrow::Cow::Borrowed(&[0; 6]);
    assert!(!path.eligible_alternative(&config));
    path.strongest_bigram += 1;
    assert!(path.eligible_alternative(&config));
    path.strongest_bigram = 0;
    path.reading = std::borrow::Cow::Borrowed(&[0; 8]);
    assert!(path.eligible_alternative(&config));
    path.rarest_single = 0.000_000_5;
    assert!(!path.eligible_alternative(&config));
}

#[test]
fn japanese_forms_and_radicals_follow_even_rare_chinese_characters() {
    for glyph in ['垰', '収', '焼', '獣', '痩', '扌'] {
        assert!(is_deferred_chinese_character(glyph), "{glyph}");
    }
    let bytes = lexicon(false, 1.0);
    let dictionary = DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap();
    for (input_mode, single, phrase) in [
        (InputMode::FullPinyin, "shou", "shouhaochi"),
        (
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            "uz",
            "uzhcii",
        ),
    ] {
        let mut engine = Engine::new(Settings {
            input_mode,
            ..Settings::default()
        });
        engine.attach_dictionaries(dictionary);
        for keys in [single, phrase] {
            let result = engine.candidate_list(keys, "", RankingOptions::default());
            let rank = |text| {
                result
                    .candidates
                    .iter()
                    .position(|entry| entry.text == text && entry.reading == "shou")
                    .unwrap_or_else(|| panic!("{keys}: missing {text}"))
            };
            assert!(rank("收") < rank("狩"), "{keys}");
            for text in ["収", "扌"] {
                assert!(rank("狩") < rank(text), "{keys}: {text}");
            }
        }
    }
}

#[test]
fn a_previous_selection_survives_the_composition_limit() {
    let bytes = lexicon(false, 1.0);
    let mut settings = Settings::default();
    settings.ranking.chinese_composition_limit = 0;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(
        DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap(),
    );
    let keys = "haochimifan";
    let word = candidate(
        "好吃米饭",
        Language::Chinese,
        "hao chi mi fan",
        CandidateSource::Dictionary,
        0.0,
        keys.len(),
    );
    let query = |engine: &Engine<'_>| {
        engine
            .candidate_list(keys, "", RankingOptions::default())
            .candidates
    };
    assert!(query(&engine).iter().all(|c| c.text != word.text));
    engine.record_selection(SelectionFeedback {
        keys,
        candidate: &word,
        allow_learning: true,
    });
    assert!(query(&engine).iter().any(|c| c.text == word.text));
}
