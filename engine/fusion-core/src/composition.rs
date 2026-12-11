//! Conversion state for shells that display a selected prefix and pending keys.

use std::sync::Arc;

use crate::{
    Candidate, CandidateSource, Engine, InputMode, Language, SelectionFeedback,
    dictionary::{Dictionary, Kind},
    ranking::{CommittedWord, Learning, PinyinEvidence},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(try_from = "CompositionState")]
pub struct Composition(CompositionState);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct CompositionState {
    keys: String,
    steps: Vec<Step>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Step {
    candidate: Candidate,
    end: usize,
    keys_at_selection: usize,
}

#[derive(Debug)]
pub enum Selection {
    Continue,
    Commit(Commit),
}

#[derive(Clone, Debug)]
pub struct Commit(CompositionState);

/// Tracks the last two accepted Chinese commits in one input field.
#[derive(Clone, Default)]
pub struct CommitHistory {
    recent: [Option<Arc<CommittedWord>>; 2],
    mode: InputMode,
}

impl CommitHistory {
    pub fn is_empty(&self) -> bool {
        self.recent[0].is_none()
    }

    pub fn clear(&mut self) {
        self.recent = [None, None];
    }

    pub fn matches(&self, mode: &InputMode, before: Option<&str>) -> bool {
        self.mode == *mode
            && before.is_none_or(|before| {
                self.recent
                    .iter()
                    .flatten()
                    .try_fold(before, |text, part| text.strip_suffix(&part.text))
                    .is_some()
            })
    }

    fn record(
        &mut self,
        mode: &InputMode,
        word: Option<CommittedWord>,
        dictionary: Option<Dictionary<'_>>,
        learning: &mut Learning,
    ) {
        if self.mode != *mode {
            self.clear();
            self.mode.clone_from(mode);
        }
        let Some(word) = word else {
            self.clear();
            return;
        };
        if let [Some(previous), older] = &self.recent {
            learning.consecutive_word(mode, &[previous, &word], dictionary);
            if let Some(older) = older {
                learning.consecutive_word(mode, &[older, previous, &word], dictionary);
            }
        }
        self.recent[1] = self.recent[0].take();
        self.recent[0] = Some(Arc::new(word));
    }
}

fn can_create_word(candidate: &Candidate) -> bool {
    candidate.language == Language::Chinese
        && !matches!(
            candidate.source,
            CandidateSource::RawInput | CandidateSource::AfterCommitPrediction
        )
}

impl TryFrom<CompositionState> for Composition {
    type Error = &'static str;

    fn try_from(state: CompositionState) -> Result<Self, Self::Error> {
        let mut end = 0;
        let mut keys_at_selection = 0;
        for step in &state.steps {
            if step.end <= end
                || step.end - end != step.candidate.covered_keys
                || step.end >= step.keys_at_selection
                || step.keys_at_selection < keys_at_selection
                || !state.keys.is_char_boundary(step.keys_at_selection)
                || !state.keys.is_char_boundary(step.end)
                || step.candidate.text.is_empty()
            {
                return Err("invalid composition step");
            }
            end = step.end;
            keys_at_selection = step.keys_at_selection;
        }
        Ok(Self(state))
    }
}

impl Composition {
    pub fn keys(&self) -> &str {
        &self.0.keys
    }

    pub fn remaining_keys(&self) -> &str {
        &self.0.keys[self.consumed()..]
    }

    pub fn selected_text(&self) -> String {
        self.0
            .steps
            .iter()
            .map(|step| step.candidate.text.as_str())
            .collect()
    }

    pub fn push(&mut self, key: char) {
        self.0.keys.push(key);
    }

    fn consumed(&self) -> usize {
        self.0.steps.last().map_or(0, |step| step.end)
    }

    /// Select a candidate returned for the current remaining keys.
    /// Invalid coverage leaves the composition intact.
    pub fn select(&mut self, candidate: Candidate) -> Option<Selection> {
        let remaining = self.remaining_keys();
        if candidate.covered_keys == 0
            || !remaining.is_char_boundary(candidate.covered_keys)
            || candidate.text.is_empty()
        {
            return None;
        }
        let end = self.consumed() + candidate.covered_keys;
        let keys_at_selection = self.0.keys.len();
        self.0.steps.push(Step {
            candidate,
            end,
            keys_at_selection,
        });
        Some(if end == keys_at_selection {
            Selection::Commit(Commit(std::mem::take(&mut self.0)))
        } else {
            Selection::Continue
        })
    }

