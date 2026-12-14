use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
};

use crate::{
    Candidate, CandidateSource, ChineseScript, InputMode, Language, Settings, auxiliary,
    dictionary::{Dictionary, DictionarySet, Kind, WordId, ZhFollowers, ZhWord},
    pinyin::{Edge, EdgeKind, FuzzyGroups, Lattice, SyllableId},
    ranking::{ChineseEvidence, FOREIGN_CONTEXT_CHINESE_SLOTS, RankingConfig, is_weak_vowel},
};

use super::{Budget, candidate, is_deferred_chinese_character, japanese_only};

pub(super) mod incremental;
pub(super) mod learned;
mod sentence;
#[cfg(test)]
mod tests;

struct Word<'a> {
    entry: ZhWord<'a>,
    reading: &'a [u8],
    end: usize,
    phonetics: Phonetics,
    auxiliary: bool,
    log_frequency: f32,
}

#[derive(Clone, Copy, Default)]
struct Phonetics {
    quality: usize,
    cost: usize,
    fuzzy_count: usize,
    fuzzy_groups: FuzzyGroups,
    weak_vowel: bool,
}

impl Phonetics {
    fn edge(lattice: &Lattice<'_>, edge: &Edge<'_>) -> Self {
        let fuzzy_count = usize::from(edge.kind == EdgeKind::Fuzzy);
        // The decoder charges fuzzy syllables in the language-model score.
        let cost = edge.cost() - fuzzy_count;
        Self {
            quality: if lattice.unfinished_syllable(edge) {
                2
            } else {
                cost - usize::from(edge.auxiliary.is_some())
            },
            cost,
            fuzzy_count,
            fuzzy_groups: edge.fuzzy_groups,
            weak_vowel: false,
        }
    }

    fn then(self, next: Self) -> Self {
        Self {
            quality: self.quality.max(next.quality),
            cost: self.cost + next.cost,
            fuzzy_count: self.fuzzy_count + next.fuzzy_count,
            fuzzy_groups: self.fuzzy_groups.union(next.fuzzy_groups),
            weak_vowel: self.weak_vowel || next.weak_vowel,
        }
    }
}

struct WordGraph<'a, 'k, 'd> {
    lattice: &'a Lattice<'k>,
    learned: &'a [learned::Phrase],
    lexicon: Dictionary<'d>,
    auxiliary: auxiliary::Lookup<'a, 'd>,
    previous_word: Option<WordId>,
    max_quality: usize,
    simplified: bool,
    exact_sentences: bool,
    allow_low_evidence: bool,
}

enum BigramScores<'a> {
    Rows(ZhFollowers<'a>),
    Indexed(HashMap<WordId, (u32, f32)>),
}

impl BigramScores<'_> {
    fn index(&mut self) {
        if let Self::Rows(rows) = self {
            *self = Self::Indexed(
                rows.iter()
                    .map(|(id, count)| (id, (count, bigram_bonus(count))))
                    .collect(),
            );
        }
    }

    fn score(&self, word: WordId) -> (u32, f32) {
        match self {
            Self::Rows(rows) => {
                let count = rows.count(word);
                (count, bigram_bonus(count))
            }
            Self::Indexed(scores) => scores.get(&word).copied().unwrap_or_default(),
        }
    }

    fn add_words(&self, words: &mut HashSet<WordId>) {
        match self {
            Self::Rows(rows) => words.extend(rows.iter().map(|(id, _)| id)),
            Self::Indexed(scores) => words.extend(scores.keys().copied()),
        }
    }
}

pub(super) struct WordCache<'a> {
    words: Option<HashMap<(usize, usize, usize), WordMatches<'a>>>,
    followers: HashMap<WordId, BigramScores<'a>>,
    paged: HashMap<(usize, usize), Decoded<'a>>,
    correction_patterns: Option<CorrectionPatterns<'a>>,
}

#[derive(Clone, Copy)]
struct PatternWord<'a> {
    entry: ZhWord<'a>,
    reading: &'a [u8],
    log_frequency: f32,
}

impl<'a> PatternWord<'a> {
    fn new(entry: ZhWord<'a>, reading: &'a [u8]) -> Self {
        Self {
            entry,
            reading,
            log_frequency: entry.frequency.max(f32::MIN_POSITIVE).ln(),
        }
    }
}

// Corrected readings query the same syllable sequences even if a changed
// cut moves them to different offsets. Keep a bounded memo of dictionary rows.
#[derive(Default)]
struct CorrectionPatterns<'a> {
    patterns: HashMap<Vec<&'static str>, (Vec<PatternWord<'a>>, bool)>,
    retained_rows: usize,
}

impl<'d> CorrectionPatterns<'d> {
    fn visit(
        &mut self,
        lexicon: Dictionary<'d>,
        path: &[Edge<'_>],
        mut visit: impl FnMut(PatternWord<'d>),
    ) -> bool {
        const MAX_PATTERNS: usize = 256;
        const MAX_ROWS: usize = 1_536;
        let mut syllables = [""; 8];
        for (slot, edge) in syllables.iter_mut().zip(path) {
            *slot = edge.syllable;
        }
        let key = &syllables[..path.len()];
        if let Some((entries, longer)) = self.patterns.get(key) {
            entries.iter().copied().for_each(visit);
            return *longer;
        }
        let mut entries = Vec::new();
        let mut fits = self.patterns.len() < MAX_PATTERNS && self.retained_rows < MAX_ROWS;
        let longer = lexicon
            .zh_pattern(path, true, |entry, reading| {
                let word = PatternWord::new(entry, reading);
                if fits {
                    if entries.len() == MAX_ROWS - self.retained_rows {
                        fits = false;
                    } else {
                        entries.push(word);
                    }
                }
                visit(word);
            })
            .unwrap_or(false);
        if fits && self.retained_rows + entries.capacity() <= MAX_ROWS {
            self.retained_rows += entries.capacity();
            self.patterns.insert(key.to_vec(), (entries, longer));
        }
        longer
    }
}

struct WordMatches<'a> {
    words: Vec<Word<'a>>,
    dependencies: incremental::Dependencies,
}

impl Default for WordCache<'_> {
    fn default() -> Self {
        Self {
            words: Some(HashMap::new()),
            followers: HashMap::new(),
            paged: HashMap::new(),
            correction_patterns: None,
        }
    }
}

impl WordCache<'_> {
    pub(super) fn for_corrections() -> Self {
        // Positions, phonetic penalties and reachability belong to each
        // lattice. Raw exact dictionary matches and follower tables do not.
        Self {
            words: None,
            correction_patterns: Some(CorrectionPatterns::default()),
            ..Self::default()
        }
    }
}

impl<'k, 'd> WordGraph<'_, 'k, 'd> {
    fn collect(
        &self,
        start: usize,
        path: &mut Vec<Edge<'k>>,
        previous: Phonetics,
        gates: incremental::Gates<'_>,
        output: &mut WordMatches<'d>,
        mut patterns: Option<&mut CorrectionPatterns<'d>>,
    ) {
        output.dependencies.inspected = output.dependencies.inspected.max(start + 1);
        for &edge in self.lattice.edges_from(start) {
            let phonetics = previous.then(Phonetics::edge(self.lattice, &edge));
            let end = self.lattice.next_offset(&edge);
            if phonetics.quality <= self.max_quality {
                output.dependencies.end = output.dependencies.end.max(end);
            }
            // Every continuation must pay at least the cheapest remaining
            // phonetic cost. Offset zero also supplies standalone opening words.
            if phonetics.quality > self.max_quality
                || phonetics
                    .cost
                    .saturating_add(gates.cheapest.get(end).copied().unwrap_or(0))
                    > gates.max_cost
            {
                continue;
            }
            path.push(edge);
            let mut visit = |PatternWord {
                                 entry,
                                 reading,
                                 log_frequency,
                             }: PatternWord<'d>| {
                // 鱻 is explicitly available by its exact single-character
                // reading in the paged list, even in simplified mode.
                let direct_rare_form = edge.start == 0
                    && end == self.lattice.keys().len()
                    && phonetics.quality == 0
                    && phonetics.fuzzy_count == 0
                    && entry.word == "鱻";
                if self.simplified
                    && !direct_rare_form
                    && entry.word.chars().any(crate::variants::traditional_only)
                {
                    return;
                }
                let auxiliary = edge.auxiliary.is_some_and(|code| {
                    let mut chars = entry.word.chars();
                    let Some(character) = chars.next().filter(|_| chars.next().is_none()) else {
                        return false;
                    };
                    self.auxiliary.matches(character, code.keys)
                });
                if edge.auxiliary.is_none() || auxiliary {
                    output.words.push(Word {
                        entry,
                        reading,
                        end,
                        phonetics: Phonetics {
                            // Weak vowels only count when used as standalone words.
                            weak_vowel: path.len() == 1
                                && is_weak_vowel(&edge, self.lattice.keys().len()),
                            ..phonetics
                        },
                        auxiliary,
                        log_frequency,
                    });
                }
            };
            let longer = if let Some(patterns) = patterns.as_deref_mut()
                && self.max_quality == 0
                && path.len() <= 8
            {
                patterns.visit(self.lexicon, path, &mut visit)
            } else {
                self.lexicon
                    .zh_pattern(path, true, |entry, reading| {
                        visit(PatternWord::new(entry, reading));
                    })
                    .unwrap_or(false)
            };
            if longer && end < self.lattice.keys().len() {
                self.collect(end, path, phonetics, gates, output, patterns.as_deref_mut());
            }
            path.pop();
        }
    }
}

