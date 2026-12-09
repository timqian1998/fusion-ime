use std::{env, fmt::Write as _, fs, process::Command, time::SystemTime};

use fusion_cli::DictionaryPack;
use fusion_core::{
    Engine, InputMode, Query, Settings,
    auxiliary::{Scheme, Source},
    dictionary::Kind,
};
use fusion_session::{Context, Key, Modifiers, Session, candidate_note};

#[test]
fn imported_shapes_rank_first_across_input_schemes() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = env::temp_dir().join(format!("fusion-cli-aux-{}-{stamp}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let source = directory.join("形码.bin");
    let destination = directory.join("playground/aux_xiaohe.tsv");
    let dictionaries = directory.join("dict");
    DictionaryPack::write_fixtures(&dictionaries).unwrap();
    // The importer can read Unihan without loading the Japanese lexicon.
    fs::write(dictionaries.join(Kind::Japanese.file_name()), b"invalid").unwrap();
    let import = || {
        Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
            .arg("import-aux")
            .arg(&source)
            .arg(&destination)
            .env("FUSION_IME_HOME", &directory)
            .output()
            .unwrap()
    };
    // 乗 has cheng in the fixture's Mandarin readings, but not in its Chinese lexicon.
    fs::write(&source, "乗\tigjk\n").unwrap();
    let too_small = import();
    assert!(!too_small.status.success());
    assert!(
        String::from_utf8(too_small.stderr)
            .unwrap()
            .contains("小鹤双拼吻合：1/1")
    );
    assert!(!destination.exists());

    let mut rows = String::from("字\t形码\n钥\tjk\n钥\tqx\n");
    for character in ('一'..).take(2_000) {
        writeln!(rows, "{character}\taa").unwrap();
    }
    fs::write(&source, rows).unwrap();
    let result = import();
    assert!(result.status.success(), "{:?}", result);
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("单字：2001")
    );
    let pack = DictionaryPack::fixtures().unwrap();
    let query = |engine: &Engine<'_>, keys: &str| {
        engine.candidates(Query {
            keys,
            context_before_cursor: "",
            limit: 9,
        })
    };

    for (scheme, base) in [("xiaohe", "yc"), ("weiruan", "yk"), ("quanpin", "yao[")] {
        let mut settings = Settings::default();
        if scheme != "quanpin" {
            settings.input_mode = InputMode::Shuangpin {
                scheme_id: scheme.into(),
            };
        }
        settings.pinyin.auxiliary.enabled = true;
        settings.pinyin.auxiliary.scheme = Scheme::Xiaohe;
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(pack.views());
        assert_eq!(engine.auxiliary_source(), Source::RadicalFallback);
        assert_eq!(query(&engine, &format!("{base}j"))[0].text, "钥");
        assert!(engine.load_xiaohe_auxiliary(&source).is_err());
        engine.load_xiaohe_auxiliary(&destination).unwrap();
        assert_eq!(engine.auxiliary_source(), Source::Xiaohe);
        for suffix in ["j", "jk", "q", "qx"] {
            let keys = format!("{base}{suffix}");
            let candidates = query(&engine, &keys);
            assert_eq!(candidates[0].text, "钥", "{scheme} {keys}");
            assert_eq!(candidates[0].covered_keys, keys.len());
        }
        assert!(
            engine
                .load_xiaohe_auxiliary(&directory.join("missing"))
                .is_err()
        );
        assert_eq!(engine.auxiliary_source(), Source::RadicalFallback);
        assert_eq!(query(&engine, &format!("{base}j"))[0].text, "钥");
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn shape_notes_follow_the_active_source_without_changing_candidates() {
    let pack = DictionaryPack::fixtures().unwrap();
    let mut settings = Settings::default();
    assert!(!settings.pinyin.auxiliary.show_shape_codes);
    settings.input_mode = InputMode::Shuangpin {
        scheme_id: "xiaohe".into(),
    };
    settings.pinyin.auxiliary.enabled = true;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(pack.views());
    let mut session = Session::default();
    for c in "ycj".chars() {
        session.key(
            &mut engine,
            Key::Character(c),
            Modifiers::default(),
            Context::default(),
        );
    }
    let before = session.candidates().to_vec();
    assert_eq!(before[0].text, "钥");
    assert_eq!(candidate_note(&engine, &before[0]), "");

    let mut settings = Settings {
        input_mode: InputMode::Shuangpin {
            scheme_id: "xiaohe".into(),
        },
        ..Settings::default()
    };
    settings.pinyin.auxiliary.enabled = true;
    settings.pinyin.auxiliary.show_shape_codes = true;
    engine.update_settings(settings);
    session.refresh(&engine, None);
    assert_eq!(session.candidates(), before);
    assert_eq!(candidate_note(&engine, &session.candidates()[0]), "j");

    let mut candidate = before[0].clone();
    candidate.text = "钥匙".into();
    assert_eq!(candidate_note(&engine, &candidate), "");
    candidate.text = "钥".into();
    candidate.language = fusion_core::Language::Japanese;
    candidate.reading = "かぎ".into();
    assert_eq!(candidate_note(&engine, &candidate), "かぎ");
    candidate.language = fusion_core::Language::English;
    assert_eq!(candidate_note(&engine, &candidate), "");
    candidate.source = fusion_core::CandidateSource::Loanword;
    candidate.annotation = Some("〔德〕Arbeit".into());
    assert_eq!(candidate_note(&engine, &candidate), "〔德〕Arbeit");
}