    /// Undo the latest selection at its original key boundary. Keys typed
    /// since that selection are deleted one at a time first.
    pub fn backspace(&mut self) {
        if self
            .0
            .steps
            .last()
            .is_some_and(|step| self.0.keys.len() == step.keys_at_selection)
        {
            self.0.steps.pop();
        } else {
            self.0.keys.pop();
        }
    }

    pub fn enter(&mut self) -> String {
        let mut text = self.selected_text();
        text.push_str(self.remaining_keys());
        self.cancel();
        text
    }

    /// Commit the original keystrokes, including any converted prefix.
    pub fn take_keys(&mut self) -> String {
        self.0.steps.clear();
        std::mem::take(&mut self.0.keys)
    }

    pub fn cancel(&mut self) {
        self.0.keys.clear();
        self.0.steps.clear();
    }
}

impl Commit {
    pub fn text(&self) -> String {
        self.0
            .steps
            .iter()
            .map(|step| step.candidate.text.as_str())
            .collect()
    }
}

impl Engine<'_> {
    /// Record an accepted selection and any resulting automatic words together.
    pub fn record_session_selection(
        &mut self,
        keys: &str,
        candidate: &Candidate,
        history: &mut CommitHistory,
    ) {
        let mode = &self.settings.input_mode;
        let mut learning = Learning::new();
        learning.selection(
            mode,
            SelectionFeedback {
                keys,
                candidate,
                allow_learning: true,
            },
            None,
        );
        self.record_commit_history(history, &mut learning, || {
            if can_create_word(candidate) && candidate.covered_keys == keys.len() {
                CommittedWord::new(keys, candidate.text.clone(), candidate.reading.clone())
            } else {
                None
            }
        });
        let _ = self.memory.learn(learning);
    }

    /// Call after successful insertion. A cancelled or private composition
    /// does not update the session's selection or user-word history.
    pub fn record_composition(&mut self, commit: &Commit, allow_learning: bool) {
        if allow_learning {
            self.record_session_composition(commit, None);
        }
    }