#[derive(Clone)]
struct Path<'a> {
    text: Cow<'a, str>,
    text_hash: u64,
    reading: Cow<'a, [u8]>,
    last: Option<WordId>,
    phonetics: Phonetics,
    score: f32,
    end: usize,
    auxiliary: bool,
    words: usize,
    isolated_singles: usize,
    last_isolated: bool,
    weakest_bigram: Option<u32>,
    word_frequency: f32,
    is_person_name: bool,
    whole_input_only: bool,
    sentence_anchor: bool,
    needs_sentence_anchor: bool,
    contains_low_evidence: bool,
    rarest_single: f32,
    strongest_bigram: u32,
}

/// How many rare two-syllable words may precede the characters that open the input.
const RARE_WORDS_IN_HEAD: usize = 2;

#[derive(Clone)]
struct Decoded<'a> {
    full: Vec<Path<'a>>,
    prefixes: Vec<Opening<'a>>,
    compatible_first_page: bool,
    sentence_alternatives: bool,
    modern_short: bool,
}

// Opening words are never extended by the decoder. Keep their borrowed
// dictionary fields and display score without allocating a sentence path
// slot for each hit from a broad syllable or initials lookup.
#[derive(Clone)]
struct Opening<'a> {
    text: &'a str,
    reading: &'a [u8],
    phonetics: Phonetics,
    end: usize,
    auxiliary: bool,
    score: f32,
    frequency: f32,
    common_character: bool,
    nonstandard_character: bool,
}

impl<'a> Opening<'a> {
    fn rank(&self, other: &Self, end: usize) -> Ordering {
        self.nonstandard_character
            .cmp(&other.nonstandard_character)
            .then_with(|| self.as_path().rank(&other.as_path(), end))
    }

    fn as_path(&self) -> Path<'a> {
        Path {
            text: Cow::Borrowed(self.text),
            text_hash: 0,
            reading: Cow::Borrowed(self.reading),
            last: None,
            phonetics: self.phonetics,
            score: self.score,
            end: self.end,
            auxiliary: self.auxiliary,
            words: 1,
            isolated_singles: usize::from(self.reading.len() == 2),
            last_isolated: self.reading.len() == 2,
            weakest_bigram: None,
            word_frequency: self.frequency,
            is_person_name: false,
            whole_input_only: false,
            sentence_anchor: false,
            needs_sentence_anchor: false,
            contains_low_evidence: false,
            rarest_single: f32::INFINITY,
            strongest_bigram: 0,
        }
    }
}

enum DisplayPath<'q, 'd> {
    Full(&'q Path<'d>),
    Opening(&'q Opening<'d>),
}

fn common_character_frequency(config: &RankingConfig) -> f32 {
    config.chinese_common_character_ppb as f32 / 1_000_000_000.0
}

fn nonstandard_character(word: &Word<'_>) -> bool {
    let mut characters = word.entry.word.chars();
    word.reading.len() == 2
        && characters.next().is_some_and(is_deferred_chinese_character)
        && characters.next().is_none()
}

pub(super) struct CompositionLimit {
    best: Option<f32>,
    remaining: usize,
    max_gap: f32,
}

impl CompositionLimit {
    pub(super) fn new(config: &RankingConfig) -> Self {
        Self {
            best: None,
            remaining: config.chinese_composition_limit.min(3),
            max_gap: config.chinese_composition_max_log_gap as f32 / 1024.0,
        }
    }

    pub(super) fn accept(&mut self, score: f32, eligible: bool) -> bool {
        if self.remaining == 0
            || self
                .best
                .is_some_and(|best| !eligible || best - score > self.max_gap)
        {
            return false;
        }
        self.best.get_or_insert(score);
        self.remaining -= 1;
        true
    }
}

/// Reuse temporary path storage discarded by the beam. These buffers only
/// live during one decode and are never part of a saved prefix.
struct PathBuffers {
    free: Vec<(String, Vec<u8>)>,
    limit: usize,
}

impl PathBuffers {
    fn join<'a>(
        &mut self,
        path: &Path<'_>,
        word: &str,
        syllables: &[u8],
    ) -> (Cow<'a, str>, Cow<'a, [u8]>) {
        let (mut text, mut reading) = self.free.pop().unwrap_or_default();
        text.reserve(path.text.len() + word.len());
        reading.reserve(path.reading.len() + syllables.len());
        text.push_str(&path.text);
        text.push_str(word);
        reading.extend_from_slice(&path.reading);
        reading.extend_from_slice(syllables);
        (Cow::Owned(text), Cow::Owned(reading))
    }

    fn recycle(&mut self, path: Path<'_>) {
        if self.free.len() < self.limit
            && let (Cow::Owned(mut text), Cow::Owned(mut reading)) = (path.text, path.reading)
        {
            text.clear();
            reading.clear();
            self.free.push((text, reading));
        }
    }
}

impl<'a> Path<'a> {
    fn extend(
        &self,
        word: &Word<'a>,
        score: f32,
        counts: (u32, u32),
        min_bigram: u32,
        buffers: &mut PathBuffers,
    ) -> Self {
        let (text, reading) = if self.words == 0 {
            (Cow::Borrowed(word.entry.word), Cow::Borrowed(word.reading))
        } else {
            buffers.join(self, word.entry.word, word.reading)
        };
        let (bigram_count, observed) = counts;
        let supported_join = self.words > 0 && bigram_count >= min_bigram.max(1);
        let last_isolated = word.reading.len() == 2 && !supported_join;
        Self {
            text,
            text_hash: extend_hash(self.text_hash, word.entry.word),
            reading,
            last: Some(word.entry.id),
            phonetics: self.phonetics.then(word.phonetics),
            score: self.score + score,
            end: word.end,
            auxiliary: word.auxiliary,
            words: self.words + 1,
            isolated_singles: self.isolated_singles
                - usize::from(self.last_isolated && supported_join)
                + usize::from(last_isolated),
            last_isolated,
            weakest_bigram: (self.words != 0).then(|| {
                self.weakest_bigram
                    .map_or(bigram_count, |weakest| weakest.min(bigram_count))
            }),
            word_frequency: word.entry.frequency,
            is_person_name: word.entry.is_person_name,
            whole_input_only: word.entry.whole_input_only && self.words == 0,
            sentence_anchor: word.sentence_anchor(),
            needs_sentence_anchor: word.entry.low_evidence() && !self.sentence_anchor,
            contains_low_evidence: self.contains_low_evidence || word.entry.low_evidence(),
            rarest_single: if word.reading.len() == 2 {
                self.rarest_single.min(word.entry.frequency)
            } else {
                self.rarest_single
            },
            strongest_bigram: self.strongest_bigram.max(observed),
        }
    }

    fn extend_phrase(
        &self,
        phrase: &learned::Phrase,
        last: Option<WordId>,
        score: f32,
        counts: (u32, u32),
        min_bigram: u32,
    ) -> Self {
        let (bigram_count, observed) = counts;
        let mut result = self.clone();
        result.text.to_mut().push_str(&phrase.text);
        result.text_hash = extend_hash(self.text_hash, &phrase.text);
        result.reading.to_mut().extend_from_slice(&phrase.reading);
        result.last = last;
        result.score += score;
        result.end = phrase.end;
        result.words += 1;
        result.sentence_anchor = false;
        result.isolated_singles -=
            usize::from(self.last_isolated && bigram_count >= min_bigram.max(1));
        result.last_isolated = false;
        result.weakest_bigram = (self.words != 0).then(|| {
            self.weakest_bigram
                .map_or(bigram_count, |weakest| weakest.min(bigram_count))
        });
        result.strongest_bigram = self.strongest_bigram.max(observed);
        result
    }

    fn syllables(&self) -> usize {
        self.reading.len() / 2
    }

    fn unsupported(&self) -> bool {
        self.words > 1 && self.isolated_singles == self.syllables()
    }

    fn eligible_alternative(&self, config: &RankingConfig) -> bool {
        // Longer phrases often use valid single characters across unseen word pairs.
        // Keep the tighter collocation check for short inputs used to pick characters.
        self.rarest_single >= common_character_frequency(config)
            && (self.syllables() >= 4
                || self.rarest_single.is_infinite()
                || self.strongest_bigram >= config.chinese_composition_min_bigram.max(1))
    }

    fn supported_composition(&self, config: &RankingConfig) -> bool {
        self.words > 1
            && self.isolated_singles <= config.chinese_composition_max_isolated
            && (self.syllables() - self.isolated_singles) * 100
                >= self.syllables() * config.chinese_composition_min_coverage.min(100)
    }

    fn protectable_reading(&self, config: &RankingConfig) -> bool {
        self.phonetics.quality == 0
            && self.phonetics.fuzzy_count == 0
            && !self.auxiliary
            && !self.whole_input_only
            && (self.words == 1 || self.supported_composition(config))
    }

