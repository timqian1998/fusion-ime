use std::sync::OnceLock;

use fusion_cli::DictionaryPack;
use fusion_core::{
    Candidate, CandidateSource, Engine, InputMode, Language, Query, Settings,
    candidates::is_deferred_chinese_character,
};
use fusion_session::{
    Context, Key, MAX_KEYS, Modifiers, PAGE_SIZE, Page, Session, View, needs_kana_note,
};

#[path = "session/auto_word.rs"]
mod auto_word;

fn with_scheme(id: &str) -> Settings {
    Settings {
        input_mode: InputMode::Shuangpin {
            scheme_id: id.into(),
        },
        ..Settings::default()
    }
}

#[test]
#[ignore = "requires the full dictionaries under FUSION_IME_HOME/dict"]
fn full_dictionary_keeps_shou_characters_available_for_partial_selection() {
    let home = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env first");
    let pack = DictionaryPack::load(&std::path::PathBuf::from(home).join("dict")).unwrap();
    let mut engine = Engine::new(with_scheme("xiaohe"));
    engine.attach_dictionaries(pack.views());
    let mut session = Session::default();
    let ctx = Context {
        before: Some(""),
        allow_learning: false,
    };
    let mut key = |session: &mut Session, key| {
        session.key(&mut engine, key, Modifiers::default(), ctx);
    };
    for c in "uzxiuc".chars() {
        key(&mut session, Key::Character(c));
    }
    for text in ["手", "受", "首", "收"] {
        assert!(
            session.candidates().iter().any(|c| c.text == text),
            "{text}"
        );
    }
    let mut first_five = session.candidates().to_vec();
    for _ in 1..5 {
        key(&mut session, Key::PageDown);
        first_five.extend_from_slice(session.candidates());
    }
    let rank = |text: &str| {
        first_five
            .iter()
            .position(|c| c.text == text)
            .unwrap_or_else(|| panic!("missing {text}"))
            + 1
    };
    for text in ["首席", "受洗"] {
        assert_eq!(first_five[rank(text) - 1].covered_keys, 4);
    }
    let shou = rank("寿");
    assert!(shou <= 18);
    let full: Vec<_> = first_five
        .iter()
        .filter(|c| c.language == Language::Chinese && c.covered_keys == 6)
        .collect();
    assert!(full.len() <= 3);
    assert!(full.iter().all(|c| !c.text.contains(['垰', '芍', '劭'])));
    assert!(first_five.iter().all(|c| c.text != "受洗绍"));

    for _ in (shou - 1) / PAGE_SIZE..4 {
        key(&mut session, Key::PageUp);
    }
    let view = session
        .select(&mut engine, (shou - 1) % PAGE_SIZE, ctx)
        .unwrap();
    assert_eq!((view.selected, view.remaining), ("寿", "xiuc"));
    let first_page = view.candidates.iter().any(|c| c.text == "喜");
    let second_page = session.key(&mut engine, Key::PageDown, Modifiers::default(), ctx);
    assert!(first_page || second_page.candidates.iter().any(|c| c.text == "喜"));

    for keys in ["uz", "uzxiuc"] {
        let list = engine.candidate_list(keys, "", Default::default());
        let mut deferred = false;
        for entry in list
            .candidates
            .iter()
            .filter(|entry| entry.language == Language::Chinese && entry.reading == "shou")
        {
            if entry.text.chars().any(is_deferred_chinese_character) {
                deferred = true;
            } else {
                assert!(!deferred, "{keys}: {} follows a deferred form", entry.text);
            }
        }
        for text in ["狩", "収", "扌", "痩", "獣"] {
            assert!(
                list.candidates
                    .iter()
                    .any(|c| c.text == text && c.reading == "shou"),
                "{keys}: missing {text}"
            );
        }
    }
    let rare = engine
        .candidate_list("uc", "", Default::default())
        .candidates;
    assert!(rare.iter().any(|c| c.text == "芍" && c.reading == "shao"));
}

struct Typist {
    engine: Engine<'static>,
    session: Session,
    allow_learning: bool,
}

fn fixtures() -> &'static DictionaryPack {
    static FIXTURES: OnceLock<DictionaryPack> = OnceLock::new();
    FIXTURES.get_or_init(|| DictionaryPack::fixtures().unwrap())
}

impl Typist {
    fn new(settings: Settings) -> Self {
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(fixtures().views());
        Self {
            engine,
            session: Session::default(),
            allow_learning: true,
        }
    }

    fn key(&mut self, key: Key, before: Option<&str>) -> View<'_> {
        self.modified_key(key, Modifiers::default(), before)
    }

    fn modified_key(&mut self, key: Key, modifiers: Modifiers, before: Option<&str>) -> View<'_> {
        self.session.key(
            &mut self.engine,
            key,
            modifiers,
            Context {
                before,
                allow_learning: self.allow_learning,
            },
        )
    }

    fn select(&mut self, index: usize, before: Option<&str>) -> Option<View<'_>> {
        self.session.select(
            &mut self.engine,
            index,
            Context {
                before,
                allow_learning: self.allow_learning,
            },
        )
    }

    fn type_keys(&mut self, keys: &str, before: Option<&str>) {
        for c in keys.chars() {
            let view = self.key(Key::Character(c), before);
            assert!(view.handled && view.commit.is_empty(), "{c}: {view:?}");
        }
    }

    fn candidates(&self) -> &[Candidate] {
        self.session.candidates()
    }

    fn index(&self, text: &str, covered: usize) -> usize {
        self.candidates()
            .iter()
            .position(|c| c.text == text && c.covered_keys == covered)
            .unwrap_or_else(|| panic!("missing {text} ({covered} keys) in {:?}", self.candidates()))
    }

    fn clear(&mut self) {
        let view = self.session.clear(&self.engine);
        assert!(
            view.selected.is_empty() && view.remaining.is_empty() && view.candidates.is_empty()
        );
    }
}

