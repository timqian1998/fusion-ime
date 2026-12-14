//! Same-language prediction after a commit and Chinese composition completion.

use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use crate::{
    Candidate, CandidateSource, ChineseScript, Engine, Language,
    candidates::candidate,
    dictionary::{Dictionary, DictionarySet, Kind, WordId},
    pinyin::{EdgeKind, Lattice, SyllableId},
    ranking::{is_han, is_kana},
};

pub const DEFAULT_LONG_WORD_MIN_FREQUENCY_PPB: u32 = 2_000;
const MAX_WORD_CHARS: usize = 32;
const MAX_REMEMBERED_PAIRS: usize = 256;
const MEMORY_HALF_LIFE_SECONDS: f32 = 30.0 * 60.0;

#[derive(Debug, PartialEq, Eq)]
pub struct PredictionSettings {
    pub after_commit: bool,
    pub long_word: bool,
    /// Minimum relative frequency in parts per billion.
    pub long_word_min_frequency_ppb: u32,
}

impl Default for PredictionSettings {
    fn default() -> Self {
        Self {
            after_commit: false,
            long_word: true,
            long_word_min_frequency_ppb: DEFAULT_LONG_WORD_MIN_FREQUENCY_PPB,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PredictionQuery<'a> {
    pub committed: &'a str,
    pub language: Language,
    /// Text at the cursor, either before the commit or including it as a suffix.
    pub context_before_cursor: &'a str,
    pub limit: usize,
    pub private_input: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prediction {
    pub text: String,
    pub language: Language,
    pub corpus_count: u32,
    pub bigram_probability: f32,
    pub memory_boost: f32,
}

impl Prediction {
    pub fn score(&self) -> f32 {
        self.bigram_probability + self.memory_boost
    }
}

/// Bounded, in-memory feedback for a local input session.
#[derive(Clone, Default)]
pub struct PredictionMemory(Arc<Mutex<Vec<Remembered>>>);

struct Remembered {
    language: Language,
    previous: String,
    next: String,
    count: f32,
    last_used: Instant,
}

impl Remembered {
    fn effective_count(&self, now: Instant) -> f32 {
        self.count
            * 0.5_f32
                .powf(now.duration_since(self.last_used).as_secs_f32() / MEMORY_HALF_LIFE_SECONDS)
    }
}

impl Engine<'_> {
    pub fn predict(&self, query: PredictionQuery<'_>) -> Vec<Prediction> {
        if !self.prediction_enabled(query) || query.limit == 0 {
            return Vec::new();
        }
        let Some((previous, model)) = predecessor(self.dictionaries, query) else {
            return Vec::new();
        };
        let memory = self
            .prediction_memory
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let now = Instant::now();
        let mut learned: Vec<_> = memory
            .iter()
            .filter_map(|entry| {
                if entry.language != query.language || entry.previous != previous {
                    return None;
                }
                if !self.valid_follower(&previous, &entry.next, query.language) {
                    return None;
                }
                let count = entry.effective_count(now);
                (count >= 0.01).then_some((entry.next.as_str(), 0.35 * count / (3.0 + count)))
            })
            .collect();
        let mut best = Vec::new();
        let read_limit = if learned.is_empty() {
            query.limit
        } else {
            usize::MAX
        };
        let mut add = |word: &str, count, probability| {
            let boost = learned
                .iter()
                .position(|(next, _)| *next == word)
                .map_or(0.0, |index| learned.swap_remove(index).1);
            offer(
                &mut best,
                query.limit,
                query.language,
                word,
                count,
                probability,
                boost,
            );
        };
        match model {
            Some(Model::Chinese(lexicon, bigram, id)) => {
                if let Ok(followers) = bigram.zh_followers(id) {
                    let eligible = followers.filter_map(|row| {
                        let (id, count) = row.ok()?;
                        let word = lexicon.zh_word(id).ok()??;
                        (count >= 3 && self.valid_follower(&previous, word, query.language))
                            .then_some((word, count))
                    });
                    let total: u64 = eligible.clone().map(|(_, count)| u64::from(count)).sum();
                    for (word, count) in eligible {
                        add(word, count, count as f32 / total as f32);
                    }
                }
            }
            Some(Model::Surface(dict)) => {
                if let Ok(followers) = dict.bigram_followers(&previous) {
                    for (word, count, total) in followers
                        .filter_map(Result::ok)
                        .filter(|(word, _, _)| self.valid_follower(&previous, word, query.language))
                        .take(read_limit)
                    {
                        add(word, count, count as f32 / total as f32);
                    }
                }
            }
            None => {}
        }
        for (word, boost) in learned {
            offer(&mut best, query.limit, query.language, word, 0, 0.0, boost);
        }
        best
    }

    /// Record a confirmed same-language transition in this engine's session.
    pub fn record_prediction_selection(
        &mut self,
        query: PredictionQuery<'_>,
        selected: &str,
        language: Language,
    ) {
        if language != query.language || !self.prediction_enabled(query) || self.incognito() {
            return;
        }
        let Some((previous, _)) = predecessor(self.dictionaries, query) else {
            return;
        };
        let selected = normalize_english(selected, language);
        if !self.valid_follower(&previous, &selected, language) {
            return;
        }
        let mut memory = self
            .prediction_memory
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let now = Instant::now();
        if let Some(index) = memory.iter().position(|entry| {
            entry.language == language && entry.previous == previous && entry.next == selected
        }) {
            let mut entry = memory.remove(index);
            entry.count = (entry.effective_count(now) + 1.0).min(32.0);
            entry.last_used = now;
            memory.push(entry);
        } else {
            if memory.len() == MAX_REMEMBERED_PAIRS {
                memory.remove(0);
            }
            memory.push(Remembered {
                language,
                previous,
                next: selected,
                count: 1.0,
                last_used: now,
            });
        }
    }

    fn prediction_enabled(&self, query: PredictionQuery<'_>) -> bool {
        !query.private_input
            && self.settings.prediction.after_commit
            && self.settings.languages.enabled(query.language)
    }

    fn valid_follower(&self, previous: &str, word: &str, language: Language) -> bool {
        valid_word(word, language)
            && match language {
                Language::Chinese => {
                    self.settings.chinese_script != ChineseScript::Simplified
                        || !word
                            .chars()
                            .any(|c| c == '妳' || crate::variants::traditional_only(c))
                }
                Language::Japanese => {
                    // The surface bigram table has no part-of-speech data. A
                    // continuative stem can share its spelling with a noun.
                    word != "ござい"
                        && !(word.ends_with(['っ', 'ッ']) && word.chars().any(is_han))
                        && !(previous == "よろしく" && word == "伝え")
                }
                _ => true,
            }
    }
}

fn offer(
    best: &mut Vec<Prediction>,
    limit: usize,
    language: Language,
    word: &str,
    corpus_count: u32,
    bigram_probability: f32,
    memory_boost: f32,
) {
    let score = bigram_probability + memory_boost;
    let index = best.partition_point(|entry| {
        entry.score() > score || entry.score() == score && entry.text.as_str() < word
    });
    if index < limit {
        if best.len() == limit {
            best.pop();
        }
        best.insert(
            index,
            Prediction {
                text: word.into(),
                language,
                corpus_count,
                bigram_probability,
                memory_boost,
            },
        );
    }
}

#[derive(Clone, Copy)]
enum Model<'a> {
    Chinese(Dictionary<'a>, Dictionary<'a>, WordId),
    Surface(Dictionary<'a>),
}

fn model<'a>(dicts: DictionarySet<'a>, language: Language, word: &str) -> Option<Model<'a>> {
    match language {
        Language::Chinese => {
            let lexicon = dicts.get(Kind::Chinese)?;
            let bigram = dicts.get(Kind::ChineseBigram)?;
            let id = lexicon.zh_word_id(word).ok()??;
            bigram.zh_followers(id).ok()?.find_map(Result::ok)?;
            Some(Model::Chinese(lexicon, bigram, id))
        }
        Language::English | Language::Japanese => {
            let kind = if language == Language::English {
                Kind::EnglishBigram
            } else {
                Kind::JapaneseBigram
            };
            let dict = dicts.get(kind)?;
            dict.bigram_followers(word).ok()?.find_map(Result::ok)?;
            Some(Model::Surface(dict))
        }
        Language::Other => None,
    }
}