    fn exact_person_name(&self, end: usize) -> bool {
        self.end == end
            && self.words == 1
            && self.is_person_name
            && self.phonetics.quality == 0
            && self.phonetics.fuzzy_count == 0
            && !self.auxiliary
    }

    fn common_whole_word(&self, min_frequency_ppb: u32) -> bool {
        self.words == 1
            && self.syllables() > 1
            && self.phonetics.quality == 0
            && self.phonetics.fuzzy_count == 0
            && !self.auxiliary
            && !self.whole_input_only
            && self.word_frequency >= min_frequency_ppb as f32 / 1_000_000_000.0
    }

    /// An ordinary dictionary word that spells the whole input exactly.
    fn exact_listed_word(&self, syllables: usize) -> bool {
        self.words == 1
            && self.syllables() == syllables
            && self.phonetics.quality == 0
            && self.phonetics.fuzzy_count == 0
            && !self.auxiliary
            && !self.whole_input_only
            && !self.is_person_name
    }

    fn common_exact_reading(&self, config: &RankingConfig) -> bool {
        // Single-character input has its own language and kana reserves.
        if self.syllables() < 2
            || self.phonetics.quality != 0
            || self.phonetics.fuzzy_count != 0
            || self.auxiliary
            || self.whole_input_only
            || self.contains_low_evidence
        {
            return false;
        }
        if self.words == 1 {
            return self.sentence_anchor;
        }
        self.weakest_bigram.is_some_and(|count| count >= 3)
            && self.rarest_single * 1_000_000.0 >= config.chinese_common_per_million as f32
    }

    fn candidate(&self) -> Candidate {
        let mut entry = candidate(
            &self.text,
            Language::Chinese,
            &self.spelling().collect::<Vec<_>>().join(" "),
            CandidateSource::Dictionary,
            self.score,
            self.end,
        );
        entry.annotation = self.phonetics.fuzzy_groups.annotation();
        entry
    }

    fn rank(&self, other: &Self, end: usize) -> Ordering {
        (!self.auxiliary, self.phonetics.quality, self.end != end)
            .cmp(&(!other.auxiliary, other.phonetics.quality, other.end != end))
            .then_with(|| {
                if self.end != end && other.end != end {
                    other.end.cmp(&self.end)
                } else {
                    Ordering::Equal
                }
            })
            .then_with(|| self.phonetics.cost.cmp(&other.phonetics.cost))
            .then_with(|| other.score.total_cmp(&self.score))
            .then_with(|| self.phonetics.fuzzy_count.cmp(&other.phonetics.fuzzy_count))
            .then_with(|| self.text.cmp(&other.text))
            .then_with(|| {
                if self.reading == other.reading {
                    Ordering::Equal
                } else {
                    self.spelling().cmp(other.spelling())
                }
            })
    }

    fn spelling(&self) -> impl Iterator<Item = &'static str> + use<'_> {
        spelling(&self.reading)
    }
}

