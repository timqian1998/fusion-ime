use std::{env, path::PathBuf};

use fusion_cli::DictionaryPack;

use super::*;

fn apply(trial: &mut Trial<'_>, action: Action) -> Value {
    with_learning_time(1_800_000_000.0, || trial.apply(action)).unwrap()
}

fn type_keys(trial: &mut Trial<'_>, keys: &str) -> Value {
    keys.chars()
        .map(|key| {
            apply(
                trial,
                Action::Key {
                    key: key.to_string(),
                },
            )
        })
        .last()
        .unwrap()
}

fn candidate_texts(view: &Value) -> Vec<&str> {
    view["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|candidate| candidate["text"].as_str().unwrap())
        .collect()
}

#[test]
fn keys_pages_context_and_display() {
    let pack = DictionaryPack::fixtures().unwrap();
    let mut trial = Trial::new(pack.views(), Scheme::Quanpin);
    assert!(trial.engine.settings().autocorrect);
    let view = type_keys(&mut trial, "xiaoku");
    assert_eq!(view["composition"], "xiao ku");
    assert_eq!(view["selected"], "");
    assert_eq!(view["remaining"], "xiaoku");
    assert_eq!(view["page"], 1);
    assert_eq!(view["candidates"][0]["index"], 1);

    let first = type_keys(&mut trial, "=");
    if view["hasNext"] == true {
        assert_eq!(first["page"], 2);
        assert_eq!(apply(&mut trial, Action::Page { delta: -1 })["page"], 1);
    }
    let switched = apply(&mut trial, Action::Key { key: "Tab".into() });
    assert!(!switched["forcedLanguage"].is_null());
    assert_eq!(
        apply(
            &mut trial,
            Action::Key {
                key: "Backspace".into()
            }
        )["remaining"],
        "xiaok"
    );
    assert_eq!(
        apply(
            &mut trial,
            Action::Key {
                key: "Escape".into()
            }
        )["composition"],
        ""
    );

    apply(
        &mut trial,
        Action::SetContext {
            text: "日本では".into(),
        },
    );
    let tsunami = type_keys(&mut trial, "tsunami");
    let japanese = tsunami["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["text"] == "津波")
        .unwrap();
    assert_eq!(
        (japanese["note"].as_str(), japanese["noteKind"].as_str()),
        (Some("つなみ"), Some("kana"))
    );
    apply(&mut trial, Action::Clear);
    let arubaito = type_keys(&mut trial, "arubaito");
    let loanword = arubaito["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|candidate| candidate["text"] == "アルバイト")
        .unwrap();
    assert_eq!(
        (loanword["note"].as_str(), loanword["noteKind"].as_str()),
        (Some("〔德〕Arbeit"), Some("loanword"))
    );
}

#[test]
fn minus_on_the_first_page_can_type_japanese_long_vowels() {
    let pack = DictionaryPack::fixtures().unwrap();
    let mut trial = Trial::new(pack.views(), Scheme::Quanpin);
    let view = type_keys(&mut trial, "ko-hi-");
    assert_eq!(view["remaining"], "ko-hi-");
    assert_eq!(view["page"], 1);
    assert!(candidate_texts(&view).contains(&"コーヒー"));
}

#[test]
fn commit_scheme_change_and_in_memory_learning() {
    let pack = DictionaryPack::fixtures().unwrap();
    let mut trial = Trial::new(pack.views(), Scheme::Quanpin);
    for (scheme, keys) in [(Scheme::Xiaohe, "rshe"), (Scheme::Weiruan, "rshe")] {
        apply(&mut trial, Action::SetScheme { scheme });
        for _ in 0..3 {
            let view = type_keys(&mut trial, keys);
            assert_eq!(view["composition"], "rong he");
            let index = candidate_texts(&view)
                .iter()
                .position(|&word| word == "融合")
                .unwrap()
                + 1;
            assert_eq!(
                apply(&mut trial, Action::Select { index })["commit"],
                "融合"
            );
            assert_eq!(
                apply(
                    &mut trial,
                    Action::SetContext {
                        text: String::new()
                    }
                )["commit"],
                ""
            );
        }
        assert_eq!(type_keys(&mut trial, keys)["candidates"][0]["text"], "融合");
        assert_eq!(type_keys(&mut trial, " ")["commit"], "融合");
    }
    // `rshe` is the same in both layouts, so also check keys only one of them reads this way:
    // ing is K in Xiaohe and the semicolon in Microsoft; zero-initial a is aa and oa.
    for (scheme, keys, composition) in [
        (Scheme::Xiaohe, "mktm", "ming tian"),
        (Scheme::Weiruan, "m;tm", "ming tian"),
        (Scheme::Xiaohe, "aa", "a"),
        (Scheme::Weiruan, "oa", "a"),
        (Scheme::Weiruan, "lyse", "lv se"),
    ] {
        apply(&mut trial, Action::SetScheme { scheme });
        assert_eq!(type_keys(&mut trial, keys)["composition"], composition);
        apply(&mut trial, Action::Clear);
    }
    assert!(!trial.engine.ranking_memory().learning_entries().is_empty());
    let mut fresh = Trial::new(pack.views(), Scheme::Quanpin);
    assert!(fresh.engine.ranking_memory().learning_entries().is_empty());
    type_keys(&mut fresh, "xiao");
    assert_eq!(
        apply(
            &mut fresh,
            Action::Key {
                key: "Enter".into()
            }
        )["commit"],
        "xiao"
    );
    let first = type_keys(&mut fresh, "ku")["candidates"][0]["text"].clone();
    assert_eq!(type_keys(&mut fresh, "1")["commit"], first);
    assert!(fresh.apply(Action::Select { index: 1 }).is_err());
    assert!(fresh.apply(Action::Page { delta: 2 }).is_err());
}

fn stage(bytes: &[u8]) {
    let pointer = alloc(bytes.len());
    assert!(!pointer.is_null());
    // SAFETY: alloc reserves exactly this many bytes and the call is synchronous.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer, bytes.len()) };
}

fn response(pointer: *const u8) -> Value {
    // SAFETY: The preceding call returned this live buffer and result_len gives its length.
    serde_json::from_slice(unsafe { std::slice::from_raw_parts(pointer, result_len()) }).unwrap()
}

#[test]
fn native_exports_validate_staging_and_dictionary_kinds() {
    assert!(alloc(0).is_null());
    stage(b"discard me");
    dealloc();
    assert_eq!(response(call())["error"], "missing input buffer");
    stage(b"{");
    assert!(
        response(call())["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid request")
    );
    stage(br#"{"op":"clear","now_ms":0}"#);
    assert_eq!(response(call())["error"], "engine is not initialized");
    stage(br#"{"op":"init","now_ms":0,"scheme":"quanpin"}"#);
    assert_eq!(
        response(call())["error"],
        "missing dictionary: zh_lexicon.dict"
    );
    let file = fusion_core::dictionary::format::encode(Kind::English, 0, [&[]; 7]).unwrap();
    stage(&file);
    assert_eq!(
        response(load_dict(1))["error"],
        "incorrect dictionary kind for zh_lexicon.dict"
    );
    stage(&file);
    assert_eq!(response(load_dict(6))["ok"], true);
    stage(&file);
    assert_eq!(
        response(load_dict(6))["error"],
        "duplicate dictionary: en_words.dict"
    );
    stage(b"not a dictionary");
    assert!(
        response(load_dict(3))["error"]
            .as_str()
            .unwrap()
            .contains("header")
    );
}

#[test]
#[ignore = "requires the generated web pack and the current full pack"]
fn web_quality_matches_full_pack() {
    let home = PathBuf::from(env::var_os("FUSION_IME_HOME").unwrap());
    let web = env::var_os("FUSION_WEB_TRY_DIR")
        .filter(|path| !path.is_empty())
        .map_or_else(|| home.join("web-try"), PathBuf::from);
    // SAFETY: These generated files stay unchanged while the comparison is running.
    let (full_pack, web_pack) = unsafe {
        (
            DictionaryPack::map(&home.join("dict")).unwrap(),
            DictionaryPack::map(&web).unwrap(),
        )
    };
    let web_views = web_pack.views();
    let lexicon = web_views.get(Kind::Chinese).unwrap();
    let word_model = web_views.get(Kind::ChineseBigram).unwrap();
    assert_eq!(lexicon.vocabulary_crc(), word_model.vocabulary_crc());
    assert!(!word_model.is_legacy_chinese_bigram());
    assert!(
        word_model.entry_count() > 0,
        "web word model has no bigrams"
    );
    for line in include_str!("../../../data/zh_common_words.tsv")
        .lines()
        .skip(1)
    {
        let mut fields = line.split('\t');
        let word = fields.next().unwrap();
        if fields.nth(1) != Some("alias") {
            assert!(
                lexicon.zh_word_id(word).unwrap().is_some(),
                "missing {word}"
            );
        }
    }
    let cases: Vec<Value> = serde_json::from_str(include_str!("../tests/quality.json")).unwrap();
    for case in cases {
        let scheme = serde_json::from_value(case["scheme"].clone()).unwrap();
        let keys = case["keys"].as_str().unwrap();
        let full = type_keys(&mut Trial::new(full_pack.views(), scheme), keys);
        let web = type_keys(&mut Trial::new(web_views, scheme), keys);
        let expected = candidate_texts(&full);
        let actual = candidate_texts(&web);
        eprintln!("{keys}: full {expected:?}; web {actual:?}");
        if let Some(first4) = case["first4"].as_array() {
            let reference: Vec<_> = first4.iter().map(|value| value.as_str().unwrap()).collect();
            assert_eq!(expected.get(..4), Some(reference.as_slice()), "full {keys}");
            assert_eq!(actual.get(..4), expected.get(..4), "web {keys}");
        }
        if let Some(contains) = case["contains"].as_str() {
            assert!(
                expected.contains(&contains) && actual.contains(&contains),
                "{keys}"
            );
        }
        if let Some(first) = case["first"].as_str() {
            assert_eq!(expected.first(), Some(&first), "full {keys}");
            assert_eq!(actual.first(), Some(&first), "web {keys}");
        }
    }
    // Changing corpora can move homophones to different positions. The loaded
    // model still has to affect the visible sentence candidates.
    let web_without_model = DictionarySet::new(
        Kind::ALL
            .into_iter()
            .filter(|&kind| kind != Kind::ChineseBigram)
            .filter_map(|kind| web_views.get(kind)),
    )
    .unwrap();
    assert!(
        ["bushizhengfu", "nihaoshijie", "womenyiqiquchifan"]
            .into_iter()
            .any(|keys| {
                let visible = |views| {
                    let result = type_keys(&mut Trial::new(views, Scheme::Quanpin), keys);
                    result["candidates"].clone()
                };
                visible(web_views) != visible(web_without_model)
            }),
        "loading the Chinese model did not affect any sentence candidates"
    );
}
