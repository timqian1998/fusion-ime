//! Platform-independent keystroke handling for one active input field.

use std::{cell::Cell, sync::Arc};

use fusion_core::{
    Candidate, CandidateSource, Engine, Language, LanguageOptions, Query, SelectionFeedback,
    candidates::page_range,
    composition::{CommitHistory, Composition, Selection},
    pinyin::EdgeKind,
    prediction::PredictionQuery,
    punctuation::{self, CompositionAction, PunctuationMode},
    ranking::RankingOptions,
};

mod display;
pub use display::{
    DisplayNote, candidate_display_note, candidate_note, candidate_shape_note, composition_reading,
    needs_kana_note,
};

pub const MAX_KEYS: usize = 128;
pub const PAGE_SIZE: usize = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Character(char),
    Backspace,
    Escape,
    Enter,
    Tab,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagingDirection {
    Previous,
    Next,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub command: bool,
    pub repeat: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Context<'a> {
    /// Text before the start of the marked range, or before the cursor when idle.
    /// Use None when the host cannot read the surrounding text.
    pub before: Option<&'a str>,
    pub allow_learning: bool,
}

/// The host owns the timer and verifies that its cursor still follows the inserted suffix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PunctuationRepeat {
    #[default]
    Disabled,
    Track,
    Continue,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub index: usize,
    pub has_previous: bool,
    pub has_next: bool,
}

#[derive(Debug)]
pub struct View<'a> {
    pub handled: bool,
    /// One notification per observed change to the engine's memory status.
    pub memory_status_changed: bool,
    pub commit: &'a str,
    /// Unicode scalar values in the previous punctuation suffix to replace.
    pub delete_before: usize,
    /// Track this trailing substring of the commit for the next press, if present.
    pub punctuation_suffix: Option<&'a str>,
    pub selected: &'a str,
    pub remaining: &'a str,
    /// The original key buffer, including a selected prefix, is at MAX_KEYS.
    /// A backspace that removes a key, a commit, or cancellation clears this.
    /// Partial selection and backspace that only undoes a selection keep it set.
    pub composition_full: bool,
    pub candidates: &'a [Candidate],
    pub predicting: bool,
    pub page: Page,
    pub forced_language: Option<Language>,
    pub punctuation_mode: PunctuationMode,
}

#[derive(Clone, Default)]
struct CandidatePage {
    entries: Option<Arc<Vec<Candidate>>>,
    page: Page,
}

#[derive(Clone)]
struct PunctuationCycle {
    key: char,
    mode: PunctuationMode,
    current: punctuation::Punctuation,
    next: punctuation::Punctuation,
    third: Option<punctuation::Punctuation>,
}

impl PunctuationCycle {
    fn advance(&mut self) {
        std::mem::swap(&mut self.current, &mut self.next);
        if let Some(third) = &mut self.third {
            std::mem::swap(&mut self.next, third);
        }
    }
}

#[derive(Clone)]
enum Learning {
    Word(String, Candidate),
    Composition(fusion_core::composition::Commit),
    Prediction(PredictionOrigin),
}

#[derive(Clone)]
struct PredictionOrigin {
    committed: String,
    language: Language,
}

impl PredictionOrigin {
    fn query(committed: &str, language: Language, allow_learning: bool) -> PredictionQuery<'_> {
        PredictionQuery {
            committed,
            language,
            context_before_cursor: "",
            limit: PAGE_SIZE,
            private_input: !allow_learning,
        }
    }
}

#[derive(Clone, Default)]
pub struct Session {
    composition: Composition,
    selected: String,
    current: CandidatePage,
    prediction: Option<PredictionOrigin>,
    staged_commit: bool,
    pending_prediction: Option<Language>,
    forced: Option<Language>,
    commit: String,
    punctuation: punctuation::State,
    last_language: Option<Language>,
    last_english_word: bool,
    suppress_learning: bool,
    english_mode: bool,
    punctuation_cycle: Option<PunctuationCycle>,
    delete_before: usize,
    learning: Option<Learning>,
    commit_history: CommitHistory,
    consecutive_commit: bool,
    languages: LanguageOptions,
    memory_status_revision: Cell<u64>,
}

impl Session {
    /// Stage feedback until the host accepts the edit, then allow prediction on a later frame.
    pub fn with_staged_commits() -> Self {
        Self {
            staged_commit: true,
            ..Self::default()
        }
    }

    pub fn candidates(&self) -> &[Candidate] {
        self.current.entries.as_deref().map_or(&[], Vec::as_slice)
    }

    pub fn page(&self) -> Page {
        self.current.page
    }

    pub fn forced_language(&self) -> Option<Language> {
        self.forced
    }

    pub fn is_composing(&self) -> bool {
        !self.composition.keys().is_empty()
    }

    pub fn is_composition_full(&self) -> bool {
        self.composition.keys().len() >= MAX_KEYS
    }

    pub fn is_predicting(&self) -> bool {
        self.prediction.is_some()
    }

    pub fn english_mode(&self) -> bool {
        self.english_mode
    }