fn spelling(reading: &[u8]) -> impl Iterator<Item = &'static str> + use<'_> {
    reading
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|&raw| SyllableId::from_raw(u16::from_le_bytes(raw)).map(SyllableId::spelling))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn query<'d>(
    lattice: &Lattice<'_>,
    learned: &[learned::Phrase],
    lexicon: Dictionary<'d>,
    dicts: DictionarySet<'d>,
    auxiliary: auxiliary::Lookup<'_, 'd>,
    selected_prefix: &str,
    budget: Budget,
    settings: &Settings,
    for_correction: bool,
    reserve_after_foreign_context: bool,
    check_abbreviation_competitor: bool,
    mut exact_text: Option<&mut HashSet<String>>,
    mut cache: Option<&mut WordCache<'d>>,
    mut incremental: Option<&mut incremental::Cache<'d>>,
) -> (Vec<Candidate>, ChineseEvidence) {
    let all_direct = budget.paged;
    let limit = budget.limit;
    let beam = if all_direct {
        settings.ranking.page_size.saturating_add(1)
    } else {
        limit
    }
    .saturating_mul(3)
    .max(24);
    let bigram = dicts.get(Kind::ChineseBigram);
    let previous_word = bigram.and_then(|_| {
        selected_prefix
            .char_indices()
            .find_map(|(start, _)| lexicon.zh_word_id(&selected_prefix[start..]).ok().flatten())
    });
    let mut graph = WordGraph {
        lattice,
        learned,
        lexicon,
        auxiliary,
        previous_word,
        max_quality: 0,
        simplified: settings.chinese_script == ChineseScript::Simplified,
        exact_sentences: !for_correction && settings.fuzzy_pairs.is_empty(),
        allow_low_evidence: !for_correction,
    };
    let end = lattice.keys().len();
    let full_pinyin = settings.input_mode == InputMode::FullPinyin;
    let single_syllable = full_pinyin
        && lattice.edges_from(0).iter().any(|edge| {
            edge.end == end && edge.kind == EdgeKind::Exact && edge.auxiliary.is_none()
        });
    let config = &settings.ranking;
    let mut available = [false; 5];
    for offset in 0..end {
        for edge in lattice.edges_from(offset) {
            available[Phonetics::edge(lattice, edge).quality] = true;
        }
    }
    let mut ordered = Vec::new();
    let mut seen = HashSet::new();
    let mut has_full = false;
    let mut deferred_prefix = None;
    let mut evidence = ChineseEvidence::default();
    let mut allow_unsupported = !single_syllable;
    let mut composition_limit = CompositionLimit::new(config);
    for quality in (0..available.len()).filter(|&quality| available[quality]) {
        graph.max_quality = quality;
        let cached = cache
            .as_ref()
            .and_then(|cache| cache.paged.get(&(quality, beam)))
            .filter(|decoded| all_direct || decoded.compatible_first_page);
        let Decoded {
            mut full,
            mut prefixes,
            sentence_alternatives,
            modern_short,
            ..
        } = if let Some(decoded) = cached {
            decoded.clone()
        } else {
            let decoded = decode(
                &graph,
                bigram,
                end,
                beam,
                all_direct,
                config,
                single_syllable,
                deferred_prefix.is_none(),
                cache.as_deref_mut(),
                incremental.as_deref_mut(),
            );
            if all_direct && let Some(cache) = cache.as_deref_mut() {
                cache.paged.insert((quality, beam), decoded.clone());
            }
            decoded
        };
        if quality == 0 {
            evidence.complete_word = full.iter().any(|path| {
                path.words == 1
                    && path.phonetics.quality == 0
                    && path.phonetics.fuzzy_count == 0
                    && !path.auxiliary
                    && !path.whole_input_only
            });
            evidence.low_evidence_word = full.iter().any(|path| {
                path.whole_input_only && !path.is_person_name && path.phonetics.quality == 0
            });
            // A complete syllable keeps its own characters ahead of alternate cuts.
            // Otherwise a weak sentence cannot take the place of a full word hit.
            let first = full.first();
            let promote = if single_syllable {
                full.iter().position(|path| {
                    path.syllables() == 1 && path.phonetics.fuzzy_count == 0 && !path.auxiliary
                })
            } else if !modern_short
                && lattice.keys() != "made"
                && let Some(first) = first.filter(|path| !path.auxiliary && path.words > 1)
            {
                let exact_word = |path: &Path<'_>| {
                    path.words == 1
                        && path.phonetics.quality == 0
                        && path.phonetics.fuzzy_count == 0
                        && !path.auxiliary
                };
                full.iter()
                    .position(|path| {
                        exact_word(path) && (!path.whole_input_only || path.is_person_name)
                    })
                    .filter(|&index| {
                        let word = &full[index];
                        // A longer established name can lead a composed guess on
                        // exact input if no ordinary complete word competes.
                        !first.supported_composition(config)
                            || previous_word.is_none()
                                && word.syllables() == 2
                                && !word.is_person_name
                                && word.common_whole_word(10_000)
                            // A full hit disables the sentence model, so the
                            // composition here only carries the older counts.
                            || previous_word.is_none()
                                && word.syllables() >= 4
                                && !word.is_person_name
                                && word.common_whole_word(100)
                            || word.is_person_name
                                && !word.whole_input_only
                                && word.syllables() >= 3
                                && !full
                                    .iter()
                                    .filter(|path| exact_word(path))
                                    .any(|path| !path.is_person_name)
                    })
            } else {
                None
            };
            if let Some(position) = promote {
                full[..=position].rotate_right(1);
            }
            if !for_correction && full.first().is_some_and(|path| path.syllables() == 2) {
                order_whole_input_pair(&mut full, lexicon, bigram, config);
            }
            if settings.languages.japanese && !for_correction {
                evidence.common_exact = full
                    .iter()
                    .find(|path| {
                        (!modern_short || path.words == 1) && path.common_exact_reading(config)
                    })
                    .map(Path::candidate);
            }
            if check_abbreviation_competitor {
                evidence.abbreviation_competitor = full
                    .iter()
                    .find(|path| path.common_whole_word(10_000))
                    .map(Path::candidate);
            }
            // Names late in the lane may sit behind many opening characters.
            // Keep the best few available to the page merger even on a short query.
            if config.page_size > 1 {
                for path in full.iter().filter(|path| path.exact_person_name(end)) {
                    if evidence.person_name_reserves.len() == 3 {
                        break;
                    }
                    if !evidence
                        .person_name_reserves
                        .iter()
                        .any(|entry| entry.text == path.text.as_ref())
                    {
                        evidence.person_name_reserves.push(path.candidate());
                    }
                }
            }
        }
        let mut composed = Vec::<&str>::new();
        let ordinary = full
            .iter()
            .find(|path| path.phonetics.quality == quality && !path.whole_input_only);
        let mut full = full
            .iter()
            .filter(|path| path.phonetics.quality == quality)
            .filter(|path| {
                sentence_alternatives
                    || std::mem::replace(&mut allow_unsupported, false)
                    || !path.unsupported()
            })
            .filter(|path| {
                if path.words == 1 {
                    return true;
                }
                if composed.contains(&path.text.as_ref())
                    || seen.contains(path.text.as_ref())
                    || path.text.chars().any(japanese_only)
                    || !composition_limit.accept(path.score, path.eligible_alternative(config))
                {
                    return false;
                }
                composed.push(&path.text);
                true
            })
            .peekable();
        let best = full.peek().copied();
        if let Some(best) = best {
            evidence.direct_initials |= quality == 3 && best.words == 1;
            evidence.observe_full(
                quality,
                best.auxiliary,
                best.phonetics.weak_vowel,
                best.phonetics.fuzzy_count != 0,
            );
            if !has_full {
                // An added person may lead the Chinese lane, while ordinary Chinese
                // matches provide the evidence for choosing between languages.
                let best = if best.whole_input_only {
                    ordinary
                } else {
                    Some(best)
                };
                if let Some(best) = best {
                    // Corpus counts put new short alternatives on the page.
                    // They alone do not identify the input language.
                    let display_composition = modern_short && best.words > 1;
                    evidence.protectable_reading =
                        !display_composition && best.protectable_reading(config);
                    evidence.low_evidence_composition =
                        best.words > 1 && best.contains_low_evidence;
                    evidence.partial_completion = quality == 2 && best.syllables() == 1;
                    if quality == 0 && !best.auxiliary && best.words == 1 {
                        evidence.observe_word(best.word_frequency, best.phonetics.fuzzy_count != 0);
                    } else if best.words > 1 && !best.auxiliary {
                        evidence.observe_composition(
                            !display_composition && best.supported_composition(config),
                            best.isolated_singles == best.syllables(),
                        );
                    }
                }
            }
        }
        let mut ordered_paths = Vec::new();
        if single_syllable && quality == 0 {
            let (literal, others): (Vec<_>, Vec<_>) = full.partition(|path| {
                path.syllables() == 1 && path.phonetics.fuzzy_count == 0 && !path.auxiliary
            });
            // Allow for exact foreign reserves and Japanese tail slots on this page.
            let slots = config
                .page_size
                .saturating_sub(
                    config
                        .reserve_slots
                        .max(1)
                        .saturating_add(config.japanese_han_tail),
                )
                .max(1);
            let mut literal = literal.into_iter();
            ordered_paths.extend(literal.by_ref().take(slots).map(DisplayPath::Full));
            let mut others = others.into_iter();
            ordered_paths.extend(others.by_ref().take(1).map(DisplayPath::Full));
            ordered_paths.extend(literal.map(DisplayPath::Full));
            ordered_paths.extend(others.map(DisplayPath::Full));
            prefixes.sort_unstable_by(|a, b| a.rank(b, end));
            ordered_paths.extend(prefixes.iter().map(DisplayPath::Opening));
        } else if let Some(best) = best.filter(|path| path.syllables() > 1) {
            let first_syllable = &best.reading[..2];
            let category = |path: &Opening<'_>| {
                if path.reading.len() > 2 {
                    0
                } else if path.common_character && path.reading == first_syllable {
                    1
                } else if path.common_character {
                    2
                } else if path.nonstandard_character {
                    4
                } else {
                    3
                }
            };
            prefixes.sort_unstable_by(|a, b| {
                category(a)
                    .cmp(&category(b))
                    .then_with(|| {
                        if category(a) == 0 {
                            // Open a long sentence with its highest-scoring two-syllable word.
                            let prioritize = |path: &Opening<'_>| {
                                best.syllables() >= 5 && path.reading.len() != 4
                            };
                            prioritize(a)
                                .cmp(&prioritize(b))
                                .then_with(|| b.score.total_cmp(&a.score))
                        } else {
                            b.frequency.total_cmp(&a.frequency)
                        }
                    })
                    .then_with(|| a.as_path().rank(&b.as_path(), end))
            });
            let words = prefixes.partition_point(|path| category(path) == 0);
            let first_common = prefixes.partition_point(|path| category(path) <= 1);
            let opening_words = words.min(2);
            let dynamic = quality == 0 && !best.auxiliary && !for_correction;
            let mut rest = Vec::new();
            ordered_paths.extend(full.by_ref().take(3).map(DisplayPath::Full));
            if dynamic {
                evidence.name_only_alternatives_in_head = ordered_paths.len() > 1
                    && ordered_paths[1..].iter().all(|path| {
                        matches!(path, DisplayPath::Full(path) if path.whole_input_only && path.is_person_name)
                    });
                // Listed words stay ahead of the characters that only open the input.
                let mut rare_words = if best.syllables() == 2 {
                    RARE_WORDS_IN_HEAD
                } else {
                    0
                };
                for path in full.by_ref() {
                    let common =
                        path.words > 1 || path.common_whole_word(config.chinese_common_word_ppb);
                    let rare = !common && rare_words > 0 && path.exact_listed_word(2);
                    rare_words -= usize::from(rare);
                    if common || rare {
                        ordered_paths.push(DisplayPath::Full(path));
                    } else {
                        rest.push(path);
                    }
                }
            }
            let common_end = if dynamic {
                words.saturating_add(config.page_size).min(first_common)
            } else {
                first_common
            };
            ordered_paths.extend(prefixes[..opening_words].iter().map(DisplayPath::Opening));
            ordered_paths.extend(prefixes[words..common_end].iter().map(DisplayPath::Opening));
            ordered_paths.extend(rest.into_iter().chain(full).map(DisplayPath::Full));
            ordered_paths.extend(
                prefixes[common_end..first_common]
                    .iter()
                    .map(DisplayPath::Opening),
            );
            ordered_paths.extend(
                prefixes[opening_words..words]
                    .iter()
                    .map(DisplayPath::Opening),
            );
            ordered_paths.extend(prefixes[first_common..].iter().map(DisplayPath::Opening));
        } else {
            prefixes.sort_unstable_by(|a, b| a.rank(b, end));
            let first_full_count = if !prefixes.is_empty() && quality != 2 {
                3
            } else {
                limit
            };
            ordered_paths.extend(full.by_ref().take(first_full_count).map(DisplayPath::Full));
            let mut lengths = HashSet::new();
            ordered_paths.extend(
                prefixes
                    .iter()
                    .filter(|path| lengths.insert(path.end))
                    .map(DisplayPath::Opening),
            );
            ordered_paths.extend(full.map(DisplayPath::Full));
            ordered_paths.extend(prefixes.iter().map(DisplayPath::Opening));
        }
        if modern_short
            && best.is_some_and(|path| {
                path.syllables() == 2 && path.common_whole_word(config.chinese_common_word_ppb)
            })
            && ordered_paths.len() > 3
            && let Some(index) = ordered_paths[..3]
                .iter()
                .position(|path| matches!(path, DisplayPath::Full(path) if path.words > 1))
        {
            ordered_paths[index..=3].rotate_left(1);
        }
        for path in ordered_paths {
            let opening;
            let path = match path {
                DisplayPath::Full(path) => path,
                DisplayPath::Opening(word) => {
                    opening = word.as_path();
                    &opening
                }
            };
            let covers_input = path.end == end;
            if covers_input
                && !path.whole_input_only
                && path.phonetics.quality == 0
                && path.phonetics.fuzzy_count == 0
                && path
                    .weakest_bigram
                    .is_none_or(|count| count >= settings.ranking.chinese_composition_min_bigram)
                && let Some(exact) = exact_text.as_deref_mut()
                && exact.insert(path.text.to_string())
            {
                evidence.exact_person_matches += usize::from(path.exact_person_name(end));
            }
            if deferred_prefix.is_some() && !covers_input {
                continue;
            }
            if seen.insert(path.text.clone()) {
                if ordered.is_empty() {
                    evidence.first_is_person_name = path.exact_person_name(end);
                }
                if path.auxiliary && evidence.auxiliary_head == ordered.len() {
                    evidence.auxiliary_head += 1;
                }
                if covers_input && path.words > 1 {
                    evidence
                        .compositions
                        .push((ordered.len(), path.eligible_alternative(config)));
                }
                if covers_input
                    && settings.languages.japanese
                    && path.words > 1
                    && !path.supported_composition(config)
                {
                    evidence.weak_compositions.insert(path.text.to_string());
                }
                let entry = path.candidate();
                if settings.languages.japanese
                    && !for_correction
                    && covers_input
                    && (1..3).contains(&ordered.len())
                    && path.is_person_name
                    && path.common_whole_word(config.chinese_common_word_ppb)
                {
                    evidence.established_name_word.get_or_insert(ordered.len());
                }
                // Keep room for a completion when all displayed exact hits are
                // opening words and a weaker parse can consume the remaining keys.
                if !all_direct
                    && !has_full
                    && !covers_input
                    && limit > 1
                    && ordered.len() + 1 == limit
                    && available[quality + 1..].contains(&true)
                    && !lattice.top_paths(1).is_empty()
                {
                    deferred_prefix = Some(entry);
                    continue;
                }
                has_full |= covers_input;
                if reserve_after_foreign_context
                    && covers_input
                    && evidence.protectable_candidates.len() < FOREIGN_CONTEXT_CHINESE_SLOTS
                    && path.protectable_reading(config)
                {
                    evidence.protectable_candidates.push(ordered.len());
                }
                ordered.push(entry);
                if ordered.len() == limit {
                    return (ordered, evidence);
                }
            }
        }
    }
    ordered.extend(deferred_prefix);
    (ordered, evidence)
}