#[test]
fn idle_controls_pass_through_and_letters_start_composition() {
    let mut input = Typist::new(Settings::default());
    for key in [
        Key::Backspace,
        Key::Escape,
        Key::Enter,
        Key::Tab,
        Key::Left,
        Key::Right,
        Key::PageUp,
        Key::PageDown,
        Key::Up,
        Key::Down,
        Key::Character('1'),
        Key::Character('9'),
        Key::Character(' '),
        Key::Character('é'),
    ] {
        assert!(!input.key(key, None).handled);
    }
    assert!(input.select(0, None).is_none());
    input.type_keys("a'-", None);
    assert_eq!(input.key(Key::Backspace, None).remaining, "a'");
    assert!(input.key(Key::Escape, None).remaining.is_empty());
    input.type_keys("a", None);
    let view = input.key(Key::Backspace, None);
    assert!(view.handled && view.remaining.is_empty() && view.candidates.is_empty());
}

#[test]
fn control_shift_number_forgets_the_candidate_and_refreshes_the_page() {
    fn forget(input: &mut Typist, index: usize) {
        let key = Key::Character(char::from(b'1' + u8::try_from(index).unwrap()));
        let view = input.session.key(
            &mut input.engine,
            key,
            Modifiers {
                control: true,
                shift: true,
                ..Modifiers::default()
            },
            Context {
                before: None,
                allow_learning: input.allow_learning,
            },
        );
        assert!(view.handled && view.commit.is_empty());
    }

    let mut input = Typist::new(with_scheme("xiaohe"));
    input.type_keys("made", None);
    let base = input.candidates().to_vec();
    let index = input.index("まで", 4);
    assert_ne!(index, 0);
    assert_eq!(input.select(index, None).unwrap().commit, "まで");
    input.type_keys("made", None);
    assert_eq!(input.candidates()[0].text, "まで");
    input.allow_learning = false;
    forget(&mut input, 0);
    assert_eq!(input.candidates()[0].text, "まで");
    input.allow_learning = true;
    forget(&mut input, 0);
    assert_eq!(input.candidates(), base);

    input.clear();
    let user = Candidate {
        text: "示例用户词".into(),
        language: Language::Chinese,
        reading: "xiao he".into(),
        source: CandidateSource::UserDictionary,
        score: 0.0,
        covered_keys: 4,
        annotation: None,
        alternate_origins: Vec::new(),
    };
    input
        .engine
        .record_selection(fusion_core::SelectionFeedback {
            candidate: &user,
            keys: "xnhe",
            allow_learning: true,
        });
    input.type_keys("xnhe", None);
    let index = input.index(&user.text, 4);
    forget(&mut input, index);
    assert!(
        !input
            .candidates()
            .iter()
            .any(|candidate| candidate.text == user.text)
    );
}

#[test]
fn japanese_commit_biases_standard_romaji_but_keeps_chinese_ahead_of_ci() {
    let mut input = Typist::new(Settings::default());
    input.allow_learning = false;
    input.type_keys("koreha", Some(""));
    let index = input.index("これは", "koreha".len());
    let committed = input.select(index, Some("")).unwrap().commit.to_owned();
    assert_eq!(committed, "これは");

    input.type_keys("si", Some(&committed));
    assert_eq!(input.candidates()[0].text, "し");
    input.key(Key::Escape, Some(&committed));
    input.type_keys("ci", Some(&committed));
    let first: Vec<_> = input
        .candidates()
        .iter()
        .take(3)
        .map(|candidate| candidate.text.as_str())
        .collect();
    assert_eq!(first, ["次", "此", "词"]);
    assert!(
        input
            .candidates()
            .iter()
            .filter(|entry| entry.language == Language::Japanese)
            .count()
            <= 2
    );
    for _ in 0..3 {
        if input.key(Key::Tab, Some(&committed)).forced_language == Some(Language::Japanese) {
            break;
        }
    }
    assert!(!input.candidates().is_empty());
    assert!(
        input
            .candidates()
            .iter()
            .all(|entry| entry.language == Language::Japanese)
    );

    for before in [Some(""), Some("中文"), None] {
        input.key(Key::Escape, before);
        input.type_keys("ci", before);
        assert_eq!(input.candidates()[0].text, "次");
    }
}

#[test]
#[ignore = "requires the full dictionaries under FUSION_IME_HOME/dict"]
fn xiaohe_ci_leaves_a_chinese_first_page_after_a_japanese_commit() {
    let home = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env first");
    let pack = DictionaryPack::load(&std::path::PathBuf::from(home).join("dict")).unwrap();
    let mut settings = with_scheme("xiaohe");
    settings.fuzzy_pairs = vec![fusion_core::FuzzyPair::EnEng, fusion_core::FuzzyPair::InIng];
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(pack.views());
    let mut session = Session::default();
    let before = Context {
        before: Some(""),
        allow_learning: true,
    };
    for key in "koreha".chars() {
        session.key(
            &mut engine,
            Key::Character(key),
            Modifiers::default(),
            before,
        );
    }
    let position = session
        .candidates()
        .iter()
        .position(|c| c.text == "これは")
        .unwrap();
    let committed = session
        .select(&mut engine, position, before)
        .unwrap()
        .commit
        .to_owned();
    assert_eq!(committed, "これは");
    let after = Context {
        before: Some(&committed),
        ..before
    };
    for key in "ci".chars() {
        session.key(
            &mut engine,
            Key::Character(key),
            Modifiers::default(),
            after,
        );
    }
    let page = session.candidates();
    assert_eq!(page.len(), PAGE_SIZE);
    assert!(page[..3].iter().all(|c| c.language == Language::Chinese));
    assert!(
        page.iter()
            .filter(|c| c.language == Language::Chinese)
            .count()
            >= 6
    );
    assert!(
        page.iter()
            .filter(|c| c.language == Language::Japanese)
            .count()
            <= 2
    );
    assert!(page.iter().any(|c| c.text == "し"));
    let next = session.key(&mut engine, Key::PageDown, Modifiers::default(), after);
    assert!(
        next.candidates
            .iter()
            .any(|c| c.language == Language::Japanese)
    );
}

