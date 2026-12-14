use fusion_core::{
    dictionary::{Dictionary, Error, Kind},
    pinyin::SyllableId,
};
use serde_json::json;

use super::{Input, compile, mixed, tables::Compiled};

mod corruption;

macro_rules! fixture {
    ($name:literal) => {
        input(
            concat!($name, ".tsv"),
            include_str!(concat!("../../../../data/fixtures/", $name, ".tsv")),
        )
    };
}

fn input(name: &'static str, tsv: &str) -> Input {
    Input {
        name,
        tsv: tsv.into(),
        summary: json!({
            "tsv": name,
            "bytes": tsv.len(),
            "provenance": {"bundle_ok": true, "source_ids": ["test"], "license": {"test": "see fixture NOTICE"}},
        }),
    }
}

fn fixture_chinese() -> [Compiled; 2] {
    compile::chinese(
        &fixture!("zh_lexicon"),
        &input(
            "zh_bigram.tsv",
            "previous\tnext\tcount\n中国\t人民\t28\n中国\t甲乙丙\t3\n",
        ),
    )
    .unwrap()
}

fn legacy_bigram_fixture() -> Compiled {
    let [_, legacy] = compile::chinese(&fixture!("zh_lexicon"), &fixture!("zh_bigram")).unwrap();
    legacy
}

fn view(compiled: &Compiled) -> Dictionary<'_> {
    let dictionary = Dictionary::from_bytes(&compiled.bytes).unwrap();
    assert_eq!(dictionary.kind(), compiled.kind);
    assert!(dictionary.metadata().contains("source_ids"));
    dictionary
}

fn id(spelling: &str) -> SyllableId {
    SyllableId::from_spelling(spelling).unwrap()
}

