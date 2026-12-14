use std::process::Command;

#[test]
fn memory_sync_reports_one_peer_and_unavailable_folders() {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("fusion-cli-sync-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let cloud = root.join("cloud folder");
    let sync = |journal, folder: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
            .args(["memory-sync", "--memory-file"])
            .arg(root.join(journal))
            .arg("--sync-folder")
            .arg(folder)
            .output()
            .unwrap()
    };
    let unavailable = sync("a.log", &cloud);
    assert_eq!(unavailable.status.code(), Some(2));
    assert!(
        String::from_utf8(unavailable.stdout)
            .unwrap()
            .contains("error=Unavailable")
    );
    fs::create_dir(&cloud).unwrap();
    let first = sync("a.log", &cloud);
    assert!(first.status.success(), "{:?}", first.stderr);
    assert!(
        String::from_utf8(first.stdout)
            .unwrap()
            .contains("devices=0")
    );
    let second = sync("b.log", &cloud);
    assert!(second.status.success(), "{:?}", second.stderr);
    assert!(
        String::from_utf8(second.stdout)
            .unwrap()
            .contains("devices=1")
    );
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn help_lists_supported_options() {
    for args in [&[][..], &["--help"], &["-h"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
            .args(args)
            .output()
            .unwrap();

        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains("Usage: fusion-cli"));
        assert!(help.contains("--help"));
        assert!(help.contains("--version"));
        assert!(help.contains("romaji"));
        assert!(help.contains("punct"));
    }
}

#[test]
fn punct_replays_context_quotes_and_composition_decisions() {
    let cases: &[(&[&str], &str)] = &[
        (
            &["--before", "我们", "--key", ","],
            "text=\"，\" delete_before=0 language=Chinese reason=CjkContext",
        ),
        (
            &["--before", "東京", "--last-language", "ja", "--key", "["],
            "text=\"【\" delete_before=0 language=Chinese reason=CjkContext",
        ),
        (
            &["--before", "我用 iPhone", "--key", "["],
            "text=\"【\" delete_before=0 language=Chinese reason=CjkContext",
        ),
        (
            &["--before", "共3", "--key", "."],
            "text=\"。\" delete_before=0 language=Chinese reason=CjkContext",
        ),
        (
            &["--before", "hello ", "--automatic-space", "--key", ","],
            "text=\",\" delete_before=1",
        ),
        (
            &["--last-language", "ja", "--double-open", "--key", "\""],
            "text=\"”\"",
        ),
        (&["--before", "‘引文", "--key", "'"], "text=\"’\""),
        (
            &["--before", "カナ", "--halfwidth", "--key", "["],
            "text=\"[\" delete_before=0 language=English reason=ForcedHalfwidth",
        ),
        (
            &["--before", "hello", "--fullwidth", "--key", ","],
            "text=\"，\" delete_before=0 language=Chinese reason=LatinContext",
        ),
        (
            &["--before", "3", "--fullwidth", "--key", "."],
            "text=\"。\" delete_before=0 language=Chinese reason=DefaultChinese",
        ),
        (
            &["--compose", "n", "--scheme", "weiruan", "--key", ";"],
            "action=SchemeKey",
        ),
        (&["--compose", "xi", "--key", "'"], "action=PinyinSeparator"),
        (
            &["--compose", "yao", "--key", "[", "--aux"],
            "action=AuxiliaryGuide",
        ),
        (&["--compose", "ko", "--key", "-"], "action=RomajiLongVowel"),
        (
            &["--compose", "www", "--key", "."],
            "action=Verbatim\ncandidate=\"www.\"",
        ),
        (
            &["--compose", "name", "--key", "@"],
            "action=Verbatim\ncandidate=\"name@\"",
        ),
        (
            &["--compose", "nihao", "--key", "3"],
            "action=CandidateSelection",
        ),
        (
            &[
                "--compose",
                "nihao",
                "--before",
                "英文 abc",
                "--key",
                ",",
                "--candidate-language",
                "zh",
            ],
            "action=Punctuation\ntext=\"，\" delete_before=0 language=Chinese reason=CjkContext",
        ),
    ];
    for (args, expected) in cases {
        let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
            .arg("punct")
            .args(*args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {:?}", output.stderr);
        let stdout = String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n");
        assert!(stdout.contains(expected), "{args:?}: {stdout}");
    }
}

#[test]
fn punct_rejects_invalid_keys_languages_and_schemes() {
    let cases: &[&[&str]] = &[
        &[],
        &["--key", "!!"],
        &["--key", ",", "--last-language", "xx"],
        &["--key", ",", "--scheme", "unknown"],
    ];
    for args in cases {
        let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
            .arg("punct")
            .args(*args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("punct --help")
        );
    }
}

#[test]
fn version_matches_the_package() {
    for option in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
            .arg(option)
            .output()
            .unwrap();

        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim_end(),
            concat!("fusion-cli ", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn invalid_arguments_fail() {
    for args in [&["--unknown"][..], &["--help", "extra"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
            .args(args)
            .output()
            .unwrap();

        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8(output.stderr).unwrap().contains("--help"));
    }
}

#[test]
fn pinyin_prints_ranked_paths_and_honors_limit() {
    let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
        .args(["pinyin", "--scheme", "quanpin", "--limit", "2", "xian"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["1. cost=0 xian", "2. cost=0 xi an"]
    );
}

#[test]
fn pinyin_supports_fuzzy_and_auxiliary_options() {
    let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
        .args([
            "pinyin", "--scheme", "xiaohe", "--fuzzy", "z-zh", "--aux", "zaj",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("za[aux=j]"));
    assert!(text.contains("zha(fuzzy)[aux=j]"));
    assert!(text.contains("za ji(incomplete)"));
}

#[test]
fn pinyin_reports_configuration_errors() {
    for args in [
        ["--scheme", "unknown", "ni"],
        ["--fuzzy", "unknown", "ni"],
        ["--limit", "-1", "ni"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
            .arg("pinyin")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("pinyin --help")
        );
    }
}

#[test]
fn romaji_prints_all_readings_with_alignment_and_normalized_kana() {
    let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
        .args(["romaji", "kanyuu"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        [
            "1. cost=0 hiragana=かにゅう katakana=カニュウ loose=かにゅ",
            "   spans=[0..2, 2..5, 2..5, 5..6]",
            "2. cost=2 hiragana=かんゆう katakana=カンユウ loose=かんゆ",
            "   spans=[0..2, 2..3, 3..5, 5..6]",
        ]
    );
}

#[test]
fn romaji_prints_unfinished_suffixes_and_reports_invalid_input() {
    let pending = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
        .args(["romaji", "kak"])
        .output()
        .unwrap();
    assert!(pending.status.success());
    assert!(
        String::from_utf8(pending.stdout)
            .unwrap()
            .contains("incomplete=2..3")
    );

    let invalid = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
        .args(["romaji", "ka3"])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(2));
    assert!(
        String::from_utf8(invalid.stderr)
            .unwrap()
            .contains("unreadable romaji at byte 2 ('3')")
    );
}

#[test]
fn session_replays_character_chunks_and_function_keys() {
    let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
        .args([
            "session",
            "--dict",
            "fixtures",
            "{left}",
            "zhongguo{space}",
            "made",
            "{tab}{tab}{pgdn}{pgup}{right}{up}{down}{bs}{esc}",
            "Tokyo{enter}",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    let stdout = String::from_utf8(output.stdout).unwrap();
    for expected in [
        "Left handled=false",
        "commit=\"中国\"",
        "forced=Some(Chinese)",
        "forced=Some(Japanese)",
        "commit=\"Tokyo\"",
    ] {
        assert!(stdout.contains(expected), "{expected}: {stdout}");
    }
    for args in [&["{missing}"][..], &["--scheme", "unknown", "a"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_fusion-cli"))
            .arg("session")
            .args(args.iter().copied())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
    }
}