    /// End composition and return the original keys when the host changes mode.
    pub fn set_english_mode(&mut self, engine: &Engine<'_>, enabled: bool) -> View<'_> {
        self.begin_event();
        let changed = self.english_mode != enabled;
        if changed {
            self.english_mode = enabled;
            self.commit = self.composition.take_keys();
            self.discard_composition();
            engine.clear_composition_cache();
        }
        self.view(engine, changed)
    }

    /// End composition without insertion and retain the language and quote history.
    pub fn discard_composition(&mut self) {
        self.reset_composition();
        self.interrupt();
    }

    /// Call on a cursor/host edit when the session did not handle the key.
    pub fn interrupt(&mut self) {
        self.last_english_word = false;
        self.punctuation_cycle = None;
        self.commit_history.clear();
        self.consecutive_commit = false;
        self.dismiss_prediction();
        self.pending_prediction = None;
    }

    /// Check whether an event may need host processing. Plain idle punctuation needs
    /// surrounding text to decide whether to intercept it.
    pub fn may_handle(&self, key: Key) -> bool {
        if self.english_mode {
            return false;
        }
        let active = self.is_composing();
        match key {
            Key::Character(c) if c.is_ascii_digit() => {
                if self.is_predicting() {
                    prediction_index(c).is_some_and(|index| index < self.candidates().len())
                } else {
                    active && (c != '0' || is_address(self.composition.remaining_keys()))
                }
            }
            Key::Character(' ') => active,
            Key::Character(c) => c.is_ascii_alphabetic() || c.is_ascii_punctuation(),
            Key::Escape => active || self.is_predicting(),
            _ => active,
        }
    }

    /// A numeric/space key may refer to a visible candidate.
    pub fn selection_index(&self, key: Key) -> Option<usize> {
        match key {
            Key::Character(' ') if self.is_composing() => Some(0),
            Key::Character(c) if self.is_predicting() => prediction_index(c),
            Key::Character(c @ '1'..='9')
                if self.is_composing() && !is_address(self.composition.remaining_keys()) =>
            {
                Some(c as usize - '1' as usize)
            }
            _ => None,
        }
    }

    pub fn may_delete_learning(&self, index: usize) -> bool {
        self.is_composing()
            && !self.english_mode
            && self
                .candidates()
                .get(index)
                .is_some_and(|candidate| candidate.source != CandidateSource::RawInput)
    }

    pub fn needs_idle_punctuation_edit(
        &self,
        engine: &Engine<'_>,
        key: char,
        before: Option<&str>,
        repeat: PunctuationRepeat,
    ) -> bool {
        if self.english_mode {
            return false;
        }
        if self.punctuation_continues(engine, key, repeat) {
            return true;
        }
        let (punct, [next, _]) = self.punctuate(engine, key, before, None, repeat);
        next.is_some() || !punct.text.eq(key.encode_utf8(&mut [0; 4]))
    }

    /// Reset on focus or cursor changes. Engine settings and learned words are shared.
    pub fn clear(&mut self, engine: &Engine<'_>) -> View<'_> {
        engine.clear_composition_cache();
        *self = Self {
            english_mode: self.english_mode,
            staged_commit: self.staged_commit,
            memory_status_revision: self.memory_status_revision.clone(),
            ..Self::default()
        };
        self.view(engine, false)
    }

    /// Rebuild the first page after settings or dictionaries change.
    /// Restore any partially selected prefix to its original keys before querying.
    pub fn refresh(&mut self, engine: &Engine<'_>, before: Option<&str>) -> View<'_> {
        self.refresh_state(engine, before);
        self.view(engine, false)
    }

    fn refresh_state(&mut self, engine: &Engine<'_>, before: Option<&str>) {
        self.begin_event();
        self.commit_history.clear();
        self.punctuation_cycle = None;
        self.languages = engine.settings().languages;
        if self
            .forced
            .is_some_and(|lang| !self.languages.enabled(lang))
            || !self.languages.has_multiple()
        {
            self.forced = None;
        }
        if !self.selected.is_empty() {
            let keys = self.composition.take_keys();
            keys.chars().for_each(|key| self.composition.push(key));
            self.selected.clear();
            self.forced = None;
        }
        self.refresh_page(engine, before.unwrap_or_default());
    }

    pub fn key(
        &mut self,
        engine: &mut Engine<'_>,
        key: Key,
        modifiers: Modifiers,
        context: Context<'_>,
    ) -> View<'_> {
        self.key_with_punctuation(engine, key, modifiers, context, PunctuationRepeat::Disabled)
    }

    pub fn key_with_punctuation(
        &mut self,
        engine: &mut Engine<'_>,
        key: Key,
        modifiers: Modifiers,
        context: Context<'_>,
        repeat: PunctuationRepeat,
    ) -> View<'_> {
        let handled = self.prepare_key(engine, key, modifiers, context, repeat);
        if !self.staged_commit {
            self.learn(engine);
        }
        self.view(engine, handled)
    }

    /// Classify a paging key without changing the composition or candidate page.
    /// The host can supply an earlier visible subpage, which takes precedence
    /// over interpreting a first-page minus as a Japanese long vowel.
    pub fn paging_direction(
        &self,
        engine: &Engine<'_>,
        key: Key,
        modifiers: Modifiers,
        host_has_previous: bool,
    ) -> Option<PagingDirection> {
        use PagingDirection::{Next, Previous};
        if !matches!(
            key,
            Key::Left
                | Key::Right
                | Key::PageUp
                | Key::PageDown
                | Key::Character('<' | '>' | '-' | '=')
        ) || self.english_mode
            || !self.is_composing()
            || modifiers.control
            || modifiers.alt
            || modifiers.command
        {
            return None;
        }
        let settings = engine.settings();
        let paging = settings.paging_keys;
        let c = match key {
            Key::PageUp if !modifiers.shift => return Some(Previous),
            Key::PageDown if !modifiers.shift => return Some(Next),
            Key::Left if paging.arrows && !modifiers.shift => return Some(Previous),
            Key::Right if paging.arrows && !modifiers.shift => return Some(Next),
            Key::Character(c @ ('<' | '>')) if paging.brackets => c,
            Key::Character(c @ ('-' | '=')) if paging.minus_equal => c,
            _ => return None,
        };
        // A language change will restore the original keys and reset the page
        // before processing the event. The read-only query sees the same state.
        let languages_current = self.languages == settings.languages;
        let keys = if languages_current {
            self.composition.remaining_keys()
        } else {
            self.composition.keys()
        };
        match punctuation::composition_action(c, keys, settings) {
            CompositionAction::Punctuation => match c {
                '=' if punctuation::is_verbatim_composition(keys) => None,
                '-' | '<' => Some(Previous),
                _ => Some(Next),
            },
            CompositionAction::RomajiLongVowel
                if host_has_previous || (languages_current && self.current.page.has_previous) =>
            {
                Some(Previous)
            }
            _ => None,
        }
    }

    /// Compute the key edit. Call learn only after its commit was accepted by the host.
    pub fn prepare_key(
        &mut self,
        engine: &mut Engine<'_>,
        key: Key,
        mut modifiers: Modifiers,
        context: Context<'_>,
        repeat: PunctuationRepeat,
    ) -> bool {
        if self.languages != engine.settings().languages {
            self.refresh_state(engine, context.before);
        }
        let key = match self.paging_direction(engine, key, modifiers, false) {
            Some(direction) => {
                // Shift can be part of the character key (for example, '<').
                modifiers.shift = false;
                match direction {
                    PagingDirection::Previous => Key::PageUp,
                    PagingDirection::Next => Key::PageDown,
                }
            }
            None => key,
        };
        self.begin_event();
        if modifiers.control
            || modifiers.alt
            || modifiers.command
            || !matches!(key, Key::Character(_))
        {
            self.commit_history.clear();
        } else {
            self.check_commit_history(engine, context);
        }
        if self.is_predicting() {
            if !self.can_select_prediction(engine, context) {
                self.dismiss_prediction();
            } else if modifiers.control || modifiers.alt || modifiers.command {
                self.interrupt();
                return false;
            } else if let Key::Character(c) = key
                && let Some(index) = prediction_index(c)
                && self.choose_prediction(index, context)
            {
                return true;
            } else {
                self.dismiss_prediction();
                if key == Key::Escape {
                    return true;
                }
            }
        }
        let repeat = if modifiers.repeat {
            PunctuationRepeat::Disabled
        } else {
            repeat
        };
        if let Key::Character(c) = key
            && c.is_ascii_punctuation()
            && !modifiers.control
            && !modifiers.command
            && !modifiers.alt
            && !self.is_composing()
            && self.punctuation_continues(engine, c, repeat)
            && let Some(cycle) = self.punctuation_cycle.as_mut()
        {
            self.commit_history.clear();
            self.delete_before = cycle.current.text.chars().count();
            cycle.advance();
            self.commit.clone_from(&cycle.current.text);
            self.punctuation = cycle.current.next_state;
            return true;
        }
        self.punctuation_cycle = None;
        let handled = self.apply_key(engine, key, modifiers, context, repeat);
        if !handled {
            self.last_english_word = false;
            self.commit_history.clear();
        }
        handled
    }

    /// Select a zero-based index in the current page, as with a mouse click.
    pub fn select(
        &mut self,
        engine: &mut Engine<'_>,
        index: usize,
        context: Context<'_>,
    ) -> Option<View<'_>> {
        if !self.prepare_select(engine, index, context) {
            return None;
        }
        if !self.staged_commit {
            self.learn(engine);
        }
        Some(self.view(engine, true))
    }

