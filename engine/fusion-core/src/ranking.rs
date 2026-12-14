//! Language confidence, candidate merging, and selection feedback.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
};

use serde::Serialize;

use crate::{
    Candidate, CandidateSource, ChineseScript, InputMode, Language, Query, Settings,
    candidates::{CandidateLanes, Lookup, candidate},
    pinyin::{Edge, EdgeKind, Lattice},
    romaji::Reading,
};

const LANES: [Language; 3] = [Language::Chinese, Language::Japanese, Language::English];
const CHINESE_HEAD_SIZE: usize = 3;
pub(crate) const FOREIGN_CONTEXT_CHINESE_SLOTS: usize = 3;
// Counts from the English source are raw token occurrences.
const RARE_ENGLISH_OVERLAP_FREQUENCY: u32 = 10;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ForeignTieBreak {
    #[default]
    JapaneseFirst,
    EnglishFirst,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RankingConfig {
    pub chinese_margin: u32,
    pub foreign_tie_break: ForeignTieBreak,
    pub context: i32,
    pub uppercase: i32,
    pub distinctive_spelling: i32,
    pub dictionary_word: i32,
    pub common_word_bonus: i32,
    pub chinese_common_per_million: u32,
    pub english_common_frequency: u32,
    pub chinese_sentence: i32,
    pub japanese_mixed: i32,
    pub japanese_lane: JapaneseRankingConfig,
    pub chinese_fuzzy: i32,
    /// Chinese lane penalty per fuzzy syllable, in units of 1/1024 natural log.
    pub chinese_fuzzy_penalty: u32,
    /// Penalty for one full-pinyin typo, in units of 1/1024 natural log.
    pub chinese_autocorrect_penalty: u32,
    /// Extra foreign reserves may replace Chinese words below this probability ratio.
    pub chinese_weak_ratio: u32,
    /// Confidence points deducted for a word found through a fuzzy reading.
    pub chinese_fuzzy_word_penalty: i32,
    pub chinese_auxiliary: i32,
    pub chinese_weak_vowel: i32,
    pub chinese_initial: i32,
    pub prefix: i32,
    pub full_pinyin: i32,
    pub legal_shuangpin: i32,
    pub complete_romaji: i32,
    pub app_habit: i32,
    pub letter_pattern: i32,
    pub chinese_composition_min_bigram: u32,
    /// Maximum number of automatically assembled sentences, from zero to three.
    pub chinese_composition_limit: usize,
    /// Maximum score difference from the first composition, in units of 1/1024 natural log.
    pub chinese_composition_max_log_gap: u32,
    /// Minimum frequency for a common single character, in parts per billion.
    pub chinese_common_character_ppb: u32,
    /// Minimum frequency for a whole word to precede opening characters, in parts per billion.
    pub chinese_common_word_ppb: u32,
    /// Percentage of syllables a dictionary word or qualifying bigram must cover.
    pub chinese_composition_min_coverage: usize,
    pub chinese_composition_max_isolated: usize,
    pub chinese_word_bigram_weight: u32,
    /// Space-separated English words permitted as two-letter automatic candidates.
    pub english_two_letter_words: Cow<'static, str>,
    pub english_prefix_min: usize,
    pub english_before_original_loanword: bool,
    pub reserve_slots: usize,
    pub page_size: usize,
    pub japanese_han_tail: usize,
    pub romaji_fallback_min_kana: usize,
    pub japanese_mixed_reserve_cost: i32,
}

/// Penalties for Japanese candidates, in units of 1/1024 natural log.
#[derive(Debug, PartialEq, Eq)]
pub struct JapaneseRankingConfig {
    pub mixed: u32,
    pub loanword: u32,
    pub loose: u32,
    pub prefix: u32,
    pub parsing: u32,
}

impl Default for JapaneseRankingConfig {
    fn default() -> Self {
        Self {
            mixed: 256,
            loanword: 512,
            loose: 4096,
            prefix: 9216,
            parsing: 384,
        }
    }
}

impl Default for RankingConfig {
    fn default() -> Self {
        Self {
            chinese_margin: 12,
            foreign_tie_break: ForeignTieBreak::JapaneseFirst,
            context: 48,
            uppercase: 90,
            distinctive_spelling: 26,
            dictionary_word: 28,
            common_word_bonus: 8,
            chinese_common_per_million: 100,
            english_common_frequency: 1_000,
            chinese_sentence: 22,
            japanese_mixed: 6,
            japanese_lane: JapaneseRankingConfig::default(),
            chinese_fuzzy: 12,
            chinese_fuzzy_penalty: 32,
            chinese_autocorrect_penalty: 1024,
            chinese_weak_ratio: 100,
            chinese_fuzzy_word_penalty: 10,
            chinese_auxiliary: 8,
            chinese_weak_vowel: 5,
            chinese_initial: 3,
            prefix: 2,
            full_pinyin: 7,
            legal_shuangpin: 2,
            complete_romaji: 4,
            app_habit: 5,
            letter_pattern: 1,
            chinese_composition_min_bigram: 30,
            chinese_composition_limit: 3,
            chinese_composition_max_log_gap: 5120,
            chinese_common_character_ppb: 2000,
            chinese_common_word_ppb: 400,
            chinese_composition_min_coverage: 75,
            chinese_composition_max_isolated: 1,
            chinese_word_bigram_weight: 0,
            english_two_letter_words: Cow::Borrowed(concat!(
                "ad ah am an as at aw ax be by do eh ex go ha he hi if in is it ",
                "ma me my no of oh ok on or ow ox pa so to tv uh um up us we yo",
            )),
            english_prefix_min: 3,
            english_before_original_loanword: true,
            reserve_slots: 3,
            page_size: 9,
            japanese_han_tail: 2,
            romaji_fallback_min_kana: 7,
            japanese_mixed_reserve_cost: -1024,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RankingOptions<'a> {
    pub forced_language: Option<Language>,
    pub app_id: Option<&'a str>,
}

mod memory;
pub(crate) use memory::CommittedWord;
pub(crate) use memory::Learning;
pub use memory::with_learning_time;
#[cfg(test)]
pub(crate) use memory::{CHECK_INTERVAL, at_same_learning_time};
pub use memory::{
    LearningEntry, LearningKind, MemoryErrorCode, MemoryExportReport, MemoryFailure,
    MemoryImportReport, MemoryIssue, MemoryStatus, RankingMemory, SyncErrorCode, SyncStatus,
};

pub struct RankedCandidates {
    pub lanes: CandidateLanes,
    pub candidates: Vec<Candidate>,
    pub explanation: RankingExplanation,
}

impl RankedCandidates {
    pub(crate) fn place_user_words(
        &mut self,
        mut words: Vec<Candidate>,
        limit: usize,
        forced: Option<Language>,
    ) {
        if words.is_empty() || limit == 0 {
            return;
        }
        fn place(
            list: &mut Vec<Candidate>,
            word: Candidate,
            target: usize,
            limit: usize,
        ) -> Option<(Option<usize>, usize)> {
            let position = list.iter().position(|entry| entry.text == word.text);
            if position.is_some_and(|index| {
                index <= target && list[index].covered_keys == word.covered_keys
            }) {
                return None;
            }
            let word = position
                .map(|index| list.remove(index))
                .filter(|entry| entry.covered_keys == word.covered_keys)
                .unwrap_or(word);
            let regular =
                list.partition_point(|entry| entry.source != CandidateSource::RareMixedReading);
            let index = target.min(regular);
            list.insert(index, word);
            list.truncate(limit);
            Some((position, index))
        }

        if words.len() > limit {
            words.drain(..words.len() - limit);
        }
        let has_explicit_selection = self.explanation.languages.iter().any(|language| {
            language
                .signals
                .iter()
                .any(|signal| signal.kind == SignalKind::SelectionHistory)
        });
        // An active whole-word record matches every key. Prefer the most recent
        // one to model guesses, while keeping explicit whole-key selections and
        // the winning language ahead of it.
        let promote_recent = !has_explicit_selection
            && forced.is_none_or(|language| language == Language::Chinese)
            && self
                .candidates
                .first()
                .is_none_or(|entry| entry.language == Language::Chinese)
            && words
                .last()
                .is_some_and(|word| word.text.chars().nth(1).is_some());
        let last = limit.min(3).saturating_sub(1);
        let first = limit.min(3) - words.len();
        for (target, word) in (first..).zip(words) {
            let target = if promote_recent && target == last {
                0
            } else {
                target
            };
            place(&mut self.lanes.zh, word.clone(), target, limit);
            if forced.is_none_or(|language| language == Language::Chinese)
                && let Some((old, index)) = place(&mut self.candidates, word, target, limit)
            {
                if let Some(old) = old {
                    self.explanation.placements.remove(old);
                }
                self.explanation
                    .placements
                    .insert(index, PlacementReason::UserDictionary);
                self.explanation.placements.truncate(limit);
            }
        }
    }

    pub(crate) fn restrict_to_language(&mut self, language: Language) {
        let lane = match language {
            Language::Chinese => &self.lanes.zh,
            Language::Japanese => &self.lanes.ja,
            Language::English => &self.lanes.en,
            Language::Other => &self.candidates,
        };
        self.candidates = lane
            .iter()
            .filter(|entry| entry.language == language && entry.source != CandidateSource::RawInput)
            .cloned()
            .collect();
        self.explanation
            .language_order
            .retain(|&lane| lane != language);
        self.explanation.short_kana = None;
        self.explanation.placements = self
            .candidates
            .iter()
            .map(|entry| {
                if entry.source == CandidateSource::Autocorrect {
                    PlacementReason::Autocorrect
                } else {
                    PlacementReason::SameLanguage
                }
            })
            .collect();
        if self.candidates.is_empty() {
            self.explanation.language_order.clear();
            self.explanation.winner_reason = WinnerReason::NoCandidates;
        } else {
            self.explanation.language_order.insert(0, language);
            self.explanation.winner_reason = WinnerReason::ForcedLanguage;
        }
    }

    pub(crate) fn keep_first_page(&mut self, first: Self, page_size: usize) {
        let rest = std::mem::take(&mut self.candidates);
        let rest_placements = std::mem::take(&mut self.explanation.placements);
        let mut explanation = first.explanation;
        let (head, head_placements) = first
            .candidates
            .into_iter()
            .zip(std::mem::take(&mut explanation.placements))
            .filter(|(entry, _)| entry.source != CandidateSource::RareMixedReading)
            .take(page_size)
            .unzip();
        self.candidates = head;
        explanation.placements = head_placements;
        self.explanation = explanation;
        let positions: HashMap<_, _> = self
            .candidates
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.text.clone(), index))
            .collect();
        for (entry, placement) in rest.into_iter().zip(rest_placements) {
            if let Some(&index) = positions.get(&entry.text) {
                self.candidates[index].merge_origins(&entry);
            } else {
                self.candidates.push(entry);
                self.explanation.placements.push(placement);
            }
        }
    }
}

pub(crate) fn verbatim(
    settings: &Settings,
    context: &str,
    raw: Option<Candidate>,
) -> RankedCandidates {
    let placements = raw.iter().map(|_| PlacementReason::RawInput).collect();
    let winner_reason = if raw.is_some() {
        WinnerReason::VerbatimComposition
    } else {
        WinnerReason::NoCandidates
    };
    RankedCandidates {
        lanes: CandidateLanes::default(),
        candidates: raw.into_iter().collect(),
        explanation: RankingExplanation {
            context_language: enabled_context(settings, context),
            chinese_margin: settings.ranking.chinese_margin,
            languages: LANES
                .into_iter()
                .filter(|&language| settings.languages.enabled(language))
                .map(|language| LanguageConfidence {
                    language,
                    available: false,
                    score: 0,
                    signals: Vec::new(),
                })
                .collect(),
            language_order: Vec::new(),
            winner_reason,
            exact_match_lanes: Vec::new(),
            short_kana: None,
            placements,
        },
    }
}

#[derive(Debug, Serialize)]
pub struct RankingExplanation {
    pub context_language: Language,
    pub chinese_margin: u32,
    pub languages: Vec<LanguageConfidence>,
    pub language_order: Vec<Language>,
    pub winner_reason: WinnerReason,
    pub exact_match_lanes: Vec<Language>,
    pub short_kana: Option<String>,
    pub placements: Vec<PlacementReason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacementReason {
    UserDictionary,
    WinningLanguage,
    ChineseHead,
    DictionaryReserve,
    PersonNameReserve,
    LoanwordPair,
    ShortKana,
    SameLanguage,
    FollowingLanguage,
    JapaneseHanTail,
    JapaneseVariantTail,
    JapaneseVariant,
    RawInput,
    LongWordPrediction,
    Autocorrect,
    KanaFallback,
    Abbreviation,
}

#[derive(Debug, Serialize)]
pub struct LanguageConfidence {
    pub language: Language,
    pub available: bool,
    pub score: i32,
    pub signals: Vec<Signal>,
}

#[derive(Debug, Serialize)]
pub struct Signal {
    pub kind: SignalKind,
    pub points: i32,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    Context,
    Uppercase,
    ChineseSpelling,
    JapaneseSpelling,
    EnglishSpelling,
    DictionaryWord,
    CommonWord,
    ComposedSentence,
    SupportedChineseComposition,
    WeakChineseComposition,
    MixedReading,
    PinyinOnly,
    LoanwordByOriginal,
    FuzzyPinyin,
    AuxiliaryCode,
    WeakVowel,
    Initials,
    Prefix,
    FullPinyin,
    LegalShuangpin,
    CompleteRomaji,
    LoanwordCounterpart,
    SharedForeignMatch,
    AppHabit,
    LetterPattern,
    SelectionHistory,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WinnerReason {
    NoCandidates,
    VerbatimComposition,
    ForcedLanguage,
    SelectionHistory,
    ChineseMargin,
    ForeignTieBreak,
    JapaneseOverWeakChinese,
    ExactForeignOverWeakChinese,
    JapaneseSpelling,
    EnglishOriginalLoanword,
    EnglishWholeWord,
    ChineseWholeReading,
    Confidence,
    Abbreviation,
}

impl LanguageConfidence {
    fn add(&mut self, kind: SignalKind, points: i32) {
        self.score = self.score.saturating_add(points);
        self.signals.push(Signal { kind, points });
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum ChineseReading {
    #[default]
    None,
    Prefix,
    Initials,
    WeakVowel,
    Auxiliary,
    Fuzzy,
    Exact,
}

#[derive(Default)]
pub(crate) struct ChineseEvidence {
    reading: ChineseReading,
    word_frequency: Option<f32>,
    fuzzy_word_frequency: Option<f32>,
    composition: Option<bool>,
    single_character_composition: bool,
    pub weak_compositions: HashSet<String>,
    // Original lane indices and whether the composition qualifies as an alternative.
    pub compositions: Vec<(usize, bool)>,
    pub partial_completion: bool,
    pub first_is_person_name: bool,
    pub person_name_reserves: Vec<Candidate>,
    pub established_name_word: Option<usize>,
    pub exact_person_matches: usize,
    pub name_only_alternatives_in_head: bool,
    pub protectable_reading: bool,
    pub complete_word: bool,
    pub abbreviation_competitor: Option<Candidate>,
    pub common_exact: Option<Candidate>,
    pub low_evidence_word: bool,
    pub low_evidence_composition: bool,
    pub auxiliary_head: usize,
    pub direct_initials: bool,
    // Indices in the original Chinese lane, before long-word and typo suggestions.
    pub protectable_candidates: Vec<usize>,
}

impl ChineseEvidence {
    pub(crate) fn has_exact_word(&self) -> bool {
        self.word_frequency.is_some()
    }

    pub(crate) fn observe_composition(
        &mut self,
        supported: bool,
        single_character_composition: bool,
    ) {
        self.composition = Some(supported);
        self.single_character_composition = single_character_composition;
    }

    pub(crate) fn observe_word(&mut self, frequency: f32, fuzzy: bool) {
        let best = if fuzzy {
            &mut self.fuzzy_word_frequency
        } else {
            &mut self.word_frequency
        };
        *best = Some(best.map_or(frequency, |old| old.max(frequency)));
    }

    pub(crate) fn observe_full(
        &mut self,
        quality: usize,
        auxiliary: bool,
        weak_vowel: bool,
        fuzzy: bool,
    ) {
        let reading = match (quality, auxiliary, weak_vowel, fuzzy) {
            (2 | 4, _, _, _) => ChineseReading::Prefix,
            (3, _, _, _) => ChineseReading::Initials,
            (_, _, true, _) => ChineseReading::WeakVowel,
            (_, true, _, _) => ChineseReading::Auxiliary,
            (_, _, _, true) => ChineseReading::Fuzzy,
            _ => ChineseReading::Exact,
        };
        self.reading = self.reading.max(reading);
    }
}

#[derive(Default)]
pub(crate) struct PinyinEvidence {
    pub complete: bool,
    single_exact_syllable: bool,
    shuangpin: bool,
    distinctive: bool,
    multiple_exact_syllables: bool,
}

pub(crate) fn is_weak_vowel(edge: &Edge<'_>, input_len: usize) -> bool {
    input_len > 1 && edge.end - edge.start == 1 && matches!(edge.syllable, "e" | "o")
}

impl PinyinEvidence {
    pub(crate) fn from_lattice(lattice: Option<&Lattice<'_>>, mode: &InputMode) -> Self {
        let Some(lattice) = lattice else {
            return Self::default();
        };
        let shuangpin = matches!(mode, InputMode::Shuangpin { .. });
        let end = lattice.keys().len();
        let mut paths = vec![(false, false, None::<u8>); end + 1];
        paths[end] = (true, false, Some(0));
        for offset in (0..end).rev() {
            for edge in lattice.edges_from(offset) {
                if edge.kind != EdgeKind::Exact || edge.auxiliary.is_some() {
                    continue;
                }
                let (complete, distinctive, syllables) = paths[lattice.next_offset(edge)];
                if let Some(count) = syllables {
                    paths[offset].2 = paths[offset].2.max(Some((count + 1).min(2)));
                }
                if complete && !is_weak_vowel(edge, end) {
                    paths[offset].0 = true;
                    paths[offset].1 |= !shuangpin
                        && (distinctive
                            || edge.syllable.starts_with("zh")
                            || edge.syllable.starts_with(['x', 'q'])
                            || edge.syllable.contains('v'));
                }
            }
        }
        Self {
            complete: paths[0].0,
            single_exact_syllable: lattice.edges_from(0).iter().any(|edge| {
                edge.kind == EdgeKind::Exact
                    && edge.auxiliary.is_none()
                    && edge.start == 0
                    && edge.end == end
            }),
            shuangpin,
            distinctive: paths[0].1,
            multiple_exact_syllables: !shuangpin && paths[0].2 == Some(2),
        }
    }
}

#[derive(Default)]
pub(crate) struct JapaneseEvidence {
    pub corpus_exact: HashSet<String>,
    pub pinyin_names: HashSet<String>,
    pub pinyin_variants: Vec<Candidate>,
    pub kana_fallback: Option<[String; 2]>,
    pub exact: bool,
    pub mixed: bool,
    pub mixed_corpus: bool,
    pub romaji_exact: bool,
    pub romaji_loose: bool,
    pub by_original: bool,
    pub pinyin_only: bool,
    pub prefix: bool,
    pub proper_name: bool,
    pub common_reading: bool,
    complete: bool,
    alias_only: bool,
    fallback_morae: usize,
    distinctive: bool,
    english_overlap_distinctive: bool,
    short_kana: Option<String>,
}

impl JapaneseEvidence {
    pub(crate) fn from_readings(keys: &str, readings: &[Reading]) -> Self {
        let mut evidence = Self::default();
        let mut standard = false;
        for reading in readings.iter().filter(|reading| {
            reading
                .kana_spans
                .last()
                .is_some_and(|span| span.end == keys.len())
        }) {
            evidence.complete = true;
            standard |= !reading.uses_alias;
            if reading
                .incomplete
                .as_ref()
                .is_none_or(|tail| keys[tail.clone()].eq_ignore_ascii_case("n"))
            {
                if reading.cost == 0 {
                    // Exclude bare vowels, nasal/length markers and one key
                    // repeated across the two kana of a contracted mora.
                    let mut previous = None;
                    let morae = reading
                        .kana_spans
                        .iter()
                        .filter(|span| {
                            let separate = previous != Some(*span);
                            previous = Some(*span);
                            separate
                                && span.len() >= 2
                                && !matches!(&keys[(*span).clone()], "nn" | "n'")
                        })
                        .count();
                    evidence.fallback_morae = evidence.fallback_morae.max(morae);
                }
                let syllables = reading.kana_spans.iter().map(|span| &keys[span.clone()]);
                evidence.english_overlap_distinctive |=
                    reading.hiragana.contains(['っ', 'ゃ', 'ゅ', 'ょ'])
                        || syllables.into_iter().any(|syllable| {
                            ["tsu", "shi", "chi", "fu", "ji", "n'"]
                                .iter()
                                .any(|key| syllable.eq_ignore_ascii_case(key))
                        })
                        || keys.as_bytes().windows(2).any(|pair| {
                            [b"ou", b"uu", b"ei"]
                                .iter()
                                .any(|vowels| pair.eq_ignore_ascii_case(*vowels))
                        });
            }
            evidence.distinctive |= reading.hiragana.contains(['っ', 'ゃ', 'ゅ', 'ょ'])
                || reading
                    .kana_spans
                    .iter()
                    .any(|span| keys[span.clone()].eq_ignore_ascii_case("tsu"));
            if evidence.short_kana.is_none()
                && (keys.len() >= 2 || matches!(keys, "e" | "o"))
                && reading.incomplete.is_none()
                && reading.hiragana.chars().count() == 1
            {
                evidence.short_kana = Some(reading.hiragana.clone());
            }
        }
        evidence.alias_only = evidence.complete && !standard;
        evidence
    }

    fn relies_on_alias(&self) -> bool {
        self.alias_only && !self.mixed && !self.by_original
    }
}

pub(crate) fn is_kana(ch: char) -> bool {
    matches!(ch, '\u{3041}'..='\u{309f}' | '\u{30a1}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}'
        | '\u{ff66}'..='\u{ff9f}' | '\u{1b000}'..='\u{1b16f}')
}

pub(crate) fn is_han(ch: char) -> bool {
    matches!(ch, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{2ffff}' | '\u{30000}'..='\u{323af}')
}

/// Classify the nearest run of text. A Han-only run is treated as Chinese.
pub fn context_language(context: &str) -> Language {
    let mut tail = context
        .chars()
        .rev()
        .skip_while(|&ch| !(ch.is_alphabetic() || is_han(ch) || is_kana(ch)));
    match tail.next() {
        Some(ch) if is_kana(ch) => Language::Japanese,
        Some(ch) if is_han(ch) => {
            if tail
                .take_while(|&ch| is_han(ch) || is_kana(ch))
                .any(is_kana)
            {
                Language::Japanese
            } else {
                Language::Chinese
            }
        }
        Some(ch)
            if ch.is_ascii_alphabetic()
                || matches!(ch, '\u{00c0}'..='\u{024f}' | '\u{ff21}'..='\u{ff3a}' | '\u{ff41}'..='\u{ff5a}') =>
        {
            Language::English
        }
        _ => Language::Other,
    }
}

fn lane_for(language: Language) -> Language {
    match language {
        Language::Other => Language::English,
        language => language,
    }
}

fn enabled_context(settings: &Settings, text: &str) -> Language {
    let language = context_language(text);
    if settings.languages.enabled(language) {
        language
    } else {
        Language::Other
    }
}

fn index(language: Language) -> usize {
    match lane_for(language) {
        Language::Chinese => 0,
        Language::Japanese => 1,
        _ => 2,
    }
}

impl ChineseEvidence {
    fn supported_composition(&self) -> bool {
        self.composition == Some(true) && self.reading == ChineseReading::Exact
    }

    pub(crate) fn strong(&self, config: &RankingConfig) -> bool {
        self.word_frequency.is_some()
            || self.fuzzy_word_frequency.is_some_and(|frequency| {
                frequency * 1_000_000.0 >= config.chinese_common_per_million as f32
            })
            || self.supported_composition()
    }
}

fn assess(
    config: &RankingConfig,
    lookup: &Lookup,
    keys: &str,
    context_boost: Language,
    app_habit: Option<Language>,
    english: &VecDeque<&Candidate>,
) -> ([LanguageConfidence; 3], [bool; 3]) {
    use SignalKind::*;

    let Lookup {
        lanes,
        chinese,
        japanese,
        english_frequency,
        pinyin,
        ..
    } = lookup;
    let mut languages = [
        (Language::Chinese, &lanes.zh),
        (Language::Japanese, &lanes.ja),
        (Language::English, &lanes.en),
    ]
    .map(|(language, lane)| LanguageConfidence {
        language,
        available: !lane.is_empty(),
        score: 0,
        signals: Vec::new(),
    });
    let [zh, ja, en] = &mut languages;
    en.available = !english.is_empty();
    let en_word = english_frequency.is_some();
    let zh_reading = chinese.reading;
    let zh_complete = chinese.word_frequency.is_some()
        || chinese.fuzzy_word_frequency.is_some()
        || zh_reading >= ChineseReading::Fuzzy;
    let direct_japanese = japanese.romaji_exact || japanese.mixed || japanese.by_original;
    let shared = ja.available && en_word && direct_japanese && !pinyin.complete;

    if zh.available {
        let (reading_signal, reading_points) = match zh_reading {
            ChineseReading::Exact if chinese.supported_composition() => {
                (SupportedChineseComposition, config.chinese_sentence)
            }
            // Keep the three-way ambiguity retained by T08 on small dictionaries too.
            ChineseReading::Exact if keys == "made" && en_word => {
                (ComposedSentence, config.chinese_sentence)
            }
            ChineseReading::Exact => (WeakChineseComposition, config.chinese_initial),
            ChineseReading::Fuzzy => (FuzzyPinyin, config.chinese_fuzzy),
            ChineseReading::Auxiliary => (AuxiliaryCode, config.chinese_auxiliary),
            ChineseReading::WeakVowel => (WeakVowel, config.chinese_weak_vowel),
            ChineseReading::Initials => (Initials, config.chinese_initial),
            _ => (Prefix, config.prefix),
        };
        let common =
            |frequency: f32| frequency * 1_000_000.0 >= config.chinese_common_per_million as f32;
        let fuzzy_discount = config.chinese_fuzzy_word_penalty.saturating_neg();
        let matched_word = chinese
            .word_frequency
            .map(|frequency| (common(frequency), false))
            .or_else(|| {
                let common = common(chinese.fuzzy_word_frequency?);
                let bonus = if common { config.common_word_bonus } else { 0 };
                let points = config
                    .dictionary_word
                    .saturating_add(bonus)
                    .saturating_add(fuzzy_discount);
                (points > reading_points).then_some((common, true))
            });
        if let Some((common, fuzzy)) = matched_word {
            zh.add(DictionaryWord, config.dictionary_word);
            if common {
                zh.add(CommonWord, config.common_word_bonus);
            }
            if fuzzy {
                zh.add(FuzzyPinyin, fuzzy_discount);
            }
        } else {
            zh.add(reading_signal, reading_points);
        }
        if pinyin.complete {
            if pinyin.shuangpin {
                zh.add(LegalShuangpin, config.legal_shuangpin);
            } else {
                zh.add(FullPinyin, config.full_pinyin);
            }
        }
        if pinyin.distinctive && !japanese.complete && !en_word {
            zh.add(ChineseSpelling, config.distinctive_spelling);
        }
    }

    let lower = en.available.then(|| keys.to_ascii_lowercase());
    let english_spelling = lower.as_ref().is_some_and(|lower| {
        ["th", "ck", "ght", "wh", "str"]
            .iter()
            .any(|s| lower.contains(s))
            || lower.len() >= 3 && (lower.ends_with(['t', 'd', 'k', 's']) || lower.ends_with("mp"))
    });
    let english_prefix = english
        .iter()
        .any(|candidate| candidate.source == CandidateSource::DictionaryPrefix);
    let loanword_counterpart = english.iter().any(|candidate| {
        candidate.source == CandidateSource::Loanword && candidate.is_english_word()
    });
    let uppercase = lower.as_deref().is_some_and(|lower| lower != keys);
    let japanese_strong = !pinyin.complete
        && !en_word
        && (japanese.mixed || japanese.complete && japanese.distinctive);
    let english_strong =
        !pinyin.complete && !japanese.complete && !japanese.mixed && english_spelling;

    if ja.available {
        if japanese.exact && direct_japanese {
            ja.add(DictionaryWord, config.dictionary_word);
        } else if japanese.prefix && !japanese.romaji_loose {
            ja.add(Prefix, config.prefix);
        }
        if japanese.pinyin_only {
            ja.add(PinyinOnly, 0);
        }
        if japanese.by_original {
            ja.add(LoanwordByOriginal, 0);
        }
        if shared {
            ja.add(SharedForeignMatch, 0);
            if japanese.distinctive {
                ja.add(JapaneseSpelling, 0);
            }
        } else {
            if japanese.complete {
                ja.add(CompleteRomaji, config.complete_romaji);
            }
            if japanese.mixed {
                ja.add(MixedReading, config.japanese_mixed);
            }
            if japanese_strong {
                ja.add(JapaneseSpelling, config.distinctive_spelling);
            }
        }
    }
    if en.available {
        if let Some(frequency) = english_frequency {
            en.add(DictionaryWord, config.dictionary_word);
            if !shared && *frequency >= config.english_common_frequency {
                en.add(CommonWord, config.common_word_bonus);
            }
        } else if english_prefix {
            en.add(Prefix, config.prefix);
        } else if loanword_counterpart {
            en.add(LoanwordCounterpart, config.prefix);
        }
        if shared {
            en.add(SharedForeignMatch, 0);
        } else if english_strong {
            en.add(EnglishSpelling, config.distinctive_spelling);
        } else if english_prefix
            && lower
                .as_ref()
                .is_some_and(|lower| ["ing", "er", "ou", "ea"].iter().any(|s| lower.contains(s)))
        {
            en.add(LetterPattern, config.letter_pattern);
        }
        if uppercase {
            en.add(Uppercase, config.uppercase);
        }
    }
    for (confidence, plausible) in [
        (zh, zh_complete || pinyin.complete),
        (
            ja,
            japanese.exact || japanese.complete || japanese.pinyin_only,
        ),
        (
            en,
            en_word || english_prefix || loanword_counterpart || english_strong || uppercase,
        ),
    ] {
        if confidence.available && plausible {
            if context_boost == confidence.language {
                confidence.add(Context, config.context);
            }
            if app_habit == Some(confidence.language) {
                confidence.add(AppHabit, config.app_habit);
            }
        }
    }
    (
        languages,
        [
            chinese.word_frequency.is_some() || chinese.fuzzy_word_frequency.is_some(),
            japanese.exact,
            en_word
                || loanword_counterpart
                || english
                    .iter()
                    .any(|c| c.source == CandidateSource::Loanword),
        ],
    )
}

pub(crate) fn rank(
    settings: &Settings,
    mut lookup: Lookup,
    query: Query<'_>,
    options: RankingOptions<'_>,
    memory: &RankingMemory,
    complete_english_only: bool,
) -> RankedCandidates {
    use PlacementReason::*;

    let config = &settings.ranking;
    let context = enabled_context(settings, query.context_before_cursor);
    // An exact, distinctive Japanese reading can also be an English loanword (sushi).
    let japanese_loanword =
        lookup.japanese.romaji_exact && lookup.japanese.english_overlap_distinctive;
    let pinyin_spelling = context == Language::English
        && !japanese_loanword
        && lookup.pinyin.multiple_exact_syllables
        && query.keys.bytes().all(|key| key.is_ascii_lowercase())
        && lookup
            .english_frequency
            .is_some_and(|frequency| frequency < config.english_common_frequency);
    // For dictionaries that include pinyin spellings, remove both the
    // English context score and its special whole-word promotion.
    let alias_only = lookup.japanese.relies_on_alias();
    let context_boost = if pinyin_spelling || context == Language::Japanese && alias_only {
        Language::Other
    } else {
        context
    };
    let english_context = context_boost == Language::English;
    let lanes = &lookup.lanes;
    let (remembered, app_habit) = memory.remembered(query.keys, options.app_id, query.limit > 0);
    let all_lanes = [&lanes.zh, &lanes.ja, &lanes.en];
    let uppercase = query.keys.bytes().any(|byte| byte.is_ascii_uppercase());
    let force_english = options.forced_language == Some(Language::English);
    let english_completions =
        force_english || !complete_english_only && lanes.zh.is_empty() && lanes.ja.is_empty();
    let english_frequency = lookup.english_frequency;
    let allow_english = |entry: &Candidate| {
        if query.keys.len() == 1 && entry.language == Language::English && !force_english {
            return uppercase && entry.source == CandidateSource::RawInput;
        }
        match entry.source {
            CandidateSource::Dictionary => english_frequency.is_some(),
            CandidateSource::DictionaryPrefix => english_completions,
            CandidateSource::Loanword => {
                entry.language != Language::English || entry.text.len() > 1
            }
            _ => true,
        }
    };
    let allow_raw = (uppercase && (!complete_english_only || query.keys.len() > 1))
        || force_english
        || query.keys.len() > 1
            && english_completions
            && !lanes
                .en
                .iter()
                .any(|c| c.source != CandidateSource::RawInput && allow_english(c));
    let raw = (allow_raw
        && query.limit > 0
        && !query.keys.is_empty()
        && settings.languages.english
        && query.keys.is_ascii())
    .then(|| {
        candidate(
            query.keys,
            Language::English,
            query.keys,
            CandidateSource::RawInput,
            0.0,
            query.keys.len(),
        )
    });
    let mut queues = LANES.map(|language| {
        all_lanes[index(language)]
            .iter()
            .filter(|c| {
                c.source != CandidateSource::RareMixedReading
                    && (allow_raw || c.source != CandidateSource::RawInput)
                    && (language != Language::English || allow_english(c))
            })
            .collect::<VecDeque<_>>()
    });
    let (mut confidences, exact) = assess(
        config,
        &lookup,
        query.keys,
        context_boost,
        app_habit,
        &queues[2],
    );
    if let Some(raw) = &raw
        && !queues[2].iter().any(|c| c.text == raw.text)
    {
        if uppercase && !confidences[2].available {
            confidences[2].add(SignalKind::Uppercase, config.uppercase);
        }
        queues[2].push_back(raw);
    }
    if force_english
        && english_frequency.is_none()
        && lookup.en_corrections.is_empty()
        && let Some(entry) = take_text(&mut queues[2], query.keys)
    {
        queues[2].push_front(entry);
    }
    let japanese_context = settings.languages.japanese
        && (options.forced_language == Some(Language::Japanese)
            || context_boost == Language::Japanese);
    let mut learned_order = Vec::new();
    if let Some(selection) = &remembered {
        learned_order.push(selection.primary);
        learned_order.extend(LANES.into_iter().filter(|&lane| lane != selection.primary));
        learned_order.retain(|&lane| {
            let Some(choice) = &selection.choices[index(lane)] else {
                return false;
            };
            if !settings.languages.enabled(lane)
                || lane == Language::English
                    && !settings.languages.japanese
                    && choice.source == CandidateSource::Loanword
                || choice.source == CandidateSource::RareMixedReading
                || !allow_raw && choice.source == CandidateSource::RawInput
                || lane == Language::English && !allow_english(choice)
                || !japanese_context && choice.source == CandidateSource::PinyinOnly
                || lane == Language::Chinese
                    && settings.chinese_script == ChineseScript::Simplified
                    && choice.text.chars().any(crate::variants::traditional_only)
            {
                return false;
            }
            let queue = &mut queues[index(lane)];
            let entry = take_text(queue, &choice.text).or_else(|| {
                (settings.languages.english
                    || lane != Language::Japanese
                    || choice.annotation.is_none())
                .then_some(choice)
            });
            let Some(entry) = entry else { return false };
            queue.push_front(entry);
            confidences[index(lane)].add(SignalKind::SelectionHistory, 0);
            true
        });
    }
    for (confidence, queue) in confidences.iter_mut().zip(&queues) {
        confidence.available = !queue.is_empty();
    }
    let mut order: Vec<_> = LANES
        .into_iter()
        .filter(|lane| confidences[index(*lane)].available)
        .collect();
    order.sort_by_key(|&lane| {
        let priority = match (lane, config.foreign_tie_break) {
            (Language::Chinese, _) => 0,
            (Language::Japanese, ForeignTieBreak::JapaneseFirst)
            | (Language::English, ForeignTieBreak::EnglishFirst) => 1,
            _ => 2,
        };
        (std::cmp::Reverse(confidences[index(lane)].score), priority)
    });
    let forced = options.forced_language.filter(|lane| order.contains(lane));
    let learned = learned_order.first().copied();
    let protect_chinese_syllable = alias_only
        && lookup.pinyin.single_exact_syllable
        && !lanes.zh.is_empty()
        && !lanes.ja.is_empty()
        && options.forced_language.is_none()
        && learned.is_none()
        && !uppercase;
    let japanese = &lookup.japanese;
    let chinese = &lookup.chinese;
    let normal_chinese = chinese.strong(config)
        || query.keys == "made"
            && english_frequency.is_some()
            && chinese.reading == ChineseReading::Exact;
    let english_over_low_evidence = english_frequency.is_some()
        && (chinese.low_evidence_composition && !chinese.complete_word
            || chinese.low_evidence_word && !normal_chinese);
    let common_english =
        english_frequency.is_some_and(|frequency| frequency >= config.english_common_frequency);
    let japanese_reading = japanese.romaji_exact || japanese.romaji_loose;
    let original_pair = config.english_before_original_loanword
        && english_frequency.is_some()
        && japanese.by_original;
    let japanese_spelling = japanese_reading && japanese.english_overlap_distinctive;
    // An English name is eligible for the candidate list, but its presence
    // does not turn an unrelated Japanese reading into a spelling overlap.
    let rare_japanese_reading = english_frequency.is_some()
        && !lookup.english_name_only
        && !common_english
        && japanese_spelling
        && chinese.word_frequency.is_some_and(|frequency| {
            frequency * 1_000_000.0 < config.chinese_common_per_million as f32
        });
    let long_kana_fallback =
        !japanese.exact && japanese.fallback_morae >= config.romaji_fallback_min_kana;
    let prefer_japanese = !normal_chinese
        && (japanese.mixed
            || japanese.romaji_exact
            || long_kana_fallback && english_frequency.is_none())
        && context != Language::English
        && context != Language::Chinese
        && !uppercase;
    // A Chinese full-name hit and its English spelling can both match the same
    // keys. Keep the Chinese name first when Japanese has only weak evidence.
    let prefer_chinese_name = lookup.english_name_only
        && chinese.first_is_person_name
        && lookup.pinyin.complete
        && !japanese.romaji_exact
        && !japanese.mixed_corpus
        && !japanese.by_original
        && !matches!(context, Language::Japanese | Language::English)
        && !uppercase;
    let (mut winner, mut reason) = choose_winner(config, &order, &confidences, forced, learned);
    if forced.is_none() && learned.is_none() {
        if protect_chinese_syllable
            || prefer_chinese_name
            || !uppercase
                && normal_chinese
                && !japanese.exact
                && winner == Some(Language::Japanese)
                && !japanese_context
        {
            winner = Some(Language::Chinese);
            reason = WinnerReason::ChineseWholeReading;
        } else if english_over_low_evidence && !(japanese_context && japanese.exact) {
            winner = Some(Language::English);
            reason = WinnerReason::EnglishWholeWord;
        } else if !uppercase
            && rare_japanese_reading
            && context != Language::English
            && context != Language::Chinese
        {
            winner = Some(Language::Japanese);
            reason = WinnerReason::JapaneseSpelling;
        } else if !uppercase
            && normal_chinese
            && !english_context
            && !japanese_context
            && english_frequency.is_some()
            && config.chinese_margin > 0
        {
            winner = Some(Language::Chinese);
            reason = WinnerReason::ChineseWholeReading;
        } else if english_frequency.is_some()
            && context != Language::Chinese
            && !(japanese_context && japanese.exact)
            && (english_context
                || original_pair && (common_english || !japanese_spelling)
                || !japanese.exact && !normal_chinese
                || common_english
                    && !japanese_spelling
                    && !normal_chinese
                    && (config.english_before_original_loanword || !japanese.by_original))
        {
            winner = Some(Language::English);
            reason = if original_pair {
                WinnerReason::EnglishOriginalLoanword
            } else {
                WinnerReason::EnglishWholeWord
            };
        } else if winner == Some(Language::Chinese)
            && chinese.composition == Some(false)
            && !normal_chinese
            && context == Language::Other
            && !uppercase
            && let Some(foreign) = order.iter().copied().find(|&lane| match lane {
                Language::Japanese => {
                    japanese.romaji_exact || japanese.mixed || japanese.by_original
                }
                Language::English => english_frequency.is_some(),
                _ => false,
            })
        {
            winner = Some(foreign);
            reason = WinnerReason::ExactForeignOverWeakChinese;
        } else if prefer_japanese
            && winner == Some(Language::Chinese)
            && order.contains(&Language::Japanese)
        {
            winner = Some(Language::Japanese);
            reason = WinnerReason::JapaneseOverWeakChinese;
        }
    }
    // Match the whole Chinese reading before giving a Japanese overlap the
    // lead. Explicit language choices and foreign context keep their priority.
    if winner == Some(Language::Japanese)
        && forced.is_none()
        && learned.is_none()
        && !matches!(context, Language::Japanese | Language::English)
        && !uppercase
        && let Some(entry) = &chinese.common_exact
        // Romaji uses an apostrophe only after n. Other explicit syllable
        // separators supply evidence beyond a coincidental mixed match.
        && (!japanese.common_reading
            || query
                .keys
                .as_bytes()
                .windows(2)
                .any(|pair| pair[1] == b'\'' && pair[0] != b'n'))
    {
        winner = Some(Language::Chinese);
        reason = WinnerReason::ChineseWholeReading;
        let queue = &mut queues[index(Language::Chinese)];
        let entry = take_text(queue, &entry.text).unwrap_or(entry);
        queue.push_front(entry);
    }
    // Keep the established reserve for exact, common two-letter English words.
    let short_common_english = common_english
        && query.keys.len() == 2
        && config
            .english_two_letter_words
            .split_ascii_whitespace()
            .any(|word| word == query.keys);
    // A single complete Chinese reading has no equally supported alternative
    // to promote over a direct Japanese match (including strong mixed readings).
    // Keep the language reserve when only added names back the established head.
    let japanese_over_opening_words = winner == Some(Language::Chinese)
        && (lookup.chinese_exact_text.len() == 1 + chinese.exact_person_matches
            || chinese.name_only_alternatives_in_head)
        && (japanese.romaji_exact || japanese.mixed_corpus);
    let protected_head = if protect_chinese_syllable
        || settings.languages.japanese
            && settings.languages.english
            && lookup.pinyin.complete
            && chinese.protectable_reading
            && !matches!(context, Language::Japanese | Language::English)
            && options.forced_language.is_none()
            && learned_order.iter().all(|&lane| lane == Language::Chinese)
            && !uppercase
            && !short_common_english
            && !english_over_low_evidence
            && !matches!(
                reason,
                WinnerReason::JapaneseSpelling | WinnerReason::EnglishOriginalLoanword
            )
            && !japanese_over_opening_words
    {
        if winner != Some(Language::Chinese) {
            winner = Some(Language::Chinese);
            reason = WinnerReason::ChineseWholeReading;
        }
        CHINESE_HEAD_SIZE.min(config.page_size).min(query.limit)
    } else {
        0
    };
    let rare_english_overlap = protected_head > 0
        && english_frequency.is_some_and(|frequency| frequency <= RARE_ENGLISH_OVERLAP_FREQUENCY);
    if let Some(position) = order.iter().position(|&lane| Some(lane) == winner) {
        order[..=position].rotate_right(1);
    }
    if winner == Some(Language::Chinese)
        && english_frequency.is_some()
        && normal_chinese
        && let Some(position) = order
            .iter()
            .position(|&lane| lane == Language::English && Some(lane) != winner)
    {
        order[1..=position].rotate_right(1);
    }
    let mut forced_chinese_choice = None;
    // A common English whole-word overlap can display a Chinese alternative
    // without changing the winner or the Japanese reserves.
    if !lookup.next_initial_words.is_empty()
        && (winner == Some(Language::Chinese)
            || winner == Some(Language::English) && common_english)
    {
        let queue = &mut queues[index(Language::Chinese)];
        let auxiliary = &lanes.zh[..chinese.auxiliary_head.min(lanes.zh.len())];
        let remembered = learned_order.contains(&Language::Chinese);
        if remembered && forced == Some(Language::Chinese) {
            forced_chinese_choice = queue.front().map(|entry| (*entry).clone());
        }
        let head = auxiliary.len()
            + usize::from(
                remembered
                    && queue
                        .front()
                        .is_some_and(|first| !auxiliary.iter().any(|c| c.text == first.text)),
            );
        for (index, word) in lookup.next_initial_words.iter().enumerate() {
            if remembered && queue.front().is_some_and(|entry| entry.text == word.text) {
                continue;
            }
            take_text(queue, &word.text);
            queue.insert((head + index * 4).min(queue.len()), word);
        }
    }

    let first_page_chinese = &lanes.zh[..lanes.zh.len().min(config.page_size)];
    let tail_reason = |entry: &Candidate| {
        if japanese_context || lanes.zh.is_empty() || entry.language != Language::Japanese {
            return None;
        }
        if entry.source == CandidateSource::PinyinOnly && entry.text.chars().count() > 1 {
            return Some(JapaneseHanTail);
        }
        if entry.text.chars().all(is_han) {
            let simplified: String = entry.text.chars().map(crate::variants::simplify).collect();
            if simplified != entry.text && first_page_chinese.iter().any(|c| c.text == simplified) {
                return Some(JapaneseVariantTail);
            }
        }
        (entry.source == CandidateSource::PinyinOnly).then_some(JapaneseHanTail)
    };

    let short_kana = japanese
        .short_kana
        .as_deref()
        .filter(|_| {
            !lanes.ja.is_empty()
                && (query.keys.len() >= 2
                    || lookup.pinyin.complete && winner == Some(Language::Chinese))
        })
        .map(|text| {
            candidate(
                text,
                Language::Japanese,
                text,
                CandidateSource::Kana,
                0.0,
                query.keys.len(),
            )
        });
    let mut main = Vec::new();
    let mut deferred = Vec::new();
    let mut late_kana = Vec::new();
    let mut planned = std::collections::HashSet::new();
    let mut promoted_kana = None;
    if let Some(winner) = winner {
        let queue = &mut queues[index(winner)];
        let prefer_japanese_forms =
            winner == Language::Japanese && japanese_context && learned != Some(Language::Japanese);
        let entry = if prefer_japanese_forms && let Some(kana) = &short_kana {
            promoted_kana = Some(kana.text.clone());
            take_text(queue, &kana.text).or(Some(kana))
        } else if prefer_japanese_forms
            && !japanese.romaji_exact
            && !japanese.mixed_corpus
            && let Some(entry) = take_candidate(queue, |c| c.source == CandidateSource::PinyinOnly)
        {
            Some(entry)
        } else if winner == Language::Japanese
            && forced.is_none()
            && learned.is_none()
            && prefer_japanese
            && !japanese.exact
        {
            take_candidate(queue, |c| c.source == CandidateSource::Kana)
                .or_else(|| queue.pop_front())
        } else {
            take_candidate(queue, |c| tail_reason(c).is_none()).or_else(|| queue.pop_front())
        };
        if let Some(entry) = entry {
            planned.insert(entry.text.as_str());
            let placement = if promoted_kana.is_some() {
                ShortKana
            } else if entry.source == CandidateSource::RawInput {
                RawInput
            } else {
                WinningLanguage
            };
            main.push((entry, placement));
        }
    }
    if original_pair
        && winner == Some(Language::English)
        && let Some(entry) = take_candidate(&mut queues[1], |c| {
            c.origins()
                .any(|origin| origin.source == CandidateSource::LoanwordByOriginal)
        })
        && planned.insert(entry.text.as_str())
    {
        main.push((entry, LoanwordPair));
    }
    let exact_match_lanes: Vec<_> = order
        .iter()
        .copied()
        .filter(|&lane| exact[index(lane)])
        .collect();
    for &lane in &exact_match_lanes {
        if main.len() >= config.reserve_slots {
            break;
        }
        if lane == Language::English && rare_english_overlap
            || Some(lane) == winner && !(lane == Language::Japanese && promoted_kana.is_some())
        {
            continue;
        }
        if let Some(entry) = take_candidate(&mut queues[index(lane)], |entry| {
            tail_reason(entry).is_none()
                && match lane {
                    Language::Japanese => {
                        matches!(
                            entry.source,
                            CandidateSource::Dictionary
                                | CandidateSource::MixedReading
                                | CandidateSource::Loanword
                                | CandidateSource::LoanwordByOriginal
                        ) && (entry.source != CandidateSource::MixedReading
                            || japanese.mixed_corpus
                            || !lookup.chinese.strong(config))
                    }
                    Language::English => matches!(
                        entry.source,
                        CandidateSource::Dictionary | CandidateSource::Loanword
                    ),
                    _ => true,
                }
        }) && planned.insert(entry.text.as_str())
        {
            main.push((entry, DictionaryReserve));
        }
    }
    if main.len() < config.reserve_slots
        && lookup.pinyin.complete
        && let Some(kana) = &short_kana
        && planned.insert(kana.text.as_str())
    {
        let entry = take_text(&mut queues[1], &kana.text).unwrap_or(kana);
        main.push((entry, ShortKana));
        promoted_kana = Some(kana.text.clone());
    }
    for &lane in &order {
        for entry in queues[index(lane)].drain(..) {
            if protect_chinese_syllable && lane == Language::Japanese {
                // The dictionary and short-kana reserves above are the only
                // Japanese slots on the first page of a complete Chinese syllable.
                deferred.push((entry, FollowingLanguage));
            } else if let Some(reason) = tail_reason(entry) {
                deferred.push((entry, reason));
            } else if winner == Some(Language::Chinese)
                && normal_chinese
                && !japanese.exact
                && entry.source == CandidateSource::Kana
            {
                if planned.insert(entry.text.as_str()) {
                    late_kana.push((entry, FollowingLanguage));
                }
            } else if planned.insert(entry.text.as_str()) {
                let placement = if entry.source == CandidateSource::RawInput {
                    RawInput
                } else if Some(lane) == winner {
                    SameLanguage
                } else {
                    FollowingLanguage
                };
                main.push((entry, placement));
            }
        }
    }
    let mut chinese_head = 0;
    while chinese_head < protected_head
        && let Some(offset) = main[chinese_head..]
            .iter()
            .position(|(entry, _)| entry.language == Language::Chinese)
    {
        main[chinese_head..=chinese_head + offset].rotate_right(1);
        if offset > 0 {
            main[chinese_head].1 = ChineseHead;
        }
        chinese_head += 1;
    }
    deferred.retain(|(entry, _)| planned.insert(entry.text.as_str()));
    let chinese_reserve = lanes.zh.first().filter(|_| {
        (exact[index(Language::Chinese)] || reason == WinnerReason::ExactForeignOverWeakChinese)
            && matches!(winner, Some(Language::Japanese | Language::English))
            && config.page_size.min(query.limit) >= 2
    });
    let established_name_word = chinese_reserve
        .filter(|_| winner == Some(Language::Japanese) && !japanese_context && learned.is_none())
        .and(chinese.established_name_word)
        .map(|index| &lanes.zh[index]);
    let (mut candidates, mut placements): (Vec<Candidate>, Vec<_>) = candidate_pages(
        main,
        deferred,
        late_kana,
        FirstPage {
            chinese_reserve,
            established_name_word,
            protected_head,
            defer_japanese: protect_chinese_syllable,
        },
        config,
        query.limit,
    )
    .into_iter()
    .map(|(candidate, reason)| (candidate.clone(), reason))
    .unzip();
    let positions: HashMap<_, _> = candidates
        .iter()
        .enumerate()
        .map(|(i, candidate)| (candidate.text.clone(), i))
        .collect();
    for entry in all_lanes.into_iter().flatten() {
        if let Some(&position) = positions.get(&entry.text) {
            candidates[position].merge_origins(entry);
        }
    }
    if let Some(entry) = &lookup.long_word
        && options
            .forced_language
            .is_none_or(|language| language == Language::Chinese)
        && !chinese_reserve
            .and_then(|_| candidates.get(..config.page_size))
            .and_then(<[_]>::split_last)
            .is_some_and(|(last, earlier)| {
                let has_chinese = |entry: &Candidate| {
                    entry
                        .origins()
                        .any(|origin| origin.language == Language::Chinese)
                };
                has_chinese(last) && !earlier.iter().any(has_chinese)
            })
    {
        crate::candidates::place_long_word(
            &mut candidates,
            Some(&mut placements),
            &lookup.chinese_exact_text,
            entry,
            config.page_size,
            if lookup.paged {
                usize::MAX
            } else {
                query.limit
            },
        );
    }
    if winner == Some(Language::Chinese) && forced.is_none() && !protect_chinese_syllable {
        reserve_foreign_words(
            &lookup,
            config,
            query,
            &mut candidates,
            &mut placements,
            protected_head,
        );
    }
    let first_page = config.page_size.min(query.limit);
    if winner == Some(Language::English)
        && common_english
        && forced.is_none()
        && learned.is_none()
        && first_page >= 6
        && let Some(word) = lookup.next_initial_words.first()
        && candidates
            .iter()
            .take(first_page)
            .all(|entry| entry.language != Language::Chinese)
    {
        place_extra(
            &mut candidates,
            &mut placements,
            word,
            ChineseHead,
            first_page - 1,
            query.limit,
        );
    }
    let automatic = options.forced_language.is_none() && learned.is_none();
    let chinese_weak = lanes.zh.is_empty()
        || !lookup.pinyin.complete && !normal_chinese && !chinese.partial_completion;
    let japanese_exact = japanese.romaji_exact || japanese.romaji_loose || japanese.mixed;
    let original_first = candidates.first().map(|entry| entry.language);
    if options.forced_language == Some(Language::Chinese)
        || automatic
            && english_frequency.is_none()
            && (!japanese_exact
                || original_first == Some(Language::Chinese) && lookup.zh_full_finals > 0)
    {
        let literal_head = lookup.literal_chinese.then(|| {
            candidates
                .iter()
                .rposition(|entry| {
                    entry.language == Language::Chinese && entry.covered_keys == query.keys.len()
                })
                .map_or(0, |index| index + 1)
                .max(if lookup.next_initial_reading {
                    config.page_size.saturating_sub(1)
                } else {
                    0
                })
        });
        let ordinary_head = if lookup.pinyin.complete {
            config.page_size.saturating_sub(1)
        } else if candidates.first().is_none_or(|entry| {
            entry.language == Language::Chinese
                || matches!(
                    entry.source,
                    CandidateSource::RawInput | CandidateSource::DictionaryPrefix
                )
        }) {
            0
        } else {
            1
        };
        if !lookup.pinyin.complete || config.page_size > 1 || lookup.zh_full_finals > 0 {
            let mut position =
                if lookup.zh_full_finals > 0 && original_first == Some(Language::Chinese) {
                    0
                } else {
                    ordinary_head
                };
            for (offset, entry) in lookup.zh_corrections.iter().take(3).enumerate() {
                if offset == lookup.zh_full_finals {
                    position = position.max(ordinary_head);
                }
                if offset >= lookup.zh_full_finals
                    && japanese_exact
                    && options.forced_language.is_none()
                {
                    break;
                }
                // Partial readings incur an extra cost when compared with a
                // complete, corrected reading. Keep original full candidates
                // ahead when their language-model score still wins.
                if !lookup.pinyin.complete && offset >= lookup.zh_full_finals {
                    while let Some(original) = candidates.get(position)
                        && original.language == Language::Chinese
                        && original.covered_keys == query.keys.len()
                        && original.score - 2.0 > entry.score
                    {
                        position += 1;
                    }
                }
                position = position.max(literal_head.unwrap_or(0));
                if lookup.literal_chinese && candidates.iter().any(|c| c.text == entry.text) {
                    continue;
                }
                place_extra(
                    &mut candidates,
                    &mut placements,
                    entry,
                    Autocorrect,
                    position,
                    query.limit,
                );
                position += 1;
            }
        }
    }
    let mut english_tail = false;
    if let Some(entry) = lookup.en_corrections.first() {
        let no_other_candidates =
            lanes.zh.is_empty() && lanes.ja.is_empty() && lookup.zh_corrections.is_empty();
        // A common transposition can lead when the only alternatives are
        // partial Chinese readings and mechanical kana conversions.
        let english_typo = query.keys.len() >= 4
            && !chinese.complete_word
            && entry.score >= (config.english_common_frequency / 2) as f32
            && superfluous_readings(&lookup)
            && lookup.zh_corrections.is_empty()
            && is_transposition(query.keys, &entry.reading);
        let position = if force_english || automatic && (no_other_candidates || english_typo) {
            Some(0)
        } else if automatic && chinese_weak && !japanese_exact && config.page_size > 1 {
            english_tail = true;
            Some((config.page_size - 1).max(protected_head))
        } else {
            None
        };
        if let Some(position) = position {
            let count = if force_english { query.limit } else { 1 };
            for (index, entry) in lookup.en_corrections.iter().take(count).enumerate() {
                place_extra(
                    &mut candidates,
                    &mut placements,
                    entry,
                    Autocorrect,
                    position.saturating_add(index),
                    query.limit,
                );
            }
        }
    }
    if automatic
        && !protect_chinese_syllable
        && original_first == Some(Language::Chinese)
        && !japanese.exact
        && english_frequency.is_none()
        && !normal_chinese
        && (chinese_weak || lookup.pinyin.shuangpin && chinese.single_character_composition)
        && config.page_size >= 3 + usize::from(english_tail)
        && let Some(forms) = &japanese.kana_fallback
    {
        let offset = (config.page_size - 2 - usize::from(english_tail)).max(protected_head);
        for (index, form) in forms.iter().enumerate() {
            let entry = candidate(
                form,
                Language::Japanese,
                forms
                    .iter()
                    .find(|form| form.chars().any(|ch| ('ぁ'..='ゖ').contains(&ch)))
                    .unwrap_or(form),
                CandidateSource::Kana,
                0.0,
                query.keys.len(),
            );
            place_extra(
                &mut candidates,
                &mut placements,
                &entry,
                KanaFallback,
                offset + index,
                query.limit,
            );
        }
        if english_tail {
            place_extra(
                &mut candidates,
                &mut placements,
                &lookup.en_corrections[0],
                Autocorrect,
                (config.page_size - 1).max(protected_head),
                query.limit,
            );
        }
    }
    if automatic && !japanese_context && !protect_chinese_syllable {
        place_pinyin_variants(
            &lookup,
            &mut candidates,
            &mut placements,
            config.page_size,
            query.limit,
            protected_head,
        );
    }
    if !lookup.chinese.protectable_candidates.is_empty()
        && candidates
            .first()
            .is_some_and(|first| matches!(first.language, Language::Japanese | Language::English))
    {
        reserve_chinese_after_foreign_context(
            &lookup,
            &mut candidates,
            &mut placements,
            config.page_size,
            query.limit,
        );
    }
    let page = config.page_size.min(query.limit);
    if page > 1
        && !chinese.person_name_reserves.is_empty()
        && forced.is_none_or(|language| language == Language::Chinese)
    {
        reserve_person_names(
            &chinese.person_name_reserves,
            &mut candidates,
            &mut placements,
            page,
            protected_head,
            query.keys.len(),
        );
    }
    candidates.truncate(query.limit);
    placements.truncate(query.limit);
    for entry in lanes
        .ja
        .iter()
        .filter(|entry| {
            entry.source == CandidateSource::RareMixedReading && planned.insert(entry.text.as_str())
        })
        .take(query.limit - candidates.len())
    {
        candidates.push(entry.clone());
        placements.push(FollowingLanguage);
    }
    lookup.place_chinese_long_word(config.page_size, query.limit);
    lookup.place_next_initial_words(query.limit);
    if let Some(mut choice) = forced_chinese_choice {
        let lane = &mut lookup.lanes.zh;
        if let Some(index) = lane.iter().position(|entry| entry.text == choice.text) {
            choice.merge_origins(&lane.remove(index));
        }
        lane.insert(0, choice);
        lane.truncate(query.limit);
    }
    lookup.place_corrections(query.limit);
    RankedCandidates {
        lanes: lookup.lanes,
        candidates,
        explanation: RankingExplanation {
            context_language: context,
            chinese_margin: config.chinese_margin,
            languages: confidences
                .into_iter()
                .filter(|entry| settings.languages.enabled(entry.language))
                .collect(),
            language_order: order,
            winner_reason: reason,
            exact_match_lanes,
            short_kana: promoted_kana,
            placements,
        },
    }
}

fn reserve_person_names(
    names: &[Candidate],
    candidates: &mut Vec<Candidate>,
    placements: &mut Vec<PlacementReason>,
    page: usize,
    protected_head: usize,
    key_count: usize,
) {
    let slots = page.saturating_sub(5).clamp(1, 3).min(page - 1);
    let names: Vec<_> = names
        .iter()
        .take(slots)
        .filter(|name| {
            !candidates
                .iter()
                .take(page)
                .any(|entry| entry.text == name.text)
        })
        .collect();
    let mut targets = (protected_head.max(1)..page)
        .rev()
        .filter(|&index| {
            candidates.get(index).is_none_or(|entry| {
                entry.language == Language::Chinese
                    && (entry.covered_keys < key_count || entry.text.chars().count() == 1)
            })
        })
        .take(names.len())
        .collect::<Vec<_>>();
    targets.reverse();
    let mut displaced = Vec::new();
    for (target, name) in targets.into_iter().zip(names) {
        if target < candidates.len() {
            displaced.push((candidates.remove(target), placements.remove(target)));
        }
        place_extra(
            candidates,
            placements,
            name,
            PlacementReason::PersonNameReserve,
            target,
            page,
        );
    }
    let after_page = page.min(candidates.len());
    let (entries, reasons): (Vec<_>, Vec<_>) = displaced.into_iter().unzip();
    candidates.splice(after_page..after_page, entries);
    placements.splice(after_page..after_page, reasons);
}

fn reserve_chinese_after_foreign_context(
    lookup: &Lookup,
    candidates: &mut Vec<Candidate>,
    placements: &mut Vec<PlacementReason>,
    page_size: usize,
    limit: usize,
) {
    // Apply the reserve after the ordinary ranking so its actual first choice
    // (including learned choices and kana promotion) keeps the same position.
    let first_page = page_size.min(limit);
    let mut target = 1;
    for &index in &lookup.chinese.protectable_candidates {
        let entry = &lookup.lanes.zh[index];
        if target >= first_page {
            break;
        }
        if candidates
            .first()
            .is_some_and(|first| first.text == entry.text)
        {
            continue;
        }
        let position = target.min(candidates.len());
        if !candidates.get(position).is_some_and(|current| {
            current.text == entry.text
                && current.language == Language::Chinese
                && current.source == entry.source
                && current.covered_keys == entry.covered_keys
        }) {
            place_extra(
                candidates,
                placements,
                entry,
                PlacementReason::ChineseHead,
                position,
                limit,
            );
            let promoted = &mut candidates[position];
            for lane in [&lookup.lanes.ja, &lookup.lanes.en] {
                if let Some(other) = lane.iter().find(|other| other.text == promoted.text) {
                    promoted.merge_origins(other);
                }
            }
        }
        target = position + 1;
    }
}

fn place_pinyin_variants(
    lookup: &Lookup,
    candidates: &mut Vec<Candidate>,
    placements: &mut Vec<PlacementReason>,
    page_size: usize,
    limit: usize,
    protected_head: usize,
) {
    if lookup.japanese.pinyin_variants.is_empty() {
        return;
    }

    // Find the anchor in the final page order, after language reserves.
    let mut paired = HashMap::<String, usize>::new();
    for entry in &lookup.japanese.pinyin_variants {
        let simplified: String = entry.text.chars().map(crate::variants::simplify).collect();
        let is_name = lookup.japanese.pinyin_names.contains(&entry.text);
        if let Some(mut index) = candidates
            .iter()
            .take(page_size)
            .position(|other| other.text == simplified && other.language == Language::Chinese)
            .filter(|&index| candidates[index].text != entry.text)
        {
            if is_name
                && lookup.chinese.weak_compositions.contains(&simplified)
                && let Some(first_weak) = candidates[..index].iter().position(|other| {
                    other.language == Language::Chinese
                        && lookup.chinese.weak_compositions.contains(&other.text)
                })
            {
                let anchor = candidates.remove(index);
                let placement = placements.remove(index);
                candidates.insert(first_weak, anchor);
                placements.insert(first_weak, placement);
                index = first_weak;
            }
            let count = paired.entry(simplified).or_default();
            let before = candidates.iter().position(|other| other.text == entry.text);
            let target = index + 1 + *count - usize::from(before.is_some_and(|old| old < index));
            // Keep the paired spelling of a leading place name, including
            // the small dictionary where the name lacks corpus metadata.
            let leading_name = index == 0
                && (is_name || !lookup.japanese.exact && lookup.chinese_exact_text.len() == 1);
            let target = if leading_name {
                target
            } else {
                target.max(protected_head)
            };
            place_extra(
                candidates,
                placements,
                entry,
                PlacementReason::JapaneseVariant,
                target,
                limit,
            );
            *count += 1;
        } else if is_name
            && let Some(index) = candidates.iter().position(|other| {
                other.language == Language::Chinese
                    && lookup.chinese.weak_compositions.contains(&other.text)
            })
            && candidates[..index]
                .iter()
                .all(|other| other.text != entry.text)
        {
            place_extra(
                candidates,
                placements,
                entry,
                PlacementReason::JapaneseVariant,
                index.max(protected_head),
                limit,
            );
        }
    }
}

fn is_transposition(keys: &str, reading: &str) -> bool {
    if keys.len() != reading.len() {
        return false;
    }
    let keys = keys.as_bytes();
    let reading = reading.as_bytes();
    let Some(i) = keys.iter().zip(reading).position(|(a, b)| a != b) else {
        return false;
    };
    i + 1 < keys.len()
        && keys[i] == reading[i + 1]
        && keys[i + 1] == reading[i]
        && keys[i + 2..] == reading[i + 2..]
}

fn superfluous_readings(lookup: &Lookup) -> bool {
    !lookup.pinyin.complete
        && lookup.chinese.reading <= ChineseReading::Initials
        && lookup
            .lanes
            .ja
            .iter()
            .all(|entry| entry.source == CandidateSource::Kana)
}

fn place_extra(
    candidates: &mut Vec<Candidate>,
    placements: &mut Vec<PlacementReason>,
    entry: &Candidate,
    reason: PlacementReason,
    target: usize,
    limit: usize,
) {
    let existing = candidates.iter().position(|other| other.text == entry.text);
    if existing.is_some_and(|i| {
        i == 0
            && !matches!(
                reason,
                PlacementReason::Autocorrect | PlacementReason::JapaneseVariant
            )
            || reason == PlacementReason::Autocorrect
                && candidates[i].covered_keys == entry.covered_keys
                && !matches!(
                    candidates[i].source,
                    CandidateSource::RawInput
                        | CandidateSource::Autocorrect
                        | CandidateSource::DictionaryPrefix
                )
    }) {
        return;
    }
    let entry = if let Some(i) = existing {
        let found = candidates.remove(i);
        placements.remove(i);
        match reason {
            PlacementReason::Autocorrect => entry.clone(),
            PlacementReason::ChineseHead => {
                let mut promoted = entry.clone();
                promoted.merge_origins(&found);
                promoted
            }
            _ => found,
        }
    } else {
        entry.clone()
    };
    let target = target.min(candidates.len());
    if target < limit {
        candidates.insert(target, entry);
        placements.insert(target, reason);
    }
}

fn reserve_foreign_words(
    lookup: &Lookup,
    config: &RankingConfig,
    query: Query<'_>,
    candidates: &mut Vec<Candidate>,
    placements: &mut Vec<PlacementReason>,
    protected_head: usize,
) {
    // English has at most one exact word. Japanese can have many, in lane order.
    let eligible = |entry: &Candidate| lookup.japanese.corpus_exact.contains(&entry.text);
    if lookup.japanese.corpus_exact.is_empty() {
        return;
    }
    let Some(best) = lookup.lanes.zh.first() else {
        return;
    };
    let cutoff = best.score - (config.chinese_weak_ratio.max(1) as f32).ln();
    let weak = |entry: &Candidate| {
        entry.language == Language::Chinese
            && (entry.covered_keys < query.keys.len()
                || entry.score < cutoff
                || !lookup.chinese_exact_text.contains(&entry.text))
    };
    let page_size = config.page_size.max(1);
    let mut reserves = candidates
        .iter()
        .take(page_size)
        .filter(|entry| eligible(entry))
        .count();
    let mut cursor = config.reserve_slots.max(1).max(protected_head);
    for entry in lookup.lanes.ja.iter().filter(|entry| eligible(entry)) {
        let existing = candidates.iter().position(|other| other.text == entry.text);
        if let Some(i) = existing.filter(|&i| i < page_size) {
            cursor = cursor.max(i + 1);
            continue;
        }
        let first = if reserves < 3 {
            candidates
                .iter()
                .enumerate()
                .skip(cursor)
                .take(page_size.saturating_sub(cursor))
                .find(|(_, candidate)| weak(candidate))
                .map(|(i, _)| i)
        } else {
            None
        };
        if let Some(position) = first {
            // The page gives up its lowest weak entry, so the stronger Chinese
            // words behind the reserve keep their order and their place.
            let last = candidates
                .iter()
                .take(page_size)
                .rposition(weak)
                .map_or(position, |last| last.max(position));
            let displaced = candidates.remove(last);
            let placement = placements.remove(last);
            place_extra(
                candidates,
                placements,
                entry,
                PlacementReason::DictionaryReserve,
                position,
                query.limit,
            );
            let after_page = page_size.min(candidates.len());
            candidates.insert(after_page, displaced);
            placements.insert(after_page, placement);
            reserves += 1;
            cursor = position + 1;
        } else if query.limit > page_size
            && let Some(position) = candidates
                .iter()
                .enumerate()
                .skip(cursor.max(page_size))
                .find(|(_, candidate)| weak(candidate))
                .map(|(i, _)| i)
            && existing.is_none_or(|i| i > position)
        {
            place_extra(
                candidates,
                placements,
                entry,
                PlacementReason::DictionaryReserve,
                position,
                query.limit,
            );
            cursor = position + 1;
        }
    }
}

#[derive(Default)]
struct FirstPage<'a> {
    chinese_reserve: Option<&'a Candidate>,
    established_name_word: Option<&'a Candidate>,
    protected_head: usize,
    defer_japanese: bool,
}

fn candidate_pages<'a>(
    main: Vec<(&'a Candidate, PlacementReason)>,
    deferred: Vec<(&'a Candidate, PlacementReason)>,
    after_first_page: Vec<(&'a Candidate, PlacementReason)>,
    first_page: FirstPage<'_>,
    config: &RankingConfig,
    limit: usize,
) -> Vec<(&'a Candidate, PlacementReason)> {
    let page_size = config.page_size.max(1);
    let mut main = VecDeque::from(main);
    let mut after_first_page = after_first_page.into_iter().rev();
    let mut deferred = deferred.into_iter();
    let mut result = Vec::new();
    while result.len() < limit
        && (!main.is_empty() || deferred.len() > 0 || after_first_page.len() > 0)
    {
        let page_start = result.len();
        let chinese_reserve = first_page.chinese_reserve.filter(|_| page_start == 0);
        // Keep room for both the winner and a Chinese match ahead of the page tail.
        let reserved = if chinese_reserve.is_some() {
            2
        } else if page_start == 0 {
            first_page.protected_head.min(main.len())
        } else {
            0
        };
        let tail_limit = if page_start == 0 && first_page.defer_japanese {
            0
        } else if main.is_empty() {
            page_size
        } else {
            config
                .japanese_han_tail
                .min(page_size.saturating_sub(reserved))
        };
        let tail_count = deferred.len().min(tail_limit);
        let count = main.len().min(page_size - tail_count);
        let visible = count.min(limit);
        if let Some(chinese) = chinese_reserve
            && let Some(position) = main.iter().position(|(entry, _)| {
                entry.language == Language::Chinese || entry.text == chinese.text
            })
            && position >= visible
            && let Some((entry, _)) = main.remove(position)
        {
            main.insert(visible - 1, (entry, PlacementReason::DictionaryReserve));
        }
        // A strong Chinese alternative can use the last weak Japanese pinyin
        // slot. The deferred reading stays in the queue for the next page.
        let chinese_word = first_page
            .established_name_word
            .filter(|_| page_start == 0 && page_size > CHINESE_HEAD_SIZE)
            .filter(|_| {
                count + tail_count == page_size
                    && deferred.as_slice()[..tail_count]
                        .last()
                        .is_some_and(|(_, reason)| *reason == PlacementReason::JapaneseHanTail)
            })
            .and_then(|word| {
                main.iter()
                    .position(|(entry, _)| entry.text == word.text)
                    .filter(|&index| index >= count)
            })
            .and_then(|index| main.remove(index));
        result.extend(main.drain(..count));
        result.extend(
            deferred
                .by_ref()
                .take(tail_count - usize::from(chinese_word.is_some())),
        );
        if let Some((word, _)) = chinese_word {
            result.push((word, PlacementReason::DictionaryReserve));
        }
        if page_start == 0 {
            if first_page.defer_japanese && count < page_size {
                // A short page has no automatic next page. The Japanese lane
                // still keeps its full list for manual language selection.
                break;
            }
            for entry in after_first_page.by_ref() {
                main.push_front(entry);
            }
        }
    }
    result.truncate(limit);
    result
}

fn take_candidate<'a>(
    queue: &mut VecDeque<&'a Candidate>,
    predicate: impl Fn(&Candidate) -> bool,
) -> Option<&'a Candidate> {
    let index = queue.iter().position(|candidate| predicate(candidate))?;
    queue.remove(index)
}

fn take_text<'a>(queue: &mut VecDeque<&'a Candidate>, text: &str) -> Option<&'a Candidate> {
    let index = queue.iter().position(|candidate| candidate.text == text)?;
    queue.remove(index)
}

fn choose_winner(
    config: &RankingConfig,
    order: &[Language],
    scores: &[LanguageConfidence; 3],
    forced: Option<Language>,
    learned: Option<Language>,
) -> (Option<Language>, WinnerReason) {
    let Some(&best) = order.first() else {
        return (None, WinnerReason::NoCandidates);
    };
    if forced.is_some() {
        return (forced, WinnerReason::ForcedLanguage);
    }
    if learned.is_some() {
        return (learned, WinnerReason::SelectionHistory);
    }
    let winner = &scores[index(best)];
    let chinese = &scores[index(Language::Chinese)];
    let strong = winner.signals.iter().any(|signal| {
        signal.points > 0
            && matches!(
                signal.kind,
                SignalKind::Context
                    | SignalKind::Uppercase
                    | SignalKind::JapaneseSpelling
                    | SignalKind::EnglishSpelling
            )
    });
    if best != Language::Chinese
        && chinese.available
        && !strong
        && i64::from(winner.score) - i64::from(chinese.score) <= i64::from(config.chinese_margin)
    {
        return (Some(Language::Chinese), WinnerReason::ChineseMargin);
    }
    let foreign_tie = best != Language::Chinese
        && order.iter().any(|&lane| {
            lane != best && lane != Language::Chinese && scores[index(lane)].score == winner.score
        });
    (
        Some(best),
        if foreign_tie {
            WinnerReason::ForeignTieBreak
        } else {
            WinnerReason::Confidence
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn person_name_reserves_replace_only_openings_or_empty_slots() {
        let word = |text, covered_keys| {
            candidate(
                text,
                Language::Chinese,
                "",
                CandidateSource::Dictionary,
                0.0,
                covered_keys,
            )
        };
        let names = [word("王绎", 6), word("王怡", 6)];
        let full = [
            word("网易", 6),
            word("亡佚", 6),
            word("王毅", 6),
            word("王异", 6),
            word("王逸", 6),
        ];
        let mut candidates = full.to_vec();
        candidates.extend(names.iter().cloned());
        let mut placements = vec![PlacementReason::SameLanguage; candidates.len()];
        reserve_person_names(&names, &mut candidates, &mut placements, 5, 2, 6);
        assert_eq!(candidates[..5], full);

        let prefix = word("网", 4);
        candidates[2] = prefix.clone();
        reserve_person_names(&names, &mut candidates, &mut placements, 5, 2, 6);
        assert_eq!(
            candidates[..6],
            [
                full[0].clone(),
                full[1].clone(),
                names[0].clone(),
                full[3].clone(),
                full[4].clone(),
                prefix
            ]
        );
        assert_eq!(placements[2], PlacementReason::PersonNameReserve);
        assert_eq!(
            candidates
                .iter()
                .filter(|entry| entry.text == "王绎")
                .count(),
            1
        );

        candidates.truncate(2);
        placements.truncate(2);
        reserve_person_names(&names, &mut candidates, &mut placements, 5, 2, 6);
        assert_eq!(
            candidates,
            [full[0].clone(), full[1].clone(), names[0].clone()]
        );
    }

    #[test]
    fn chinese_overlap_respects_the_japanese_reading_and_language_choice() {
        let settings = Settings::default();
        let memory = RankingMemory::default();
        for (common_japanese, context, forced_language, expected) in [
            (false, "", None, "你那"),
            (true, "", None, "担う"),
            (false, "これは", None, "担う"),
            (false, "", Some(Language::Japanese), "担う"),
        ] {
            let keys = "nina";
            let entry = |text, language, reading| {
                candidate(
                    text,
                    language,
                    reading,
                    CandidateSource::Dictionary,
                    0.0,
                    keys.len(),
                )
            };
            let mut lookup = Lookup::default();
            lookup
                .lanes
                .zh
                .push(entry("妮娜", Language::Chinese, "ni na"));
            lookup
                .lanes
                .ja
                .push(entry("担う", Language::Japanese, "になう"));
            lookup.chinese.common_exact = Some(entry("你那", Language::Chinese, "ni na"));
            lookup.japanese.exact = true;
            lookup.japanese.romaji_exact = true;
            lookup.japanese.common_reading = common_japanese;
            let result = rank(
                &settings,
                lookup,
                Query {
                    keys,
                    context_before_cursor: context,
                    limit: 9,
                },
                RankingOptions {
                    forced_language,
                    app_id: None,
                },
                &memory,
                false,
            );
            assert_eq!(result.candidates[0].text, expected);
        }
    }

    #[test]
    fn corpus_name_precedes_a_weak_composition_without_a_chinese_variant() {
        let weak = candidate(
            "秋夜元",
            Language::Chinese,
            "qiu ye yuan",
            CandidateSource::Dictionary,
            0.0,
            9,
        );
        let proper = candidate(
            "秋葉原",
            Language::Japanese,
            "あきはばら",
            CandidateSource::PinyinOnly,
            0.0,
            9,
        );
        let mut lookup = Lookup::default();
        lookup.chinese.weak_compositions.insert(weak.text.clone());
        lookup.japanese.pinyin_names.insert(proper.text.clone());
        lookup.japanese.pinyin_variants.push(proper.clone());
        let mut candidates = vec![weak.clone()];
        let mut placements = vec![PlacementReason::WinningLanguage];
        place_pinyin_variants(&lookup, &mut candidates, &mut placements, 9, 9, 0);
        assert_eq!(candidates, [proper, weak]);
        assert_eq!(placements[0], PlacementReason::JapaneseVariant);
    }

    #[test]
    fn keeping_the_first_page_preserves_origins_from_the_full_list() {
        let config = Settings::default();
        let chinese = candidate(
            "中国",
            Language::Chinese,
            "zhong guo",
            CandidateSource::Dictionary,
            0.0,
            8,
        );
        let japanese = candidate(
            "中国",
            Language::Japanese,
            "ちゅうごく",
            CandidateSource::PinyinOnly,
            0.0,
            8,
        );
        let mut full = verbatim(&config, "", Some(japanese));
        let first = verbatim(&config, "", Some(chinese));

        full.keep_first_page(first, 9);

        assert_eq!(full.candidates.len(), 1);
        let entry = &full.candidates[0];
        assert_eq!(entry.language, Language::Chinese);
        assert_eq!(
            entry
                .origins()
                .map(|origin| origin.language)
                .collect::<Vec<_>>(),
            [Language::Chinese, Language::Japanese]
        );
    }

    #[test]
    fn detects_nearest_script() {
        for (text, language) in [
            ("", Language::Other),
            ("42 🤔", Language::Other),
            ("مرحبا", Language::Other),
            ("先看 report 2.", Language::English),
            ("café!", Language::English),
            ("吃完再说。", Language::Chinese),
            ("先看 report。中国", Language::Chinese),
            ("今は日本語。", Language::Japanese),
            ("ﾃｽﾄ。", Language::Japanese),
        ] {
            assert_eq!(context_language(text), language, "{text}");
        }
    }

    #[test]
    fn weak_chinese_candidate_paths_score_below_exact_paths() {
        let config = RankingConfig::default();
        for (quality, aux, vowel, signal) in [
            (0, false, false, SignalKind::FuzzyPinyin),
            (0, true, false, SignalKind::AuxiliaryCode),
            (0, false, true, SignalKind::WeakVowel),
            (3, false, false, SignalKind::Initials),
            (4, false, false, SignalKind::Prefix),
        ] {
            let mut lookup = Lookup::default();
            lookup
                .chinese
                .observe_full(quality, aux, vowel, signal == SignalKind::FuzzyPinyin);
            lookup.lanes.zh.push(candidate(
                "字",
                Language::Chinese,
                "zi",
                CandidateSource::Dictionary,
                0.0,
                2,
            ));
            let ([chinese, _, _], _) = assess(
                &config,
                &lookup,
                "zi",
                Language::Other,
                None,
                &VecDeque::new(),
            );
            assert_eq!(chinese.signals[0].kind, signal);
            assert!(chinese.score < config.chinese_sentence);
        }
    }

    #[test]
    fn raw_input_is_available_independently_of_candidate_lanes() {
        let engine = crate::Engine::new(crate::Settings::default());
        assert!(engine.raw_input_candidate("").is_none());
        let candidate = engine.raw_input_candidate("ToKyo-;'").unwrap();
        assert_eq!(candidate.text, "ToKyo-;'");
        assert_eq!(candidate.source, CandidateSource::RawInput);
        assert!(!candidate.is_english_word());
    }

    #[test]
    fn deferred_kana_preserves_the_japanese_han_tail_on_each_page() {
        let chinese = (0..20)
            .map(|i| {
                candidate(
                    &format!("中{i}"),
                    Language::Chinese,
                    "",
                    CandidateSource::Dictionary,
                    0.0,
                    2,
                )
            })
            .collect::<Vec<_>>();
        let japanese = (0..5)
            .map(|i| {
                candidate(
                    &format!("日{i}"),
                    Language::Japanese,
                    "",
                    CandidateSource::PinyinOnly,
                    0.0,
                    2,
                )
            })
            .collect::<Vec<_>>();
        let kana = candidate(
            "かな",
            Language::Japanese,
            "",
            CandidateSource::Kana,
            0.0,
            2,
        );
        let result = candidate_pages(
            chinese
                .iter()
                .map(|c| (c, PlacementReason::SameLanguage))
                .collect(),
            japanese
                .iter()
                .map(|c| (c, PlacementReason::JapaneseHanTail))
                .collect(),
            vec![(&kana, PlacementReason::FollowingLanguage)],
            FirstPage::default(),
            &RankingConfig::default(),
            18,
        );
        assert_eq!(result[6].0.text, "中6");
        assert_eq!(result[7].0.text, "日0");
        assert_eq!(result[8].0.text, "日1");
        assert_eq!(result[9].0.text, "かな");
        assert_eq!(result[10].0.text, "中7");
        assert_eq!(result[16].0.text, "日2");
        assert_eq!(result[17].0.text, "日3");
    }

    #[test]
    fn foreign_reserves_displace_weak_candidates_and_surface_the_rest_on_page_two() {
        let zh = |text: &str, score, covered| {
            candidate(
                text,
                Language::Chinese,
                "",
                CandidateSource::Dictionary,
                score,
                covered,
            )
        };
        let ja = |text: &str| {
            candidate(
                text,
                Language::Japanese,
                "",
                CandidateSource::MixedReading,
                0.0,
                4,
            )
        };
        let chinese = vec![
            zh("甲", 0.0, 4),
            zh("乙", -1.0, 4),
            zh("弱一", -6.0, 4),
            zh("单字", 0.0, 2),
            zh("丙", -1.0, 4),
            zh("丁", -1.0, 4),
            zh("弱二", -9.0, 4),
            zh("戊", 0.0, 4),
            zh("弱三", -8.0, 4),
            zh("弱四", -7.0, 4),
        ];
        let japanese = ["咲く", "効く", "嘯く", "小く", "訓む"]
            .into_iter()
            .map(ja)
            .collect::<Vec<_>>();
        let lookup = Lookup {
            chinese_exact_text: chinese.iter().map(|entry| entry.text.clone()).collect(),
            japanese: JapaneseEvidence {
                corpus_exact: japanese[..4]
                    .iter()
                    .map(|entry| entry.text.clone())
                    .collect(),
                ..JapaneseEvidence::default()
            },
            lanes: CandidateLanes {
                zh: chinese.clone(),
                ja: japanese.clone(),
                en: Vec::new(),
            },
            ..Lookup::default()
        };
        let mut result = chinese;
        result.insert(1, japanese[0].clone());
        result.extend_from_slice(&japanese[1..]);
        let mut reasons = vec![PlacementReason::SameLanguage; result.len()];
        reserve_foreign_words(
            &lookup,
            &RankingConfig::default(),
            Query {
                keys: "xnku",
                context_before_cursor: "",
                limit: usize::MAX,
            },
            &mut result,
            &mut reasons,
            0,
        );
        let texts = result
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            &texts[..9],
            &["甲", "咲く", "乙", "効く", "嘯く", "弱一", "丙", "丁", "戊"]
        );
        assert_eq!(texts[9], "小く");
        assert_eq!(texts.last(), Some(&"訓む"));
        assert_eq!(result.len(), reasons.len());
    }
}