#[test]
fn tab_cycles_and_editing_restores_automatic_ranking() {
    let mut input = Typist::new(Settings::default());
    for (before, first) in [
        (None, Language::Chinese),
        (Some("これは日本語です。"), Language::Japanese),
        (Some("I like "), Language::English),
    ] {
        input.type_keys("made", before);
        assert_eq!(input.candidates()[0].language, first);
        for language in [
            Language::Chinese,
            Language::Japanese,
            Language::English,
            Language::Chinese,
        ] {
            let view = input.key(Key::Tab, before);
            assert!(view.handled && view.commit.is_empty());
            assert_eq!(view.forced_language, Some(language));
            assert_eq!(view.page.index, 0);
            assert!(!view.candidates.is_empty());
            assert!(
                view.candidates
                    .iter()
                    .all(|candidate| candidate.language == language)
            );
        }
        assert_eq!(input.key(Key::Backspace, before).forced_language, None);
        assert_eq!(
            input.key(Key::Tab, before).forced_language,
            Some(Language::Chinese)
        );
        assert_eq!(input.key(Key::Character('e'), before).forced_language, None);
        assert_eq!(input.candidates()[0].language, first);
        input.key(Key::Tab, before);
        assert_eq!(input.key(Key::Escape, before).forced_language, None);
    }
    input.type_keys("made", None);
    input.key(Key::Tab, None);
    let commit = input.key(Key::Character(' '), None);
    assert!(!commit.commit.is_empty() && commit.forced_language.is_none());
}

#[test]
fn japanese_tab_can_page_through_all_prefixes_and_back() {
    let mut input = Typist::new(Settings::default());
    input.allow_learning = false;
    input.type_keys("ko", None);
    for _ in 0..3 {
        if input.key(Key::Tab, None).forced_language == Some(Language::Japanese) {
            break;
        }
    }
    assert_eq!(input.session.forced_language(), Some(Language::Japanese));
    let mut pages = vec![input.candidates().to_vec()];
    while input.session.page().has_next {
        let view = input.key(Key::PageDown, None);
        assert_eq!(view.page.index, pages.len());
        assert!(view.page.index < 20, "fixture paging should reach the end");
        assert_eq!(view.forced_language, Some(Language::Japanese));
        assert!(
            view.candidates
                .iter()
                .all(|c| c.language == Language::Japanese)
        );
        pages.push(view.candidates.to_vec());
    }
    assert!(pages.len() > 1);
    assert_eq!(
        input.key(Key::PageDown, None).candidates,
        pages.last().unwrap()
    );
    for expected in pages[..pages.len() - 1].iter().rev() {
        assert_eq!(input.key(Key::PageUp, None).candidates, expected);
    }
}

#[test]
fn paging_keeps_composition_and_all_numbers_and_mouse_select_from_current_page() {
    let mut input = Typist::new(with_scheme("xiaohe"));
    input.allow_learning = false;
    input.type_keys("jpgz", None);
    let first = input.candidates().to_vec();
    for key in [Key::Left, Key::PageUp, Key::Up, Key::Down] {
        let view = input.key(key, None);
        assert!(view.handled && view.commit.is_empty());
        assert_eq!(view.remaining, "jpgz");
        assert_eq!(view.candidates, first);
        assert_eq!(
            view.page,
            Page {
                index: 0,
                has_previous: false,
                has_next: true
            }
        );
    }
    let view = input.key(Key::Right, None);
    assert_eq!(view.page.index, 1);
    assert!(view.page.has_previous);
    let second = view.candidates.to_vec();
    assert!(!second.is_empty());
    assert!(
        second
            .iter()
            .all(|candidate| first.iter().all(|entry| entry.text != candidate.text))
    );
    assert_eq!(input.key(Key::PageUp, None).candidates, first);
    assert_eq!(input.key(Key::PageDown, None).candidates, second);
    for next in [Key::Right, Key::PageDown] {
        loop {
            let view = input.key(next, None);
            if !view.page.has_next {
                let page = view.page;
                let candidates = view.candidates.to_vec();
                let end = input.key(next, None);
                assert!(end.handled);
                assert_eq!(end.remaining, "jpgz");
                assert_eq!(end.page, page);
                assert_eq!(end.candidates, candidates);
                break;
            }
        }
    }
    for index in 0..second.len() + 2 {
        input.clear();
        input.type_keys("jpgz", None);
        input.key(Key::PageDown, None);
        let view = match index {
            0 => input.key(Key::Character(' '), None),
            1 => input.select(0, None).unwrap(),
            _ => input.key(Key::Character(char::from(b'1' + (index - 2) as u8)), None),
        };
        let expected = &second[index.saturating_sub(2)];
        if expected.covered_keys == 4 {
            assert_eq!(view.commit, expected.text);
            assert_eq!(view.page, Page::default());
        } else {
            assert_eq!(view.selected, expected.text);
            assert_eq!(view.remaining, &"jpgz"[expected.covered_keys..]);
        }
    }
    for key in [Key::Character('a'), Key::Backspace, Key::Tab] {
        input.clear();
        input.type_keys("jpgz", None);
        input.key(Key::Right, None);
        let view = input.key(key, None);
        assert_eq!(view.page.index, 0);
        assert_eq!(view.forced_language.is_some(), key == Key::Tab);
    }
}