pub(super) fn next_initial_words<'d>(
    lattice: &Lattice<'_>,
    lexicon: Dictionary<'d>,
    dicts: DictionarySet<'d>,
    settings: &Settings,
    selected_prefix: &str,
    learned: &[learned::Phrase],
    incremental: Option<&mut incremental::Cache<'d>>,
) -> Vec<Candidate> {
    // Frequencies in the Chinese lexicon are normalized per token.
    const MIN_FREQUENCY: f32 = 0.000_010;
    let bigram = dicts.get(Kind::ChineseBigram);
    let previous_word = bigram.and_then(|_| {
        selected_prefix
            .char_indices()
            .find_map(|(start, _)| lexicon.zh_word_id(&selected_prefix[start..]).ok().flatten())
    });
    let mut graph = WordGraph {
        lattice,
        learned: &[],
        lexicon,
        auxiliary: auxiliary::Lookup::Off,
        previous_word,
        max_quality: 0,
        simplified: settings.chinese_script == ChineseScript::Simplified,
        exact_sentences: settings.fuzzy_pairs.is_empty(),
        allow_low_evidence: false,
    };
    let end = lattice.keys().len();
    let mut matches = WordMatches {
        words: Vec::new(),
        dependencies: incremental::Dependencies::default(),
    };
    graph.collect(
        0,
        &mut Vec::new(),
        Phonetics::default(),
        incremental::Gates {
            cheapest: &[],
            max_cost: usize::MAX,
        },
        &mut matches,
        None,
    );
    let mut words: Vec<_> = matches
        .words
        .iter()
        .filter(|word| {
            word.end == end
                && word.entry.frequency >= MIN_FREQUENCY
                && !word.entry.is_person_name
                && !word.entry.whole_input_only
                && !word.entry.word.chars().any(japanese_only)
        })
        .collect();
    words.sort_unstable_by(|a, b| {
        b.entry
            .frequency
            .total_cmp(&a.entry.frequency)
            .then_with(|| a.entry.word.cmp(b.entry.word))
            .then_with(|| a.reading.cmp(b.reading))
    });
    if let Some(best) = words.first() {
        // A near tie can share the page while the opening characters remain easy to pick.
        return std::iter::once(*best)
            .chain(words.iter().copied().find(|word| {
                settings.ranking.page_size >= 6
                    && word.entry.word != best.entry.word
                    && word.entry.frequency >= best.entry.frequency * 0.8
            }))
            .map(|word| {
                candidate(
                    word.entry.word,
                    Language::Chinese,
                    &spelling(word.reading).collect::<Vec<_>>().join(" "),
                    CandidateSource::Dictionary,
                    word.log_frequency,
                    end,
                )
            })
            .collect();
    }
    // Short inputs only promote dictionary words. For a longer sentence,
    // let the usual decoder score supported continuations across word boundaries.
    if sentence::exact_syllables(lattice) < 4 {
        return Vec::new();
    }
    let learned: Vec<_> = learned
        .iter()
        .filter(|phrase| phrase.end < end)
        .cloned()
        .collect();
    graph.learned = &learned;
    let config = &settings.ranking;
    let decoded = decode(
        &graph,
        bigram,
        end,
        24,
        false,
        config,
        false,
        false,
        None,
        incremental,
    );
    let best = decoded.full.iter().find(|path| {
        path.words > 1
            && !path.is_person_name
            && path.word_frequency >= MIN_FREQUENCY
            && path.supported_composition(config)
            && path.eligible_alternative(config)
            && !path.text.chars().any(japanese_only)
    });
    best.map(Path::candidate).into_iter().collect()
}

