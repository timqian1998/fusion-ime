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
    encode_lexicon_with_flags(words, frequency_scale, &[])
}

fn word_model(word_count: usize, transitions: &[[u32; 3]]) -> Vec<u8> {
    let mut contexts = Vec::new();
    let mut pairs = Vec::new();
    let mut offset = 0;
    for group in transitions.chunk_by(|a, b| a[0] == b[0]) {
        let total = group.iter().map(|row| row[2]).sum::<u32>();
        contexts.extend(
            [group[0][0], offset, total]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
        for &[_, next, count] in group {
            pairs.extend([next, count].into_iter().flat_map(u32::to_le_bytes));
            offset += 1;
        }
    }
    let unigrams: Vec<_> = std::iter::once(word_count as u32 * 1000)
        .chain(std::iter::repeat_n(1000, word_count))
        .flat_map(u32::to_le_bytes)
        .collect();
    format::encode_chinese_word_model(0, [b"{}", &[], &contexts, &pairs, &[], &[], &unigrams])
        .unwrap()
}

#[test]
fn modern_short_phrases_keep_whole_words_and_supply_composed_alternatives() {
    let mut words = [
        ("为", "wei", 0.03),
        ("喂", "wei", 0.02),
        ("毛", "mao", 0.01),
        ("猫", "mao", 0.02),
        ("为毛", "wei mao", 0.0004),
        ("围帽", "wei mao", 0.0003),
        ("微毛", "wei mao", 0.0002),
        ("喂毛了", "wei mao le", 0.000_001),
        ("了", "le", 0.02),
    ];
    let lexicon = encode_lexicon(&mut words, 1.0);
    let id = |text| words.iter().position(|word| word.0 == text).unwrap() as u32;
    let mut transitions = [
        [id("喂"), id("猫"), 850],
        [id("猫"), id("了"), 500],
        [id("猫"), id("猫"), 400],
    ];
    transitions.sort_unstable();
    let bigram = word_model(words.len(), &transitions);
    let dictionary =
        DictionarySet::new([&lexicon, &bigram].map(|bytes| Dictionary::from_bytes(bytes).unwrap()))
            .unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(dictionary);
    let query = |keys| {
        engine
            .candidate_lanes(Query {
                keys,
                context_before_cursor: "",
                limit: 9,
            })
            .zh
            .into_iter()
            .map(|entry| entry.text)
            .collect::<Vec<_>>()
    };

    let two = query("weimao");
    assert_eq!(&two[..4], ["为毛", "围帽", "微毛", "喂猫"]);
    let three = query("weimaole");
    assert_eq!(&three[..2], ["喂毛了", "喂猫了"]);
    assert_eq!(query("weimaomao")[0], "喂猫猫");
}

#[test]
fn an_exact_whole_input_pair_beats_weak_compositions_but_yields_to_attested_ones() {
    let mut words = [
        ("随", "sui", 0.02),
        ("岁", "sui", 0.04),
        ("碎", "sui", 0.02),
        ("礼", "li", 0.02),
        ("李", "li", 0.04),
        ("粒", "li", 0.02),
        ("随礼", "sui li", 0.04),
    ];
    let lexicon = encode_lexicon_with_flags(
        &mut words,
        1.0,
        &[("随礼", format::CHINESE_WHOLE_INPUT_FLAG)],
    );
    let id = |text| words.iter().position(|word| word.0 == text).unwrap() as u32;
    for (count, expected) in [(40, "随礼"), (125, "随礼"), (200, "岁李")] {
        let mut transitions = [
            [id("岁"), id("李"), count],
            [id("碎"), id("粒"), 32],
            [id("随"), id("礼"), 130],
        ];
        transitions.sort_unstable();
        let bigram = word_model(words.len(), &transitions);
        let dictionary = DictionarySet::new(
            [&lexicon, &bigram].map(|bytes| Dictionary::from_bytes(bytes).unwrap()),
        )
        .unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(dictionary);
        let candidates = engine.candidate_lanes(Query {
            keys: "suili",
            context_before_cursor: "",
            limit: 9,
        });
        assert_eq!(candidates.zh[0].text, expected);
        let rank = |word| candidates.zh.iter().position(|entry| entry.text == word);
        assert!(rank("随礼").unwrap() < rank("碎粒").unwrap());
    }
}

#[test]
fn a_common_four_syllable_word_leads_a_composition_of_frequent_pieces() {
    let mut words = [
        ("真的", "zhen de", 0.0003),
        ("家的", "jia de", 0.02),
        ("真的假的", "zhen de jia de", 0.0),
    ];
    for (frequency, expected) in [(0.000_000_7, "真的假的"), (0.000_000_05, "真的家的")] {
        words
            .iter_mut()
            .find(|word| word.0 == "真的假的")
            .unwrap()
            .2 = frequency;
        let lexicon = encode_lexicon(&mut words, 1.0);
        let dictionary = DictionarySet::new([Dictionary::from_bytes(&lexicon).unwrap()]).unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(dictionary);
        let candidates = engine.candidate_lanes(Query {
            keys: "zhendejiade",
            context_before_cursor: "",
            limit: 9,
        });
        assert_eq!(candidates.zh[0].text, expected);
    }
}

#[test]
fn witten_bell_checkpoints_replay_across_edits_like_a_cold_decode() {
    let lexicon_bytes = lexicon(false, 1.0);
    let lexicon = Dictionary::from_bytes(&lexicon_bytes).unwrap();
    let id = |word| lexicon.zh_word_id(word).unwrap().unwrap();
    let mut transitions = [[id("好吃"), id("米饭"), 850], [id("米饭"), id("好吃"), 800]];
    transitions.sort_unstable();
    let bigram = word_model(14, &transitions);
    let dictionary =
        DictionarySet::new([lexicon, Dictionary::from_bytes(&bigram).unwrap()]).unwrap();
    let settings = || Settings {
        languages: LanguageOptions {
            japanese: false,
            english: false,
        },
        ..Settings::default()
    };
    let mut warm = Engine::new(settings());
    warm.attach_dictionaries(dictionary);
    let keys = "hao'chi'mi'fan'hao'chi'mi'fan'hao'chi'mi'fan'hao'chi'mi'fan";
    for index in 24..=keys.len() {
        let key = &keys[..index];
        let mut cold = Engine::new(settings());
        cold.attach_dictionaries(dictionary);
        let query = Query {
            keys: key,
            context_before_cursor: "",
            limit: 10,
        };
        assert_eq!(warm.candidates(query), cold.candidates(query), "{key}");
    }
    let cache = warm.sentence_cache.lock().unwrap();
    assert!(cache.decoder.word_model_replays > 0);
}

fn encode_lexicon_with_flags(
    words: &mut [(&str, &str, f32)],
    frequency_scale: f32,
    flags: &[(&str, u32)],
) -> Vec<u8> {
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
        let mut score = (frequency * frequency_scale).to_bits();
        if !flags.is_empty() {
            score &= !format::CHINESE_PERSON_FLAGS;
            score |= flags
                .iter()
                .find(|flag| flag.0 == text)
                .map_or(0, |flag| flag.1);
        }
        readings
            .entry(reading)
            .or_default()
            .push([id as u32, score]);
    }
    let mut index = Vec::new();
    let mut rows = Vec::new();
    for (reading, entries) in readings {
        index.extend(intern(&reading));
        index.extend(((rows.len() / 8) as u32).to_le_bytes());
        rows.extend(entries.into_iter().flatten().flat_map(u32::to_le_bytes));
    }
    let metadata: &[u8] = if flags.is_empty() {
        b"{}"
    } else {
        br#"{"packed_person_names":true}"#
    };
    format::encode(
        Kind::Chinese,
        0,
        [metadata, &pool, &index, &rows, &[], &[], &vocabulary],
    )
    .unwrap()
}