#[test]
fn shifted_angle_brackets_page_without_committing_at_either_boundary() {
    let mut input = Typist::new(with_scheme("xiaohe"));
    input.type_keys("jpgz", None);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let first = input.candidates().to_vec();
    let view = input.modified_key(Key::Character('<'), shift, None);
    assert!(view.handled && view.commit.is_empty());
    assert_eq!(
        (view.remaining, view.page.index, view.candidates),
        ("jpgz", 0, first.as_slice())
    );

    let second = input.key(Key::Right, None).candidates.to_vec();
    assert_eq!(
        input
            .modified_key(Key::Character('<'), shift, None)
            .candidates,
        first
    );
    let mut index = 0;
    loop {
        let view = input.modified_key(Key::Character('>'), shift, None);
        index += 1;
        assert!(view.handled && view.commit.is_empty());
        assert_eq!((view.remaining, view.page.index), ("jpgz", index));
        if index == 1 {
            assert_eq!(view.candidates, second);
        }
        if !view.page.has_next {
            let last = view.candidates.to_vec();
            let view = input.modified_key(Key::Character('>'), shift, None);
            assert!(view.handled && view.commit.is_empty());
            assert_eq!(
                (view.remaining, view.page.index, view.candidates),
                ("jpgz", index, last.as_slice())
            );
            break;
        }
    }
    assert!(!input.session.english_mode());
}

#[test]
fn tab_skips_empty_lanes_and_pages_within_the_selected_language() {
    let mut settings = Settings::default();
    settings.languages.english = false;
    let mut input = Typist::new(settings);
    input.type_keys("shi", None);
    let chinese = input.key(Key::Tab, None);
    assert_eq!(chinese.forced_language, Some(Language::Chinese));
    assert!(chinese.page.has_next);
    let next = input.key(Key::Right, None);
    assert_eq!(next.page.index, 1);
    assert!(!next.candidates.is_empty());
    assert!(
        next.candidates
            .iter()
            .all(|c| c.language == Language::Chinese)
    );
    for language in [Language::Japanese, Language::Chinese] {
        let view = input.key(Key::Tab, None);
        assert_eq!(view.forced_language, Some(language));
        assert_eq!(view.page.index, 0);
    }

    let mut input = Typist::new(Settings::default());
    input.type_keys("zh", None);
    for language in [Language::Chinese, Language::English, Language::Chinese] {
        let view = input.key(Key::Tab, None);
        assert_eq!(view.forced_language, Some(language));
        assert!(!view.candidates.is_empty());
    }
}

#[test]
fn tab_releases_focus_with_only_chinese_and_enter_preserves_original_keys() {
    let mut input = Typist::new(Settings::default());
    input.type_keys("made", None);
    assert_eq!(
        input.key(Key::Tab, None).forced_language,
        Some(Language::Chinese)
    );

    let mut settings = Settings::default();
    settings.languages.japanese = false;
    input.engine.update_settings(settings);
    let view = input.key(Key::Tab, None);
    assert_eq!(view.forced_language, Some(Language::English));
    assert!(
        view.candidates
            .iter()
            .all(|entry| entry.language == Language::English)
    );
    assert_eq!(
        input.key(Key::Tab, None).forced_language,
        Some(Language::Chinese)
    );

    let mut settings = Settings::default();
    settings.languages.japanese = false;
    settings.languages.english = false;
    input.engine.update_settings(settings);
    let view = input.key(Key::Tab, None);
    assert!(!view.handled);
    assert_eq!(view.forced_language, None);
    assert_eq!(view.remaining, "made");
    assert!(
        view.candidates
            .iter()
            .all(|entry| entry.language == Language::Chinese)
    );
    assert_eq!(input.key(Key::Enter, None).commit, "made");
}

#[test]
fn english_only_tab_excludes_loanword_originals_in_other_languages() {
    let mut input = Typist::new(Settings::default());
    input.type_keys("arubaito", None);
    assert!(
        input
            .candidates()
            .iter()
            .any(|c| c.text == "Arbeit" && c.language == Language::Other)
    );
    for _ in 0..3 {
        if input.key(Key::Tab, None).forced_language == Some(Language::English) {
            break;
        }
    }
    assert_eq!(input.session.forced_language(), Some(Language::English));
    assert!(!input.candidates().is_empty());
    assert!(
        input
            .candidates()
            .iter()
            .all(|c| c.language == Language::English)
    );
}

#[test]
fn refresh_reranks_active_composition_using_new_settings() {
    let mut input = Typist::new(Settings::default());
    input.type_keys("vsgo", None);
    assert!(!input.candidates().iter().any(|c| c.text == "中国"));
    input.engine.update_settings(with_scheme("xiaohe"));
    let view = input.session.refresh(&input.engine, None);
    assert_eq!(view.remaining, "vsgo");
    assert_eq!(view.candidates[0].text, "中国");
    assert_eq!(view.page.index, 0);

    input.clear();
    input.type_keys("xnhe", None);
    let small = input.index("小", 2);
    input.select(small, None).unwrap();
    input.engine.update_settings(Settings::default());
    let view = input.session.refresh(&input.engine, None);
    assert_eq!(
        (view.selected, view.remaining, view.forced_language),
        ("", "xnhe", None)
    );
}

