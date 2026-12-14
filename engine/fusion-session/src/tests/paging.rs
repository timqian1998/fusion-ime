use super::*;
use Key::Character as Ch;
use PagingDirection::{Next, Previous};
use fusion_core::PagingKeys;

const ALL: PagingKeys = PagingKeys {
    arrows: true,
    minus_equal: true,
    brackets: true,
};

fn press<'a>(session: &'a mut Session, engine: &mut Engine<'_>, key: Key) -> View<'a> {
    session.key(engine, key, Modifiers::default(), Context::default())
}

fn compose(engine: &mut Engine<'_>, keys: &str) -> Session {
    let mut session = Session::default();
    for key in keys.chars() {
        let view = press(&mut session, engine, Ch(key));
        assert!(view.handled && view.commit.is_empty());
    }
    assert_eq!(session.view(engine, false).remaining, keys);
    session
}

fn dictionary() -> Vec<u8> {
    let reading = SyllableId::from_spelling("ku").unwrap().raw().to_le_bytes();
    let mut pool = vec![2, 0, reading[0], reading[1]];
    let keys = [0; 8]; // One reading at pool offset 0, starting at row 0.
    let mut rows = Vec::new();
    let mut words = Vec::new();
    for (i, word) in "苦哭库酷裤枯窟骷绔箍古咕姑故谷顾孤鼓固骨估辜菇沽"
        .chars()
        .enumerate()
    {
        let offset = pool.len() as u32;
        let mut buffer = [0; 4];
        let text = word.encode_utf8(&mut buffer);
        pool.extend_from_slice(&(text.len() as u16).to_le_bytes());
        pool.extend_from_slice(text.as_bytes());
        words.extend_from_slice(&offset.to_le_bytes());
        rows.extend(
            [i as u32, 0.003_f32.to_bits()]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
    }
    encode(
        Kind::Chinese,
        0,
        [b"{}", &pool, &keys, &rows, &[], &[], &words],
    )
    .unwrap()
}

fn engine(bytes: &[u8]) -> Engine<'_> {
    let dictionary = Dictionary::from_bytes(bytes).unwrap();
    let mut engine = Engine::new(Settings {
        paging_keys: ALL,
        ..Settings::default()
    });
    engine.attach_dictionaries(DictionarySet::new([dictionary]).unwrap());
    engine
}

#[test]
fn enabled_paging_agrees_with_the_query_at_all_page_positions() {
    let bytes = dictionary();
    let mut engine = engine(&bytes);
    let mut session = compose(&mut engine, "ku");
    let mut middle = session.clone();
    press(&mut middle, &mut engine, Key::PageDown);
    assert!(middle.page().has_previous && middle.page().has_next);
    let mut last = middle.clone();
    while last.page().has_next {
        press(&mut last, &mut engine, Key::PageDown);
    }
    for start in [&session, &middle, &last] {
        let page = start.page();
        let candidates = start.candidates().to_vec();
        for (key, direction) in [
            (Key::Left, Previous),
            (Key::PageUp, Previous),
            (Ch('<'), Previous),
            (Key::Right, Next),
            (Key::PageDown, Next),
            (Ch('>'), Next),
            (Ch('='), Next),
            (Ch('-'), Previous),
        ] {
            if key == Ch('-') && !page.has_previous {
                continue;
            }
            let modifiers = Modifiers {
                shift: matches!(key, Ch('<' | '>')),
                ..Modifiers::default()
            };
            assert_eq!(
                start.paging_direction(&engine, key, modifiers, false),
                Some(direction)
            );
            assert_eq!(start.page(), page);
            assert_eq!(start.candidates(), candidates);
            let mut attempt = start.clone();
            let view = attempt.key(&mut engine, key, modifiers, Context::default());
            let index = match direction {
                Previous => page.index.saturating_sub(1),
                Next => page.index + usize::from(page.has_next),
            };
            assert_eq!(
                (view.handled, view.commit, view.remaining, view.page.index),
                (true, "", "ku", index)
            );
        }
    }
    for (host_has_previous, direction) in [(false, None), (true, Some(Previous))] {
        assert_eq!(
            session.paging_direction(&engine, Ch('-'), Modifiers::default(), host_has_previous),
            direction
        );
        assert_eq!(session.page().index, 0);
    }
    let view = press(&mut session, &mut engine, Ch('-'));
    assert_eq!(
        (view.commit, view.remaining, view.page.index),
        ("", "ku-", 0)
    );

    let mut second = middle;
    let view = press(&mut second, &mut engine, Ch('-'));
    assert_eq!(
        (view.commit, view.remaining, view.page.index),
        ("", "ku", 0)
    );
    assert_eq!(press(&mut second, &mut engine, Ch('-')).remaining, "ku-");
}

