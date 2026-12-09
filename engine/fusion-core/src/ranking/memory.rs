use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::{Arc, RwLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use super::{index, is_han, lane_for};
use crate::{
    Candidate, CandidateSource, ChineseScript, InputMode, Language, SelectionFeedback, Settings,
    candidates::candidate, dictionary::Dictionary, pinyin::SyllableId,
};

mod status;
mod store;
mod sync;
mod sync_model;
#[cfg(test)]
mod tests;
mod tsv;

pub use status::{
    MemoryErrorCode, MemoryExportReport, MemoryFailure, MemoryImportReport, MemoryIssue,
    MemoryStatus,
};
#[cfg(test)]
pub(crate) use store::CHECK_INTERVAL;
pub use sync::{SyncErrorCode, SyncStatus};
use sync_model::{History, Id, Tombstones};

const KEY_CAPACITY: usize = 1024;
const APP_CAPACITY: usize = 128;
const USER_WORD_CAPACITY: usize = 512;
const TRANSIENT_WORD_CAPACITY: usize = 256;
const MAX_ROW_BYTES: usize = 2048;
const RETRY_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Default)]
pub struct RankingMemory(Arc<RwLock<Memory>>);

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LearningKind {
    Selection,
    Word,
    PendingWord,
}

#[derive(Debug, Serialize)]
pub struct LearningEntry {
    pub kind: LearningKind,
    pub scheme: String,
    pub keys: String,
    pub text: String,
    pub reading: String,
    pub count: f32,
    pub last_used_unix: f64,
}

#[derive(Default)]
struct Memory {
    selections: Selections,
    store: Option<store::Store>,
    attaching: bool,
    incognito: bool,
    pending: Vec<Batch>,
    fallback: Option<Selections>,
    failure: Option<MemoryFailure>,
    retry: Option<(Instant, Retry)>,
    revision: u64,
    content_revision: u64,
    sync: Option<Box<sync::Link>>,
}

#[derive(Clone, Copy)]
enum Retry {
    Read,
    Write,
}

struct Batch {
    at: f64,
    rows: Vec<Row>,
}

impl Batch {
    fn apply(&self, selections: &mut Selections, bounded: bool) {
        for row in &self.rows {
            selections.insert(row.clone(), true, bounded, self.at);
        }
    }
}