#[allow(clippy::too_many_arguments)]
fn decode<'d>(
    graph: &WordGraph<'_, '_, 'd>,
    bigram: Option<Dictionary<'d>>,
    end: usize,
    beam: usize,
    all_direct: bool,
    config: &RankingConfig,
    single_syllable: bool,
    show_openings: bool,
    cache: Option<&mut WordCache<'d>>,
    incremental: Option<&mut incremental::Cache<'d>>,
) -> Decoded<'d> {
    // Skip sentence decoding for input with a stranded key. Prefix words can
    // still be collected directly from offset zero.
    let mut cheapest = vec![usize::MAX; end + 1];
    cheapest[end] = 0;
    for offset in (0..end).rev() {
        cheapest[offset] = graph
            .lattice
            .edges_from(offset)
            .iter()
            .filter_map(|edge| {
                let phonetics = Phonetics::edge(graph.lattice, edge);
                (phonetics.quality <= graph.max_quality).then(|| {
                    phonetics
                        .cost
                        .saturating_add(cheapest[graph.lattice.next_offset(edge)])
                })
            })
            .min()
            .unwrap_or(usize::MAX);
    }
    // Additional initials are strictly worse within the same precision tier.
    // Bound the weak-reading search around the cheapest complete phonetic path.
    let max_cost = if graph.max_quality >= 3 {
        cheapest[0].saturating_add(6)
    } else {
        usize::MAX
    };
    let sentence_syllables = if graph.exact_sentences
        && graph.max_quality == 0
        && cheapest[0] == 0
        && !single_syllable
    {
        sentence::exact_syllables(graph.lattice)
    } else {
        0
    };
    let word_model = bigram.and_then(Dictionary::zh_word_model);
    let modern_short = word_model.is_some()
        && graph.previous_word.is_none()
        && (2..=3).contains(&sentence_syllables);
    let sparse = word_model.is_some_and(|model| model.has_sparse_pairs())
        && (modern_short || sentence_syllables >= 8);
    let mut sentence_alternatives = sentence_syllables >= 4 || modern_short;
    // Fill the gap between two-syllable word lookup and the sentence model.
    // Score only complete two-word paths, after preserving exact word hits.
    let mut short_phrase =
        (!modern_short || sparse) && sentence_syllables == 3 && graph.previous_word.is_none();
    let scoring = if sparse {
        sentence::Scoring::SparseWittenBell
    } else if modern_short || word_model.is_some() && sentence_syllables >= 4 {
        sentence::Scoring::WittenBell
    } else if (4..=7).contains(&sentence_syllables) {
        sentence::Scoring::Legacy
    } else {
        sentence::Scoring::Outgoing
    };
    let mut sentence = (scoring != sentence::Scoring::Outgoing)
        .then(|| sentence::Model::new(graph.lexicon, bigram, scoring, modern_short));
    let mut positions: Vec<Position<'d>> = (0..=end).map(|_| Position::default()).collect();
    positions[0].paths.push(Path {
        text: Cow::Borrowed(""),
        text_hash: 0,
        reading: Cow::Borrowed(&[]),
        last: graph.previous_word,
        phonetics: Phonetics::default(),
        score: 0.0,
        end: 0,
        auxiliary: false,
        words: 0,
        isolated_singles: 0,
        last_isolated: false,
        weakest_bigram: None,
        word_frequency: 0.0,
        is_person_name: false,
        whole_input_only: false,
        sentence_anchor: false,
        needs_sentence_anchor: false,
        contains_low_evidence: false,
        rarest_single: f32::INFINITY,
        strongest_bigram: 0,
    });
    let mut direct = Vec::new();
    let mut nonstandard_direct = Vec::new();
    let mut has_rare_form = false;
    let mut prefixes = Vec::new();
    let incremental = incremental.filter(|_| {
        // For these lengths a complete dictionary hit may switch the scoring
        // mode at offset zero. A saved prefix cannot make that decision.
        !all_direct
            && (sentence_syllables == 0 || sentence_syllables >= 8)
            && !single_syllable
            && cheapest[0] != usize::MAX
    });
    let gates = incremental::Gates {
        cheapest: &cheapest,
        max_cost,
    };
    let mut replay = incremental.map(|cache| {
        cache.replay(
            graph,
            gates,
            beam,
            sentence_alternatives,
            show_openings,
            scoring,
            &mut positions,
            &mut prefixes,
        )
    });
    let mut words = WordMatches {
        words: Vec::new(),
        dependencies: incremental::Dependencies::default(),
    };
    let mut pattern = Vec::new();
    let mut local_followers = HashMap::new();
    let (mut word_cache, followers, mut patterns) = if let Some(cache) = cache {
        (
            cache.words.as_mut(),
            &mut cache.followers,
            cache.correction_patterns.as_mut(),
        )
    } else {
        (None, &mut local_followers, None)
    };
    let mut word_scores = HashMap::new();
    let mut buffers = PathBuffers {
        free: Vec::new(),
        limit: if end >= incremental::MIN_KEYS {
            beam.saturating_mul(8).min(128)
        } else {
            0
        },
    };
    let mut supported_words = HashSet::new();
    let fuzzy_penalty = config.chinese_fuzzy_penalty as f32 / 1024.0;
    let mut active_beam = beam;
    let offset = replay.as_ref().map_or(0, |replay| replay.offset());
    let mut learned = &graph.learned[graph
        .learned
        .partition_point(|phrase| phrase.start < offset)..];
    let mut dependencies = replay
        .as_ref()
        .map_or_else(Default::default, |replay| replay.dependencies());
    for start in offset..end {
        if let Some(replay) = &mut replay {
            replay.save(start, dependencies, &positions, &prefixes);
        }
        let (phrases, rest) =
            learned.split_at(learned.partition_point(|phrase| phrase.start <= start));
        learned = rest;
        let mut paths = std::mem::take(&mut positions[start].paths);
        if paths.is_empty() {
            continue;
        }
        prune(
            &mut paths,
            end,
            active_beam,
            sentence_alternatives,
            &mut buffers,
        );
        let min_cost = paths
            .iter()
            .map(|path| path.phonetics.cost)
            .min()
            .unwrap_or(0);
        let word_cap = if start == 0 {
            usize::MAX
        } else {
            max_cost.saturating_sub(min_cost)
        };
        let mut collect = |output: &mut WordMatches<'d>, pattern: &mut Vec<_>| {
            let suffix_costs = if start == 0 { &[][..] } else { &cheapest };
            graph.collect(
                start,
                pattern,
                Phonetics::default(),
                incremental::Gates {
                    cheapest: suffix_costs,
                    max_cost: word_cap,
                },
                output,
                patterns.as_deref_mut(),
            );
        };
        let matches = if let Some(cache) = word_cache.as_deref_mut() {
            let matches = cache
                .entry((start, graph.max_quality, word_cap))
                .or_insert_with(|| {
                    let mut matches = WordMatches {
                        words: Vec::new(),
                        dependencies: incremental::Dependencies::default(),
                    };
                    collect(&mut matches, &mut pattern);
                    matches
                });
            dependencies.include(matches.dependencies);
            &matches.words
        } else {
            words.words.clear();
            words.dependencies = incremental::Dependencies::default();
            collect(&mut words, &mut pattern);
            dependencies.include(words.dependencies);
            &words.words
        };
        let matches_count = matches.len();
        if matches_count == 0 && phrases.is_empty() {
            continue;
        }
        if start == 0
            && (3..=7).contains(&sentence_syllables)
            && !modern_short
            && (sentence_alternatives || short_phrase)
            && matches
                .iter()
                .any(|word| word.end == end && !word.entry.whole_input_only)
        {
            // Exact dictionary words retain their existing competition and ordering.
            sentence = None;
            sentence_alternatives = false;
            short_phrase = false;
        }
        if sentence.is_some() && !modern_short && !sparse {
            active_beam = beam.min(12);
        }
        // Broad initials matches probe the same follower lists for every word
        // at this position. Resolve each predecessor once before the inner loop.
        if sentence.is_none()
            && let Some(dict) = bigram
        {
            for last in paths.iter().filter_map(|path| path.last) {
                let scores = followers
                    .entry(last)
                    .or_insert_with(|| BigramScores::Rows(dict.zh_follower_rows(last)));
                if matches_count >= 32 {
                    scores.index();
                }
            }
        }
        let outgoing = paths
            .iter()
            .map(|path| path.last.and_then(|last| followers.get(&last)))
            .collect::<Vec<_>>();
        let sentence_contexts = sentence.as_mut().map(|model| {
            paths
                .iter()
                .map(|path| model.context(path.last))
                .collect::<Vec<_>>()
        });
        let phrase_objects = |word: &&Word<'_>| {
            word.end == end
                && word.phonetics.cost == 0
                && word.phonetics.fuzzy_count == 0
                && !word.entry.is_person_name
                && !word.entry.whole_input_only
        };
        let phrase_heads = (short_phrase && start > 0).then(|| {
            paths
                .iter()
                .zip(&outgoing)
                .enumerate()
                .map(|(index, (path, outgoing))| {
                    if path.words == 1
                        && path.syllables() <= 2
                        && path.phonetics.cost == 0
                        && !path.is_person_name
                        && path.word_frequency > 0.0
                    {
                        if sentence::is_verb(&path.text) {
                            let objects = matches
                                .iter()
                                .filter(phrase_objects)
                                .filter(|word| path.syllables() + word.reading.len() / 2 == 3);
                            sentence::object_slot_bonus(objects.map(|word| {
                                let (_, bonus) = if let Some(contexts) = &sentence_contexts {
                                    let inverse_count = sentence.as_ref().map_or(0.0, |model| {
                                        model.inverse_unigram_count(word.entry.id)
                                    });
                                    contexts[index].score(&word.entry, None, inverse_count)
                                } else {
                                    outgoing.map_or((0, 0.0), |scores| scores.score(word.entry.id))
                                };
                                let score = word.log_frequency + bonus;
                                (word.entry.word, score)
                            }))
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    }
                })
                .collect::<Vec<_>>()
        });
        // Most words in a broad initials match have no bigram with any
        // surviving predecessor. Check that once per word instead of once
        // per path, and bound the best possible unigram-only continuation.
        let broad = sentence.is_none() && matches_count >= 64 && paths.len() >= 16;
        let mut best = [None::<(usize, f32)>; 5];
        if broad {
            supported_words.clear();
            let mut visited = HashSet::new();
            for (path, scores) in paths.iter().zip(&outgoing) {
                if let Some(scores) = scores
                    && visited.insert(path.last)
                {
                    scores.add_words(&mut supported_words);
                }
                let slot = &mut best[path.phonetics.quality];
                let bound = (path.phonetics.cost, path.score);
                if slot.is_none_or(|(cost, score)| {
                    bound.0 < cost || bound.0 == cost && bound.1 > score
                }) {
                    *slot = Some(bound);
                }
            }
        }
        let allows_sentence_words = sentence.is_some() && !sparse;
        let matches = || {
            matches.iter().filter(|word| {
                // 鱻 is available by its exact single-character reading in the paged list.
                let complete = start == 0 && word.end == end;
                let permitted = if word.entry.low_evidence() {
                    graph.allow_low_evidence
                        && (complete || allows_sentence_words)
                        && word.phonetics.quality == 0
                        && word.phonetics.cost == 0
                        && word.phonetics.fuzzy_count == 0
                        && !word.auxiliary
                } else {
                    !word.entry.whole_input_only || complete
                };
                permitted && (all_direct || !graph.simplified || word.entry.word != "鱻")
            })
        };
        for word in matches() {
            if cheapest[word.end] == usize::MAX {
                continue;
            }
            let mut unigram = word.score(fuzzy_penalty);
            if sentence.is_some() && !sparse {
                unigram -= sentence::WORD_COST;
                if word.entry.low_evidence() && (start > 0 || word.end < end) {
                    unigram -= sentence::LOW_EVIDENCE_COST;
                }
            }
            if config.chinese_word_bigram_weight != 0
                && start == 0
                && word.end == end
                && (!word.entry.whole_input_only || word.entry.low_evidence())
                && let Some(bigram) = bigram
            {
                let mut chars = word.entry.word.chars();
                // Only two-character words use an internal bigram score.
                let bonus = if let (Some(left), Some(right), None) =
                    (chars.next(), chars.next(), chars.next())
                {
                    *word_scores.entry(word.entry.id).or_insert_with(|| {
                        let count = (|| {
                            let mut left_buf = [0; 4];
                            let mut right_buf = [0; 4];
                            let left = graph
                                .lexicon
                                .zh_word_id(left.encode_utf8(&mut left_buf))
                                .ok()??;
                            let right = graph
                                .lexicon
                                .zh_word_id(right.encode_utf8(&mut right_buf))
                                .ok()??;
                            bigram.zh_bigram(left, right).ok().flatten()
                        })()
                        .unwrap_or(0);
                        bigram_bonus(count) * (config.chinese_word_bigram_weight as f32 / 1024.0)
                    })
                } else {
                    0.0
                };
                unigram += bonus;
            }
            if start == 0 && word.end == end {
                // Complete dictionary matches do not compete for the sentence beam.
                has_rare_form |= graph.simplified && word.entry.word == "鱻";
                let count = score_bigram(bigram, graph.previous_word, word.entry.id);
                let target = if nonstandard_character(word) {
                    &mut nonstandard_direct
                } else {
                    &mut direct
                };
                target.push(paths[0].extend(
                    word,
                    unigram + bigram_bonus(count),
                    (0, 0),
                    config.chinese_composition_min_bigram,
                    &mut buffers,
                ));
                continue;
            }
            let phrase_heads = phrase_heads.as_deref().filter(|_| phrase_objects(&word));
            let without_bigram = broad && !supported_words.contains(&word.entry.id);
            if without_bigram
                && phrase_heads.is_none()
                && !word.auxiliary
                && best.iter().enumerate().all(|(quality, bound)| {
                    bound.is_none_or(|(cost, score)| {
                        let cost = cost + word.phonetics.cost;
                        let quality = quality.max(word.phonetics.quality);
                        cost.saturating_add(cheapest[word.end]) > max_cost
                            || positions[word.end].cutoffs[quality].is_some_and(|(old, minimum)| {
                                cost > old || cost == old && score + (unigram + 0.0) < minimum
                            })
                    })
                })
            {
                continue;
            }
            let boundary = sentence
                .as_mut()
                .and_then(|model| model.first_character(word.entry.word));
            let inverse_count = sentence
                .as_ref()
                .map_or(0.0, |model| model.inverse_unigram_count(word.entry.id));
            for (index, (previous, outgoing)) in paths.iter().zip(&outgoing).enumerate() {
                // An exact but sparsely attested segment needs an adjacent
                // ordinary word. Two weak segments cannot support each other.
                if previous.needs_sentence_anchor && !word.sentence_anchor()
                    || word.entry.low_evidence() && word.end == end && !previous.sentence_anchor
                {
                    continue;
                }
                let cost = previous.phonetics.cost + word.phonetics.cost;
                if cost.saturating_add(cheapest[word.end]) > max_cost {
                    continue;
                }
                let next = &mut positions[word.end];
                let quality = previous.phonetics.quality.max(word.phonetics.quality);
                let cutoff = next.cutoffs[quality];
                if cutoff.is_some_and(|(old, _)| cost > old) && !word.auxiliary {
                    continue;
                }
                let (count, bonus) = if let Some(contexts) = &sentence_contexts {
                    contexts[index].score(&word.entry, boundary, inverse_count)
                } else if without_bigram {
                    (0, 0.0)
                } else {
                    outgoing.map_or((0, 0.0), |scores| scores.score(word.entry.id))
                };
                let mut score = unigram + bonus;
                if modern_short && sentence_syllables == 2 && word.end == end {
                    // With a single possible transition, the absolute count
                    // helps distinguish a common pair from a strong ratio
                    // caused by a very rare predecessor.
                    score += 0.35 * (count as f32).ln_1p();
                }
                if let Some(heads) = phrase_heads
                    && previous.syllables() + word.reading.len() / 2 == 3
                {
                    score += heads[index];
                }
                if cutoff
                    .is_some_and(|(old, minimum)| cost == old && previous.score + score < minimum)
                    && !word.auxiliary
                {
                    continue;
                }
                let bigram_count = sentence_contexts.as_ref().map_or(count, |contexts| {
                    contexts[index].evidence(word.entry.id, count)
                });
                let observed = if modern_short {
                    count
                } else {
                    count.max(bigram_count)
                };
                next.paths.push(previous.extend(
                    word,
                    score,
                    (bigram_count, if previous.words > 0 { observed } else { 0 }),
                    config.chinese_composition_min_bigram,
                    &mut buffers,
                ));
                if next.paths.len() >= active_beam.saturating_mul(8) {
                    prune(
                        &mut next.paths,
                        end,
                        active_beam,
                        sentence_alternatives,
                        &mut buffers,
                    );
                    next.update_cutoffs(active_beam);
                }
            }
        }
        if graph.max_quality == 0 {
            for phrase in phrases {
                dependencies.end = dependencies.end.max(phrase.end);
                let word = phrase.dictionary_word(graph.lexicon);
                let mut unigram = phrase.score(word.as_ref());
                if sentence.is_some() && !sparse {
                    unigram -= sentence::WORD_COST;
                }
                let boundary = sentence
                    .as_mut()
                    .and_then(|model| model.first_character(&phrase.text));
                let inverse_count = sentence
                    .as_ref()
                    .zip(word.as_ref())
                    .map_or(0.0, |(model, word)| model.inverse_unigram_count(word.id));
                let next = &mut positions[phrase.end];
                for (index, previous) in paths.iter().enumerate().filter(|(_, path)| {
                    path.phonetics.cost == 0
                        && path.phonetics.fuzzy_count == 0
                        && !path.needs_sentence_anchor
                }) {
                    let (count, bonus, observed) = match (&sentence_contexts, word.as_ref()) {
                        (Some(contexts), Some(word)) => {
                            let context = contexts[index];
                            let (count, bonus) = context.score(word, boundary, inverse_count);
                            let evidence = context.evidence(word.id, count);
                            (evidence, bonus, count.max(evidence))
                        }
                        // An out-of-vocabulary learned phrase is an unseen
                        // successor and receives the same backoff as any other.
                        (Some(contexts), None) => (0, contexts[index].unobserved_lift(), 0),
                        (None, Some(word)) => {
                            let (count, bonus) =
                                outgoing[index].map_or((0, 0.0), |scores| scores.score(word.id));
                            (count, bonus, count)
                        }
                        (None, None) => (0, 0.0, 0),
                    };
                    next.paths.push(previous.extend_phrase(
                        phrase,
                        word.as_ref().map(|word| word.id),
                        unigram + bonus,
                        (count, if previous.words > 0 { observed } else { 0 }),
                        config.chinese_composition_min_bigram,
                    ));
                    if next.paths.len() >= active_beam.saturating_mul(8) {
                        prune(
                            &mut next.paths,
                            end,
                            active_beam,
                            sentence_alternatives,
                            &mut buffers,
                        );
                        next.update_cutoffs(active_beam);
                    }
                }
            }
        }
        if start == 0 && show_openings {
            prefixes.extend(
                matches()
                    .filter(|word| {
                        word.end != end
                            && word.phonetics.quality == graph.max_quality
                            && !word.entry.whole_input_only
                    })
                    .map(|word| {
                        let count = score_bigram(bigram, graph.previous_word, word.entry.id);
                        let nonstandard_character = nonstandard_character(word);
                        Opening {
                            text: word.entry.word,
                            reading: word.reading,
                            phonetics: word.phonetics,
                            end: word.end,
                            auxiliary: word.auxiliary,
                            score: word.score(fuzzy_penalty) + bigram_bonus(count),
                            frequency: word.entry.frequency,
                            common_character: word.reading.len() == 2
                                && word.entry.frequency >= common_character_frequency(config)
                                && !nonstandard_character,
                            nonstandard_character,
                        }
                    }),
            );
        }
        if buffers.limit != 0 {
            for path in paths {
                buffers.recycle(path);
            }
        }
    }

    let mut full = positions.pop().unwrap_or_default().paths;
    prune(
        &mut full,
        end,
        active_beam,
        sentence_alternatives,
        &mut buffers,
    );
    let compatible_first_page = !has_rare_form;
    if !direct.is_empty() {
        cap_added_names(&mut direct);
        if graph.max_quality == 0 && graph.previous_word.is_none() {
            // Score a complete two-syllable dictionary word by its
            // lexical entry. A second path from its component characters must
            // not give the same spelling a different unigram rank.
            full.retain(|path| {
                if path.syllables() != 2 {
                    return true;
                }
                let Some(word) = direct.iter_mut().find(|word| {
                    word.phonetics.quality == 0
                        && word.text_hash == path.text_hash
                        && word.text == path.text
                }) else {
                    return true;
                };
                if word.is_person_name {
                    // Training counts a name as its separate characters.
                    word.strongest_bigram = word.strongest_bigram.max(path.strongest_bigram);
                }
                false
            });
        }
        // Reserve the tail up front so a broad initials match does not grow twice.
        full.reserve(direct.len() + nonstandard_direct.len());
        full.extend(direct);
        full.sort_unstable_by(|a, b| a.rank(b, end));
        prefer_ordinary_word(&mut full);
    }
    nonstandard_direct.sort_unstable_by(|a, b| a.rank(b, end));
    full.extend(nonstandard_direct);
    if modern_short {
        order_short_compositions(&mut full, sentence_syllables, config);
    }
    Decoded {
        full,
        prefixes,
        compatible_first_page,
        sentence_alternatives,
        modern_short,
    }
}