#[test]
fn bindings_can_be_disabled_independently_during_composition() {
    let bytes = dictionary();
    let mut engine = engine(&bytes);
    let mut second = compose(&mut engine, "ku");
    press(&mut second, &mut engine, Key::PageDown);
    assert_eq!(second.page().index, 1);
    engine.update_settings(Settings {
        paging_keys: PagingKeys {
            arrows: false,
            ..ALL
        },
        ..Settings::default()
    });
    for key in [Key::Left, Key::Right, Key::Up, Key::Down] {
        assert_eq!(
            second.paging_direction(&engine, key, Modifiers::default(), false),
            None
        );
        let view = press(&mut second, &mut engine, key);
        assert_eq!(
            (view.handled, view.commit, view.remaining, view.page.index),
            (true, "", "ku", 1)
        );
    }
    assert_eq!(press(&mut second, &mut engine, Key::PageUp).page.index, 0);
    assert_eq!(press(&mut second, &mut engine, Key::PageDown).page.index, 1);

    engine.update_settings(Settings {
        paging_keys: PagingKeys {
            brackets: false,
            ..ALL
        },
        punctuation_mode: PunctuationMode::AlwaysFullwidth,
        ..Settings::default()
    });
    for (c, punctuation) in [('<', '《'), ('>', '》')] {
        let mut session = compose(&mut engine, "ku");
        let first = session.candidates()[0].text.clone();
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        assert_eq!(session.paging_direction(&engine, Ch(c), shift, false), None);
        let view = session.key(&mut engine, Ch(c), shift, Context::default());
        assert_eq!(view.commit, format!("{first}{punctuation}"));
        assert!(view.remaining.is_empty());
    }

    engine.update_settings(Settings::default());
    let first = second.candidates()[0].text.clone();
    let mut equal = second.clone();
    assert_eq!(
        equal.paging_direction(&engine, Ch('='), Modifiers::default(), false),
        None
    );
    assert_eq!(
        press(&mut equal, &mut engine, Ch('=')).commit,
        format!("{first}=")
    );
    assert_eq!(
        second.paging_direction(&engine, Ch('-'), Modifiers::default(), true),
        None
    );
    let view = press(&mut second, &mut engine, Ch('-'));
    assert_eq!(
        (view.commit, view.remaining, view.page.index),
        ("", "ku-", 0)
    );
}

#[test]
fn japanese_selection_is_followed_by_chinese_punctuation() {
    let bytes = dictionary();
    let mut engine = engine(&bytes);
    for punctuation_mode in [
        PunctuationMode::FollowLanguage,
        PunctuationMode::AlwaysFullwidth,
    ] {
        engine.update_settings(Settings {
            paging_keys: ALL,
            punctuation_mode,
            ..Settings::default()
        });
        for (key, mark) in [('[', "【"), (',', "，")] {
            let mut session = compose(&mut engine, "ko-hi-");
            let index = session
                .candidates()
                .iter()
                .position(|c| c.text == "コーヒー" && c.language == Language::Japanese)
                .unwrap();
            let selected = session
                .select(&mut engine, index, Context::default())
                .unwrap();
            assert_eq!(selected.commit, "コーヒー");
            let view = press(&mut session, &mut engine, Ch(key));
            assert_eq!((view.handled, view.commit), (true, mark));
        }
    }
}