#[test]
fn digits_select_all_nine_ranked_candidates_and_learning_follows_permission() {
    let mut input = Typist::new(Settings::default());
    input.allow_learning = false;
    input.type_keys("shi", None);
    let expected = input.candidates().to_vec();
    assert_eq!(expected.len(), PAGE_SIZE);
    assert!(input.select(PAGE_SIZE, None).is_none());
    assert!(!input.key(Key::Character('0'), None).handled);
    for (index, candidate) in expected.iter().enumerate() {
        input.clear();
        input.type_keys("shi", None);
        let view = input.key(Key::Character(char::from(b'1' + index as u8)), None);
        assert_eq!(view.commit, candidate.text);
        assert!(view.remaining.is_empty());
    }
    input.type_keys("made", None);
    let original = input.candidates()[0].text.clone();
    let alternate = input.candidates()[1].text.clone();
    input.select(1, None).unwrap();
    input.type_keys("made", None);
    assert_eq!(input.candidates()[0].text, original);
    input.allow_learning = true;
    input.key(Key::Escape, None);
    input.type_keys("made", None);
    input.select(1, None).unwrap();
    input.type_keys("made", None);
    assert_eq!(input.candidates()[0].text, alternate);
}

#[test]
fn idle_punctuation_follows_the_sentence_and_keeps_manual_spaces() {
    for (before, keys, expected) in [
        ("你好", ",", "你好，"),
        ("こんにちは", ",", "こんにちは，"),
        ("hello", ",", "hello,"),
        ("hello ", ",", "hello ,"),
        ("你好", "<>", "你好《》"),
        ("hello", "<>", "hello<>"),
        ("", "3.14 1,000 12:30", "3。14 1，000 12：30"),
        ("I bought ", "3,000", "I bought 3,000"),
        ("I love 寿司", ".", "I love 寿司."),
        ("你好", "\"!\"", "你好“！”"),
        ("你好", "'!'", "你好‘！’"),
    ] {
        let mut input = Typist::new(Settings::default());
        let mut document = before.to_owned();
        for c in keys.chars() {
            let view = input.key(Key::Character(c), Some(&document));
            if view.handled {
                document.push_str(view.commit);
            } else {
                document.push(c);
            }
        }
        assert_eq!(document, expected);
    }
}

#[test]
fn english_space_is_added_in_front_of_the_next_word_and_tracks_context() {
    fn word(input: &mut Typist, keys: &str, before: Option<&str>, expected: &str) {
        input.type_keys(keys, before);
        let i = input.index(keys, keys.len());
        assert_eq!(input.candidates()[i].language, Language::English);
        assert_eq!(input.select(i, before).unwrap().commit, expected);
    }

    let mut input = Typist::new(Settings::default());
    word(&mut input, "computer", Some(""), "computer");
    word(&mut input, "another", None, " another");
    assert!(!input.key(Key::Character(','), None).handled);
    word(&mut input, "computer", None, "computer");
    word(&mut input, "another", Some("computer "), "another");
    word(&mut input, "computer", Some("另"), "computer");
    input.clear();
    word(&mut input, "another", None, "another");
    input.key(Key::Character('3'), None);
    word(&mut input, "computer", None, "computer");
    input.type_keys("zhongguo", None);
    assert_eq!(input.key(Key::Character(' '), None).commit, "中国");
    word(&mut input, "computer", None, "computer");
    input.type_keys("tsunami", None);
    let japanese = input.index("津波", 7);
    assert_eq!(input.select(japanese, None).unwrap().commit, "津波");
    word(&mut input, "computer", Some("manual"), " computer");
    input.type_keys("another", Some("manual computer"));
    assert_eq!(
        input
            .key(Key::Character(','), Some("manual computer"))
            .commit,
        " another,"
    );
}

#[test]
fn punctuation_commits_first_candidate_as_part_of_the_sentence() {
    let mut input = Typist::new(Settings::default());
    for (key, expected) in [(',', "中国，"), ('.', "中国。")] {
        input.type_keys("zhongguo", None);
        let view = input.key(Key::Character(key), None);
        assert!(view.handled && view.remaining.is_empty());
        assert_eq!(view.commit, expected);
    }
    input.type_keys("zhongguo", Some("hello "));
    assert_eq!(
        input.key(Key::Character(';'), Some("hello ")).commit,
        "中国；"
    );
    input.type_keys("tsunami", Some("hello 中国；"));
    for _ in 0..2 {
        if input.candidates()[0].language == Language::Japanese {
            break;
        }
        input.key(Key::Tab, Some("hello 中国；"));
    }
    let first = input.candidates()[0].clone();
    assert_eq!(first.language, Language::Japanese);
    assert_eq!(
        input.key(Key::Character(','), Some("hello 中国；")).commit,
        format!("{}，", first.text)
    );
    assert_eq!(input.key(Key::Character('"'), None).commit, "“");
    assert_eq!(input.key(Key::Character('"'), None).commit, "”");
    assert_eq!(input.key(Key::Character(','), None).commit, "，");
    input.clear();
    assert_eq!(input.key(Key::Character(','), None).commit, "，");

    input.type_keys("another", Some("我最近在用 "));
    assert_eq!(input.candidates()[0].text, "another");
    assert_eq!(
        input.key(Key::Character(','), Some("我最近在用 ")).commit,
        "another，"
    );
    input.type_keys("zhongguo", Some("I love "));
    assert_eq!(
        input.key(Key::Character('.'), Some("I love ")).commit,
        "中国."
    );
}

#[test]
fn scheme_keys_and_addresses_stay_in_composition_and_commit_verbatim() {
    let mut input = Typist::new(Settings::default());
    for address in ["WWW.Example.com", "http://localhost:8080", "me@example.com"] {
        input.type_keys(address, None);
        assert_eq!(input.candidates()[0].source, CandidateSource::RawInput);
        let view = input.key(Key::Tab, None);
        assert_eq!(view.remaining, address);
        assert_eq!(view.forced_language, None);
        assert_eq!(input.key(Key::Enter, None).commit, address);
    }
    for (scheme, keys) in [("xiaohe", "nk"), ("weiruan", "n;")] {
        input.engine.update_settings(with_scheme(scheme));
        input.type_keys(keys, None);
        if scheme == "xiaohe" {
            assert!(
                input
                    .key(Key::Character(';'), Some("中文"))
                    .commit
                    .ends_with('；')
            );
        } else {
            assert_eq!(input.key(Key::Enter, None).commit, "n;");
        }
    }
    let mut settings = Settings::default();
    settings.pinyin.auxiliary.enabled = true;
    input.engine.update_settings(settings);
    input.type_keys("yao[j", None);
    assert_eq!(input.key(Key::Enter, None).commit, "yao[j");
}