#[test]
fn complete_readings_put_common_words_before_a_page_of_opening_characters() {
    let bytes = encode_lexicon_with_flags(
        &mut [
            ("好吃饭", "hao chi fan", 0.008),
            ("郝吃饭", "hao chi fan", 0.006),
            ("号吃饭", "hao chi fan", 0.004),
            ("蒿吃饭", "hao chi fan", 0.002),
            ("好吃范", "hao chi fan", 0.000_000_2),
            ("郝吃范", "hao chi fan", 0.001),
            ("号吃范", "hao chi fan", 0.001),
            ("好吃", "hao chi", 0.01),
            ("郝吃", "hao chi", 0.008),
            ("号吃", "hao chi", 0.006),
            ("好", "hao", 0.07),
            ("号", "hao", 0.06),
            ("郝", "hao", 0.05),
            ("蒿", "hao", 0.04),
            ("浩", "hao", 0.03),
        ],
        1.0,
        &[
            ("郝吃范", format::CHINESE_WHOLE_INPUT_FLAG),
            ("号吃范", format::CHINESE_PERSON_FLAG),
        ],
    );
    let mut settings = Settings::default();
    settings.ranking.page_size = 3;
    settings.ranking.chinese_composition_limit = 0;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(
        DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap(),
    );
    let query = Query {
        keys: "haochifan",
        context_before_cursor: "",
        limit: usize::MAX,
    };
    let lane = engine.candidate_lanes(query).zh;
    let texts = lane
        .iter()
        .map(|entry| entry.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        texts,
        [
            "好吃饭",
            "郝吃饭",
            "号吃饭",
            "蒿吃饭",
            "号吃范",
            "好吃",
            "郝吃",
            "好",
            "号",
            "郝",
            "郝吃范",
            "好吃范",
            "蒿",
            "浩",
            "号吃"
        ]
    );
    let rare = lane.iter().find(|entry| entry.text == "好吃范").unwrap();
    engine.record_selection(SelectionFeedback {
        keys: query.keys,
        candidate: rare,
        allow_learning: true,
    });
    assert_eq!(engine.candidates(query)[0].text, "好吃范");
}