#[test]
fn chinese_exact_last_prefix_and_initials() {
    let [lexicon, _] = fixture_chinese();
    let lexicon = view(&lexicon);
    let exact = lexicon
        .zh_exact(&[id("zhong"), id("guo")])
        .unwrap()
        .map(Result::unwrap)
        .find(|word| word.word == "中国")
        .unwrap();
    assert!((exact.frequency - 0.003).abs() < 1e-9);
    assert_eq!(lexicon.zh_word_id("中国").unwrap(), Some(exact.id));
    for prefix in ["g", "gu", "guo"] {
        assert!(
            lexicon
                .zh_last_prefix(&[id("zhong")], prefix)
                .unwrap()
                .map(Result::unwrap)
                .any(|word| word == exact)
        );
    }
    assert!(
        lexicon
            .zh_last_prefix(&[id("ren")], "guo")
            .unwrap()
            .map(Result::unwrap)
            .all(|word| word.word != "中国")
    );
    for initials in [&["z", "g"][..], &["zh", "g"][..]] {
        assert!(
            lexicon
                .zh_initials(initials, true)
                .unwrap()
                .map(Result::unwrap)
                .any(|word| word == exact)
        );
    }
    assert!(
        lexicon
            .zh_initials(&["z", "g"], false)
            .unwrap()
            .map(Result::unwrap)
            .all(|word| word.word != "中国")
    );
    assert!(
        lexicon
            .zh_exact(&[id("guo"), id("zhong"), id("zhong")])
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn chinese_bigram_uses_shared_word_ids_and_preserves_unreadable_tokens() {
    let [lexicon, bigrams] = fixture_chinese();
    let (lexicon, bigrams) = (view(&lexicon), view(&bigrams));
    assert_eq!(lexicon.vocabulary_crc(), bigrams.vocabulary_crc());
    let china = lexicon.zh_word_id("中国").unwrap().unwrap();
    let people = lexicon.zh_word_id("人民").unwrap().unwrap();
    let unknown = lexicon.zh_word_id("甲乙丙").unwrap().unwrap();
    assert_eq!(lexicon.zh_word(china).unwrap(), Some("中国"));
    assert_eq!(bigrams.zh_bigram(china, people).unwrap(), Some(28));
    assert_eq!(bigrams.zh_bigram(china, unknown).unwrap(), Some(3));
    assert_eq!(bigrams.zh_bigram(people, china).unwrap(), None);
    assert_eq!(lexicon.zh_word(u32::MAX).unwrap(), None);
    assert!(matches!(
        bigrams.en_exact("china"),
        Err(Error::WrongKind { .. })
    ));
}

#[test]
fn chinese_word_model_compiles_singletons_and_rejects_future_versions() {
    let legacy = input("zh_bigram.tsv", "previous\tnext\tcount\n中国\t人民\t28\n");
    let model = input(
        "zh_bigram_witten_bell.tsv",
        "previous\tnext\tcount\n\t中国\t2\n\t人民\t1\n中国\t人民\t1\n",
    );
    let lexicon = fixture!("zh_lexicon");
    let [old_lexicon, old] = compile::chinese(&lexicon, &legacy).unwrap();
    let [new_lexicon, mut new] =
        compile::chinese_with_model(&lexicon, &legacy, Some(&model)).unwrap();
    assert_eq!(old_lexicon.bytes, new_lexicon.bytes);
    let (old, dictionary) = (view(&old), view(&new));
    assert!(old.is_legacy_chinese_bigram());
    assert!(!dictionary.is_legacy_chinese_bigram());
    assert_eq!(dictionary.entry_count(), 1);
    let lexicon = view(&new_lexicon);
    let china = lexicon.zh_word_id("中国").unwrap().unwrap();
    let people = lexicon.zh_word_id("人民").unwrap().unwrap();
    assert_eq!(dictionary.zh_bigram(china, people).unwrap(), Some(28));
    new.bytes[8..10].copy_from_slice(&3u16.to_le_bytes());
    assert!(matches!(
        Dictionary::from_bytes(&new.bytes),
        Err(Error::UnsupportedVersion(3))
    ));
}

#[test]
fn fixture_sentences_use_witten_bell_scores() {
    use fusion_core::{Engine, Query, Settings, dictionary::DictionarySet};

    let v2 = crate::DictionaryPack::fixtures().unwrap();
    let lexicon = v2.views().get(Kind::Chinese).unwrap();
    let bigram = v2.views().get(Kind::ChineseBigram).unwrap();
    let legacy = legacy_bigram_fixture();
    let mut engine = Engine::new(Settings::default());
    let query = Query {
        keys: "nihaoshijie",
        context_before_cursor: "",
        limit: 9,
    };
    assert!(lexicon.zh_word_id("你好世界").unwrap().is_none());
    engine.attach_dictionaries(DictionarySet::new([lexicon, view(&legacy)]).unwrap());
    let old = engine.candidates(query);
    assert!(!bigram.is_legacy_chinese_bigram());
    engine.attach_dictionaries(DictionarySet::new([lexicon, bigram]).unwrap());
    let new = engine.candidates(query);
    assert_eq!(old[0].text, "你好世界");
    assert_eq!(new[0].text, "你好世界");
    assert!(new[0].score > old[0].score);
    let seven = engine.candidates(Query {
        keys: "womenyiqiquchifan",
        ..query
    });
    assert_eq!(seven[0].text, "我们一起去吃饭");
}

#[test]
fn a_common_complete_homophone_keeps_its_frequency_rank() {
    use fusion_core::{Engine, Query, Settings, dictionary::DictionarySet};

    let words = input(
        "zh_lexicon.tsv",
        concat!(
            "word\tpinyin\tfrequency\tsource\n",
            "记得\tji de\t0.0002\ttest\n",
            "级的\tji de\t0.00001\ttest\n",
            "级\tji\t0.03\ttest\n",
            "机\tji\t0.03\ttest\n",
            "的\tde\t0.05\ttest\n",
        ),
    );
    let pairs = input(
        "zh_bigram.tsv",
        "previous\tnext\tcount\n级\t的\t200\n机\t的\t300\n",
    );
    let [lexicon, bigram] = compile::chinese(&words, &pairs).unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(DictionarySet::new([view(&lexicon), view(&bigram)]).unwrap());
    let candidates = engine.candidates(Query {
        keys: "jide",
        context_before_cursor: "",
        limit: 9,
    });
    assert_eq!(candidates[0].text, "记得");
}

#[test]
fn partial_query_consumes_separators_and_auxiliary_keys_and_uses_the_selected_word() {
    use fusion_core::{
        Engine, InputMode, Query, Settings, dictionary::DictionarySet, ranking::RankingOptions,
    };

    let [lexicon, bigrams] = compile::chinese(
        &input("zh_lexicon.tsv", "word\tpinyin\tfrequency\tsource\n小\txiao\t0.1\ttest\n和\the\t0.05\ttest\n河\the\t0.1\ttest\n"),
        &input("zh_bigram.tsv", "previous\tnext\tcount\n小\t和\t100\n"),
    ).unwrap();
    let auxiliary = compile::auxiliary(&input(
        "radical_aux.tsv",
        "hanzi\tradical_number\tradical\taux_code\n和\t115\t禾\th\n",
    ))
    .unwrap();
    let dicts = DictionarySet::new([view(&lexicon), view(&bigrams), view(&auxiliary)]).unwrap();
    for (mode, keys, covered, aux) in [
        (InputMode::FullPinyin, "xiao'he", 5, "he[h"),
        (
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            "xnhe",
            2,
            "heh",
        ),
    ] {
        let mut settings = Settings {
            input_mode: mode,
            ..Settings::default()
        };
        settings.pinyin.auxiliary.enabled = true;
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(dicts);
        let options = RankingOptions::default();
        let query = |keys| Query {
            keys,
            context_before_cursor: "",
            limit: 9,
        };
        let lanes = engine.candidate_lanes(query(keys));
        assert!(
            lanes
                .zh
                .iter()
                .any(|entry| entry.text == "小" && entry.covered_keys == covered)
        );
        assert!(
            lanes
                .zh
                .iter()
                .any(|entry| entry.text == "小和" && entry.covered_keys == keys.len())
        );
        assert_eq!(engine.candidate_lanes(query("he")).zh[0].text, "河");
        for ranked in [
            engine.ranked_candidates_with_prefix(query("he"), options, "小"),
            engine.candidate_list_with_prefix("he", "", options, "你好小"),
        ] {
            assert_eq!(ranked.lanes.zh[0].text, "和");
            assert_eq!(ranked.lanes.zh[0].covered_keys, 2);
        }
        let lanes = engine.candidate_lanes(query(aux));
        assert_eq!(lanes.zh[0].text, "和");
        assert_eq!(lanes.zh[0].covered_keys, aux.len());
    }
}

#[test]
fn unsupported_syllables_keep_word_ids_and_standard_aliases_are_searchable() {
    let lexicon = input(
        "zh_lexicon.tsv",
        "word\tpinyin\tfrequency\tsource\n掠\tlue\t1\ttest\n嗯\tng\t2\ttest\n",
    );
    let bigram = input("zh_bigram.tsv", "previous\tnext\tcount\n嗯\t掠\t9\n");
    let [lexicon, bigram] = compile::chinese(&lexicon, &bigram).unwrap();
    let (lexicon, bigram) = (view(&lexicon), view(&bigram));
    assert_eq!(lexicon.entry_count(), 1);
    let word = lexicon
        .zh_exact(&[id("lve")])
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(word.word, "掠");
    assert_eq!(
        bigram
            .zh_bigram(lexicon.zh_word_id("嗯").unwrap().unwrap(), word.id)
            .unwrap(),
        Some(9)
    );
    let metadata: serde_json::Value = serde_json::from_str(lexicon.metadata()).unwrap();
    assert_eq!(metadata["statistics"]["unknown_syllables"]["ng"], 1);
    assert_eq!(metadata["statistics"]["alias_occurrences"], 1);
}

#[test]
fn japanese_exact_and_prefix_return_lexical_features() {
    let lexicon = fixture!("ja_lexicon");
    let frequency = fixture!("ja_word_freq");
    let japanese = compile::JapaneseInput::new(&lexicon, Some(&frequency)).unwrap();
    let bytes = compile::japanese(&japanese).unwrap();
    let dict = view(&bytes);
    let stem = dict
        .ja_exact("うけたまわる")
        .unwrap()
        .map(Result::unwrap)
        .find(|word| word.surface == "承る" && word.conjugation_form == "終止形-一般")
        .unwrap();
    assert_eq!(stem.reading, "うけたまわる");
    assert_eq!(stem.lemma, "承る");
    assert!(stem.pos.starts_with("動詞"));
    assert_eq!(stem.conjugation_type, "五段-ラ行");
    assert_eq!(stem.cost, 9698);
    assert_eq!(stem.rank_cost, -486);
    assert!(
        dict.ja_prefix("うけたまわ")
            .unwrap()
            .map(Result::unwrap)
            .any(|word| word == stem)
    );
    assert!(
        dict.ja_prefix("うけたまわ")
            .unwrap()
            .map(Result::unwrap)
            .any(|word| word.surface == "承り" && word.lemma == "承る")
    );
    assert!(
        dict.ja_exact("うけたまわ")
            .unwrap()
            .map(Result::unwrap)
            .all(|word| word.surface != "承る")
    );

    let base = bytes.bytes.as_ptr() as usize;
    assert!((base..base + bytes.bytes.len()).contains(&(stem.surface.as_ptr() as usize)));
}

#[test]
fn japanese_frequency_round_trips_and_rejects_misaligned_rows_and_old_files() {
    let lexicon = fixture!("ja_lexicon");
    let frequency = fixture!("ja_word_freq");
    let kanji = fixture!("ja_kanji_mandarin");
    let japanese = compile::JapaneseInput::new(&lexicon, Some(&frequency)).unwrap();
    let bytes = compile::japanese(&japanese).unwrap();
    let mixed = mixed::compile(&japanese, &kanji, None).unwrap();
    let rank = |dict: &Compiled| {
        view(dict)
            .ja_exact("たべる")
            .unwrap()
            .map(Result::unwrap)
            .find(|word| word.surface == "食べる" && word.conjugation_form == "連体形-一般")
            .unwrap()
            .rank_cost
    };
    assert_eq!(rank(&bytes), -631_836);
    assert_eq!(
        view(&mixed)
            .ja_mixed_exact(&mixed_key("shi", "べる"))
            .unwrap()
            .map(Result::unwrap)
            .find(|word| word.surface == "食べる")
            .unwrap()
            .rank_cost,
        -631_836
    );
    let fallback = compile::JapaneseInput::new(&lexicon, None).unwrap();
    assert_eq!(rank(&compile::japanese(&fallback).unwrap()), 7491 + 32_768);

    for dict in [bytes, mixed] {
        let mut old = dict.bytes;
        old[8..10].copy_from_slice(&1u16.to_le_bytes());
        assert!(matches!(
            Dictionary::from_bytes(&old),
            Err(Error::UnsupportedVersion(1))
        ));
    }
    let mut lines: Vec<_> = frequency.tsv.lines().collect();
    lines.swap(1, 2);
    let swapped = input(frequency.name, &lines.join("\n"));
    assert!(
        matches!(compile::JapaneseInput::new(&lexicon, Some(&swapped)), Err(err) if err.contains("row does not match"))
    );
    lines.swap(1, 2);
    lines.pop();
    let short = input(frequency.name, &lines.join("\n"));
    assert!(
        matches!(compile::JapaneseInput::new(&lexicon, Some(&short)), Err(err) if err.contains("fewer rows"))
    );
}

#[test]
fn long_vowel_lookup_uses_corpus_evidence_and_preserves_attested_exact_readings() {
    let lexicon = input(
        "ja_lexicon.tsv",
        concat!(
            "surface\treading\tpos\tconjugation_type\tconjugation_form\tlemma\tcost\n",
            "東京\tとうきょう\t*\t*\t*\t東京\t1\n",
            "小坂\tおさか\t*\t*\t*\t小坂\t2\n",
            "大阪\tおおさか\t*\t*\t*\t大阪\t3\n",
            "叔母さん\tおばさん\t*\t*\t*\t叔母さん\t4\n",
            "お祖母さん\tおばあさん\t*\t*\t*\tお祖母さん\t5\n",
            "叔母さん方\tおばさんがた\t*\t*\t*\t叔母さん方\t6\n",
        ),
    );
    let frequency = input(
        "ja_word_freq.tsv",
        concat!(
            "surface\treading\tlemma\tform_count\tlemma_count\trank_cost\tpos\tconjugation_type\tconjugation_form\tsudachi_cost\n",
            "東京\tとうきょう\t東京\t616\t616\t-630784\t*\t*\t*\t1\n",
            "小坂\tおさか\t小坂\t0\t0\t32770\t*\t*\t*\t2\n",
            "大阪\tおおさか\t大阪\t170\t170\t-174080\t*\t*\t*\t3\n",
            "叔母さん\tおばさん\t叔母さん\t1\t1\t-1024\t*\t*\t*\t4\n",
            "お祖母さん\tおばあさん\tお祖母さん\t1024\t1024\t-1048576\t*\t*\t*\t5\n",
            "叔母さん方\tおばさんがた\t叔母さん方\t128\t128\t-131072\t*\t*\t*\t6\n",
        ),
    );
    let japanese = compile::JapaneseInput::new(&lexicon, Some(&frequency)).unwrap();
    let compiled = compile::japanese(&japanese).unwrap();
    let dictionary = view(&compiled);
    let alias = dictionary
        .ja_loose("ときょ")
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(
        (alias.surface, alias.reading, alias.rank_cost),
        ("東京", "とうきょう", -630_784)
    );
    let mut engine = fusion_core::Engine::new(fusion_core::Settings::default());
    engine.attach_dictionaries(fusion_core::dictionary::DictionarySet::new([dictionary]).unwrap());
    for (keys, first) in [
        ("tokyo", "東京"),
        ("osaka", "大阪"),
        ("obasann", "叔母さん"),
        ("obasan", "叔母さん"),
        ("obaasann", "お祖母さん"),
    ] {
        let lanes = engine.candidate_lanes(fusion_core::Query {
            keys,
            context_before_cursor: "",
            limit: 5,
        });
        assert_eq!(lanes.ja[0].text, first, "{keys}");
        if keys.starts_with("obasan") {
            assert_eq!(lanes.ja[1].text, "お祖母さん");
        }
    }

    let mut settings = fusion_core::Settings::default();
    settings.ranking.japanese_lane.prefix = 0;
    engine.update_settings(settings);
    let input = fusion_core::Query {
        keys: "obasann",
        context_before_cursor: "",
        limit: 5,
    };
    assert_eq!(engine.candidate_lanes(input).ja[0].text, "叔母さん方");
    let alias = engine.ranked_candidates(
        fusion_core::Query {
            keys: "tokyo",
            ..input
        },
        fusion_core::ranking::RankingOptions::default(),
    );
    assert!(
        alias.explanation.languages[1]
            .signals
            .iter()
            .all(|signal| !matches!(
                signal.kind,
                fusion_core::ranking::SignalKind::DictionaryWord
                    | fusion_core::ranking::SignalKind::Prefix
            ))
    );
}

#[test]
fn kanji_readings_and_radical_codes() {
    let kanji = compile::kanji(&fixture!("ja_kanji_mandarin")).unwrap();
    let dict = view(&kanji);
    let readings = dict
        .kanji_mandarin('承')
        .unwrap()
        .unwrap()
        .map(|reading| reading.unwrap().spelling())
        .collect::<Vec<_>>();
    assert_eq!(readings.first(), Some(&"cheng"));
    assert!(dict.kanji_mandarin('🤖').unwrap().is_none());

    let radicals = compile::auxiliary(&fixture!("radical_aux")).unwrap();
    assert_eq!(view(&radicals).auxiliary_code('钥').unwrap(), Some("J"));
    assert_eq!(view(&radicals).auxiliary_code('🤖').unwrap(), None);
}

#[test]
fn loanwords_use_loose_kana_and_case_preserving_reverse_results() {
    let unidic = fixture!("loanwords_unidic");
    let wold = fixture!("loanwords");
    let both = compile::loanwords(Some(&unidic), Some(&wold)).unwrap();
    let dictionary = view(&both);
    let computer = dictionary
        .loanword_by_kana("こんぴゅーた")
        .unwrap()
        .map(Result::unwrap)
        .find(|word| word.original == "computer")
        .unwrap();
    assert_eq!(computer.katakana, "コンピューター");
    assert!(
        computer
            .variants
            .split('|')
            .any(|variant| variant == "コンピュータ")
    );
    assert!(
        dictionary
            .loanword_by_loose_key("こんぴゅた")
            .unwrap()
            .map(Result::unwrap)
            .any(|word| word == computer)
    );
    assert!(
        dictionary
            .loanword_by_original("computer")
            .unwrap()
            .map(Result::unwrap)
            .any(|word| word == computer)
    );
    let arbeit = dictionary
        .loanword_by_original("arbeit")
        .unwrap()
        .map(Result::unwrap)
        .find(|word| word.katakana == "アルバイト")
        .unwrap();
    assert_eq!(arbeit.original, "Arbeit");
    assert_eq!(arbeit.language, "deu");

    let fallback = compile::loanwords(None, Some(&wold)).unwrap();
    assert!(
        view(&fallback)
            .loanword_by_original("idea")
            .unwrap()
            .map(Result::unwrap)
            .any(|word| word.katakana == "アイデア")
    );
    assert!(
        dictionary
            .loanword_by_original("idea")
            .unwrap()
            .map(Result::unwrap)
            .any(|word| word.katakana == "アイデア")
    );
}

#[test]
fn english_exact_and_prefix_preserve_frequencies() {
    let english = compile::english(&fixture!("en_words"), None).unwrap();
    let dict = view(&english);
    let word = dict.en_exact("computer").unwrap().next().unwrap().unwrap();
    assert_eq!(word.word, "computer");
    assert!(word.frequency > 0);
    assert!(
        dict.en_prefix("comp")
            .unwrap()
            .map(Result::unwrap)
            .any(|candidate| candidate == word)
    );
    assert!(
        dict.en_exact("comp")
            .unwrap()
            .map(Result::unwrap)
            .all(|candidate| candidate != word)
    );
    assert!(dict.en_prefix("🪟").unwrap().next().is_none());
}

#[test]
fn famous_english_people_use_exact_keys_and_preserve_display_spelling() {
    use fusion_core::{Engine, Query, Settings, dictionary::DictionarySet};

    let names = input(
        "en_famous_people.tsv",
        "keys\tname\tsitelinks\ntaylorswift\tTaylor Swift\t80\ncomputer\tComputer\t30\n",
    );
    let compiled = compile::english(&fixture!("en_words"), Some(&names)).unwrap();
    let dictionary = view(&compiled);
    assert_eq!(
        u16::from_le_bytes(compiled.bytes[8..10].try_into().unwrap()),
        1
    );
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(DictionarySet::new([dictionary]).unwrap());
    let english = |keys| {
        engine
            .candidate_lanes(Query {
                keys,
                context_before_cursor: "",
                limit: 9,
            })
            .en
    };
    assert_eq!(english("taylorswift")[0].text, "Taylor Swift");
    assert!(
        english("taylorswif")
            .iter()
            .all(|entry| entry.text != "Taylor Swift")
    );
    let computer = english("computer");
    assert_eq!(computer[0].text, "computer");
    assert!(
        computer
            .iter()
            .skip(1)
            .any(|entry| entry.text == "Computer")
    );
}

#[test]
fn japanese_person_names_are_available_only_for_a_complete_reading() {
    use fusion_core::{Engine, Query, Settings, dictionary::DictionarySet};

    let pos = fusion_core::dictionary::format::JAPANESE_PERSON_POS;
    let lexicon = input(
        "ja_lexicon.tsv",
        &format!(
            "surface\treading\tpos\tconjugation_type\tconjugation_form\tlemma\tcost\n青木茂\tあおきしげる\t{pos}\t*\t*\t青木茂\t-10\n"
        ),
    );
    let compiled =
        compile::japanese(&compile::JapaneseInput::new(&lexicon, None).unwrap()).unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(DictionarySet::new([view(&compiled)]).unwrap());
    let japanese = |keys| {
        engine
            .candidate_lanes(Query {
                keys,
                context_before_cursor: "",
                limit: 9,
            })
            .ja
    };
    assert!(
        japanese("aokishigeru")
            .iter()
            .any(|word| word.text == "青木茂")
    );
    assert!(
        japanese("aokishige")
            .iter()
            .all(|word| word.text != "青木茂")
    );
}

#[test]
fn famous_chinese_people_retain_positive_word_weights() {
    let [lexicon, _] = compile::chinese(
        &input(
            "zh_lexicon.tsv",
            "word\tpinyin\tfrequency\tsource\n素食\tsu shi\t0.001\tbase\n苏轼\tsu shi\t0.0002\tbase+wikidata-famous-people\n苏识\tsu shi\t0.00001\twikidata-famous-people\n",
        ),
        &input("zh_bigram.tsv", "previous\tnext\tcount\n"),
    )
    .unwrap();
    assert_eq!(
        u16::from_le_bytes(lexicon.bytes[8..10].try_into().unwrap()),
        1
    );
    let dictionary = view(&lexicon);
    let reading = ["su", "shi"].map(|s| SyllableId::from_spelling(s).unwrap());
    let words = dictionary
        .zh_exact(&reading)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(words.iter().any(|word| word.word == "苏轼"
        && word.is_person_name
        && !word.whole_input_only
        && (word.frequency - 0.0002).abs() < 1e-10));
    assert!(words.iter().any(|word| word.word == "素食"
        && !word.is_person_name
        && (word.frequency - 0.001).abs() < 5e-10));
    assert!(
        words
            .iter()
            .any(|word| word.word == "苏识" && word.whole_input_only)
    );
    assert!(
        dictionary
            .zh_initials(&["s", "sh"], false)
            .unwrap()
            .all(|word| word.unwrap().word != "苏识")
    );
}

#[test]
fn weak_chinese_words_keep_exact_readings_without_lending_language_evidence() {
    use fusion_core::{
        CandidateSource, Engine, Language, Query, Settings, dictionary::DictionarySet,
    };

    let [lexicon, bigram] = compile::chinese(
        &input(
            "zh_lexicon.tsv",
            concat!(
                "word\tpinyin\tfrequency\tsource\n",
                "聋儿\tlong er\t0.0000002\tjieba-dict+unihan-mandarin;whole-input-only\n",
                "海舟\thai zhou\t0.0000002\tjieba-dict+unihan-mandarin;whole-input-only\n",
                "俄亥俄州\te hai e zhou\t0.0000001\tbase\n",
                "龙\tlong\t0.0002\tbase\n",
                "研究\tyan jiu\t0.001\tbase\n",
                "我\two\t0.01\tbase\n",
                "和\the\t0.01\tbase\n",
            ),
        ),
        &input("zh_bigram.tsv", "previous\tnext\tcount\n"),
    )
    .unwrap();
    let english = compile::english(
        &input(
            "en_words.tsv",
            "word\tfrequency\nlonger\t200\nyanjiuhaizhou\t1\n",
        ),
        None,
    )
    .unwrap();
    assert_eq!(
        u16::from_le_bytes(lexicon.bytes[8..10].try_into().unwrap()),
        1
    );
    let chinese = view(&lexicon);
    let reading = ["long", "er"].map(|s| SyllableId::from_spelling(s).unwrap());
    let entry = chinese.zh_exact(&reading).unwrap().next().unwrap().unwrap();
    assert!(entry.whole_input_only && !entry.is_person_name && entry.frequency > 0.0);
    assert!(
        chinese
            .zh_initials(&["l", "e"], false)
            .unwrap()
            .next()
            .is_none()
    );

    let mut engine = Engine::new(Settings::default());
    engine
        .attach_dictionaries(DictionarySet::new([chinese, view(&bigram), view(&english)]).unwrap());
    let ranked = |keys| {
        engine
            .ranked_candidates(
                Query {
                    keys,
                    context_before_cursor: "",
                    limit: 9,
                },
                Default::default(),
            )
            .candidates
    };
    let longer = ranked("longer");
    assert_eq!(
        (&*longer[0].text, longer[0].language),
        ("longer", Language::English)
    );
    assert!(longer.iter().any(|word| word.text == "聋儿"));
    assert!(ranked("lhaizhou").iter().all(|word| word.text != "海舟"));
    assert!(
        ranked("wohehaizhou")
            .iter()
            .all(|word| !word.text.contains("海舟"))
    );
    let sentence = ranked("haizhouyanjiu");
    assert_eq!(sentence[0].text, "海舟研究");
    assert!(sentence.iter().all(|word| word.text != "海舟"));
    assert_eq!(ranked("yanjiuhaizhou")[0].language, Language::English);
    let exact = ranked("ehai'ezhou");
    assert_eq!(exact[0].text, "俄亥俄州");
    assert_eq!(exact[0].source, CandidateSource::Dictionary);
}

#[test]
fn damaged_header_is_rejected_and_invalid_index_reference_is_an_error() {
    let english = compile::english(
        &input("en_words.tsv", "word\tfrequency\ncomputer\t170\n"),
        None,
    )
    .unwrap();
    let bytes = english.bytes;
    let mut wrong_version = bytes.clone();
    wrong_version[8..10].copy_from_slice(&u16::MAX.to_le_bytes());
    assert!(matches!(
        Dictionary::from_bytes(&wrong_version),
        Err(Error::UnsupportedVersion(u16::MAX))
    ));
    for end in 0..bytes.len() {
        assert!(Dictionary::from_bytes(&bytes[..end]).is_err());
    }
    let mut changed = bytes.clone();
    *changed.last_mut().unwrap() ^= 128;
    assert!(matches!(
        Dictionary::from_bytes_verified(&changed),
        Err(Error::Checksum)
    ));
    assert!(Dictionary::from_bytes(&changed).is_ok());

    let mut forged = bytes;
    let main_key = u32::from_le_bytes(forged[40..44].try_into().unwrap()) as usize;
    forged[main_key..main_key + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let dictionary = Dictionary::from_bytes(&forged).unwrap();
    assert!(matches!(
        dictionary.en_exact("computer"),
        Err(Error::Malformed("pool offset"))
    ));
}

#[test]
fn bigram_tables_order_words_and_validate_counts() {
    let compiled = compile::bigrams(
        &input(
            "en_bigram.tsv",
            "previous\tnext\tcount\nthank\tthem\t4\nthank\tyou\t20\nthank\tgod\t4\n",
        ),
        Kind::EnglishBigram,
    )
    .unwrap();
    let dict = view(&compiled);
    assert_eq!(
        dict.bigram_followers("thank")
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        [("you", 20, 28), ("god", 4, 28), ("them", 4, 28)]
    );
    assert!(dict.bigram_followers("tha").unwrap().next().is_none());
    for rows in ["thank\tyou\t2\n", "thank\tyou\t3\nthank\tyou\t4\n"] {
        let data = format!("previous\tnext\tcount\n{rows}");
        assert!(compile::bigrams(&input("en_bigram.tsv", &data), Kind::EnglishBigram).is_err());
    }
}

fn mixed_key(pinyin: &str, kana: &str) -> Vec<u8> {
    let mut key = vec![0];
    key.extend(id(pinyin).raw().to_le_bytes());
    key.extend(kana.as_bytes());
    key
}

#[test]
fn mixed_compound_spellings_use_both_readings_and_keep_standard_first() {
    use fusion_core::{Engine, Query, Settings, dictionary::DictionarySet};

    let japanese = input(
        "ja_lexicon.tsv",
        concat!(
            "surface\treading\tpos\tconjugation_type\tconjugation_form\tlemma\tcost\n",
            "差し込む\tさしこむ\t動詞,一般\t五段-マ行\t終止形-一般\t差し込む\t8000\n",
            "差しこむ\tさしこむ\t動詞,一般\t五段-マ行\t終止形-一般\t差しこむ\t1000\n",
            "差し込ま\tさしこま\t動詞,一般\t五段-マ行\t未然形-一般\t差し込む\t8000\n",
            "差しこま\tさしこま\t動詞,一般\t五段-マ行\t未然形-一般\t差しこむ\t1000\n",
            "引っ越す\tひっこす\t動詞,一般\t五段-サ行\t終止形-一般\t引っ越す\t2000\n",
        ),
    );
    let kanji = input(
        "ja_kanji_mandarin.tsv",
        "kanji\tmandarin\treading_source\n差\tcha\ttest\n込\tru\ttest\n引\tyin\ttest\n越\tyue\ttest\n",
    );
    let japanese = compile::JapaneseInput::new(&japanese, None).unwrap();
    let lexicon = compile::japanese(&japanese).unwrap();
    let mixed = mixed::compile(&japanese, &kanji, None).unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(DictionarySet::new([view(&lexicon), view(&mixed)]).unwrap());

    for (keys, text, alternate) in [
        ("chashikomu", "差し込む", Some("差しこむ")),
        ("sashirumu", "差し込む", None),
        ("chashirumu", "差し込む", None),
        ("chashikomanai", "差し込まない", Some("差しこまない")),
        ("yinxtuyuesu", "引っ越す", None),
        ("yinltuyuesu", "引っ越す", None),
        ("hixtuyuesu", "引っ越す", None),
    ] {
        let hits = engine.candidate_lanes(Query {
            keys,
            context_before_cursor: "",
            limit: 9,
        });
        assert_eq!(hits.ja[0].text, text, "{keys}");
        if let Some(alternate) = alternate {
            assert!(
                hits.ja[1..].iter().any(|hit| hit.text == alternate),
                "{keys}"
            );
        }
    }
}

#[test]
fn mixed_index_limits_rare_combinations_and_filters_loan_variants() {
    let japanese = input(
        "ja_lexicon.tsv",
        "surface\treading\tpos\tconjugation_type\tconjugation_form\tlemma\tcost\n行く行\tいくぎょう\t*\t*\t*\t行く行\t10\n行く行く\tいくいく\t*\t*\t*\t行く行く\t10\n創氏\tそうし\t*\t*\t*\t創氏\t10\n",
    );
    let kanji = input(
        "ja_kanji_mandarin.tsv",
        "kanji\tmandarin\treading_source\n行\thang xing\ttest\n創\tchuang\ttest\n氏\tshi zhi\ttest\n",
    );
    let rare = input(
        "ja_kanji_mandarin_rare.tsv",
        "kanji\tmandarin\treading_source\n行\thang heng\ttest\n創\tqiang\ttest\n氏\tjing\ttest\n",
    );
    let japanese = compile::JapaneseInput::new(&japanese, None).unwrap();
    let compiled = mixed::compile(&japanese, &kanji, Some(&rare)).unwrap();
    let dict = view(&compiled);
    assert_eq!(dict.entry_count(), 18);
    let mut engine = fusion_core::Engine::new(fusion_core::Settings::default());
    engine.attach_dictionaries(fusion_core::dictionary::DictionarySet::new([dict]).unwrap());
    for first in ["hang", "xing", "heng"] {
        for last in ["hang", "xing", "heng"] {
            let is_rare = first == "heng" || last == "heng";
            let mut key = mixed_key(first, "く");
            key.extend(mixed_key(last, ""));
            if first == "heng" && last == "heng" {
                assert!(dict.ja_mixed_exact(&key).unwrap().next().is_none());
                continue;
            }
            let hit = dict.ja_mixed_exact(&key).unwrap().next().unwrap().unwrap();
            assert_eq!(hit.surface, "行く行");
            assert_eq!(hit.reading, "いくぎょう");
            assert_eq!(hit.rare_reading, is_rare);
            key.extend("く".as_bytes());
            assert_eq!(
                dict.ja_mixed_exact(&key).unwrap().next().is_some(),
                !is_rare
            );
            let lanes = engine.candidate_lanes(fusion_core::Query {
                keys: &format!("{first}ku{last}"),
                context_before_cursor: "",
                limit: 3,
            });
            assert_eq!(lanes.ja[0].text, "行く行");
            if is_rare {
                let list = engine.candidate_list(
                    &format!("{first}ku{last}"),
                    "",
                    fusion_core::ranking::RankingOptions::default(),
                );
                assert!(list.explanation.exact_match_lanes.is_empty());
                assert!(list.explanation.languages[1].signals.is_empty());
                assert_eq!(
                    list.candidates.last().unwrap().source,
                    fusion_core::CandidateSource::RareMixedReading
                );
            }
        }
    }

    let mut key = mixed_key("qiang", "");
    key.extend(mixed_key("jing", ""));
    let hit = dict.ja_mixed_exact(&key).unwrap().next().unwrap().unwrap();
    assert_eq!(hit.surface, "創氏");
    assert!(hit.rare_reading);

    let data = input(
        "loanwords_unidic.tsv",
        "katakana\tvariants\toriginal\toriginal_note\tpos\tlanguage\twasei_eigo\tlanguage_evidence\nカフェ\tカッフェ|カツフヱー|カ〜フェ|Ｃａｆｅ|幇\tcafe\t\t\teng?\t\t\n",
    );
    let compiled = compile::loanwords(Some(&data), None).unwrap();
    let dict = view(&compiled);
    let word = dict
        .loanword_by_kana("かっふぇ")
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(word.variants, "カッフェ");
    assert_eq!(word.original, "cafe");
    let metadata: serde_json::Value = serde_json::from_str(dict.metadata()).unwrap();
    assert_eq!(metadata["statistics"]["filtered_variants"], 4);
}

#[test]
fn chinese_scores_fuzzy_readings_with_unigrams_and_bigrams() {
    use fusion_core::{Engine, FuzzyPair, Query, Settings, dictionary::DictionarySet};
    let lexicon = input(
        "zh_lexicon.tsv",
        concat!(
            "word\tpinyin\tfrequency\tsource\n甲\tjia\t0.4\ttest\n假\tjia\t0.8\ttest\n乙\tyi\t0.7\ttest\n",
            "脏\tzang\t0.1\ttest\n张\tzhang\t1.0\ttest\n食\tsi\t0.2\ttest\n食\tshi\t0.2\ttest\n",
        ),
    );
    let bigrams = input(
        "zh_bigram.tsv",
        "previous\tnext\tcount\n甲\t乙\t8\n脏\t乙\t16\n",
    );
    let [lexicon, bigrams] = compile::chinese(&lexicon, &bigrams).unwrap();
    let settings = || Settings {
        fuzzy_pairs: vec![FuzzyPair::ZZh, FuzzyPair::AnAng, FuzzyPair::SSh],
        ..Settings::default()
    };
    let mut engine = Engine::new(settings());
    let query = |keys| Query {
        keys,
        context_before_cursor: "",
        limit: 9,
    };
    engine.attach_dictionaries(DictionarySet::new([view(&lexicon)]).unwrap());
    assert_eq!(engine.candidate_lanes(query("jiayi")).zh[0].text, "假乙");
    assert_eq!(engine.candidate_lanes(query("zangyi")).zh[0].text, "张乙");
    engine.attach_dictionaries(DictionarySet::new([view(&lexicon), view(&bigrams)]).unwrap());
    assert_eq!(engine.candidate_lanes(query("jiayi")).zh[0].text, "甲乙");
    assert_eq!(engine.candidate_lanes(query("zangyi")).zh[0].text, "脏乙");
    let fuzzy = engine.candidate_lanes(query("zan")).zh;
    assert_eq!(fuzzy[0].text, "张");
    assert_eq!(fuzzy[0].annotation.as_deref(), Some("模糊音 z/zh、an/ang"));

    let mut settings = settings();
    settings.ranking.chinese_fuzzy_penalty = 0;
    engine.update_settings(settings);
    let same_word = engine.candidate_lanes(query("si")).zh;
    assert_eq!(same_word.iter().filter(|c| c.text == "食").count(), 1);
    assert_eq!(same_word[0].reading, "si");
    assert!(same_word[0].annotation.is_none());

    let mut settings = Settings {
        fuzzy_pairs: vec![FuzzyPair::ZZh],
        ..Settings::default()
    };
    settings.ranking.chinese_fuzzy_penalty = 4 * 1024;
    engine.update_settings(settings);
    assert_eq!(engine.candidate_lanes(query("zang")).zh[0].text, "脏");
}

#[test]
fn frequent_chinese_character_pairs_keep_priority_over_japanese_mixed_hits() {
    use fusion_core::{
        Engine, Query, Settings,
        dictionary::DictionarySet,
        ranking::{RankingOptions, SignalKind},
    };
    let lexicon = input(
        "zh_lexicon.tsv",
        "word\tpinyin\tfrequency\tsource\n成\tcheng\t0.1\ttest\n如\tru\t0.1\ttest\n",
    );
    let bigrams = input("zh_bigram.tsv", "previous\tnext\tcount\n成\t如\t35\n");
    let [lexicon, bigrams] = compile::chinese(&lexicon, &bigrams).unwrap();
    let pack = crate::DictionaryPack::fixtures().unwrap();
    let mixed = pack.views().get(Kind::JapaneseMixed).unwrap();
    let mut engine = Engine::new(Settings::default());
    let query = Query {
        keys: "chengru",
        context_before_cursor: "",
        limit: 9,
    };
    engine.attach_dictionaries(DictionarySet::new([view(&lexicon), mixed]).unwrap());
    assert_eq!(engine.candidates(query)[0].text, "承る");
    engine
        .attach_dictionaries(DictionarySet::new([view(&lexicon), view(&bigrams), mixed]).unwrap());
    let result = engine.ranked_candidates(query, RankingOptions::default());
    assert_eq!(result.candidates[0].text, "成如");
    assert!(
        result.explanation.languages[0]
            .signals
            .iter()
            .any(|signal| signal.kind == SignalKind::SupportedChineseComposition)
    );
}