#[test]
fn split_selection_commits_and_learns_only_after_the_whole_phrase() {
    fn learned(input: &mut Typist) -> bool {
        // The fixture lexicon can already compose 小和 from single characters.
        // With it detached, only a learned word can supply this exact candidate.
        input.engine.attach_dictionaries(Default::default());
        input
            .engine
            .candidates(Query {
                keys: "xnhe",
                context_before_cursor: "",
                limit: PAGE_SIZE,
            })
            .iter()
            .take(3)
            .any(|c| c.text == "小和" && c.source == CandidateSource::UserDictionary)
    }

    for allow_at_end in [false, true] {
        let mut input = Typist::new(with_scheme("xiaohe"));
        input.type_keys("xnhe", None);
        let small = input.index("小", 2);
        let view = input.select(small, None).unwrap();
        assert_eq!(
            (view.selected, view.remaining, view.commit),
            ("小", "he", "")
        );
        assert_eq!((view.forced_language, view.page.index), (None, 0));
        let he = input.index("和", 2);
        input.allow_learning = allow_at_end;
        let view = input.key(Key::Character(char::from(b'1' + he as u8)), None);
        assert_eq!(
            (view.selected, view.remaining, view.commit),
            ("", "", "小和")
        );
        input.type_keys("xnhe", None);
        assert!(input.candidates().iter().take(3).any(|c| c.text == "小和"));
        assert_eq!(learned(&mut input), allow_at_end);
    }

    let mut input = Typist::new(with_scheme("xiaohe"));
    input.allow_learning = false;
    input.type_keys("xnhe", None);
    let small = input.index("小", 2);
    input.select(small, None).unwrap();
    input.allow_learning = true;
    let he = input.index("和", 2);
    assert_eq!(input.select(he, None).unwrap().commit, "小和");
    input.type_keys("xnhe", None);
    assert!(!learned(&mut input));
}

#[test]
fn split_backspace_undoes_new_keys_then_selection_and_enter_preserves_remaining_case() {
    let mut input = Typist::new(with_scheme("xiaohe"));
    input.type_keys("xnhe", None);
    let small = input.index("小", 2);
    input.select(small, None).unwrap();
    input.type_keys("a", None);
    let view = input.key(Key::Backspace, None);
    assert_eq!((view.selected, view.remaining), ("小", "he"));
    let view = input.key(Key::Backspace, None);
    assert_eq!((view.selected, view.remaining), ("", "xnhe"));
    input.select(small, None).unwrap();
    assert_eq!(input.key(Key::Enter, None).commit, "小he");
    input.type_keys("xnhe", None);
    input.select(small, None).unwrap();
    let view = input.key(Key::Escape, None);
    assert_eq!((view.selected, view.remaining, view.commit), ("", "", ""));
    assert!(view.candidates.is_empty());
    input.type_keys("Tokyo", None);
    assert_eq!(input.key(Key::Enter, None).commit, "Tokyo");
}

#[test]
fn displays_japanese_kanji_reading_and_autocorrect_metadata() {
    let mut input = Typist::new(Settings::default());
    input.type_keys("nakano", None);
    for _ in 0..2 {
        if input.candidates().iter().any(|c| c.text == "中野") {
            break;
        }
        input.key(Key::Tab, None);
    }
    let candidate = &input.candidates()[input.index("中野", 6)];
    assert_eq!(candidate.reading, "なかの");
    assert!(needs_kana_note(candidate));
    input.clear();
    input.type_keys("zhognguo", None);
    let found = &input.candidates()[input.index("中国", 8)];
    assert_eq!(found.source, CandidateSource::Autocorrect);
    assert_eq!(found.reading, "zhong guo");
    assert!(found.annotation.is_some());
    assert!(!needs_kana_note(found));
}

#[test]
fn mixed_japanese_candidates_show_full_readings_with_complete_dictionaries() {
    use std::path::PathBuf;

    use fusion_core::dictionary::Kind;
    use fusion_session::candidate_note;

    let Some(directory) = std::env::var_os("FUSION_IME_HOME")
        .map(PathBuf::from)
        .map(|home| home.join("dict"))
    else {
        eprintln!("Skipping full-dictionary kana notes: FUSION_IME_HOME is not set");
        return;
    };
    if Kind::ALL
        .into_iter()
        .filter(|kind| !kind.is_optional())
        .any(|kind| !directory.join(kind.file_name()).is_file())
    {
        eprintln!(
            "Skipping full-dictionary kana notes: incomplete dictionaries at {}",
            directory.display()
        );
        return;
    }
    let pack = DictionaryPack::load(&directory).unwrap();
    for (settings, keys, text, reading) in [
        (with_scheme("xiaohe"), "pcru", "抛る", "ほうる"),
        (Settings::default(), "tabemasu", "食べます", "たべます"),
        (Settings::default(), "kaita", "書いた", "かいた"),
        (Settings::default(), "takakatta", "高かった", "たかかった"),
        (Settings::default(), "keshigomu", "消しゴム", "けしごむ"),
    ] {
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(pack.views());
        let mut session = Session::default();
        for key in keys.chars() {
            let view = session.key(
                &mut engine,
                Key::Character(key),
                Modifiers::default(),
                Context {
                    before: Some(""),
                    allow_learning: false,
                },
            );
            assert!(view.handled && view.commit.is_empty(), "{keys}: {view:?}");
        }
        let view = session.view(&engine, false);
        assert_eq!(view.page.index, 0, "{keys}");
        let candidate = view
            .candidates
            .iter()
            .find(|candidate| {
                candidate.text == text
                    && candidate.language == Language::Japanese
                    && candidate.covered_keys == keys.len()
            })
            .unwrap_or_else(|| panic!("{keys}: missing {text} on page one: {:?}", view.candidates));
        assert!(needs_kana_note(candidate), "{keys}: {candidate:?}");
        assert_eq!(
            candidate_note(&engine, candidate),
            reading,
            "{keys}: {text}"
        );
        println!("{keys}: {text} → {reading}");
    }
}