#[test]
fn established_fuzzy_words_keep_their_ranks_before_ordinary_exact_words() {
    let bytes = encode_lexicon(
        &mut [
            ("即使", "ji shi", 0.055),
            ("即时", "ji shi", 0.0008),
            ("祭祀", "ji si", 0.06),
            ("祭司", "ji si", 0.05),
            ("系思", "ji si", 0.04),
            ("几", "ji", 0.03),
            ("机", "ji", 0.02),
            ("即", "ji", 0.01),
        ],
        1.0,
    );
    let mut settings = Settings {
        fuzzy_pairs: vec![crate::FuzzyPair::SSh],
        ..Settings::default()
    };
    settings.ranking.chinese_composition_limit = 0;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(
        DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap(),
    );
    let lane = engine
        .candidate_lanes(Query {
            keys: "jishi",
            context_before_cursor: "",
            limit: usize::MAX,
        })
        .zh;
    let texts = lane
        .iter()
        .map(|entry| entry.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        texts,
        ["祭祀", "即使", "祭司", "即时", "几", "机", "即", "系思"]
    );
}

#[test]
fn shuangpin_abbreviations_follow_common_exact_words_with_base_evidence() {
    let bytes = encode_lexicon_with_flags(
        &mut [
            ("运动", "yun dong", 0.000_011),
            ("云孙", "yun sun", 0.000_2),
            ("呆呆", "dai dai", 0.000_006_1),
        ],
        1.0,
        &[
            ("运动", format::CHINESE_PERSON_FLAG),
            (
                "云孙",
                format::CHINESE_PERSON_FLAG | format::CHINESE_WHOLE_INPUT_FLAG,
            ),
        ],
    );
    let mut engine = Engine::new(Settings {
        input_mode: InputMode::Shuangpin {
            scheme_id: "xiaohe".into(),
        },
        ..Settings::default()
    });
    engine.attach_dictionaries(
        DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap(),
    );
    let query = |keys, limit| Query {
        keys,
        context_before_cursor: "",
        limit,
    };
    for limit in [2, 9, usize::MAX] {
        let input = query("yyds", limit);
        for candidates in [engine.candidates(input), engine.candidate_lanes(input).zh] {
            assert_eq!(candidates[0].text, "运动");
            assert_eq!(candidates[0].source, CandidateSource::Dictionary);
            assert_eq!(candidates[1].text, "永远的神");
            assert_eq!(candidates[1].source, CandidateSource::Abbreviation);
        }
    }
    assert_eq!(engine.candidates(query("yysy", 2))[0].text, "有一说一");
    assert_eq!(
        engine.candidates(query("dddd", 2))[0].source,
        CandidateSource::Abbreviation
    );
}

#[test]
fn person_name_predictions_require_half_the_reading_and_an_available_tail() {
    let bytes = encode_lexicon_with_flags(
        &mut [
            ("王一博", "wang yi bo", 0.02),
            ("王一民国", "wang yi min guo", 0.03),
            ("王一之中华", "wang yi zhi zhong hua", 0.04),
            ("网易", "wang yi", 0.001),
            ("亡佚", "wang yi", 0.0005),
            ("王", "wang", 0.002),
        ],
        1.0,
        &[
            (
                "王一博",
                format::CHINESE_PERSON_FLAG | format::CHINESE_WHOLE_INPUT_FLAG,
            ),
            (
                "王一民国",
                format::CHINESE_PERSON_FLAG | format::CHINESE_WHOLE_INPUT_FLAG,
            ),
            (
                "王一之中华",
                format::CHINESE_PERSON_FLAG | format::CHINESE_WHOLE_INPUT_FLAG,
            ),
        ],
    );
    for (page_size, expected) in [(3, Some("王一民国")), (2, None)] {
        let mut settings = Settings::default();
        settings.ranking.page_size = page_size;
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(
            DictionarySet::new([Dictionary::from_bytes(&bytes).unwrap()]).unwrap(),
        );
        let query = Query {
            keys: "wangyi",
            context_before_cursor: "",
            limit: usize::MAX,
        };
        for list in [engine.candidate_lanes(query).zh, engine.candidates(query)] {
            assert_eq!(
                list.iter()
                    .find(|entry| entry.source == CandidateSource::LongWordPrediction)
                    .map(|entry| entry.text.as_str()),
                expected
            );
        }
    }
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
