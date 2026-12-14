use fusion_core::{Candidate, Engine, Language};
use fusion_session::{Context, Key as SessionKey, Modifiers, PunctuationRepeat, Session, View};

use fusion_session::Page;
#[cfg(windows)]
pub const MAX_CONTEXT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Character(char),
    Backspace,
    Escape,
    Select(usize),
    DeleteLearning {
        digit: char,
        repeat: bool,
    },
    Enter,
    Tab,
    Left,
    Right,
    PreviousPage,
    NextPage,
    VerticalArrow,
    #[cfg(windows)]
    TogglePunctuation {
        repeat: bool,
    },
    EnglishMode(bool),
}

impl Key {
    fn session_key(self) -> Option<SessionKey> {
        Some(match self {
            Self::Character(c) => SessionKey::Character(c),
            Self::Backspace => SessionKey::Backspace,
            Self::Escape => SessionKey::Escape,
            Self::Enter => SessionKey::Enter,
            Self::Tab => SessionKey::Tab,
            Self::Left => SessionKey::Left,
            Self::Right => SessionKey::Right,
            Self::PreviousPage => SessionKey::PageUp,
            Self::NextPage => SessionKey::PageDown,
            Self::VerticalArrow => SessionKey::Up,
            _ => return None,
        })
    }
}

#[derive(Clone, Default)]
pub struct State {
    session: Session,
    pub preedit: String,
    pub reading: String,
}

#[derive(Debug)]
pub enum Change {
    Unchanged,
    Preedit,
    Candidates,
    DismissPrediction {
        handled: bool,
    },
    Cancel,
    Commit {
        text: String,
        delete_before: usize,
        punctuation_suffix: Option<String>,
    },
}

impl State {
    pub fn candidates(&self) -> &[Candidate] {
        self.session.candidates()
    }

    pub fn page(&self) -> Page {
        self.session.page()
    }

    pub fn forced_language(&self) -> Option<Language> {
        self.session.forced_language()
    }

    pub fn english_mode(&self) -> bool {
        self.session.english_mode()
    }

    pub fn is_predicting(&self) -> bool {
        self.session.is_predicting()
    }

    pub fn is_composition_full(&self) -> bool {
        self.session.is_composition_full()
    }

    pub fn handles(&self, key: Key) -> bool {
        match key {
            Key::Select(_) => {
                self.is_predicting() || self.session.may_handle(SessionKey::Character(' '))
            }
            Key::DeleteLearning { digit, .. } => "123456789"
                .find(digit)
                .is_some_and(|index| self.session.may_delete_learning(index)),
            Key::EnglishMode(enabled) => enabled != self.english_mode(),
            #[cfg(windows)]
            Key::TogglePunctuation { .. } => !self.english_mode(),
            key => key
                .session_key()
                .is_some_and(|key| self.session.may_handle(key)),
        }
    }

    #[cfg(windows)]
    pub fn selection_index(&self, key: Key) -> Option<usize> {
        match key {
            Key::Select(index) => Some(index),
            key => self.session.selection_index(key.session_key()?),
        }
    }

    #[cfg(windows)]
    pub fn punctuation_shortcut(&self, key: Key) -> Option<crate::settings::Edit> {
        (matches!(key, Key::TogglePunctuation { repeat: false }) && self.handles(key))
            .then_some(crate::settings::Edit::TogglePunctuation)
    }

    pub fn needs_idle_punctuation_edit(
        &self,
        engine: &Engine<'_>,
        key: char,
        before: Option<&str>,
        repeat: PunctuationRepeat,
    ) -> bool {
        self.session
            .needs_idle_punctuation_edit(engine, key, before, repeat)
    }

    pub fn clear_composition(&mut self) {
        self.session.discard_composition();
        self.preedit.clear();
        self.reading.clear();
    }

    #[cfg(windows)]
    pub fn interrupt(&mut self) {
        self.session.interrupt();
    }

    pub fn learn(&mut self, engine: &mut Engine<'_>) {
        self.session.learn(engine);
    }

    pub fn refresh_candidates(&mut self, engine: &Engine<'_>, before: Option<&str>) -> bool {
        let view = self.session.refresh(engine, before);
        let changed = update_preedit(&mut self.preedit, &view);
        self.reading = reading(engine, &view);
        changed
    }