#[test]
fn return_preserves_case_and_missing_dictionary_provides_only_literal_candidate() {
    let mut input = Typist::new(Settings::default());
    input.engine.attach_dictionaries(Default::default());
    input.type_keys("Tokyo-", None);
    assert_eq!(input.candidates().len(), 1);
    assert_eq!(input.candidates()[0].source, CandidateSource::RawInput);
    assert_eq!(input.candidates()[0].text, "Tokyo-");
    assert_eq!(input.key(Key::Enter, None).commit, "Tokyo-");
    let full = "a".repeat(MAX_KEYS);
    input.type_keys(&full, None);
    let view = input.key(Key::Character('b'), None);
    assert!(view.handled);
    assert_eq!(view.remaining, full);
    assert_eq!(input.key(Key::Character(' '), None).commit, full);
}

fn prediction_settings() -> Settings {
    let mut settings = Settings::default();
    settings.prediction.after_commit = true;
    settings
}

#[test]
fn invalid_prediction_selection_leaves_the_commit_and_candidates_intact() {
    let mut input = Typist::new(prediction_settings());
    input.type_keys("zhngguo", None);
    let committed = input.select(0, None).unwrap();
    assert!(committed.predicting);
    let text = committed.commit.to_owned();
    let candidates = committed.candidates.to_vec();
    input.allow_learning = false;
    assert!(input.select(usize::MAX, None).is_none());
    let view = input.session.view(&input.engine, false);
    assert_eq!(view.commit, text);
    assert!(view.predicting);
    assert_eq!(view.candidates, candidates);

    input.allow_learning = true;
    assert!(input.select(usize::MAX, None).is_none());
    assert_eq!(input.session.view(&input.engine, false).commit, text);
    assert_eq!(input.select(0, None).unwrap().commit, candidates[0].text);
}

fn commit_word<'a>(input: &'a mut Typist, keys: &str, word: &str) -> View<'a> {
    input.type_keys(keys, None);
    let index = input.index(word, keys.len());
    input.select(index, None).unwrap()
}

#[test]
fn committed_words_offer_one_page_in_their_language() {
    for (keys, word, language, follower) in [
        ("women", "我们", Language::Chinese, "的"),
        ("thank", "thank", Language::English, "you"),
        ("arigatou", "ありがとう", Language::Japanese, "ございます"),
    ] {
        let mut input = Typist::new(prediction_settings());
        let view = commit_word(&mut input, keys, word);
        assert_eq!((view.commit, view.selected, view.remaining), (word, "", ""));
        assert!(view.predicting);
        assert_eq!(view.page, Page::default());
        assert!(view.candidates.len() <= PAGE_SIZE);
        assert!(
            view.candidates
                .iter()
                .take(5)
                .any(|item| item.text == follower)
        );
        assert!(view.candidates.iter().all(|item| {
            item.language == language && item.source == CandidateSource::AfterCommitPrediction
        }));
        let index = input.index(follower, 0);
        let expected = if language == Language::English {
            " you"
        } else {
            follower
        };
        assert_eq!(input.select(index, None).unwrap().commit, expected);
    }
}

#[test]
fn staged_commit_records_learning_once_and_drops_prediction_on_the_next_key() {
    let mut input = Typist::new(prediction_settings());
    input.session = Session::with_staged_commits();
    let edit = commit_word(&mut input, "women", "我们");
    assert_eq!(edit.commit, "我们");
    assert!(edit.candidates.is_empty());
    assert!(input.engine.ranking_memory().learning_entries().is_empty());
    assert!(input.session.accept_commit(&mut input.engine));
    let learned = input.engine.ranking_memory().learning_entries();
    assert_eq!(learned.len(), 1);
    assert!(input.session.accept_commit(&mut input.engine));
    let repeated = input.engine.ranking_memory().learning_entries();
    assert_eq!(repeated.len(), 1);
    assert_eq!(repeated[0].count, learned[0].count);

    let view = input.session.publish_prediction(&input.engine);
    assert!(view.predicting && view.candidates.iter().any(|item| item.text == "的"));

    input.session.clear(&input.engine);
    let edit = commit_word(&mut input, "women", "我们");
    assert!(!edit.predicting);
    assert!(input.session.accept_commit(&mut input.engine));
    input.key(Key::Character('n'), Some("我们"));
    let view = input.session.publish_prediction(&input.engine);
    assert_eq!(view.remaining, "n");
    assert!(!view.predicting);
}

#[test]
fn split_selection_predicts_once_complete_and_number_keys_chain_and_learn() {
    use fusion_core::prediction::PredictionQuery;

    let mut input = Typist::new(prediction_settings());
    input.type_keys("women", None);
    let first = input.index("我", 2);
    let view = input.select(first, None).unwrap();
    assert_eq!(
        (view.selected, view.remaining, view.commit),
        ("我", "men", "")
    );
    assert!(!view.predicting);
    let second = input.index("们", 3);
    let view = input.select(second, None).unwrap();
    assert_eq!(view.commit, "我们");
    assert!(view.predicting && view.candidates.iter().any(|item| item.text == "的"));

    let query = PredictionQuery {
        committed: "中国",
        language: Language::Chinese,
        context_before_cursor: "",
        limit: 9,
        private_input: false,
    };
    assert_eq!(input.engine.predict(query)[0].memory_boost, 0.0);
    commit_word(&mut input, "zhongguo", "中国");
    let view = input.key(Key::Character('1'), Some("中国"));
    assert_eq!(view.commit, "人民");
    assert!(view.predicting);
    assert_eq!(view.candidates[0].text, "生活");
    let view = input.key(Key::Character('1'), Some("中国人民"));
    assert_eq!(view.commit, "生活");
    assert!(!view.predicting);
    assert!(input.engine.predict(query)[0].memory_boost > 0.0);
}