    pub fn accept_commit(&mut self, engine: &mut Engine<'_>) -> bool {
        if !self.staged_commit || self.commit.is_empty() {
            return false;
        }
        self.learn(engine);
        self.pending_prediction.is_some()
    }

    pub fn publish_prediction(&mut self, engine: &Engine<'_>) -> View<'_> {
        if self.learning.is_none()
            && let Some(language) = self.pending_prediction.take()
        {
            self.query_prediction(engine, language, true);
        }
        View {
            commit: "",
            delete_before: 0,
            punctuation_suffix: None,
            ..self.view(engine, false)
        }
    }

    /// Compute a mouse selection. Call learn only after a successful host insertion.
    pub fn prepare_select(
        &mut self,
        engine: &Engine<'_>,
        index: usize,
        context: Context<'_>,
    ) -> bool {
        if index >= self.candidates().len() {
            return false;
        }
        if self.languages != engine.settings().languages {
            self.refresh_state(engine, context.before);
            return false;
        }
        if self.is_predicting() {
            self.begin_event();
            self.check_commit_history(engine, context);
            if !self.can_select_prediction(engine, context) {
                self.dismiss_prediction();
                return false;
            }
            return self.choose_prediction(index, context);
        }
        let candidate = self.candidates()[index].clone();
        self.begin_event();
        self.check_commit_history(engine, context);
        self.punctuation_cycle = None;
        self.choose(engine, Some(candidate), None, context);
        true
    }

    pub fn learn(&mut self, engine: &mut Engine<'_>) {
        let history = self.consecutive_commit.then_some(&mut self.commit_history);
        match self.learning.take() {
            Some(Learning::Word(keys, candidate)) => {
                if let Some(history) = history {
                    engine.record_session_selection(&keys, &candidate, history);
                } else {
                    engine.record_selection(SelectionFeedback {
                        keys: &keys,
                        candidate: &candidate,
                        allow_learning: true,
                    });
                }
            }
            Some(Learning::Composition(commit)) => {
                engine.record_session_composition(&commit, history);
            }
            Some(Learning::Prediction(origin)) => {
                let word = self.commit.trim_start();
                engine.record_prediction_selection(
                    PredictionOrigin::query(&origin.committed, origin.language, true),
                    word,
                    origin.language,
                );
                self.start_prediction(engine, origin.language, true);
            }
            None => {}
        }
    }

    fn begin_event(&mut self) {
        self.commit.clear();
        self.pending_prediction = None;
        self.delete_before = 0;
        if self.learning.take().is_some() {
            // The host did not confirm the previous edit.
            self.commit_history.clear();
        }
        self.consecutive_commit = false;
    }

    fn check_commit_history(&mut self, engine: &Engine<'_>, context: Context<'_>) {
        if !self.commit_history.is_empty()
            && (!context.allow_learning
                || !self
                    .commit_history
                    .matches(&engine.settings().input_mode, context.before)
                || engine.incognito())
        {
            self.commit_history.clear();
        }
    }

    pub fn view(&self, engine: &Engine<'_>, handled: bool) -> View<'_> {
        let suffix = self
            .punctuation_cycle
            .as_ref()
            .filter(|_| !self.commit.is_empty())
            .map(|cycle| cycle.current.text.as_str());
        View {
            handled,
            memory_status_changed: {
                let revision = engine.memory_status_revision();
                self.memory_status_revision.replace(revision) != revision
            },
            commit: &self.commit,
            delete_before: self.delete_before,
            punctuation_suffix: suffix,
            selected: &self.selected,
            remaining: self.composition.remaining_keys(),
            composition_full: self.is_composition_full(),
            candidates: self.candidates(),
            predicting: self.is_predicting(),
            page: self.current.page,
            forced_language: self.forced,
            punctuation_mode: engine.settings().punctuation_mode,
        }
    }

    fn apply_key(
        &mut self,
        engine: &mut Engine<'_>,
        key: Key,
        modifiers: Modifiers,
        context: Context<'_>,
        repeat: PunctuationRepeat,
    ) -> bool {
        if self.english_mode || modifiers.command || modifiers.alt {
            return false;
        }
        if modifiers.control {
            if modifiers.shift
                && let Key::Character(c) = key
                && let Some(index) = "123456789".find(c).or_else(|| "!@#$%^&*(".find(c))
                && self.may_delete_learning(index)
            {
                if context.allow_learning && !self.suppress_learning && !modifiers.repeat {
                    let candidate = &self.candidates()[index];
                    let keys = self.composition.remaining_keys();
                    if let Some(covered) = keys.get(..candidate.covered_keys)
                        && engine.delete_learning(covered, candidate).is_ok()
                    {
                        self.refresh_page(engine, context.before.unwrap_or_default());
                    }
                }
                return true;
            }
            if key != Key::Character('.') || modifiers.shift {
                return false;
            }
            if !modifiers.repeat {
                let mode = match engine.settings().punctuation_mode {
                    PunctuationMode::FollowLanguage => PunctuationMode::AlwaysFullwidth,
                    PunctuationMode::AlwaysFullwidth | PunctuationMode::AlwaysHalfwidth => {
                        PunctuationMode::FollowLanguage
                    }
                };
                engine.set_punctuation_mode(mode);
            }
            return true;
        }
        if modifiers.shift
            && matches!(
                key,
                Key::Tab
                    | Key::Left
                    | Key::Right
                    | Key::Up
                    | Key::Down
                    | Key::PageUp
                    | Key::PageDown
            )
        {
            return false;
        }
        let active = self.is_composing();
        let before = context.before.unwrap_or_default();
        if active {
            self.suppress_learning |= !context.allow_learning;
        }
        let page = self.current.page;
        match key {
            Key::Character(c) => return self.character(engine, c, context, repeat),
            _ if !active => return false,
            Key::Backspace => {
                self.composition.backspace();
                self.edited(engine, before);
            }
            Key::Escape => {
                self.reset_composition();
                engine.clear_composition_cache();
            }
            Key::Enter => {
                self.commit = self.composition.enter();
                self.last_english_word = false;
                self.reset_composition();
                engine.clear_composition_cache();
            }
            Key::Tab if self.languages.has_multiple() => self.cycle_language(engine, before),
            Key::Tab => return false,
            Key::PageUp if page.has_previous => {
                self.turn_page(engine, before, page.index - 1);
            }
            Key::PageDown if page.has_next => {
                self.turn_page(engine, before, page.index + 1);
            }
            Key::Left | Key::Right | Key::Up | Key::Down | Key::PageUp | Key::PageDown => {}
        }
        true
    }

    fn character(
        &mut self,
        engine: &Engine<'_>,
        key: char,
        context: Context<'_>,
        repeat: PunctuationRepeat,
    ) -> bool {
        let keys = self.composition.remaining_keys();
        if let Some(index) = self.selection_index(Key::Character(key)) {
            if let Some(candidate) = self.candidates().get(index).cloned() {
                self.choose(engine, Some(candidate), None, context);
            } else {
                self.commit_history.clear();
            }
            return true;
        }
        if !self.may_handle(Key::Character(key)) {
            return false;
        }
        if key.is_ascii_punctuation()
            && punctuation::composition_action(key, keys, engine.settings())
                == CompositionAction::Punctuation
        {
            self.commit_history.clear();
            if keys.is_empty() {
                let (punct, alternates) = self.punctuate(engine, key, context.before, None, repeat);
                if alternates[0].is_none() && punct.text.eq(key.encode_utf8(&mut [0; 4])) {
                    return false;
                }
                self.commit_punctuation(key, engine.settings().punctuation_mode, punct, alternates);
            } else {
                self.choose(
                    engine,
                    self.candidates().first().cloned(),
                    Some((key, repeat)),
                    context,
                );
            }
            return true;
        }
        if !key.is_ascii_alphabetic() && !key.is_ascii_punctuation() {
            self.commit_history.clear();
        }
        if !self.is_composition_full() {
            self.suppress_learning |= !context.allow_learning;
            self.composition.push(key);
            self.edited(engine, context.before.unwrap_or_default());
        }
        true
    }

    fn choose(
        &mut self,
        engine: &Engine<'_>,
        candidate: Option<Candidate>,
        punctuation: Option<(char, PunctuationRepeat)>,
        context: Context<'_>,
    ) {
        let allow_learning = context.allow_learning && !self.suppress_learning;
        let language = candidate.as_ref().map(|candidate| candidate.language);
        let predict = engine.settings().prediction.after_commit
            && punctuation.is_none()
            && candidate
                .as_ref()
                .is_some_and(|candidate| candidate.source != CandidateSource::RawInput);
        let mut english_word = false;
        let mut text = if let Some(candidate) = candidate {
            let keys = self.composition.remaining_keys();
            if self.selected.is_empty() && candidate.covered_keys == keys.len() {
                english_word = candidate.is_english_word()
                    && candidate.source != CandidateSource::RawInput
                    && candidate.text.chars().any(char::is_alphabetic);
                if allow_learning {
                    let text = candidate.text.clone();
                    self.learning = Some(Learning::Word(keys.to_owned(), candidate));
                    text
                } else {
                    candidate.text
                }
            } else {
                match self.composition.select(candidate) {
                    Some(Selection::Commit(commit)) => {
                        let text = commit.text();
                        if allow_learning {
                            self.learning = Some(Learning::Composition(commit));
                        }
                        text
                    }
                    Some(Selection::Continue) if punctuation.is_some() => self.composition.enter(),
                    Some(Selection::Continue) => {
                        self.suppress_learning |= !context.allow_learning;
                        self.edited(engine, context.before.unwrap_or_default());
                        return;
                    }
                    None => return,
                }
            }
        } else {
            self.composition.enter()
        };

        self.consecutive_commit = punctuation.is_none() && self.learning.is_some();
        if !self.consecutive_commit {
            self.commit_history.clear();
        }
        if english_word && self.needs_english_space(context) {
            text.insert(0, ' ');
        }
        self.commit = text;
        self.last_english_word = english_word && punctuation.is_none();
        if let Some((key, repeat)) = punctuation {
            let (punct, alternates) = self.punctuate(engine, key, context.before, language, repeat);
            self.commit_punctuation(key, engine.settings().punctuation_mode, punct, alternates);
        }
        if language.is_some() {
            self.last_language = language;
        }
        self.reset_composition();
        engine.clear_composition_cache();
        if predict && let Some(language) = language {
            self.start_prediction(engine, language, allow_learning);
        }
    }

    fn needs_english_space(&self, context: Context<'_>) -> bool {
        context.before.map_or(self.last_english_word, |before| {
            before.ends_with(|ch: char| ch.is_ascii_alphabetic())
        })
    }

    fn can_select_prediction(&self, engine: &Engine<'_>, context: Context<'_>) -> bool {
        engine.settings().prediction.after_commit
            && context.allow_learning
            && self
                .prediction
                .as_ref()
                .is_some_and(|origin| engine.settings().languages.enabled(origin.language))
    }

    fn choose_prediction(&mut self, index: usize, context: Context<'_>) -> bool {
        let Some(candidate) = self
            .current
            .entries
            .as_ref()
            .and_then(|entries| entries.get(index))
        else {
            return false;
        };
        self.commit_history.clear();
        let english_word = candidate.is_english_word();
        if english_word && self.needs_english_space(context) {
            self.commit.push(' ');
        }
        self.commit.push_str(&candidate.text);
        self.last_english_word = english_word;
        self.last_language = Some(candidate.language);
        self.current = CandidatePage::default();
        self.learning = self.prediction.take().map(Learning::Prediction);
        true
    }

    fn start_prediction(&mut self, engine: &Engine<'_>, language: Language, allow_learning: bool) {
        if self.staged_commit {
            self.pending_prediction = allow_learning.then_some(language);
        } else {
            self.query_prediction(engine, language, allow_learning);
        }
    }

    fn query_prediction(&mut self, engine: &Engine<'_>, language: Language, allow_learning: bool) {
        let committed = self.commit.trim_start();
        let entries = engine.predict(PredictionOrigin::query(committed, language, allow_learning));
        if entries.is_empty() {
            return;
        }
        self.prediction = Some(PredictionOrigin {
            committed: committed.to_owned(),
            language,
        });
        self.current.entries = Some(Arc::new(
            entries
                .into_iter()
                .map(|entry| Candidate {
                    score: entry.score(),
                    text: entry.text,
                    language: entry.language,
                    reading: String::new(),
                    source: CandidateSource::AfterCommitPrediction,
                    covered_keys: 0,
                    annotation: None,
                    alternate_origins: Vec::new(),
                })
                .collect(),
        ));
    }

    fn dismiss_prediction(&mut self) {
        if self.prediction.take().is_some() {
            self.current = CandidatePage::default();
        }
    }

    fn punctuate(
        &self,
        engine: &Engine<'_>,
        key: char,
        before: Option<&str>,
        candidate_language: Option<Language>,
        repeat: PunctuationRepeat,
    ) -> (
        punctuation::Punctuation,
        [Option<punctuation::Punctuation>; 2],
    ) {
        let context = punctuation::Context {
            before,
            last_language: self.last_language,
            candidate_language,
        };
        let settings = engine.settings();
        let result = punctuation::punctuate(key, context, settings, self.punctuation);
        let alternate = |inserted| {
            punctuation::alternate_punctuation(key, context, settings, self.punctuation, inserted)
        };
        let next = if repeat == PunctuationRepeat::Disabled {
            None
        } else {
            alternate(&result)
        };
        let third = if key == ',' {
            next.as_ref().and_then(alternate)
        } else {
            None
        };
        (result, [next, third])
    }

    fn punctuation_continues(
        &self,
        engine: &Engine<'_>,
        key: char,
        repeat: PunctuationRepeat,
    ) -> bool {
        !self.english_mode
            && self.languages == engine.settings().languages
            && repeat == PunctuationRepeat::Continue
            && self.punctuation_cycle.as_ref().is_some_and(|cycle| {
                cycle.key == key && cycle.mode == engine.settings().punctuation_mode
            })
    }

    fn commit_punctuation(
        &mut self,
        key: char,
        mode: PunctuationMode,
        current: punctuation::Punctuation,
        [next, third]: [Option<punctuation::Punctuation>; 2],
    ) {
        self.commit.push_str(&current.text);
        self.punctuation = current.next_state;
        self.last_english_word = false;
        self.punctuation_cycle = next.map(|next| PunctuationCycle {
            key,
            mode,
            current,
            next,
            third,
        });
    }

    fn reset_composition(&mut self) {
        self.composition.cancel();
        self.selected.clear();
        self.current = CandidatePage::default();
        self.prediction = None;
        self.forced = None;
        self.suppress_learning = false;
    }

    fn edited(&mut self, engine: &Engine<'_>, before: &str) {
        self.selected = self.composition.selected_text();
        self.forced = None;
        self.refresh_page(engine, before);
    }

    fn refresh_page(&mut self, engine: &Engine<'_>, before: &str) {
        let keys = self.composition.remaining_keys();
        if keys.is_empty() {
            self.reset_composition();
            engine.clear_composition_cache();
            return;
        }
        // A new composition also follows callers that discarded the old one
        // without an engine reference.
        if keys.len() == 1 {
            engine.clear_composition_cache();
        }
        if !engine.has_dictionaries() {
            self.forced = None;
            self.current = CandidatePage {
                entries: engine
                    .raw_input_candidate(keys)
                    .map(|entry| Arc::new(vec![entry])),
                ..CandidatePage::default()
            };
            return;
        }
        self.current = self.query_page(engine, before, self.forced, 0);
        if self.forced.is_some() && self.candidates().is_empty() {
            self.forced = None;
            self.current = self.query_page(engine, before, None, 0);
        }
    }

    fn cycle_language(&mut self, engine: &Engine<'_>, before: &str) {
        use Language::{Chinese, English, Japanese};
        if !engine.has_dictionaries() {
            return;
        }
        let order = match self.forced {
            Some(Chinese) => [Japanese, English, Chinese],
            Some(Japanese) => [English, Chinese, Japanese],
            _ => [Chinese, Japanese, English],
        };
        for language in order {
            if !self.languages.enabled(language) {
                continue;
            }
            let page = self.query_page(engine, before, Some(language), 0);
            if page.entries.is_some() {
                self.forced = Some(language);
                self.current = page;
                break;
            }
        }
    }

    fn turn_page(&mut self, engine: &Engine<'_>, before: &str, index: usize) {
        let page = self.query_page(engine, before, self.forced, index);
        if page.entries.is_some() {
            self.current = page;
        }
    }

    fn query_page(
        &self,
        engine: &Engine<'_>,
        before: &str,
        forced: Option<Language>,
        index: usize,
    ) -> CandidatePage {
        let keys = self.composition.remaining_keys();
        let ranking = RankingOptions {
            forced_language: forced,
            ..RankingOptions::default()
        };
        if index != 0
            && engine.settings().ranking.page_size == PAGE_SIZE
            && forced.is_none_or(|language| language == Language::Chinese)
            && engine.parse_pinyin(keys).is_ok_and(|lattice| {
                lattice.top_paths(1).first().is_some_and(|path| {
                    path.edges.len() >= 2
                        && path
                            .edges
                            .iter()
                            .all(|edge| edge.kind == EdgeKind::Exact && edge.auxiliary.is_none())
                })
            })
        {
            // Whole words and the candidates they displace must keep the same
            // order when the page budget grows.
            let ranked =
                engine.candidate_page_with_prefix(keys, before, ranking, &self.selected, index);
            return CandidatePage::from_entries(ranked.candidates, index);
        }

        let count = (index + 1) * PAGE_SIZE + 1;
        let mut limit = count;
        loop {
            let ranked = engine.ranked_candidates_with_prefix(
                Query {
                    keys,
                    context_before_cursor: before,
                    limit,
                },
                ranking,
                &self.selected,
            );
            let mut entries = match forced {
                Some(Language::Chinese) => ranked.lanes.zh,
                Some(Language::Japanese) => ranked.lanes.ja,
                Some(Language::English) => ranked.lanes.en,
                _ => ranked.candidates,
            };
            if let Some(language) = forced {
                let lane_len = entries.len();
                entries.retain(|candidate| candidate.language == language);
                // The English lane can contain original words in other languages.
                if lane_len == limit && entries.len() < count {
                    limit += lane_len - entries.len();
                    continue;
                }
            }
            return CandidatePage::from_entries(entries, index);
        }
    }
}

impl CandidatePage {
    fn from_entries(entries: Vec<Candidate>, index: usize) -> Self {
        let range = page_range(&entries, index, PAGE_SIZE);
        let has_next = range.end < entries.len();
        Self {
            entries: (!range.is_empty()).then(|| {
                Arc::new(
                    entries
                        .into_iter()
                        .skip(range.start)
                        .take(range.len())
                        .collect(),
                )
            }),
            page: Page {
                index,
                has_previous: index != 0,
                has_next,
            },
        }
    }
}

fn prediction_index(key: char) -> Option<usize> {
    ('1'..='9')
        .contains(&key)
        .then(|| key as usize - '1' as usize)
}

fn is_address(keys: &str) -> bool {
    keys.contains(['.', ':', '@']) && punctuation::is_verbatim_composition(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_core::{
        Settings,
        dictionary::{Dictionary, DictionarySet, Kind, format::encode},
        pinyin::SyllableId,
    };

    mod paging;

    #[test]
    fn composition_full_counts_the_original_keys_until_the_buffer_shrinks() {
        let mut engine = Engine::new(Settings::default());
        let mut session = Session::default();
        let context = Context::default();
        for i in 0..MAX_KEYS {
            let view = session.key(
                &mut engine,
                Key::Character('a'),
                Modifiers::default(),
                context,
            );
            assert_eq!(view.composition_full, i + 1 == MAX_KEYS);
        }
        let blocked = session.key(
            &mut engine,
            Key::Character('b'),
            Modifiers::default(),
            context,
        );
        assert!(blocked.handled && blocked.composition_full && blocked.commit.is_empty());
        assert_eq!(blocked.remaining, "a".repeat(MAX_KEYS));
        let partial = engine.raw_input_candidate("a").unwrap();
        session.choose(&engine, Some(partial), None, context);
        let view = session.view(&engine, false);
        assert!(view.composition_full);
        assert_eq!((view.selected, view.remaining.len()), ("a", MAX_KEYS - 1));
        let undo = session.key(&mut engine, Key::Backspace, Modifiers::default(), context);
        assert!(undo.composition_full && undo.selected.is_empty());
        let erased = session.key(&mut engine, Key::Backspace, Modifiers::default(), context);
        assert!(!erased.composition_full);
        session.key(
            &mut engine,
            Key::Character('b'),
            Modifiers::default(),
            context,
        );
        let committed = session.select(&mut engine, 0, context).unwrap();
        assert!(!committed.composition_full && committed.commit.ends_with('b'));
        for _ in 0..MAX_KEYS {
            session.key(
                &mut engine,
                Key::Character('a'),
                Modifiers::default(),
                context,
            );
        }
        let cancelled = session.key(&mut engine, Key::Escape, Modifiers::default(), context);
        assert!(!cancelled.composition_full && cancelled.remaining.is_empty());
    }

    #[test]
    fn memory_status_change_is_delivered_once_to_each_session() {
        let mut engine = Engine::new(Settings::default());
        let mut first = Session::default();
        let second = Session::default();
        assert!(!first.view(&engine, false).memory_status_changed);
        engine.set_incognito(true);
        assert!(
            first
                .key(
                    &mut engine,
                    Key::Character('a'),
                    Modifiers::default(),
                    Context::default()
                )
                .memory_status_changed
        );
        assert!(
            !first
                .key(
                    &mut engine,
                    Key::Backspace,
                    Modifiers::default(),
                    Context::default()
                )
                .memory_status_changed
        );
        assert!(!first.clear(&engine).memory_status_changed);
        assert!(second.view(&engine, false).memory_status_changed);
        engine.set_incognito(true);
        assert!(!second.view(&engine, false).memory_status_changed);
        engine.set_incognito(false);
        assert!(first.refresh(&engine, None).memory_status_changed);
        assert!(!first.view(&engine, false).memory_status_changed);
    }

    #[test]
    fn space_commits_chinese_pinyin_after_an_english_word() {
        let reading = ["zhong", "guo"]
            .map(|syllable| {
                SyllableId::from_spelling(syllable)
                    .unwrap()
                    .raw()
                    .to_le_bytes()
            })
            .concat();
        let mut zh_pool = Vec::new();
        let mut en_pool = Vec::new();
        let pool_insert = |pool: &mut Vec<u8>, bytes: &[u8]| {
            let offset = pool.len() as u32;
            pool.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
            pool.extend_from_slice(bytes);
            offset
        };
        let reading_offset = pool_insert(&mut zh_pool, &reading);
        let word_offset = pool_insert(&mut zh_pool, "中国".as_bytes());
        let chinese_key = [reading_offset, 0].map(u32::to_le_bytes).concat();
        let chinese_row = [0, 0.003_f32.to_bits()].map(u32::to_le_bytes).concat();
        let chinese = encode(
            Kind::Chinese,
            0,
            [
                b"{}",
                &zh_pool,
                &chinese_key,
                &chinese_row,
                &[],
                &[],
                &word_offset.to_le_bytes(),
            ],
        )
        .unwrap();
        let english_keys = ["computer", "zhongguo"]
            .into_iter()
            .zip([10_000_u32, 1])
            .flat_map(|(text, frequency)| {
                [pool_insert(&mut en_pool, text.as_bytes()), frequency].map(u32::to_le_bytes)
            })
            .flatten()
            .collect::<Vec<_>>();
        let english = encode(
            Kind::English,
            0,
            [b"{}", &en_pool, &english_keys, &[], &[], &[], &[]],
        )
        .unwrap();
        let dictionaries = DictionarySet::new(
            [&chinese, &english].map(|bytes| Dictionary::from_bytes(bytes).unwrap()),
        )
        .unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(dictionaries);
        let mut session = Session::default();
        let mut text = String::new();
        for ch in "computer  zhongguo ".chars() {
            let view = session.key(
                &mut engine,
                Key::Character(ch),
                Modifiers::default(),
                Context {
                    before: Some(&text),
                    allow_learning: true,
                },
            );
            if view.handled {
                text.push_str(view.commit);
            } else {
                assert_eq!(ch, ' ');
                text.push(ch);
            }
        }
        assert_eq!(text, "computer 中国");
    }

    #[test]
    fn punctuation_repeat_replaces_the_suffix_and_preserves_the_quote_role() {
        let engine = &mut Engine::new(Settings::default());
        let mut session = Session::default();
        let mut press = |key, repeat, before| {
            let view = session.key_with_punctuation(
                engine,
                Key::Character(key),
                Modifiers::default(),
                Context {
                    before,
                    allow_learning: false,
                },
                repeat,
            );
            (
                view.commit.to_owned(),
                view.delete_before,
                view.punctuation_suffix.is_some(),
            )
        };
        use PunctuationRepeat::{Continue, Disabled, Track};
        assert_eq!(press('"', Track, Some("你好")), ("“".into(), 0, true));
        assert_eq!(press('"', Continue, None), ("\"".into(), 1, true));
        assert_eq!(press('"', Continue, None), ("“".into(), 1, true));
        assert_eq!(press('"', Track, None), ("”".into(), 0, true));
        assert_eq!(press('^', Track, Some("你好")), ("……".into(), 0, true));
        assert_eq!(press('^', Continue, None), ("^".into(), 2, true));
        assert_eq!(press('^', Continue, None), ("……".into(), 1, true));
        assert_eq!(press('\\', Track, Some("你好")), ("、".into(), 0, true));
        assert_eq!(press('\\', Continue, None), ("\\".into(), 1, true));
        assert_eq!(press('\\', Continue, None), ("、".into(), 1, true));
        assert_eq!(press('\\', Continue, None), ("\\".into(), 1, true));
        assert_eq!(press('.', Track, Some("价格是3")), ("。".into(), 0, true));
        assert_eq!(press('.', Continue, None), (".".into(), 1, true));
        assert_eq!(
            press(',', Disabled, Some("like,")),
            (String::new(), 0, false)
        );
    }

    #[test]
    fn comma_repeat_uses_the_initial_context_for_the_whole_cycle() {
        use PunctuationMode::{AlwaysFullwidth, FollowLanguage};
        use PunctuationRepeat::{Continue, Track};
        let engine = &mut Engine::new(Settings::default());
        let fullwidth = ["，", "、", ",", "，"];
        for (mode, before, last_language, expected) in [
            (FollowLanguage, "死", None, fullwidth),
            (FollowLanguage, "死", Some(Language::Japanese), fullwidth),
            (FollowLanguage, "これは死", None, fullwidth),
            (FollowLanguage, "これは", None, fullwidth),
            (FollowLanguage, "です", None, fullwidth),
            (FollowLanguage, "hello", None, [",", "，", "、", ","]),
            (AlwaysFullwidth, "hello", None, fullwidth),
        ] {
            engine.set_punctuation_mode(mode);
            let mut session = Session {
                last_language,
                ..Session::default()
            };
            for (press, expected) in expected.into_iter().enumerate() {
                let repeat = if press == 0 { Track } else { Continue };
                let context = Context {
                    before: (press == 0).then_some(before),
                    ..Context::default()
                };
                assert!(session.needs_idle_punctuation_edit(engine, ',', context.before, repeat));
                let view = session.key_with_punctuation(
                    engine,
                    Key::Character(','),
                    Modifiers::default(),
                    context,
                    repeat,
                );
                assert!(view.handled);
                assert_eq!(view.commit, expected, "{before:?} press {press}");
                assert_eq!(view.delete_before, usize::from(press != 0));
                assert_eq!(view.punctuation_suffix, Some(expected));
            }
        }
    }

    #[test]
    fn comma_repeat_replaces_only_the_suffix_of_a_japanese_candidate_commit() {
        use PunctuationRepeat::{Continue, Track};
        let engine = &mut Engine::new(Settings::default());
        let mut session = Session::default();
        session.key(
            engine,
            Key::Character('a'),
            Modifiers::default(),
            Context::default(),
        );
        let mut candidate = engine.raw_input_candidate("a").unwrap();
        candidate.language = Language::Japanese;
        candidate.text = "です".into();
        session.current.entries = Some(Arc::new(vec![candidate]));

        for (expected, suffix, delete_before, repeat) in [
            ("です，", "，", 0, Track),
            ("、", "、", 1, Continue),
            (",", ",", 1, Continue),
            ("，", "，", 1, Continue),
        ] {
            let view = session.key_with_punctuation(
                engine,
                Key::Character(','),
                Modifiers::default(),
                Context::default(),
                repeat,
            );
            assert!(view.handled && view.remaining.is_empty());
            assert_eq!(view.commit, expected);
            assert_eq!(view.delete_before, delete_before);
            assert_eq!(view.punctuation_suffix, Some(suffix));
        }
    }

    #[test]
    fn always_halfwidth_commas_do_not_start_a_cycle() {
        use PunctuationRepeat::{Continue, Track};
        for before in ["3", "です"] {
            let engine = &mut Engine::new(Settings {
                punctuation_mode: PunctuationMode::AlwaysHalfwidth,
                ..Settings::default()
            });
            let mut session = Session::default();
            let context = Context {
                before: Some(before),
                ..Context::default()
            };
            for repeat in [Track, Continue, Continue, Continue] {
                assert!(!session.needs_idle_punctuation_edit(engine, ',', context.before, repeat));
                let view = session.key_with_punctuation(
                    engine,
                    Key::Character(','),
                    Modifiers::default(),
                    context,
                    repeat,
                );
                assert!(!view.handled);
                assert!(view.commit.is_empty());
                assert_eq!(view.delete_before, 0);
                assert_eq!(view.punctuation_suffix, None);
            }
        }
    }

    #[test]
    fn english_mode_commits_all_original_keys_and_survives_session_clear() {
        let mut engine = Engine::new(Settings {
            punctuation_mode: PunctuationMode::AlwaysFullwidth,
            ..Settings::default()
        });
        let mut session = Session::default();
        for key in "XiaoHe".chars() {
            session.key(
                &mut engine,
                Key::Character(key),
                Modifiers::default(),
                Context::default(),
            );
        }
        let mut candidate = engine.raw_input_candidate("Xiao").unwrap();
        candidate.text = "小".into();
        session.current.entries = Some(Arc::new(vec![candidate]));
        let partial = session.select(&mut engine, 0, Context::default()).unwrap();
        assert_eq!((partial.selected, partial.remaining), ("小", "He"));
        let english = session.set_english_mode(&engine, true);
        assert_eq!(english.commit, "XiaoHe");
        assert!(english.remaining.is_empty() && english.candidates.is_empty());
        session.clear(&engine);
        assert!(session.english_mode());
        for key in [Key::Character('a'), Key::Character(','), Key::Enter] {
            let view = session.key_with_punctuation(
                &mut engine,
                key,
                Modifiers::default(),
                Context::default(),
                PunctuationRepeat::Track,
            );
            assert!(!view.handled && view.commit.is_empty() && view.remaining.is_empty());
        }
        session.set_english_mode(&engine, false);
        assert!(
            session
                .key(
                    &mut engine,
                    Key::Character('a'),
                    Modifiers::default(),
                    Context::default(),
                )
                .handled
        );
    }

    #[test]
    fn shortcuts_pass_through_and_control_period_toggles_without_disturbing_composition() {
        let mut engine = Engine::new(Settings::default());
        let mut session = Session::default();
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
            let view = session.key(
                &mut engine,
                Key::Character('a'),
                modifiers,
                Context::default(),
            );
            assert!(!view.handled && view.remaining.is_empty());
        }
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        assert_eq!(
            session
                .key(&mut engine, Key::Character('A'), shift, Context::default())
                .remaining,
            "A"
        );
        for key in [
            Key::Tab,
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::PageUp,
            Key::PageDown,
        ] {
            let view = session.key(&mut engine, key, shift, Context::default());
            assert!(!view.handled);
            assert_eq!(view.remaining, "A");
        }
        let control = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        let period = Key::Character('.');
        let view = session.key(&mut engine, period, control, Context::default());
        assert!(view.handled && view.commit.is_empty());
        assert_eq!(view.remaining, "A");
        assert_eq!(view.punctuation_mode, PunctuationMode::AlwaysFullwidth);
        let repeat = Modifiers {
            repeat: true,
            ..control
        };
        assert_eq!(
            session
                .key(&mut engine, period, repeat, Context::default())
                .punctuation_mode,
            PunctuationMode::AlwaysFullwidth
        );
        session.key(
            &mut engine,
            Key::Escape,
            Modifiers::default(),
            Context::default(),
        );
        assert_eq!(
            session
                .key(
                    &mut engine,
                    period,
                    Modifiers::default(),
                    Context {
                        before: Some("hello"),
                        ..Context::default()
                    },
                )
                .commit,
            "。"
        );
        assert_eq!(
            session
                .key(&mut engine, period, control, Context::default())
                .punctuation_mode,
            PunctuationMode::FollowLanguage
        );
        assert_eq!(
            session
                .key(
                    &mut engine,
                    period,
                    Modifiers::default(),
                    Context::default()
                )
                .commit,
            "。"
        );
    }

    #[test]
    fn punctuation_after_a_partial_first_candidate_preserves_the_unconverted_keys() {
        let mut engine = Engine::new(Settings::default());
        let mut session = Session::default();
        for c in "xiaohe".chars() {
            session.composition.push(c);
        }
        let mut prefix = engine.raw_input_candidate("xiao").unwrap();
        prefix.text = "小".into();
        prefix.language = Language::Chinese;
        prefix.source = CandidateSource::Dictionary;
        session.current.entries = Some(Arc::new(vec![prefix]));
        let result = session.key(
            &mut engine,
            Key::Character(','),
            Modifiers::default(),
            Context::default(),
        );
        assert_eq!(result.commit, "小he，");
        assert!(result.selected.is_empty() && result.remaining.is_empty());
    }
}