    pub fn apply_with_context(
        &mut self,
        key: Key,
        engine: &mut Engine<'_>,
        context: Context<'_>,
        repeat: PunctuationRepeat,
    ) -> Change {
        let earlier_page = self.page();
        let earlier_language = self.forced_language();
        let was_predicting = self.is_predicting();
        let handled = match key {
            Key::EnglishMode(enabled) => self.session.set_english_mode(engine, enabled).handled,
            Key::Select(index) => self.session.prepare_select(engine, index, context),
            Key::DeleteLearning { digit, repeat } => self.session.prepare_key(
                engine,
                SessionKey::Character(digit),
                Modifiers {
                    control: true,
                    shift: true,
                    repeat,
                    ..Modifiers::default()
                },
                context,
                PunctuationRepeat::Disabled,
            ),
            key => {
                let Some(key) = key.session_key() else {
                    return Change::Unchanged;
                };
                self.session
                    .prepare_key(engine, key, Modifiers::default(), context, repeat)
            }
        };
        let view = self.session.view(engine, handled);
        if !view.commit.is_empty() {
            self.preedit.clear();
            self.reading.clear();
            return Change::Commit {
                text: view.commit.to_owned(),
                delete_before: view.delete_before,
                punctuation_suffix: view.punctuation_suffix.map(str::to_owned),
            };
        }
        if was_predicting && !view.predicting && view.remaining.is_empty() {
            return Change::DismissPrediction { handled };
        }
        if !handled {
            return Change::Unchanged;
        }
        if update_preedit(&mut self.preedit, &view) {
            self.reading = reading(engine, &view);
            return if self.preedit.is_empty() {
                Change::Cancel
            } else {
                Change::Preedit
            };
        }
        if matches!(key, Key::DeleteLearning { .. })
            || view.page != earlier_page
            || view.forced_language != earlier_language
        {
            self.reading = reading(engine, &view);
            return Change::Candidates;
        }
        Change::Unchanged
    }

    #[cfg(test)]
    pub fn apply(&mut self, key: Key, engine: &mut Engine<'_>, before: &str) -> Change {
        self.apply_with_context(
            key,
            engine,
            Context {
                before: Some(before),
                allow_learning: true,
            },
            PunctuationRepeat::Track,
        )
    }
}

fn update_preedit(preedit: &mut String, view: &View<'_>) -> bool {
    if preedit.strip_prefix(view.selected) == Some(view.remaining) {
        return false;
    }
    preedit.clear();
    preedit.push_str(view.selected);
    preedit.push_str(view.remaining);
    true
}