fn predecessor<'a>(
    dicts: DictionarySet<'a>,
    query: PredictionQuery<'_>,
) -> Option<(String, Option<Model<'a>>)> {
    let language = query.language;
    let committed = query.committed.trim_end();
    let suffix = word_tail(committed, language);
    let normalized = normalize_english(suffix, language);
    if !valid_word(&normalized, language) {
        return None;
    }
    if language == Language::English {
        // A completed English token has an explicit word boundary.
        return Some((normalized.clone(), model(dicts, language, &normalized)));
    }
    let mut context_tail = String::new();
    if suffix == committed {
        let context = query.context_before_cursor.trim_end();
        let before = context
            .strip_suffix(committed)
            .unwrap_or(query.context_before_cursor);
        context_tail.push_str(word_tail(before, language));
    }
    context_tail.push_str(suffix);
    let tail = word_tail(&context_tail, language);
    for (offset, _) in tail.char_indices() {
        let word = &tail[offset..];
        if valid_word(word, language)
            && let Some(model) = model(dicts, language, word)
        {
            return Some((word.into(), Some(model)));
        }
    }
    Some((normalized, None))
}

fn normalize_english(word: &str, language: Language) -> String {
    if language == Language::English {
        word.replace('’', "'").to_ascii_lowercase()
    } else {
        word.into()
    }
}