/// Put an ordinary word ahead of a person whose score is practically equal.
fn prefer_ordinary_word(paths: &mut [Path<'_>]) {
    const TIE: f32 = 0.15;
    let exact_word = |path: &Path<'_>| {
        path.words == 1
            && path.phonetics.quality == 0
            && path.phonetics.fuzzy_count == 0
            && !path.auxiliary
    };
    let Some(name) = paths.iter().position(exact_word) else {
        return;
    };
    if !paths[name].is_person_name {
        return;
    }
    let word = paths[name..]
        .iter()
        .position(|path| exact_word(path) && !path.is_person_name && !path.whole_input_only)
        .map(|offset| name + offset);
    if let Some(word) = word
        && paths[word].syllables() == paths[name].syllables()
        && paths[name].score - paths[word].score < TIE
    {
        paths[name..=word].rotate_right(1);
    }
}

fn order_short_compositions(paths: &mut Vec<Path<'_>>, syllables: usize, config: &RankingConfig) {
    let whole_word = |path: &Path<'_>| {
        path.words == 1 && !path.whole_input_only && path.syllables() == syllables
    };
    let best_word = paths
        .iter()
        .find(|path| whole_word(path))
        .map(|path| path.score);
    let common_pair = syllables == 2
        && paths
            .iter()
            .any(|path| whole_word(path) && path.common_whole_word(config.chinese_common_word_ppb));
    let min_count = config.chinese_composition_min_bigram.max(1);
    if best_word.is_none()
        && (syllables == 3
            || !paths
                .iter()
                .any(|path| path.words > 1 && path.strongest_bigram >= min_count))
    {
        // With no word hit the normal beam supplies a fallback even when the
        // model lacks enough evidence for a reserved two-character pair.
        return;
    }
    let mut alternatives = Vec::new();
    paths.retain(|path| {
        if path.words <= 1 {
            return true;
        }
        let limit = if common_pair { 1 } else { 3 };
        let enough_evidence = path.strongest_bigram >= min_count;
        let strong_alternative =
            syllables == 2 || best_word.is_none_or(|best| path.score > best + 0.5);
        if alternatives.len() < limit && enough_evidence && strong_alternative {
            alternatives.push(path.clone());
        }
        false
    });
    let protected = if common_pair { 4 } else { 1 };
    let insert = paths
        .iter()
        .enumerate()
        .filter(|(_, path)| whole_word(path))
        .take(protected)
        .last()
        .map_or(0, |(index, _)| index + 1);
    // A name the corpus shows at least as often as every guess leads them.
    // The best remaining one follows the first guess.
    let count = alternatives
        .iter()
        .map(|path| path.strongest_bigram)
        .max()
        .map_or(min_count, |count| count.max(min_count));
    let exact_name = |path: &Path<'_>| {
        path.is_person_name
            && path.syllables() == syllables
            && path.phonetics.quality == 0
            && path.phonetics.fuzzy_count == 0
    };
    let mut guesses = insert;
    for index in insert..paths.len() {
        if exact_name(&paths[index]) && paths[index].strongest_bigram >= count {
            paths[guesses..=index].rotate_right(1);
            guesses += 1;
        }
    }
    // Without a common word, guesses alone must not hide the next listed word either.
    let exact_word = |path: &Path<'_>| !common_pair && path.exact_listed_word(syllables);
    if syllables == 2 && alternatives.len() > 1 {
        let mut place = 1;
        for wanted in [&exact_word as &dyn Fn(&Path<'_>) -> bool, &exact_name] {
            if let Some(offset) = paths[guesses..].iter().position(wanted) {
                let path = paths.remove(guesses + offset);
                alternatives.insert(place, path);
                place += 1;
            }
        }
    }
    paths.splice(guesses..guesses, alternatives);
}