fn reading(engine: &Engine<'_>, view: &View<'_>) -> String {
    if view.remaining.is_empty() {
        return String::new();
    }
    let rest = crate::candidate_display::composition_reading(
        engine,
        view.remaining,
        view.forced_language,
        view.candidates.first(),
    );
    if view.selected.is_empty() {
        rest
    } else {
        format!("{} {rest}", view.selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_input::{InputTime, Stroke};
    use fusion_cli::DictionaryPack;
    use fusion_core::{CandidateSource, Settings};
    use std::time::{Duration, Instant};

    fn type_keys(state: &mut State, engine: &mut Engine<'_>, keys: &str, context: &str) {
        for c in keys.chars() {
            assert!(matches!(
                state.apply(Key::Character(c), engine, context),
                Change::Preedit
            ));
        }
    }

    #[test]
    fn idle_controls_pass_through_and_letters_start_composition() {
        let mut state = State::default();
        let mut engine = Engine::new(Settings::default());
        for key in [
            Key::Backspace,
            Key::Escape,
            Key::Select(0),
            Key::Select(8),
            Key::Enter,
            Key::Tab,
            Key::PreviousPage,
            Key::NextPage,
            Key::VerticalArrow,
            Key::Character('1'),
        ] {
            assert!(!state.handles(key));
            assert!(matches!(
                state.apply(key, &mut engine, ""),
                Change::Unchanged
            ));
        }
        type_keys(&mut state, &mut engine, "a'-", "");
        assert_eq!(state.preedit, "a'-");
        assert!(matches!(
            state.apply(Key::Backspace, &mut engine, ""),
            Change::Preedit
        ));
        assert_eq!(state.preedit, "a'");
        assert!(matches!(
            state.apply(Key::Escape, &mut engine, ""),
            Change::Cancel
        ));
        type_keys(&mut state, &mut engine, "a", "");
        assert!(matches!(
            state.apply(Key::Backspace, &mut engine, ""),
            Change::Cancel
        ));
        assert!(state.preedit.is_empty() && state.candidates().is_empty());
    }

    // Platform-independent use of `is_composition_full`; the popup that reads it is Windows-only.
    #[test]
    fn full_composition_is_reported_until_a_key_is_removed() {
        let fixtures = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(fixtures.views());
        let mut state = State::default();
        let keys = "zhongguo".repeat(fusion_session::MAX_KEYS / "zhongguo".len());
        type_keys(&mut state, &mut engine, &keys, "");
        assert!(state.is_composition_full());
        let full = state.preedit.clone();
        state.apply(Key::Character('z'), &mut engine, "");
        assert!(state.is_composition_full());
        assert_eq!(state.preedit, full);
        assert!(matches!(
            state.apply(Key::Backspace, &mut engine, ""),
            Change::Preedit
        ));
        assert!(!state.is_composition_full());
    }

    #[test]
    fn prediction_commits_without_preedit_and_reports_escape_as_handled() {
        let fixtures = DictionaryPack::fixtures().unwrap();
        let mut settings = Settings::default();
        settings.prediction.after_commit = true;
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(fixtures.views());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "zhongguo", "");
        assert!(
            matches!(state.apply(Key::Select(0), &mut engine, ""), Change::Commit { text, .. } if text == "中国")
        );
        state.learn(&mut engine);
        assert!(state.is_predicting() && state.preedit.is_empty());
        assert!(state.handles(Key::Character('1')));
        assert!(!state.handles(Key::Character(' ')));
        assert!(!state.handles(Key::Backspace));
        assert!(matches!(
            state.apply(Key::Character('1'), &mut engine, "中国"),
            Change::Commit { text, .. } if text == "人民"
        ));
        state.learn(&mut engine);
        assert!(state.is_predicting() && state.preedit.is_empty());
        assert_eq!(state.candidates()[0].text, "生活");
        assert!(matches!(
            state.apply(Key::Escape, &mut engine, "中国人民"),
            Change::DismissPrediction { handled: true }
        ));
        assert!(!state.handles(Key::Character('1')));
    }

    #[test]
    fn tab_cycles_and_editing_returns_to_automatic_ranking() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "made", "");
        assert_eq!(state.candidates()[0].language, Language::Chinese);
        for language in [
            Language::Chinese,
            Language::Japanese,
            Language::English,
            Language::Chinese,
        ] {
            assert!(matches!(
                state.apply(Key::Tab, &mut engine, ""),
                Change::Candidates
            ));
            assert_eq!(state.candidates()[0].language, language);
            assert!(
                state
                    .candidates()
                    .iter()
                    .all(|candidate| candidate.language == language)
            );
            assert_eq!(state.forced_language(), Some(language));
        }
        state.apply(Key::Tab, &mut engine, "");
        state.apply(Key::Backspace, &mut engine, "");
        assert_eq!(state.forced_language(), None);
        type_keys(&mut state, &mut engine, "e", "これは日本語です。");
        assert_eq!(state.candidates()[0].language, Language::Japanese);
    }

    #[test]
    fn paging_keeps_composition_and_selects_from_the_current_page() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings {
            input_mode: fusion_core::InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            ..Settings::default()
        });
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "jpgz", "");
        let first = state.candidates().to_vec();
        assert_eq!(
            state.page(),
            Page {
                index: 0,
                has_previous: false,
                has_next: true
            }
        );
        for key in [Key::PreviousPage, Key::VerticalArrow] {
            assert!(state.handles(key));
            assert!(matches!(
                state.apply(key, &mut engine, ""),
                Change::Unchanged
            ));
            assert_eq!(state.candidates(), first);
        }

        assert!(matches!(
            state.apply(Key::NextPage, &mut engine, ""),
            Change::Candidates
        ));
        assert_eq!(state.page().index, 1);
        let second = state.candidates().to_vec();
        assert!(!second.is_empty());
        assert!(
            second
                .iter()
                .all(|candidate| first.iter().all(|entry| entry.text != candidate.text))
        );
        for (index, candidate) in second.iter().enumerate() {
            let mut attempt = state.clone();
            let digit = char::from(b'1' + index as u8);
            let change = attempt.apply(Key::Character(digit), &mut engine, "");
            check_selection(&attempt, change, candidate, "jpgz");
        }
        let mut clicked = state.clone();
        let change = clicked.apply(Key::Select(0), &mut engine, "");
        check_selection(&clicked, change, &second[0], "jpgz");
        for key in [Key::Character('a'), Key::Backspace, Key::Tab] {
            let mut attempt = state.clone();
            attempt.apply(key, &mut engine, "");
            assert_eq!(attempt.page().index, 0);
            if key == Key::Tab {
                assert!(attempt.forced_language().is_some());
            } else {
                assert_eq!(attempt.forced_language(), None);
            }
        }
        let mut last = state.clone();
        while last.page().has_next {
            last.apply(Key::NextPage, &mut engine, "");
        }
        let last_page = last.page();
        let last_candidates = last.candidates().to_vec();
        assert!(last.handles(Key::NextPage));
        assert!(matches!(
            last.apply(Key::NextPage, &mut engine, ""),
            Change::Unchanged
        ));
        assert_eq!(last.page(), last_page);
        assert_eq!(last.candidates(), last_candidates);
        assert!(matches!(
            state.apply(Key::PreviousPage, &mut engine, ""),
            Change::Candidates
        ));
        assert_eq!(
            state.page(),
            Page {
                index: 0,
                has_previous: false,
                has_next: true
            }
        );
        assert_eq!(state.candidates(), first);
        assert_eq!(state.preedit, "jpgz");
    }

    #[test]
    fn tab_skips_empty_lanes_and_pages_within_the_selected_language() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut settings = Settings::default();
        settings.languages.english = false;
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "shi", "");
        state.apply(Key::Tab, &mut engine, "");
        assert_eq!(state.forced_language(), Some(Language::Chinese));
        assert!(state.page().has_next);
        state.apply(Key::NextPage, &mut engine, "");
        assert_eq!(state.page().index, 1);
        assert!(!state.candidates().is_empty());
        assert!(
            state
                .candidates()
                .iter()
                .all(|candidate| candidate.language == Language::Chinese)
        );
        state.apply(Key::Tab, &mut engine, "");
        assert_eq!(state.forced_language(), Some(Language::Japanese));
        state.apply(Key::Tab, &mut engine, "");
        assert_eq!(state.forced_language(), Some(Language::Chinese));
    }

    #[test]
    fn english_only_tab_excludes_loanword_originals_in_other_languages() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "arubaito", "");
        assert!(state.candidates().iter().any(|candidate| {
            candidate.text == "Arbeit" && candidate.language == Language::Other
        }));
        for _ in 0..3 {
            state.apply(Key::Tab, &mut engine, "");
            if state.forced_language() == Some(Language::English) {
                break;
            }
        }
        assert_eq!(state.forced_language(), Some(Language::English));
        assert!(!state.candidates().is_empty());
        assert!(
            state
                .candidates()
                .iter()
                .all(|candidate| candidate.language == Language::English)
        );
    }

    #[test]
    fn reranking_active_composition_uses_the_new_scheme() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "vsgo", "");
        assert!(
            !state
                .candidates()
                .iter()
                .any(|candidate| candidate.text == "中国")
        );
        engine.update_settings(Settings {
            input_mode: fusion_core::InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            ..Settings::default()
        });
        state.refresh_candidates(&engine, Some(""));
        assert_eq!(state.preedit, "vsgo");
        assert_eq!(state.candidates()[0].text, "中国");
    }

    fn check_selection(state: &State, change: Change, candidate: &Candidate, keys: &str) {
        match change {
            Change::Commit {
                text,
                delete_before: 0,
                ..
            } => {
                assert_eq!(text, candidate.text);
                assert_eq!(candidate.covered_keys, keys.len());
                assert_eq!(state.page(), Page::default());
            }
            Change::Preedit => {
                assert!(candidate.covered_keys < keys.len());
                assert_eq!(
                    state.preedit,
                    format!("{}{}", candidate.text, &keys[candidate.covered_keys..])
                );
            }
            _ => panic!("unexpected selection: {change:?}"),
        }
    }

    #[test]
    fn space_digits_and_click_select_ranked_candidates_and_learning_is_explicit() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "shi", "");
        let rendered = state.candidates().to_vec();
        assert_eq!(rendered.len(), fusion_session::PAGE_SIZE);
        for (index, candidate) in rendered.iter().enumerate() {
            for key in [
                Key::Character(char::from(b'1' + index as u8)),
                Key::Select(index),
            ] {
                let mut attempt = state.clone();
                let change = attempt.apply(key, &mut engine, "");
                check_selection(&attempt, change, candidate, "shi");
            }
        }
        let mut attempt = state.clone();
        let change = attempt.apply(Key::Character(' '), &mut engine, "");
        check_selection(&attempt, change, &rendered[0], "shi");
        assert!(matches!(
            state.apply(Key::Select(fusion_session::PAGE_SIZE), &mut engine, ""),
            Change::Unchanged
        ));

        state = State::default();
        type_keys(&mut state, &mut engine, "made", "");
        let original = state.candidates()[0].text.clone();
        let alternate = state.candidates()[1].text.clone();
        assert!(matches!(
            state.apply(Key::Select(1), &mut engine, ""),
            Change::Commit { .. }
        ));
        let mut untouched = State::default();
        type_keys(&mut untouched, &mut engine, "made", "");
        assert_eq!(untouched.candidates()[0].text, original);

        state.learn(&mut engine);
        type_keys(&mut state, &mut engine, "made", "");
        assert_eq!(state.candidates()[0].text, alternate);
    }

    #[test]
    fn return_preserves_case_and_missing_dictionary_provides_only_literal_candidate() {
        let mut engine = Engine::new(Settings::default());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "Tokyo-", "");
        assert_eq!(state.candidates().len(), 1);
        assert_eq!(state.candidates()[0].source, CandidateSource::RawInput);
        assert_eq!(state.candidates()[0].text, "Tokyo-");
        assert!(matches!(
            state.apply(Key::Enter, &mut engine, ""),
            Change::Commit { text, .. } if text == "Tokyo-"
        ));
        let full = "a".repeat(fusion_session::MAX_KEYS);
        type_keys(&mut state, &mut engine, &full, "");
        assert!(matches!(
            state.apply(Key::Character('b'), &mut engine, ""),
            Change::Unchanged
        ));
        assert_eq!(state.preedit, full);
    }

    fn edit_document(
        state: &mut State,
        engine: &mut Engine<'_>,
        document: &mut String,
        key: char,
        repeat: PunctuationRepeat,
    ) -> Option<String> {
        let context = Context {
            before: Some(document),
            allow_learning: true,
        };
        match state.apply_with_context(Key::Character(key), engine, context, repeat) {
            Change::Commit {
                text,
                delete_before,
                punctuation_suffix,
            } => {
                for _ in 0..delete_before {
                    document.pop().unwrap();
                }
                document.push_str(&text);
                punctuation_suffix
            }
            Change::Unchanged | Change::DismissPrediction { handled: false } => {
                document.push(key);
                None
            }
            Change::Preedit
            | Change::Candidates
            | Change::Cancel
            | Change::DismissPrediction { handled: true } => None,
        }
    }

    #[test]
    fn idle_punctuation_follows_the_sentence_and_keeps_manual_spaces() {
        let mut engine = Engine::new(Settings::default());
        for (before, keys, expected) in [
            ("你好", ",", "你好，"),
            ("こんにちは", ",", "こんにちは，"),
            ("hello", ",", "hello,"),
            ("hello ", ",", "hello ,"),
            ("", "3.14", "3。14"),
            ("3", ",", "3，"),
            ("你好", "\"!\"", "你好“！”"),
        ] {
            let mut state = State::default();
            let mut document = before.to_owned();
            for c in keys.chars() {
                edit_document(
                    &mut state,
                    &mut engine,
                    &mut document,
                    c,
                    PunctuationRepeat::Disabled,
                );
            }
            assert_eq!(document, expected);
        }
        assert!(!State::default().needs_idle_punctuation_edit(
            &engine,
            ',',
            Some("hello"),
            PunctuationRepeat::Disabled,
        ));
    }

    #[test]
    fn repeated_punctuation_cycles_only_the_inserted_suffix() {
        let mut engine = Engine::new(Settings::default());
        for (prefix, key, expected) in [
            ("hello", ',', [",", "，", "、", ","]),
            ("hello ", ',', [",", "，", "、", ","]),
            ("你好", ',', ["，", "、", ",", "，"]),
            ("死", ',', ["，", "、", ",", "，"]),
            ("これは", ',', ["，", "、", ",", "，"]),
            ("です", ',', ["，", "、", ",", "，"]),
            ("你好", '\\', ["、", "\\", "、", "\\"]),
            ("です", '.', ["。", ".", "。", "."]),
            ("hello", '?', ["?", "？", "?", "？"]),
            ("你好", '^', ["……", "^", "……", "^"]),
            ("です", '[', ["【", "[", "【", "["]),
            ("你好", '"', ["“", "\"", "“", "\""]),
            ("你好“字", '"', ["”", "\"", "”", "\""]),
        ] {
            let mut state = State::default();
            let mut document = prefix.to_owned();
            for (expected, repeat) in expected.into_iter().zip([
                PunctuationRepeat::Track,
                PunctuationRepeat::Continue,
                PunctuationRepeat::Continue,
                PunctuationRepeat::Continue,
            ]) {
                let suffix =
                    edit_document(&mut state, &mut engine, &mut document, key, repeat).unwrap();
                assert_eq!(suffix, expected);
                assert_eq!(document, format!("{prefix}{expected}"));
            }
        }
    }

    #[test]
    fn always_fullwidth_punctuation_cycles_after_english_and_digits() {
        use PunctuationRepeat::{Continue, Track};
        use fusion_core::punctuation::PunctuationMode::AlwaysFullwidth;

        let mut engine = Engine::new(Settings {
            punctuation_mode: AlwaysFullwidth,
            ..Settings::default()
        });
        let mut state = State::default();
        let mut document = "hello".to_owned();
        for (repeat, expected) in [
            (Track, "hello，"),
            (Continue, "hello、"),
            (Continue, "hello,"),
            (Continue, "hello，"),
        ] {
            edit_document(&mut state, &mut engine, &mut document, ',', repeat).unwrap();
            assert_eq!(document, expected);
        }

        let mut document = "3".to_owned();
        for (repeat, expected) in [(Track, "3。"), (Continue, "3.")] {
            edit_document(&mut state, &mut engine, &mut document, '.', repeat).unwrap();
            assert_eq!(document, expected);
        }
    }

    #[test]
    fn english_space_is_inserted_with_the_next_word_and_never_deleted() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        for (before, keys, expected) in [
            ("", "computer", "computer"),
            ("computer", "another", " another"),
            ("computer ", "another", "another"),
        ] {
            let mut state = State::default();
            type_keys(&mut state, &mut engine, keys, before);
            let index = state
                .candidates()
                .iter()
                .position(|c| c.language == Language::English && c.text == keys)
                .unwrap();
            let Change::Commit {
                text,
                delete_before: 0,
                ..
            } = state.apply(Key::Select(index), &mut engine, before)
            else {
                panic!("expected an English commit");
            };
            assert_eq!(text, expected);
            let mut document = format!("{before}{text}");
            edit_document(
                &mut state,
                &mut engine,
                &mut document,
                ',',
                PunctuationRepeat::Track,
            );
            assert_eq!(document, format!("{before}{expected},"));
        }
    }

    #[test]
    fn punctuation_commits_the_first_candidate_using_its_language() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        let mut document = "hello".to_owned();
        type_keys(&mut state, &mut engine, "zhongguo", &document);
        edit_document(
            &mut state,
            &mut engine,
            &mut document,
            ';',
            PunctuationRepeat::Track,
        );
        assert_eq!(document, "hello中国；");
        assert!(state.preedit.is_empty());
        type_keys(&mut state, &mut engine, "tsunami", &document);
        for _ in 0..2 {
            if state.candidates()[0].language == Language::Japanese {
                break;
            }
            state.apply(Key::Tab, &mut engine, &document);
        }
        let first = state.candidates()[0].clone();
        assert_eq!(first.language, Language::Japanese);
        for (suffix, repeat) in [
            ("，", PunctuationRepeat::Track),
            ("、", PunctuationRepeat::Continue),
            (",", PunctuationRepeat::Continue),
            ("，", PunctuationRepeat::Continue),
        ] {
            assert_eq!(
                edit_document(&mut state, &mut engine, &mut document, ',', repeat).as_deref(),
                Some(suffix)
            );
            assert_eq!(document, format!("hello中国；{}{suffix}", first.text));
        }
        for quote in ['“', '”'] {
            assert!(matches!(
                state.apply_with_context(Key::Character('"'), &mut engine, Context::default(), PunctuationRepeat::Track),
                Change::Commit { text, .. } if text.starts_with(quote)
            ));
        }
        assert!(matches!(
            state.apply_with_context(Key::Character(','), &mut engine, Context::default(), PunctuationRepeat::Track),
            Change::Commit { text, .. } if text == "，"
        ));
    }

    #[test]
    fn partial_selection_updates_the_marked_text_and_backspace_undoes_selection() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings {
            input_mode: fusion_core::InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            ..Settings::default()
        });
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "xnhe", "");
        let index = state
            .candidates()
            .iter()
            .position(|c| c.text == "小" && c.covered_keys == 2)
            .unwrap();
        assert!(matches!(
            state.apply(Key::Select(index), &mut engine, ""),
            Change::Preedit
        ));
        assert_eq!(state.preedit, "小he");
        assert!(state.candidates().iter().all(|c| c.covered_keys <= 2));
        type_keys(&mut state, &mut engine, "a", "");
        assert!(matches!(
            state.apply(Key::Backspace, &mut engine, ""),
            Change::Preedit
        ));
        assert_eq!(state.preedit, "小he");
        assert!(matches!(
            state.apply(Key::Backspace, &mut engine, ""),
            Change::Preedit
        ));
        assert_eq!(state.preedit, "xnhe");
        state.apply(Key::Select(index), &mut engine, "");
        let he = state
            .candidates()
            .iter()
            .position(|c| c.text == "和")
            .unwrap();
        assert!(matches!(
            state.apply(Key::Select(he), &mut engine, ""),
            Change::Commit { text, delete_before: 0, .. } if text == "小和"
        ));
        state.learn(&mut engine);
        type_keys(&mut state, &mut engine, "xnhe", "");
        assert!(state.candidates().iter().take(3).any(|c| c.text == "小和"));
    }

    #[test]
    fn independent_states_see_learned_words_from_the_same_file_on_the_next_query() {
        use fusion_core::dictionary::{DictionarySet, Kind};

        let pack = DictionaryPack::fixtures().unwrap();
        let scratch = crate::settings::tests::Scratch::new();
        let mut store = scratch.store();
        store.save(crate::settings::Edit::Scheme("xiaohe")).unwrap();
        let path = store.ensure_file().unwrap().with_file_name("memory.log");
        let mut writer = Engine::new(store.current().0.engine_settings());
        let mut reader = Engine::new(store.current().0.engine_settings());
        for engine in [&writer, &reader] {
            engine.set_memory_file(Some(&path)).unwrap();
        }
        writer.attach_dictionaries(pack.views());
        // The built-in Chinese fixtures can already compose 小和. Omit that
        // lexicon in the second state so only learning can supply the word.
        reader.attach_dictionaries(
            DictionarySet::new([pack.views().get(Kind::English).unwrap()]).unwrap(),
        );
        let mut first = State::default();
        let mut second = State::default();
        type_keys(&mut second, &mut reader, "xnhe", "");
        assert!(!second.candidates().iter().any(|entry| entry.text == "小和"));
        second.apply(Key::Backspace, &mut reader, "");

        type_keys(&mut first, &mut writer, "xnhe", "");
        let small = first
            .candidates()
            .iter()
            .position(|c| c.text == "小" && c.covered_keys == 2)
            .unwrap();
        assert!(matches!(
            first.apply(Key::Select(small), &mut writer, ""),
            Change::Preedit
        ));
        let he = first
            .candidates()
            .iter()
            .position(|c| c.text == "和")
            .unwrap();
        assert!(
            matches!(first.apply(Key::Select(he), &mut writer, ""), Change::Commit { text, .. } if text == "小和")
        );
        first.learn(&mut writer);

        second.apply(Key::Character('e'), &mut reader, "");
        let index = second
            .candidates()
            .iter()
            .take(3)
            .position(|entry| entry.text == "小和")
            .unwrap();
        let digit = char::from(b'1' + index as u8);
        assert!(matches!(
            second.apply(
                Key::DeleteLearning {
                    digit,
                    repeat: false
                },
                &mut reader,
                ""
            ),
            Change::Candidates
        ));
        assert!(!second.candidates().iter().any(|entry| entry.text == "小和"));
    }

    #[test]
    fn guide_auxiliary_keys_promote_the_matching_candidate() {
        let pack = DictionaryPack::fixtures().unwrap();
        for (scheme, keys) in [("quanpin", "yao[j"), ("xiaohe", "ycj"), ("weiruan", "ykj")] {
            let config: crate::settings::Config =
                serde_json::from_value(serde_json::json!({ "scheme": scheme, "aux": true }))
                    .unwrap();
            let mut engine = Engine::new(config.engine_settings());
            engine.attach_dictionaries(pack.views());
            let mut state = State::default();
            type_keys(&mut state, &mut engine, keys, "");
            assert_eq!(
                state.candidates()[0].text,
                "钥",
                "{scheme}: {:?}",
                state.candidates()
            );
        }
    }

    #[test]
    fn toggling_autocorrect_refreshes_the_displayed_candidate_reading() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        type_keys(&mut state, &mut engine, "zhognguo", "");
        let corrected = &state.candidates()[0];
        assert_eq!(corrected.source, CandidateSource::Autocorrect);
        assert_eq!(corrected.text, "中国");
        assert_eq!(state.reading, "zhong guo");
        engine.update_settings(Settings {
            autocorrect: false,
            ..Settings::default()
        });
        state.refresh_candidates(&engine, Some(""));
        assert_eq!(state.preedit, "zhognguo");
        assert!(
            state
                .candidates()
                .iter()
                .all(|c| c.source != CandidateSource::Autocorrect)
        );
        assert_ne!(state.reading, "zhong guo");
    }

    #[test]
    fn punctuation_window_and_setting_allow_new_insertions() {
        let at = Instant::now();
        let first = Stroke {
            physical_key: 188,
            time: InputTime { at, mouse: 0 },
            repeat: false,
        };
        let within = Stroke {
            time: InputTime {
                at: at + Duration::from_millis(600),
                mouse: 0,
            },
            ..first
        };
        let limit = Duration::from_millis(600);
        assert!(within.continues(first, limit));
        assert!(!within.continues(first, Duration::from_millis(599)));
        assert!(
            !Stroke {
                repeat: true,
                ..within
            }
            .continues(first, limit)
        );
        assert!(
            !Stroke {
                physical_key: 190,
                ..within
            }
            .continues(first, limit)
        );
        assert!(
            !Stroke {
                time: InputTime {
                    mouse: 1,
                    ..within.time
                },
                ..within
            }
            .continues(first, limit)
        );

        let mut engine = Engine::new(Settings::default());
        let mut state = State::default();
        for (prefix, key, expected) in [
            ("like,", ',', "like,,"),
            ("你好，", ',', "你好，，"),
            ("です、", ',', "です、，"),
            ("你好“", '"', "你好“”"),
        ] {
            let mut document = prefix.to_owned();
            edit_document(
                &mut state,
                &mut engine,
                &mut document,
                key,
                PunctuationRepeat::Track,
            );
            assert_eq!(document, expected);
        }
        use fusion_core::punctuation::PunctuationMode::{AlwaysHalfwidth, FollowLanguage};
        for (mode, tracking, before, key, expected) in [
            (
                FollowLanguage,
                PunctuationRepeat::Disabled,
                "like,",
                ',',
                "like,,",
            ),
            (
                FollowLanguage,
                PunctuationRepeat::Disabled,
                "你好，",
                ',',
                "你好，，",
            ),
            (
                AlwaysHalfwidth,
                PunctuationRepeat::Track,
                "你好",
                ',',
                "你好,",
            ),
            (
                FollowLanguage,
                PunctuationRepeat::Track,
                "你好",
                '/',
                "你好/",
            ),
            (
                FollowLanguage,
                PunctuationRepeat::Disabled,
                "I bought 3",
                '.',
                "I bought 3.",
            ),
        ] {
            engine.update_settings(Settings {
                punctuation_mode: mode,
                ..Settings::default()
            });
            let mut document = before.to_owned();
            assert!(edit_document(&mut state, &mut engine, &mut document, key, tracking).is_none());
            assert_eq!(document, expected);
        }
    }

    #[test]
    fn scheme_keys_and_addresses_stay_in_composition() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        for address in ["www.example.com", "http://localhost:8080", "me@example.com"] {
            type_keys(&mut state, &mut engine, address, "");
            assert_eq!(state.preedit, address);
            assert!(matches!(
                state.apply(Key::Enter, &mut engine, ""),
                Change::Commit { text, .. } if text == address
            ));
        }
        for (scheme, vowel_key) in [("xiaohe", 'k'), ("weiruan", ';')] {
            engine.update_settings(Settings {
                input_mode: fusion_core::InputMode::Shuangpin {
                    scheme_id: scheme.into(),
                },
                ..Settings::default()
            });
            type_keys(&mut state, &mut engine, &format!("n{vowel_key}"), "");
            if scheme == "xiaohe" {
                assert!(matches!(
                    state.apply(Key::Character(';'), &mut engine, "中文"),
                    Change::Commit { text, .. } if text.ends_with('；')
                ));
            }
            state.clear_composition();
        }
        let mut settings = Settings::default();
        settings.pinyin.auxiliary.enabled = true;
        engine.update_settings(settings);
        type_keys(&mut state, &mut engine, "yao[j", "");
        assert_eq!(state.preedit, "yao[j");
    }
}