#[test]
fn prediction_dismissal_keeps_host_keys_and_processes_letters_and_punctuation() {
    let mut input = Typist::new(prediction_settings());
    for key in [
        Key::Character(' '),
        Key::Character('0'),
        Key::Character('9'),
        Key::Enter,
        Key::Tab,
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::PageUp,
        Key::PageDown,
        Key::Backspace,
    ] {
        assert!(commit_word(&mut input, "women", "我们").predicting);
        assert!(!input.session.may_handle(key));
        let view = input.key(key, Some("我们"));
        assert!(
            !view.handled && !view.predicting && view.commit.is_empty(),
            "{key:?}"
        );
        assert!(view.candidates.is_empty());
    }
    for modifiers in [
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
        Modifiers {
            alt: true,
            ..Modifiers::default()
        },
        Modifiers {
            command: true,
            ..Modifiers::default()
        },
    ] {
        commit_word(&mut input, "women", "我们");
        let view = input.session.key(
            &mut input.engine,
            Key::Character('.'),
            modifiers,
            Context {
                before: Some("我们"),
                allow_learning: true,
            },
        );
        assert!(!view.handled && !view.predicting && view.commit.is_empty());
    }

    commit_word(&mut input, "women", "我们");
    let view = input.key(Key::Escape, Some("我们"));
    assert!(view.handled && !view.predicting && view.commit.is_empty());
    for (key, expected) in [('.', "。"), ('<', "《"), ('>', "》")] {
        assert!(commit_word(&mut input, "women", "我们").predicting);
        let view = input.key(Key::Character(key), Some("我们"));
        assert!(view.handled && !view.predicting && view.remaining.is_empty());
        assert_eq!(view.commit, expected);
    }
    commit_word(&mut input, "women", "我们");
    let view = input.key(Key::Character('n'), Some("我们"));
    assert!(view.handled && !view.predicting);
    assert_eq!(view.remaining, "n");

    input.clear();
    commit_word(&mut input, "women", "我们");
    input.session.interrupt();
    assert!(input.candidates().is_empty());
    commit_word(&mut input, "women", "我们");
    input.clear();
    assert!(!input.session.is_predicting());
}

#[test]
fn shifted_angle_brackets_pass_through_in_english_mode() {
    let mut input = Typist::new(Settings::default());
    input.session.set_english_mode(&input.engine, true);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    for key in ['<', '>'] {
        let view = input.modified_key(Key::Character(key), shift, Some("中文"));
        assert!(!view.handled && view.commit.is_empty() && view.remaining.is_empty());
        assert!(input.session.english_mode());
    }
}

#[test]
fn prediction_respects_settings_input_mode_and_learning_permission() {
    let mut input = Typist::new(Settings::default());
    let view = commit_word(&mut input, "women", "我们");
    assert!(!view.predicting && view.candidates.is_empty());
    assert!(!input.key(Key::Character('1'), None).handled);
    input.engine.update_settings(prediction_settings());

    input.type_keys("women", None);
    let view = input.key(Key::Enter, None);
    assert_eq!(view.commit, "women");
    assert!(!view.predicting);
    input.type_keys("women", None);
    let view = input.key(Key::Character('.'), None);
    assert_eq!(view.commit, "我们。");
    assert!(!view.predicting);

    input.allow_learning = false;
    assert!(!commit_word(&mut input, "women", "我们").predicting);
    input.type_keys("women", None);
    input.allow_learning = true;
    let index = input.index("我们", 5);
    assert!(!input.select(index, None).unwrap().predicting);
    assert!(commit_word(&mut input, "women", "我们").predicting);
    input.allow_learning = false;
    let view = input.key(Key::Character('1'), None);
    assert!(!view.handled && !view.predicting && view.commit.is_empty());
    let query = fusion_core::prediction::PredictionQuery {
        committed: "我们",
        language: Language::Chinese,
        context_before_cursor: "",
        limit: PAGE_SIZE,
        private_input: false,
    };
    assert!(
        input
            .engine
            .predict(query)
            .iter()
            .all(|item| item.memory_boost == 0.0)
    );
    input.allow_learning = true;

    commit_word(&mut input, "women", "我们");
    assert!(
        !input
            .session
            .set_english_mode(&input.engine, true)
            .predicting
    );
    assert!(!input.key(Key::Character('t'), None).handled);
    input.session.set_english_mode(&input.engine, false);

    commit_word(&mut input, "arigatou", "ありがとう");
    let mut settings = prediction_settings();
    settings.languages.japanese = false;
    input.engine.update_settings(settings);
    assert!(!input.key(Key::Character('1'), None).handled);
    input.engine.update_settings(prediction_settings());
    input.type_keys("arigatou", None);
    let japanese = input.index("ありがとう", 8);
    let mut settings = prediction_settings();
    settings.languages.japanese = false;
    input.engine.update_settings(settings);
    assert!(input.select(japanese, None).is_none());
    assert!(
        input
            .candidates()
            .iter()
            .all(|item| item.language != Language::Japanese)
    );
    let raw = input.key(Key::Enter, None);
    assert_eq!(raw.commit, "arigatou");
    assert!(!raw.predicting);
}