#[derive(Clone, Default, PartialEq)]
struct Selections {
    keys: HashMap<String, Vec<Entry<RememberedSelection>>>,
    key_count: usize,
    apps: HashMap<String, Entry<Language>>,
    user_words: Vec<UserWord>,
    deletions: Option<Box<Tombstones>>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Entry<T> {
    value: T,
    count: f32,
    modified: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    history: Option<Box<History>>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct UserWord {
    scheme: String,
    keys: String,
    text: String,
    reading: String,
    count: f32,
    last_used: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    history: Option<Box<History>>,
}

pub(crate) struct CommittedWord {
    keys: String,
    pub(crate) text: String,
    reading: String,
    chars: usize,
}

impl CommittedWord {
    pub(crate) fn new(keys: &str, text: String, reading: String) -> Option<Self> {
        let chars = text.chars().count();
        (!keys.is_empty()
            && !reading.is_empty()
            && (1..=8).contains(&chars)
            && text.chars().all(is_han))
        .then(|| Self {
            keys: keys.into(),
            text,
            reading,
            chars,
        })
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct RememberedSelection {
    scheme: String,
    pub(super) primary: Language,
    pub(super) choices: Box<[Option<Candidate>; 3]>,
}

impl RememberedSelection {
    fn text(&self) -> Option<&str> {
        self.choices[index(self.primary)]
            .as_ref()
            .map(|candidate| candidate.text.as_str())
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Row {
    Selection(String, Entry<RememberedSelection>),
    App(String, Entry<Language>),
    Word(UserWord),
}

enum Inserted {
    Added,
    Merged,
    Skipped,
}

pub(crate) struct Learning {
    rows: Vec<Row>,
}

fn unix_seconds() -> f64 {
    if let Some(now) = LEARNING_TIME.get() {
        return now;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

thread_local! {
    static LEARNING_TIME: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// Use a host-supplied Unix timestamp in seconds for synchronous learning and ranking.
pub fn with_learning_time<T>(now: f64, query: impl FnOnce() -> T) -> T {
    struct Reset(Option<f64>);
    impl Drop for Reset {
        fn drop(&mut self) {
            LEARNING_TIME.set(self.0);
        }
    }

    let _reset = Reset(LEARNING_TIME.replace(Some(now)));
    query()
}

#[cfg(test)]
pub(crate) fn at_same_learning_time<T>(query: impl FnOnce() -> T) -> T {
    with_learning_time(unix_seconds(), query)
}

fn weight(count: f32, last_used: f64, now: f64) -> f32 {
    count * 0.5_f32.powf(((now - last_used).max(0.0) / 1800.0) as f32)
}

fn increment(count: f32, last_used: f64, now: f64) -> f32 {
    (weight(count, last_used, now) + 1.0).min(32.0)
}

fn scheme_id(mode: &InputMode) -> &str {
    match mode {
        InputMode::FullPinyin => "quanpin",
        InputMode::Shuangpin { scheme_id } => scheme_id,
    }
}

impl UserWord {
    fn weight(&self, now: f64) -> f32 {
        weight(self.count, self.last_used, now)
    }

    fn same_word(&self, other: &Self) -> bool {
        self.scheme == other.scheme && self.keys == other.keys && self.text == other.text
    }
}

impl Learning {
    pub(crate) fn new() -> Self {
        Self { rows: Vec::new() }
    }

    pub(crate) fn word(&mut self, mode: &InputMode, keys: &str, text: String, reading: String) {
        self.rows.push(Row::Word(UserWord {
            scheme: scheme_id(mode).into(),
            keys: keys.into(),
            text,
            reading,
            count: 1.0,
            last_used: unix_seconds(),
            pending: false,
            history: None,
        }));
    }

    pub(crate) fn consecutive_word(
        &mut self,
        mode: &InputMode,
        parts: &[&CommittedWord],
        dictionary: Option<Dictionary<'_>>,
    ) {
        let chars: usize = parts.iter().map(|part| part.chars).sum();
        if !(3..=8).contains(&chars) || parts.iter().all(|part| part.chars == 1) {
            return;
        }
        let text: String = parts.iter().map(|part| part.text.as_str()).collect();
        let reading = parts
            .iter()
            .map(|part| part.reading.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if let Some(dictionary) = dictionary
            && let Ok(Some(id)) = dictionary.zh_word_id(&text)
            && let Some(syllables) = reading
                .split_whitespace()
                .map(SyllableId::from_spelling)
                .collect::<Option<Vec<_>>>()
            && let Ok(mut matches) = dictionary.zh_exact(&syllables)
            && matches.any(|entry| entry.is_ok_and(|word| word.id == id))
        {
            return;
        }
        self.rows.push(Row::Word(UserWord {
            scheme: scheme_id(mode).into(),
            keys: parts.iter().map(|part| part.keys.as_str()).collect(),
            text,
            reading,
            count: 1.0,
            last_used: unix_seconds(),
            pending: true,
            history: None,
        }));
    }

    pub(crate) fn selection(
        &mut self,
        mode: &InputMode,
        feedback: SelectionFeedback<'_>,
        app_id: Option<&str>,
    ) {
        if !feedback.allow_learning || feedback.keys.is_empty() {
            return;
        }
        let candidate = feedback.candidate;
        if candidate.source == CandidateSource::UserDictionary {
            if feedback.keys.len() == candidate.covered_keys {
                self.word(
                    mode,
                    feedback.keys,
                    candidate.text.clone(),
                    candidate.reading.clone(),
                );
            }
            return;
        }
        if matches!(
            candidate.source,
            CandidateSource::LongWordPrediction
                | CandidateSource::RareMixedReading
                | CandidateSource::Autocorrect
        ) || candidate.language == Language::Other
            && candidate.source != CandidateSource::Loanword
        {
            return;
        }
        // Non-English loanword originals are displayed in the English lane.
        let primary = lane_for(candidate.language);
        let mut selection = RememberedSelection {
            scheme: scheme_id(mode).into(),
            primary,
            choices: Box::new([None, None, None]),
        };
        for origin in candidate.origins() {
            selection.choices[index(origin.language)].get_or_insert_with(|| Candidate {
                text: candidate.text.clone(),
                language: origin.language,
                reading: origin.reading,
                source: origin.source,
                annotation: origin.annotation,
                score: candidate.score,
                covered_keys: candidate.covered_keys,
                alternate_origins: Vec::new(),
            });
        }
        let now = unix_seconds();
        self.rows.push(Row::Selection(
            feedback.keys.into(),
            Entry {
                value: selection,
                count: 1.0,
                modified: now,
                history: None,
            },
        ));
        if let Some(id) = app_id {
            self.rows.push(Row::App(
                id.into(),
                Entry {
                    value: primary,
                    count: 1.0,
                    modified: now,
                    history: None,
                },
            ));
        }
    }
}

impl Row {
    fn timestamp(&self) -> f64 {
        match self {
            Self::Selection(_, entry) => entry.modified,
            Self::App(_, entry) => entry.modified,
            Self::Word(word) => word.last_used,
        }
    }

    fn valid(&self) -> bool {
        let (count, valid_fields) = match self {
            Self::Selection(keys, entry) => (
                entry.count,
                !keys.is_empty()
                    && !entry.value.scheme.is_empty()
                    && entry.value.primary != Language::Other
                    && entry.value.choices[index(entry.value.primary)].is_some()
                    && entry
                        .value
                        .choices
                        .iter()
                        .enumerate()
                        .all(|(lane, candidate)| {
                            candidate.as_ref().is_none_or(|candidate| {
                                index(candidate.language) == lane
                                    && !candidate.text.is_empty()
                                    && Some(candidate.text.as_str()) == entry.value.text()
                                    && candidate.covered_keys > 0
                                    && keys.is_char_boundary(candidate.covered_keys)
                                    && candidate.alternate_origins.is_empty()
                                    && candidate.score.is_finite()
                            })
                        }),
            ),
            Self::App(id, entry) => (
                entry.count,
                !id.is_empty() && entry.value != Language::Other,
            ),
            Self::Word(word) => (
                word.count,
                !word.scheme.is_empty() && !word.keys.is_empty() && !word.text.is_empty(),
            ),
        };
        valid_fields
            && count > 0.0
            && count <= 32.0
            && self.timestamp().is_finite()
            && self.timestamp() >= 0.0
            && self.valid_size()
    }

    fn valid_size(&self) -> bool {
        let history = match self {
            Self::Selection(_, entry) => &entry.history,
            Self::App(_, entry) => &entry.history,
            Self::Word(word) => &word.history,
        };
        if let Some(history) = history {
            if !history.valid(self.timestamp()) {
                return false;
            }
            let mut plain = self.clone();
            *plain.history_mut() = None;
            return plain.valid_size();
        }
        serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() <= MAX_ROW_BYTES)
    }
}

impl Selections {
    fn row(&self, id: &Id) -> Option<Row> {
        match id {
            Id::Selection(keys, text, scheme) => self
                .keys
                .get(keys)?
                .iter()
                .find(|entry| entry.value.scheme == *scheme && entry.value.text() == Some(text))
                .map(|entry| Row::Selection(keys.clone(), entry.clone())),
            Id::App(id) => self
                .apps
                .get(id)
                .map(|entry| Row::App(id.clone(), entry.clone())),
            Id::Word(keys, text, scheme) => self
                .user_words
                .iter()
                .find(|word| word.keys == *keys && word.text == *text && word.scheme == *scheme)
                .cloned()
                .map(Row::Word),
        }
    }

    fn remove_id(&mut self, id: &Id) {
        match id {
            Id::Selection(keys, text, scheme) => {
                if let Some(entries) = self.keys.get_mut(keys) {
                    let before = entries.len();
                    entries.retain(|entry| {
                        entry.value.scheme != *scheme || entry.value.text() != Some(text)
                    });
                    self.key_count -= before - entries.len();
                    if entries.is_empty() {
                        self.keys.remove(keys);
                    }
                }
            }
            Id::App(id) => {
                self.apps.remove(id);
            }
            Id::Word(keys, text, scheme) => self
                .user_words
                .retain(|word| word.keys != *keys || word.text != *text || word.scheme != *scheme),
        }
    }

    fn rows(&self) -> impl Iterator<Item = Row> + '_ {
        let mut keys: Vec<_> = self.keys.iter().collect();
        keys.sort_unstable_by_key(|(key, _)| *key);
        let mut apps: Vec<_> = self.apps.iter().collect();
        apps.sort_unstable_by_key(|(id, _)| *id);
        keys.into_iter()
            .flat_map(|(key, entries)| {
                entries
                    .iter()
                    .map(|entry| Row::Selection(key.clone(), entry.clone()))
            })
            .chain(
                apps.into_iter()
                    .map(|(id, entry)| Row::App(id.clone(), entry.clone())),
            )
            .chain(self.user_words.iter().cloned().map(Row::Word))
    }

    fn insert(&mut self, row: Row, learning: bool, bounded: bool, now: f64) -> Inserted {
        let tracked = self.deletions.is_some();
        match row {
            Row::Selection(key, mut entry) => {
                let mut at = now;
                let choices = self.keys.entry(key).or_default();
                let previous = choices.iter().position(|old| {
                    !bounded
                        || old.value.scheme == entry.value.scheme
                            && old.value.text() == entry.value.text()
                });
                if let Some(index) = previous {
                    let old = &choices[index];
                    if learning && old.value.text() == entry.value.text() {
                        if tracked {
                            at = at.max(old.modified);
                            entry.history = Some(History::append(
                                &old.history,
                                old.modified,
                                old.count,
                                false,
                                at,
                                false,
                            ));
                        }
                        entry.count = increment(old.count, old.modified, at);
                    } else if !learning && old.modified >= entry.modified {
                        return Inserted::Skipped;
                    }
                    choices.remove(index);
                } else {
                    self.key_count += 1;
                }
                if learning {
                    entry.modified = at;
                }
                choices.push(entry);
                if bounded && self.key_count > KEY_CAPACITY {
                    self.evict_selection(now);
                }
                if previous.is_some() {
                    Inserted::Merged
                } else {
                    Inserted::Added
                }
            }
            Row::App(id, mut entry) => {
                let mut at = now;
                let old = self.apps.get(&id);
                if let Some(old) = old {
                    if learning && old.value == entry.value {
                        if tracked {
                            at = at.max(old.modified);
                            entry.history = Some(History::append(
                                &old.history,
                                old.modified,
                                old.count,
                                false,
                                at,
                                false,
                            ));
                        }
                        entry.count = increment(old.count, old.modified, at);
                    } else if !learning && old.modified >= entry.modified {
                        return Inserted::Skipped;
                    }
                }
                let result = if old.is_some() {
                    Inserted::Merged
                } else {
                    Inserted::Added
                };
                if learning {
                    entry.modified = at;
                }
                self.apps.insert(id, entry);
                if bounded && self.apps.len() > APP_CAPACITY {
                    evict(&mut self.apps, now);
                }
                result
            }
            Row::Word(mut word) => {
                let capacity = if bounded {
                    USER_WORD_CAPACITY
                } else {
                    TRANSIENT_WORD_CAPACITY
                };
                if learning {
                    word.last_used = now;
                }
                let words = &mut self.user_words;
                if let Some(old) = words.iter_mut().find(|old| old.same_word(&word)) {
                    if learning {
                        if tracked {
                            word.last_used = now.max(old.last_used);
                            word.history = Some(History::append(
                                &old.history,
                                old.last_used,
                                old.count,
                                old.pending,
                                word.last_used,
                                word.pending,
                            ));
                        }
                        word.count = increment(old.count, old.last_used, word.last_used);
                        // The count decays independently of confirmation.
                        word.pending = false;
                    } else if word.pending && !old.pending
                        || old.pending == word.pending && old.last_used >= word.last_used
                    {
                        return Inserted::Skipped;
                    }
                    *old = word;
                    Inserted::Merged
                } else {
                    if !bounded && words.len() == capacity {
                        // Preserve the standalone engine's original insertion behavior.
                        words.swap_remove(weakest_word(words, now).unwrap());
                    }
                    words.push(word);
                    if bounded && words.len() > capacity {
                        words.remove(weakest_word(words, now).unwrap());
                    }
                    Inserted::Added
                }
            }
        }
    }

    fn prune(&mut self, now: f64) {
        while self.key_count > KEY_CAPACITY {
            self.evict_selection(now);
        }
        while self.apps.len() > APP_CAPACITY {
            evict(&mut self.apps, now);
        }
    }

    fn evict_selection(&mut self, now: f64) {
        let Some((key, index, _)) = self
            .keys
            .iter()
            .flat_map(|(key, choices)| {
                choices
                    .iter()
                    .enumerate()
                    .map(move |(index, entry)| (key, index, entry))
            })
            .min_by(|(key_a, index_a, a), (key_b, index_b, b)| {
                compare_strength(a, b, now)
                    .then(key_a.cmp(key_b))
                    .then(index_a.cmp(index_b))
            })
        else {
            return;
        };
        let key = key.clone();
        let choices = self.keys.get_mut(&key).unwrap();
        choices.remove(index);
        if choices.is_empty() {
            self.keys.remove(&key);
        }
        self.key_count -= 1;
    }

    fn delete_selection(&mut self, keys: &str, text: &str) -> bool {
        let Some(choices) = self.keys.get_mut(keys) else {
            return false;
        };
        let length = choices.len();
        choices.retain(|entry| entry.value.text() != Some(text));
        let removed = length - choices.len();
        self.key_count -= removed;
        if choices.is_empty() {
            self.keys.remove(keys);
        }
        removed != 0
    }
}

fn weakest_word(words: &[UserWord], now: f64) -> Option<usize> {
    words
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            a.weight(now)
                .total_cmp(&b.weight(now))
                .then(a.last_used.total_cmp(&b.last_used))
        })
        .map(|(index, _)| index)
}

fn evict<T>(map: &mut HashMap<String, Entry<T>>, now: f64) {
    if let Some((id, _)) = map
        .iter()
        .min_by(|(a_id, a), (b_id, b)| compare_strength(a, b, now).then(a_id.cmp(b_id)))
    {
        let id = id.clone();
        map.remove(&id);
    }
}

fn compare_strength<T>(a: &Entry<T>, b: &Entry<T>, now: f64) -> std::cmp::Ordering {
    weight(a.count, a.modified, now)
        .total_cmp(&weight(b.count, b.modified, now))
        .then(a.modified.total_cmp(&b.modified))
}

impl RankingMemory {
    /// Attach an existing journal or create it on the first confirmed edit.
    /// Passing None detaches it and keeps the current view as in-memory feedback.
    pub fn set_file(&self, path: Option<&Path>) -> io::Result<()> {
        self.change(|memory| {
            let result = memory.set_file(path);
            if result.is_ok()
                && let Some(link) = &mut memory.sync
            {
                link.overlay = None;
            }
            result
        })?;
        if path.is_some() {
            self.sync_now();
        }
        Ok(())
    }

    pub fn set_incognito(&self, enabled: bool) {
        self.change(|memory| {
            if memory.incognito != enabled {
                memory.incognito = enabled;
                memory.invalidate_content();
            }
        });
    }

    pub fn incognito(&self) -> bool {
        self.0.read().expect("ranking memory lock").incognito
    }

    pub(crate) fn refresh(&self) {
        let memory = self.0.read().expect("ranking memory lock");
        let due = if memory.retry.is_some() {
            memory.read_retry_ready()
        } else {
            memory.store.as_ref().is_some_and(store::Store::refresh_due)
        };
        if !due {
            return;
        }
        drop(memory);
        self.change(Memory::refresh);
    }

    pub(crate) fn learn(&self, learning: Learning) -> io::Result<()> {
        if learning.rows.is_empty() {
            return Ok(());
        }
        self.change(|memory| memory.learn(learning.rows))
    }

    pub fn delete(&self, mode: &InputMode, keys: &str, candidate: &Candidate) -> io::Result<bool> {
        self.change(|memory| {
            memory.edit(|selections| {
                let tracked = if let Some(deletions) = &mut selections.deletions {
                    deletions.delete(keys, &candidate.text, scheme_id(mode), unix_seconds())?;
                    true
                } else {
                    false
                };
                let old_len = selections.user_words.len();
                selections.user_words.retain(|word| {
                    word.keys != keys
                        || word.scheme != scheme_id(mode)
                        || word.text != candidate.text
                });
                let selection = selections.delete_selection(keys, &candidate.text);
                Ok(tracked || selection || old_len != selections.user_words.len())
            })
        })
    }

    pub fn clear(&self) -> io::Result<()> {
        self.change(|memory| {
            memory.edit(|selections| {
                let mut deletions = selections.deletions.take();
                if let Some(deletions) = &mut deletions {
                    deletions.clear(unix_seconds());
                }
                *selections = Selections::default();
                selections.deletions = deletions;
                Ok(true)
            })
        })?;
        Ok(())
    }

    pub fn export_tsv(&self, path: &Path) -> io::Result<()> {
        self.export_tsv_report(path)
            .error
            .map_or(Ok(()), |error| Err(error.into_io()))
    }

    pub fn import_tsv(&self, path: &Path) -> io::Result<()> {
        self.import_report(path, true)
            .error
            .map_or(Ok(()), |error| Err(error.into_io()))
    }

    pub fn export_tsv_report(&self, path: &Path) -> MemoryExportReport {
        self.change(|memory| match memory.export(path) {
            Ok(written) => MemoryExportReport {
                written,
                error: None,
            },
            Err(error) => MemoryExportReport {
                written: 0,
                error: Some(error),
            },
        })
    }

    pub fn import_tsv_report(&self, path: &Path) -> MemoryImportReport {
        self.import_report(path, false)
    }

    fn import_report(&self, path: &Path, strict: bool) -> MemoryImportReport {
        self.change(|memory| {
            let mut report = MemoryImportReport::default();
            if let Err(error) = memory.import(path, strict, &mut report) {
                report.added = 0;
                report.merged = 0;
                report.error = Some(error);
                if error.line != 0 {
                    report.first_issue.get_or_insert(error);
                }
            }
            report
        })
    }

    pub fn status(&self) -> MemoryStatus {
        self.0.read().expect("ranking memory lock").status()
    }

    /// Snapshot the user-visible learning records, including unsaved changes.
    pub fn learning_entries(&self) -> Vec<LearningEntry> {
        let memory = self.0.read().expect("ranking memory lock");
        memory
            .visible()
            .rows()
            .filter_map(|row| match row {
                Row::Selection(keys, entry) => {
                    let choice = entry
                        .value
                        .choices
                        .into_iter()
                        .nth(index(entry.value.primary))??;
                    Some(LearningEntry {
                        kind: LearningKind::Selection,
                        scheme: entry.value.scheme,
                        keys,
                        text: choice.text,
                        reading: choice.reading,
                        count: entry.count,
                        last_used_unix: entry.modified,
                    })
                }
                Row::Word(word) => Some(LearningEntry {
                    kind: if word.pending {
                        LearningKind::PendingWord
                    } else {
                        LearningKind::Word
                    },
                    scheme: word.scheme,
                    keys: word.keys,
                    text: word.text,
                    reading: word.reading,
                    count: word.count,
                    last_used_unix: word.last_used,
                }),
                Row::App(..) => None,
            })
            .collect()
    }

    pub fn status_revision(&self) -> u64 {
        self.0.read().expect("ranking memory lock").revision
    }

    /// Unlike the status revision, this also covers edits that keep the same
    /// number of entries and changes read from another process's journal.
    pub(crate) fn content_revision(&self) -> u64 {
        self.0.read().expect("ranking memory lock").content_revision
    }

    #[cfg(test)]
    pub(crate) fn refresh_io(&self) -> (usize, usize) {
        let memory = self.0.read().expect("ranking memory lock");
        memory
            .store
            .as_ref()
            .map_or((0, 0), |store| store.refresh_io)
    }

    /// Run between edits. The snapshot is written and synced without holding
    /// the journal or engine lock. A concurrent change leaves the journal as-is.
    pub fn maintain(&self) -> io::Result<bool> {
        self.poll_status_revision();
        self.sync_if_due();
        let (mut job, selections) = {
            let memory = self.0.read().expect("ranking memory lock");
            let Some(store) = &memory.store else {
                return Ok(false);
            };
            if memory.incognito || memory.retry.is_some() {
                return Ok(false);
            }
            let Some(job) = store.compaction()? else {
                return Ok(false);
            };
            (job, memory.selections.clone())
        };
        job.stage(&selections)?;
        self.change(|memory| {
            if memory.incognito || memory.retry.is_some() {
                return Ok(false);
            }
            let Some(store) = &mut memory.store else {
                return Ok(false);
            };
            store.install_compaction(&job)
        })
    }

    pub fn retry_scheduled(&self) -> bool {
        self.0.read().expect("ranking memory lock").retry.is_some()
    }

    /// Advance a scheduled retry during an active session or from a host timer.
    pub fn poll_status_revision(&self) -> u64 {
        let memory = self.0.read().expect("ranking memory lock");
        if !memory.retry_ready() {
            return memory.revision;
        }
        drop(memory);
        self.change(|memory| {
            if memory.retry_ready() {
                let _ = memory.retry();
            }
        });
        self.status_revision()
    }

    pub fn retry_persistence(&self) -> Result<(), MemoryIssue> {
        self.change(|memory| {
            if memory.retry.is_none() {
                return memory.failure.map_or(Ok(()), |error| Err(error.issue));
            }
            if !memory.can_retry() {
                return Err(MemoryIssue::new(MemoryErrorCode::Incognito, 0));
            }
            memory.retry().map_err(|error| MemoryIssue::from_io(&error))
        })
    }

    fn change<T>(&self, edit: impl FnOnce(&mut Memory) -> T) -> T {
        let mut memory = self.0.write().expect("ranking memory lock");
        let before = memory.status();
        let result = edit(&mut memory);
        if memory.status() != before {
            memory.revision = memory.revision.wrapping_add(1);
        }
        result
    }

    pub(super) fn remembered(
        &self,
        keys: &str,
        app_id: Option<&str>,
        with_choices: bool,
    ) -> (Option<RememberedSelection>, Option<Language>) {
        let memory = self.0.read().expect("ranking memory lock");
        let selections = memory.visible();
        (
            selections
                .keys
                .get(keys)
                .filter(|_| with_choices)
                .and_then(|choices| {
                    choices
                        .iter()
                        .max_by(|a, b| a.modified.total_cmp(&b.modified))
                })
                .map(|entry| entry.value.clone()),
            app_id
                .and_then(|id| selections.apps.get(id))
                .map(|entry| entry.value),
        )
    }

    pub(crate) fn user_words(&self, settings: &Settings, keys: &str) -> Vec<Candidate> {
        let now = unix_seconds();
        let memory = self.0.read().expect("ranking memory lock");
        let matching = memory.visible().user_words.iter().filter(|word| {
            !word.pending
                && word.keys == keys
                && word.scheme == scheme_id(&settings.input_mode)
                && (settings.chinese_script != ChineseScript::Simplified
                    || !word.text.chars().any(crate::variants::traditional_only))
                && word.weight(now) >= 0.125
        });
        let Some(recent) = matching
            .clone()
            .max_by(|a, b| a.last_used.total_cmp(&b.last_used))
        else {
            return Vec::new();
        };
        let strongest = matching
            .max_by(|a, b| {
                a.weight(now)
                    .total_cmp(&b.weight(now))
                    .then(a.last_used.total_cmp(&b.last_used))
            })
            .filter(|word| word.text != recent.text);
        strongest
            .into_iter()
            .chain([recent])
            .map(|word| {
                candidate(
                    &word.text,
                    Language::Chinese,
                    &word.reading,
                    CandidateSource::UserDictionary,
                    word.weight(now),
                    keys.len(),
                )
            })
            .collect()
    }

    pub(crate) fn visit_phrases(
        &self,
        settings: &Settings,
        keys: &str,
        mut visit: impl FnMut(&str, &str, &str, f32),
    ) {
        let memory = self.0.read().expect("ranking memory lock");
        let selections = memory.visible();
        let scheme = scheme_id(&settings.input_mode);
        let now = unix_seconds();
        let mut visit = |keys, text: &str, reading: &str, strength| {
            if strength >= 0.125
                && text.chars().nth(1).is_some()
                && text.chars().all(is_han)
                && (settings.chinese_script != ChineseScript::Simplified
                    || !text.chars().any(crate::variants::traditional_only))
            {
                visit(keys, text, reading, strength);
            }
        };
        let matches = |part: &str| (2..keys.len()).contains(&part.len()) && keys.contains(part);
        for word in &selections.user_words {
            if !word.pending && word.scheme == scheme && matches(&word.keys) {
                visit(&word.keys, &word.text, &word.reading, word.weight(now));
            }
        }
        for (part, entries) in &selections.keys {
            if !matches(part) {
                continue;
            }
            for entry in entries {
                if entry.value.scheme == scheme
                    && entry.value.primary == Language::Chinese
                    && let Some(choice) = &entry.value.choices[index(Language::Chinese)]
                    && choice.covered_keys == part.len()
                    && matches!(
                        choice.source,
                        CandidateSource::Dictionary | CandidateSource::DictionaryPrefix
                    )
                {
                    visit(
                        part,
                        &choice.text,
                        &choice.reading,
                        weight(entry.count, entry.modified, now),
                    );
                }
            }
        }
    }
}

impl Memory {
    fn invalidate_content(&mut self) {
        self.content_revision = self.content_revision.wrapping_add(1);
    }

    fn visible(&self) -> &Selections {
        self.sync
            .as_ref()
            .and_then(|link| link.overlay.as_ref())
            .map_or_else(
                || self.fallback.as_ref().unwrap_or(&self.selections),
                |overlay| &overlay.effective,
            )
    }

    fn rebuild_sync_view(&mut self) {
        if let Some(overlay) = self.sync.as_mut().and_then(|link| link.overlay.as_mut()) {
            overlay.rebuild(self.fallback.as_ref().unwrap_or(&self.selections));
        }
    }

    fn status(&self) -> MemoryStatus {
        let view = self.visible();
        MemoryStatus {
            file_attached: self.store.is_some() && !self.attaching,
            incognito: self.incognito,
            entries: view.key_count + view.apps.len() + view.user_words.len(),
            last_error: self.failure,
        }
    }

    fn set_file(&mut self, path: Option<&Path>) -> io::Result<()> {
        self.invalidate_content();
        if let Some(path) = path {
            let result = store::Store::new(path);
            let mut next = match result {
                Ok(store) => store,
                Err(error) => return self.track(Err(error), self.retry.map(|(_, mode)| mode)),
            };
            if self
                .store
                .as_ref()
                .is_some_and(|store| store.same_file(&next))
            {
                return self.reload();
            }
            if !self.pending.is_empty() {
                self.allow_writes()?;
                self.retry()?;
            }
            let mut selections = Selections::default();
            let result = next.reload(&mut selections).map(|_| ());
            if result.is_ok() {
                self.selections = selections;
                self.store = Some(next);
                self.attaching = false;
            } else if self.store.is_none() || self.attaching {
                self.fallback
                    .get_or_insert_with(|| std::mem::take(&mut self.selections));
                self.store = Some(next);
                self.attaching = true;
                return self.track(result, Some(Retry::Read));
            }
            return self.track(result, None);
        }

        self.store = None;
        self.attaching = false;
        self.pending.clear();
        if let Some(fallback) = self.fallback.take() {
            self.selections = fallback;
        }
        let selections = &mut self.selections;
        for choices in selections.keys.values_mut() {
            let latest = choices
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.modified.total_cmp(&b.modified))
                .map(|(index, _)| index)
                .unwrap();
            choices.swap(0, latest);
            choices.truncate(1);
        }
        selections.key_count = selections.keys.len();
        let words = &mut selections.user_words;
        let now = unix_seconds();
        while words.len() > TRANSIENT_WORD_CAPACITY {
            words.remove(weakest_word(words, now).unwrap());
        }
        self.track(Ok(()), None)
    }

    fn track<T>(&mut self, result: io::Result<T>, retry: Option<Retry>) -> io::Result<T> {
        if let Err(error) = &result {
            let consecutive_failures = self
                .failure
                .map_or(1, |last| last.consecutive_failures.saturating_add(1));
            self.failure = Some(MemoryFailure {
                issue: MemoryIssue::from_io(error),
                unix_milliseconds: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
                consecutive_failures,
            });
            self.retry = retry.map(|mode| (Instant::now() + RETRY_INTERVAL, mode));
        } else {
            self.failure = None;
            self.retry = None;
        }
        result
    }

    fn can_retry(&self) -> bool {
        !self.incognito || self.pending.is_empty() && matches!(self.retry, Some((_, Retry::Read)))
    }

    fn retry_ready(&self) -> bool {
        self.retry.is_some_and(|(at, _)| Instant::now() >= at) && self.can_retry()
    }

    fn read_retry_ready(&self) -> bool {
        self.pending.is_empty()
            && matches!(self.retry, Some((_, Retry::Read)))
            && self.retry_ready()
    }

    fn retry(&mut self) -> io::Result<()> {
        // Recovery may replace the visible fallback or update the journal
        // view before a subsequent write fails.
        self.invalidate_content();
        let write = !self.pending.is_empty() || matches!(self.retry, Some((_, Retry::Write)));
        let Some(store) = &mut self.store else {
            return Ok(());
        };
        let result = if write {
            store.recover(&mut self.selections, &self.pending)
        } else if self.attaching {
            let mut selections = Selections::default();
            store
                .reload(&mut selections)
                .map(|_| self.selections = selections)
        } else {
            store.reload(&mut self.selections).map(|_| ())
        };
        if result.is_ok() {
            self.pending.clear();
            self.fallback = None;
            self.attaching = false;
        }
        self.rebuild_sync_view();
        self.track(result, Some(if write { Retry::Write } else { Retry::Read }))
    }

    fn refresh(&mut self) {
        if self.retry.is_some() {
            if self.read_retry_ready() {
                let _ = self.retry();
            }
        } else if let Some(store) = &mut self.store {
            match store.refresh(&mut self.selections) {
                Ok(true) => {
                    self.invalidate_content();
                    self.rebuild_sync_view();
                }
                Ok(false) => {}
                Err(error) => {
                    let _ = self.track::<()>(Err(error), Some(Retry::Read));
                }
            }
        }
    }

    fn reload(&mut self) -> io::Result<()> {
        if self.retry.is_some() {
            return if self.can_retry() {
                self.retry()
            } else {
                self.allow_writes()
            };
        }
        let Some(store) = &mut self.store else {
            return Ok(());
        };
        let result = store.reload(&mut self.selections);
        if matches!(result, Ok(true)) {
            self.invalidate_content();
            self.rebuild_sync_view();
        }
        self.track(result.map(|_| ()), Some(Retry::Read))
    }

    fn learn(&mut self, mut rows: Vec<Row>) -> io::Result<()> {
        if self.incognito {
            return Ok(());
        }
        if self.store.is_some() {
            rows.retain(Row::valid);
            if rows.is_empty() {
                return Ok(());
            }
        }
        let batch = Batch {
            at: unix_seconds(),
            rows,
        };
        self.invalidate_content();
        if self.retry.is_some() {
            self.queue(batch);
            return Ok(());
        }
        let bounded = self.store.is_some();
        let reloaded = if let Some(store) = &mut self.store {
            match store.learn(&mut self.selections, &batch) {
                Ok(reloaded) => reloaded,
                Err(error) => {
                    self.queue(batch);
                    return self.track(Err(error), Some(Retry::Write));
                }
            }
        } else {
            false
        };
        let overlay = self.sync.as_mut().and_then(|link| link.overlay.as_mut());
        let ids = (!reloaded && overlay.is_some())
            .then(|| batch.rows.iter().map(Row::id).collect::<Vec<_>>())
            .filter(|ids| {
                let mut keys = self.selections.key_count;
                let mut apps = self.selections.apps.len();
                let mut words = self.selections.user_words.len();
                for id in ids {
                    match id {
                        Id::Selection(..) => keys += usize::from(self.selections.row(id).is_none()),
                        Id::App(id) => apps += usize::from(!self.selections.apps.contains_key(id)),
                        Id::Word(..) => words += usize::from(self.selections.row(id).is_none()),
                    }
                }
                keys <= KEY_CAPACITY && apps <= APP_CAPACITY && words <= USER_WORD_CAPACITY
            });
        for row in batch.rows {
            self.selections.insert(row, true, bounded, batch.at);
        }
        if let Some(overlay) = overlay {
            if let Some(ids) = ids {
                for id in ids {
                    if let Some(row) = self.selections.row(&id) {
                        overlay.update(row);
                    }
                }
            } else {
                overlay.rebuild(&self.selections);
            }
        }
        Ok(())
    }

    fn queue(&mut self, batch: Batch) {
        let fallback = self.fallback.get_or_insert_with(|| self.selections.clone());
        batch.apply(fallback, true);
        self.pending.push(batch);
        self.rebuild_sync_view();
    }

    fn external_path(&self, path: &Path) -> Result<(), MemoryIssue> {
        if self.incognito {
            return Err(MemoryIssue::new(MemoryErrorCode::Incognito, 0));
        }
        if path.file_name().is_none() {
            return Err(MemoryIssue::new(MemoryErrorCode::InvalidPath, 0));
        }
        if let Some(store) = &self.store {
            store
                .check_external_path(path)
                .map_err(|error| MemoryIssue::from_io(&error))?;
        }
        Ok(())
    }

    fn export(&mut self, path: &Path) -> Result<u32, MemoryIssue> {
        self.external_path(path)?;
        self.reload()
            .map_err(|error| MemoryIssue::from_io(&error))?;
        tsv::write(path, self.fallback.as_ref().unwrap_or(&self.selections))
            .map_err(|error| MemoryIssue::from_io(&error))
    }

    fn import(
        &mut self,
        path: &Path,
        strict: bool,
        report: &mut MemoryImportReport,
    ) -> Result<(), MemoryIssue> {
        self.external_path(path)?;
        let incoming = tsv::read(path, strict, report)?;
        if incoming.is_empty()
            && let Some(issue) = report.first_issue
        {
            return Err(issue);
        }
        let bounded = self.store.is_some();
        self.edit(|selections| {
            let now = unix_seconds();
            for row in incoming {
                match selections.insert(row, false, bounded, now) {
                    Inserted::Added => report.added += 1,
                    Inserted::Merged => report.merged += 1,
                    Inserted::Skipped => report.skipped += 1,
                }
            }
            selections.prune(now);
            Ok(true)
        })
        .map_err(|error| MemoryIssue::from_io(&error))?;
        Ok(())
    }

    fn allow_writes(&self) -> io::Result<()> {
        if self.incognito {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "incognito mode",
            ));
        }
        Ok(())
    }

    fn edit(&mut self, edit: impl FnOnce(&mut Selections) -> io::Result<bool>) -> io::Result<bool> {
        let tracking = self.sync.as_ref().is_some_and(|link| link.enabled());
        let result = self.edit_store(|selections| {
            if tracking && selections.deletions.is_none() {
                selections.deletions = Some(Box::default());
            }
            edit(selections)
        });
        self.rebuild_sync_view();
        result
    }

    fn edit_store(
        &mut self,
        edit: impl FnOnce(&mut Selections) -> io::Result<bool>,
    ) -> io::Result<bool> {
        self.allow_writes()?;
        if self.retry.is_some() {
            self.retry()?;
        }
        // A store edit also refreshes the journal, even when the requested
        // deletion finds no entry or the subsequent write fails.
        self.invalidate_content();
        if let Some(store) = self.store.as_mut() {
            let result = store.edit(&mut self.selections, edit);
            self.track(result, Some(Retry::Write))
        } else {
            edit(&mut self.selections)
        }
    }
}