fn order_whole_input_pair(
    paths: &mut [Path<'_>],
    lexicon: Dictionary<'_>,
    bigram: Option<Dictionary<'_>>,
    config: &RankingConfig,
) {
    let exact_pair = |path: &Path<'_>| {
        path.syllables() == 2
            && path.phonetics.quality == 0
            && path.phonetics.fuzzy_count == 0
            && !path.auxiliary
    };
    // Compositions are few. Only look for a competing whole-input word if a
    // composition is already ahead of it, and keep ordinary dictionary order.
    let Some(first_pair) = paths
        .iter()
        .position(|path| path.words == 2 && exact_pair(path))
    else {
        return;
    };
    let Some(mut word) = paths[first_pair + 1..]
        .iter()
        .position(|path| path.whole_input_only && !path.is_person_name && exact_pair(path))
        .map(|offset| first_pair + 1 + offset)
    else {
        return;
    };
    let prior = bigram
        .and_then(Dictionary::zh_word_model)
        .map_or(0.0, |model| {
            let word = &paths[word];
            let expected = model.unigram_denominator(0.0) * word.word_frequency;
            let split_count = word.text.char_indices().nth(1).and_then(|(at, _)| {
                let (left, right) = word.text.split_at(at);
                let previous = lexicon.zh_word_id(left).ok().flatten()?;
                let next = lexicon.zh_word_id(right).ok().flatten()?;
                model.context(previous).map(|context| context.count(next))
            });
            // The word may have been counted as two tokens in training.
            // When that count is available, it limits the dictionary prior.
            split_count
                .filter(|&count| count > 0)
                .map_or(expected, |count| expected.min(count as f32 * (4.0 / 3.0)))
        });
    // Require several times the usual composition count as direct evidence,
    // and scale that floor up when the whole-input word has a higher prior.
    let minimum = (config
        .chinese_composition_min_bigram
        .max(1)
        .saturating_mul(4) as f32)
        .max(prior);
    for pair in (first_pair..word).rev() {
        let path = &paths[pair];
        if path.words == 2
            && exact_pair(path)
            && path.reading == paths[word].reading
            && (path.strongest_bigram as f32) < minimum
        {
            paths[pair..=word].rotate_left(1);
            word -= 1;
        }
    }
}

fn cap_added_names(direct: &mut [Path<'_>]) {
    let mut base = f32::NEG_INFINITY;
    let mut base_name = f32::NEG_INFINITY;
    let mut added = f32::NEG_INFINITY;
    for path in direct.iter().filter(|path| path.phonetics.quality == 0) {
        if path.whole_input_only && path.is_person_name {
            added = added.max(path.score);
        } else if !path.whole_input_only {
            base = base.max(path.score);
            if path.is_person_name {
                base_name = base_name.max(path.score);
            }
        }
    }
    if base.is_finite() && added.is_finite() {
        // Use the actual decoder score (including bigrams and alternate cuts).
        // Keep the strongest base name ahead of additions on the same keys.
        let reference = if base_name.is_finite() {
            base_name
        } else {
            base
        };
        let ceiling = reference + 0.8_f32.ln();
        let shift = (added - ceiling).max(0.0);
        for path in direct.iter_mut().filter(|path| {
            path.whole_input_only && path.is_person_name && path.phonetics.quality == 0
        }) {
            path.score -= shift;
        }
    }
}

fn score_bigram(bigram: Option<Dictionary<'_>>, previous: Option<WordId>, next: WordId) -> u32 {
    bigram
        .zip(previous)
        .and_then(|(dict, previous)| dict.zh_bigram(previous, next).ok().flatten())
        .unwrap_or(0)
}

fn bigram_bonus(count: u32) -> f32 {
    if count == 0 {
        0.0
    } else {
        (count as f32).ln_1p()
    }
}

impl Word<'_> {
    fn sentence_anchor(&self) -> bool {
        self.reading.len() >= 4
            && self.entry.frequency >= 0.000_001
            && !self.entry.whole_input_only
            && !self.entry.is_person_name
    }

    fn score(&self, fuzzy_penalty: f32) -> f32 {
        self.log_frequency - self.phonetics.fuzzy_count as f32 * fuzzy_penalty
    }
}

#[derive(Clone, Default)]
struct Position<'a> {
    paths: Vec<Path<'a>>,
    cutoffs: [Option<(usize, f32)>; 5],
}

impl Position<'_> {
    fn update_cutoffs(&mut self, beam: usize) {
        self.cutoffs = [None; 5];
        let mut counts = [0; 5];
        for path in &self.paths {
            let quality = path.phonetics.quality;
            counts[quality] += 1;
            if counts[quality] == beam {
                self.cutoffs[quality] = Some((path.phonetics.cost, path.score));
            }
        }
    }
}

fn extend_hash(prefix: u64, word: &str) -> u64 {
    // Hash only the new bytes, so pruning need not rescan each long sentence.
    word.bytes().fold(prefix, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

#[derive(PartialEq, Eq)]
struct History<'a> {
    last: Option<WordId>,
    text: &'a str,
    text_hash: u64,
}

impl Hash for History<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.last.hash(state);
        self.text_hash.hash(state);
    }
}

fn prune(
    paths: &mut Vec<Path<'_>>,
    end: usize,
    limit: usize,
    sentence: bool,
    buffers: &mut PathBuffers,
) {
    paths.sort_unstable_by(|a, b| a.rank(b, end));
    let mut kept = [0; 5];
    let mut seen = HashSet::new();
    let mut histories = HashMap::<_, usize>::new();
    let indices = paths
        .iter()
        .enumerate()
        .filter_map(|(index, path)| {
            let count = &mut kept[path.phonetics.quality];
            let last = if sentence && path.end == end {
                None
            } else {
                path.last
            };
            if *count == limit
                || !seen.insert(History {
                    last,
                    text: &path.text,
                    text_hash: path.text_hash,
                })
            {
                return None;
            }
            if sentence && path.end != end {
                // A continuation sees only the last word and can add the same
                // score to each history. Keep several distinct texts per word.
                let histories = histories.entry(last).or_default();
                if *histories == 5 {
                    return None;
                }
                *histories += 1;
            }
            *count += 1;
            Some(index)
        })
        .collect::<Vec<_>>();
    for (to, from) in indices.iter().copied().enumerate() {
        paths.swap(to, from);
    }
    if buffers.limit == 0 {
        paths.truncate(indices.len());
    } else {
        for path in paths.drain(indices.len()..) {
            buffers.recycle(path);
        }
    }
}