fn word_char(c: char, language: Language) -> bool {
    match language {
        Language::Chinese => is_han(c),
        Language::Japanese => is_han(c) || is_kana(c) || matches!(c, '々' | 'ー'),
        Language::English => c.is_alphabetic() || c.is_numeric() || matches!(c, '_' | '\'' | '’'),
        Language::Other => false,
    }
}

fn word_tail(text: &str, language: Language) -> &str {
    let mut chars = text.char_indices().rev().peekable();
    let mut offset = text.len();
    for _ in 0..MAX_WORD_CHARS {
        match chars.next() {
            Some((index, character)) if word_char(character, language) => offset = index,
            _ => return &text[offset..],
        }
    }
    if chars.peek().is_some_and(|&(_, c)| word_char(c, language)) && language == Language::English {
        return "";
    }
    &text[offset..]
}

fn valid_word(word: &str, language: Language) -> bool {
    if word.is_empty() || word.chars().count() > MAX_WORD_CHARS {
        return false;
    }
    match language {
        Language::English => {
            word.split('\'')
                .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_lowercase()))
                && (word.len() > 1 || matches!(word, "a" | "i"))
        }
        Language::Chinese | Language::Japanese => {
            word.chars().all(|c| word_char(c, language))
                && !word.chars().all(|c| {
                    "〇零一二两兩三四五六七八九十百千万萬亿億兆壹贰貳叁參肆伍陆陸柒捌玖拾佰仟"
                        .contains(c)
                })
        }
        Language::Other => false,
    }
}

pub(crate) fn long_word(
    lattice: &Lattice<'_>,
    lexicon: Dictionary<'_>,
    script: &ChineseScript,
    minimum_frequency_ppb: u32,
    existing: &[Candidate],
) -> Option<Candidate> {
    let threshold = minimum_frequency_ppb as f32 / 1_000_000_000.0;
    let mut best = None;
    for path in lattice.top_paths(16) {
        if path.edges.len() < 2
            || path
                .edges
                .iter()
                .any(|edge| edge.kind != EdgeKind::Exact || edge.auxiliary.is_some())
        {
            continue;
        }
        let reading: Vec<_> = path
            .edges
            .iter()
            .filter_map(|edge| SyllableId::from_spelling(edge.syllable))
            .collect();
        if reading.len() != path.edges.len() {
            continue;
        }
        let Ok(words) = lexicon.zh_longer_words(&reading) else {
            continue;
        };
        for (key, word) in words.filter_map(Result::ok) {
            if !word.low_evidence()
                && (!word.is_person_name || reading.len() * 2 >= key.len() / 2)
                && word.frequency > threshold
                && existing.iter().all(|entry| entry.text != word.word)
                && (*script != ChineseScript::Simplified
                    || !word.word.chars().any(crate::variants::traditional_only))
                && best.as_ref().is_none_or(|&(_, frequency, surface)| {
                    word.frequency > frequency || word.frequency == frequency && word.word < surface
                })
            {
                best = Some((key, word.frequency, word.word));
            }
        }
    }
    let (key, frequency, word) = best?;
    let (ids, trailing) = key.as_chunks::<2>();
    if !trailing.is_empty() {
        return None;
    }
    let reading = ids
        .iter()
        .map(|&raw| SyllableId::from_raw(u16::from_le_bytes(raw)).map(SyllableId::spelling))
        .collect::<Option<Vec<_>>>()?
        .join(" ");
    Some(candidate(
        word,
        Language::Chinese,
        &reading,
        CandidateSource::LongWordPrediction,
        frequency,
        lattice.keys().len(),
    ))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn prediction_excludes_incomplete_japanese_and_traditional_chinese_followers() {
        let engine = Engine::new(crate::Settings::default());
        for (previous, fragment, complete) in [
            ("ありがとう", "ござい", "ございます"),
            ("よろしく", "言っ", "言って"),
            ("よろしく", "伝え", "伝えて"),
        ] {
            assert!(!engine.valid_follower(previous, fragment, Language::Japanese));
            assert!(engine.valid_follower(previous, complete, Language::Japanese));
        }
        assert!(engine.valid_follower("遺言の", "伝え", Language::Japanese));
        assert!(engine.valid_follower("", "あっ", Language::Japanese));
        for word in ["妳", "國家"] {
            assert!(!engine.valid_follower("谢谢", word, Language::Chinese));
        }
        assert!(engine.valid_follower("谢谢", "你", Language::Chinese));
    }

    #[test]
    fn memory_weight_halves_with_time() {
        let start = Instant::now();
        let entry = Remembered {
            language: Language::English,
            previous: "thank".into(),
            next: "you".into(),
            count: 8.0,
            last_used: start,
        };
        let half_life = Duration::from_secs_f32(MEMORY_HALF_LIFE_SECONDS);
        assert_eq!(entry.effective_count(start + half_life), 4.0);
        assert_eq!(entry.effective_count(start + half_life * 2), 2.0);
    }
}