    /// Record an accepted composition and optionally extend its commit history.
    pub fn record_session_composition(
        &mut self,
        commit: &Commit,
        history: Option<&mut CommitHistory>,
    ) {
        let mode = &self.settings.input_mode;
        let mut learning = Learning::new();
        let steps = &commit.0.steps;
        let reading = || {
            steps
                .iter()
                .map(|step| step.candidate.reading.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        if steps.len() > 1
            && steps.iter().all(|step| {
                step.candidate.language == Language::Chinese
                    && step.candidate.source != CandidateSource::Autocorrect
            })
        {
            // These picks disambiguate one composition. Record its exact result
            // without replacing preferences for its homophones typed in isolation.
            learning.word(mode, &commit.0.keys, commit.text(), reading());
            let mut start = 0;
            for step in steps {
                let keys = &commit.0.keys[start..step.keys_at_selection];
                if step.end < step.keys_at_selection
                    && step.candidate.source == CandidateSource::Dictionary
                    && step.candidate.text.chars().count() == 1
                    && let Ok(lattice) = self.parse_pinyin(keys)
                    && !PinyinEvidence::from_lattice(Some(&lattice), mode).complete
                    && let Some((_, tail)) = lattice.with_next_initial(true)
                    && tail == step.end - start
                {
                    // Remember a confirmed opening-character pick for the keys
                    // present when it was selected, after the whole edit commits.
                    learning.selection(
                        mode,
                        SelectionFeedback {
                            keys,
                            candidate: &step.candidate,
                            allow_learning: true,
                        },
                        None,
                    );
                }
                start = step.end;
            }
        } else {
            let mut start = 0;
            for step in steps {
                learning.selection(
                    mode,
                    SelectionFeedback {
                        keys: &commit.0.keys[start..step.end],
                        candidate: &step.candidate,
                        allow_learning: true,
                    },
                    None,
                );
                start = step.end;
            }
        }
        if let Some(history) = history {
            self.record_commit_history(history, &mut learning, || {
                if steps.iter().all(|step| can_create_word(&step.candidate)) {
                    CommittedWord::new(&commit.0.keys, commit.text(), reading())
                } else {
                    None
                }
            });
        }
        let _ = self.memory.learn(learning);
    }

    fn record_commit_history(
        &self,
        history: &mut CommitHistory,
        learning: &mut Learning,
        word: impl FnOnce() -> Option<CommittedWord>,
    ) {
        if self.incognito() {
            history.clear();
        } else {
            history.record(
                &self.settings.input_mode,
                word(),
                self.dictionaries.get(Kind::Chinese),
                learning,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CandidateSource, InputMode, Query, Settings, candidates::candidate, ranking::RankingOptions,
    };

    fn typed(keys: &str) -> Composition {
        let mut state = Composition::default();
        for key in keys.chars() {
            state.push(key);
        }
        state
    }

    fn word(text: &str, language: Language, keys: &str) -> Candidate {
        candidate(
            text,
            language,
            keys,
            CandidateSource::Dictionary,
            0.0,
            keys.len(),
        )
    }

    #[test]
    fn backspace_erases_new_keys_then_restores_each_selected_prefix() {
        let mut state = typed("xnheka");
        assert!(matches!(
            state.select(word("小", Language::Chinese, "xn")),
            Some(Selection::Continue)
        ));
        assert!(matches!(
            state.select(word("和", Language::Chinese, "he")),
            Some(Selection::Continue)
        ));
        assert_eq!(state.selected_text(), "小和");
        state.push('n');
        state.backspace();
        assert_eq!(state.remaining_keys(), "ka");
        state.backspace();
        assert_eq!(state.selected_text(), "小");
        assert_eq!(state.remaining_keys(), "heka");
        state.backspace();
        assert_eq!(state.selected_text(), "");
        assert_eq!(state.remaining_keys(), "xnheka");
    }

    #[test]
    fn selection_can_switch_languages_and_enter_preserves_the_rest() {
        let mut state = typed("kanice");
        assert!(matches!(
            state.select(word("か", Language::Japanese, "ka")),
            Some(Selection::Continue)
        ));
        let Some(Selection::Commit(commit)) = state.select(word("nice", Language::English, "nice"))
        else {
            panic!("expected a complete composition")
        };
        assert_eq!(commit.text(), "かnice");
        assert!(state.keys().is_empty());

        let mut state = typed("xnhe");
        state.select(word("小", Language::Chinese, "xn")).unwrap();
        assert_eq!(state.enter(), "小he");
        assert!(state.keys().is_empty());
        let mut state = typed("xnhe");
        state.select(word("小", Language::Chinese, "xn")).unwrap();
        state.cancel();
        assert_eq!(state.enter(), "");
    }

    #[test]
    fn coverage_uses_utf8_boundaries_and_full_language_results_consume_the_query() {
        let mut state = typed("éhe");
        assert!(state.select(word("e", Language::English, "e")).is_none());
        assert!(
            state
                .select(word("e", Language::English, "longer"))
                .is_none()
        );
        assert_eq!(state.remaining_keys(), "éhe");
        state.select(word("é", Language::English, "é")).unwrap();
        assert_eq!(state.remaining_keys(), "he");

        let engine = Engine::new(Settings::default());
        let result = engine.ranked_candidates(
            Query {
                keys: "Ka",
                context_before_cursor: "",
                limit: 9,
            },
            RankingOptions::default(),
        );
        for lane in [&result.lanes.en, &result.lanes.ja] {
            assert!(!lane.is_empty());
            assert!(lane.iter().all(|candidate| candidate.covered_keys == 2));
        }
        assert_eq!(engine.raw_input_candidate("é").unwrap().covered_keys, 2);
    }

    #[test]
    fn learned_chinese_word_is_session_local_and_private_commits_are_ignored() {
        let mut engine = Engine::new(Settings {
            input_mode: InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            ..Settings::default()
        });
        let query = Query {
            keys: "xnhe",
            context_before_cursor: "",
            limit: 9,
        };
        let mut state = typed(query.keys);
        state.select(word("小", Language::Chinese, "xn")).unwrap();
        let Some(Selection::Commit(commit)) = state.select(word("和", Language::Chinese, "he"))
        else {
            panic!("expected a complete composition")
        };

        engine.record_composition(&commit, false);
        assert!(
            !engine
                .candidates(query)
                .iter()
                .any(|word| word.text == "小和")
        );
        engine.record_composition(&commit, true);
        let entries = engine.ranking_memory().learning_entries();
        assert_eq!(entries.len(), 1);
        assert!(matches!(
            entries[0].kind,
            crate::ranking::LearningKind::Word
        ));
        assert_eq!(entries[0].keys, "xnhe");
        assert!(
            engine
                .candidates(query)
                .iter()
                .take(3)
                .any(|word| word.text == "小和"
                    && word.covered_keys == 4
                    && word.source == CandidateSource::UserDictionary)
        );
        engine.update_settings(Settings::default());
        assert!(
            !engine
                .candidates(query)
                .iter()
                .any(|word| word.text == "小和")
        );
        let fresh = Engine::new(Settings {
            input_mode: InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            ..Settings::default()
        });
        assert!(
            !fresh
                .candidates(query)
                .iter()
                .any(|word| word.text == "小和")
        );
    }
}