#[test]
fn long_vowels_and_protected_punctuation_keep_their_roles() {
    let bytes = dictionary();
    let mut engine = engine(&bytes);
    let session = compose(&mut engine, "ko-hi-");
    assert!(session.candidates().iter().any(|c| c.text == "コーヒー"));

    let mut second = compose(&mut engine, "ku");
    press(&mut second, &mut engine, Key::PageDown);
    engine.update_settings(Settings {
        paging_keys: ALL,
        languages: LanguageOptions {
            japanese: false,
            english: true,
        },
        ..Settings::default()
    });
    assert_eq!(
        second.paging_direction(&engine, Ch('-'), Modifiers::default(), false),
        Some(Previous)
    );
    let view = press(&mut second, &mut engine, Ch('-'));
    assert_eq!(
        (view.handled, view.commit, view.remaining, view.page.index),
        (true, "", "ku", 0)
    );

    let mut settings = Settings {
        paging_keys: ALL,
        ..Settings::default()
    };
    settings.pinyin.auxiliary.enabled = true;
    engine.update_settings(settings);
    for (keys, c) in [
        ("https://example.com", '-'),
        ("mail@example.com", '-'),
        ("xi", '\''),
        ("ku", '['),
    ] {
        let mut session = compose(&mut engine, keys);
        assert_eq!(
            session.paging_direction(&engine, Ch(c), Modifiers::default(), true),
            None
        );
        assert_eq!(
            press(&mut session, &mut engine, Ch(c)).remaining,
            format!("{keys}{c}")
        );
    }
    for (keys, c) in [
        ("https://example.com", '='),
        ("mail@example.com", '='),
        ("ku", '_'),
        ("ku", '+'),
    ] {
        let mut session = compose(&mut engine, keys);
        assert_eq!(
            session.paging_direction(&engine, Ch(c), Modifiers::default(), true),
            None
        );
        let view = press(&mut session, &mut engine, Ch(c));
        assert!(!view.commit.is_empty() && view.remaining.is_empty());
    }
    for guide in ['-', '=', '<', '>'] {
        let mut settings = Settings {
            paging_keys: ALL,
            ..Settings::default()
        };
        settings.pinyin.auxiliary.enabled = true;
        settings.pinyin.auxiliary.guide = guide;
        engine.update_settings(settings);
        let mut session = compose(&mut engine, "ku");
        assert_eq!(
            session.paging_direction(&engine, Ch(guide), Modifiers::default(), true),
            None
        );
        assert_eq!(
            press(&mut session, &mut engine, Ch(guide)).remaining,
            format!("ku{guide}")
        );
    }
    engine.update_settings(Settings {
        input_mode: fusion_core::InputMode::Shuangpin {
            scheme_id: "weiruan".into(),
        },
        paging_keys: ALL,
        ..Settings::default()
    });
    let mut session = compose(&mut engine, "l");
    assert_eq!(
        session.paging_direction(&engine, Ch(';'), Modifiers::default(), true),
        None
    );
    assert_eq!(press(&mut session, &mut engine, Ch(';')).remaining, "l;");
}

#[test]
fn paging_preserves_partial_selection() {
    let bytes = dictionary();
    let mut engine = engine(&bytes);
    let mut session = compose(&mut engine, "xiaoku");
    let mut prefix = engine.raw_input_candidate("xiao").unwrap();
    prefix.text = "小".into();
    session.current.entries = Some(Arc::new(vec![prefix]));
    let view = session.select(&mut engine, 0, Context::default()).unwrap();
    assert_eq!((view.selected, view.remaining), ("小", "ku"));
    for (key, index) in [(Ch('='), 1), (Ch('-'), 0)] {
        let view = press(&mut session, &mut engine, key);
        assert_eq!(
            (view.selected, view.remaining, view.commit, view.page.index),
            ("小", "ku", "", index)
        );
    }
}

#[test]
fn paging_options_only_apply_to_composition() {
    let settings = |paging_keys| Settings {
        paging_keys,
        prediction: fusion_core::prediction::PredictionSettings {
            after_commit: true,
            ..Default::default()
        },
        ..Settings::default()
    };
    let mut enabled = Engine::new(settings(ALL));
    let mut default = Engine::new(settings(PagingKeys::default()));
    let predicting = Session {
        prediction: Some(PredictionOrigin {
            committed: "你".into(),
            language: Language::Chinese,
        }),
        ..Session::default()
    };
    let mut english = Session::default();
    english.set_english_mode(&enabled, true);
    let context = Context {
        before: Some("你"),
        allow_learning: true,
    };
    for start in [Session::default(), predicting, english] {
        for key in [
            Key::Left,
            Key::Right,
            Key::PageUp,
            Key::PageDown,
            Ch('-'),
            Ch('='),
            Ch('<'),
            Ch('>'),
        ] {
            let mut a = start.clone();
            let mut b = start.clone();
            assert_eq!(
                a.paging_direction(&enabled, key, Modifiers::default(), true),
                None
            );
            assert_eq!(a.is_predicting(), start.is_predicting());
            let actual = a.key(&mut enabled, key, Modifiers::default(), context);
            let baseline = b.key(&mut default, key, Modifiers::default(), context);
            assert_eq!(
                (
                    actual.handled,
                    actual.commit,
                    actual.remaining,
                    actual.predicting
                ),
                (
                    baseline.handled,
                    baseline.commit,
                    baseline.remaining,
                    baseline.predicting
                )
            );
        }
    }
}
