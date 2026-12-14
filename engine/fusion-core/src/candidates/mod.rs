//! Independent candidate lists and match evidence for cross-language ranking.

pub(crate) mod abbreviations;
mod autocorrect;
mod chinese;
pub(crate) use chinese::incremental::{
    Cache as SentenceCache, MIN_KEYS as SENTENCE_CACHE_MIN_KEYS,
};

pub(crate) struct SentenceCaches<'a> {
    revision: (u64, u64),
    decoder: SentenceCache<'a>,
    next_initial: SentenceCache<'a>,
    correction: SentenceCache<'a>,
    #[cfg(test)]
    invalidations: usize,
}

impl Default for SentenceCaches<'_> {
    fn default() -> Self {
        Self {
            revision: (0, 0),
            decoder: SentenceCache::new(),
            next_initial: SentenceCache::new(),
            correction: SentenceCache::for_corrections(),
            #[cfg(test)]
            invalidations: 0,
        }
    }
}

impl SentenceCaches<'_> {
    pub(crate) fn validate(&mut self, revision: (u64, u64)) {
        if self.revision != revision {
            *self = Self {
                revision,
                #[cfg(test)]
                invalidations: self.invalidations + 1,
                ..Self::default()
            };
        }
    }
}
mod japanese;
pub(crate) use japanese::PrefixMemo;
mod mixed;

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::{
    Candidate, CandidateSource, InputMode, Language, Query, Settings, auxiliary,
    dictionary::{Dictionary, DictionarySet, EnWord, Kind},
    pinyin, prediction,
    ranking::{
        ChineseEvidence, JapaneseEvidence, PinyinEvidence, PlacementReason, RankingMemory,
        context_language,
    },
    romaji,
};

#[derive(Default)]
pub struct CandidateLanes {
    pub zh: Vec<Candidate>,
    pub ja: Vec<Candidate>,
    pub en: Vec<Candidate>,
}

#[derive(Clone, Copy)]
pub(super) struct Budget {
    pub limit: usize,
    // Paged lists retain the full-list ordering rules at any depth.
    pub paged: bool,
}

/// Query-local memoization for the paged list and its compatibility first page.
#[derive(Default)]
pub(crate) struct QueryCache<'a> {
    words: chinese::WordCache<'a>,
    learned: Option<Vec<chinese::learned::Phrase>>,
    next_initial_words: Option<Vec<Candidate>>,
    romaji: Option<japanese::PrefixHits<'a>>,
    correction: Option<(bool, bool, Vec<autocorrect::ChineseHit>)>,
    pub needs_full_tail: bool,
    pub full_japanese_tail: bool,
}

/// Return the range for a zero-based display page. Keep rare mixed readings
/// on their own final pages, even if the preceding page has space left.
pub fn page_range(entries: &[Candidate], page: usize, page_size: usize) -> Range<usize> {
    let size = page_size.max(1);
    let rare_start =
        entries.partition_point(|entry| entry.source != CandidateSource::RareMixedReading);
    let normal_pages = rare_start.div_ceil(size);
    let (offset, end) = if page < normal_pages {
        (page * size, rare_start)
    } else {
        (
            rare_start.saturating_add((page - normal_pages).saturating_mul(size)),
            entries.len(),
        )
    };
    offset.min(end)..offset.saturating_add(size).min(end)
}

fn japanese_only(ch: char) -> bool {
    // Kokuji without a Chinese equivalent have no entry in the variant map.
    "垰峠込凧辻畑榊枠凪躾笹雫匂".contains(ch)
}

/// Whether a single character sorts after ordinary Chinese characters of the same reading.
pub fn is_deferred_chinese_character(ch: char) -> bool {
    japanese_only(ch)
        || "扌氵忄亻犭礻衤讠冫辶丬钅纟饣灬宀冖疒艹".contains(ch)
        || matches!(ch, '\u{2e80}'..='\u{2fdf}')
        || crate::variants::nontraditional_variant(ch)
}

#[derive(Default)]
pub(crate) struct Lookup {
    pub lanes: CandidateLanes,
    pub chinese: ChineseEvidence,
    pub japanese: JapaneseEvidence,
    pub english_frequency: Option<u32>,
    pub english_name_only: bool,
    pub pinyin: PinyinEvidence,
    pub long_word: Option<Candidate>,
    pub chinese_exact_text: HashSet<String>,
    pub zh_corrections: Vec<Candidate>,
    pub zh_full_finals: usize,
    pub en_corrections: Vec<Candidate>,
    pub next_initial_words: Vec<Candidate>,
    pub literal_chinese: bool,
    pub next_initial_reading: bool,
    pub paged: bool,
}

impl Lookup {
    pub(crate) fn place_next_initial_words(&mut self, limit: usize) {
        let lane = &mut self.lanes.zh;
        for (index, mut word) in std::mem::take(&mut self.next_initial_words)
            .into_iter()
            .enumerate()
        {
            if let Some(index) = lane.iter().position(|entry| entry.text == word.text) {
                word.merge_origins(&lane.remove(index));
            }
            let position = self.chinese.auxiliary_head + index * 4;
            lane.insert(position.min(lane.len()), word);
        }
        lane.truncate(limit);
    }

    pub(crate) fn place_corrections(&mut self, limit: usize) {
        if !self.zh_corrections.is_empty() {
            let mut finals = std::mem::take(&mut self.zh_corrections);
            if self.literal_chinese {
                finals.retain(|entry| !self.lanes.zh.iter().any(|other| other.text == entry.text));
                self.lanes.zh.extend(finals);
            } else {
                self.lanes
                    .zh
                    .retain(|original| !finals.iter().any(|entry| entry.text == original.text));
                let ordinary = finals.split_off(self.zh_full_finals);
                let position = usize::from(self.pinyin.complete && !self.lanes.zh.is_empty());
                self.lanes.zh.splice(position..position, ordinary);
                self.lanes.zh.splice(0..0, finals);
            }
            self.lanes.zh.truncate(limit);
        }
        if !self.en_corrections.is_empty() {
            self.lanes
                .en
                .splice(0..0, std::mem::take(&mut self.en_corrections));
            deduplicate(&mut self.lanes.en, limit);
        }
    }

    pub(crate) fn place_chinese_long_word(&mut self, page_size: usize, limit: usize) {
        if let Some(entry) = &self.long_word {
            place_long_word(
                &mut self.lanes.zh,
                None,
                &self.chinese_exact_text,
                entry,
                page_size,
                if self.paged { usize::MAX } else { limit },
            );
            self.lanes.zh.truncate(limit);
        }
    }
}

pub(crate) fn place_long_word(
    entries: &mut Vec<Candidate>,
    mut placements: Option<&mut Vec<PlacementReason>>,
    chinese_exact: &HashSet<String>,
    prediction: &Candidate,
    page_size: usize,
    limit: usize,
) {
    if page_size < 2 || limit < page_size || entries.is_empty() {
        return;
    }
    let position = entries.len().min(page_size - 1);
    let existing = entries
        .iter()
        .position(|entry| entry.text == prediction.text);
    if existing.is_some_and(|index| index < page_size) {
        return;
    }
    if let Some(entry) = entries.get(position) {
        let is_weaker = match entry.language {
            Language::Chinese => {
                !chinese_exact.contains(&entry.text)
                    && entry.source == CandidateSource::Dictionary
                    && !(entry.covered_keys == prediction.covered_keys
                        && entry.annotation.is_some())
            }
            _ => matches!(
                entry.source,
                CandidateSource::DictionaryPrefix | CandidateSource::Kana
            ),
        };
        if !is_weaker {
            return;
        }
    }
    let mut prediction = prediction.clone();
    if let Some(index) = existing {
        prediction.merge_origins(&entries.remove(index));
        if let Some(reasons) = placements.as_deref_mut() {
            reasons.remove(index);
        }
    }
    entries.insert(position, prediction);
    entries.truncate(limit);
    if let Some(placements) = placements {
        placements.insert(position, PlacementReason::LongWordPrediction);
        placements.truncate(limit);
    }
}

impl CandidateLanes {
    /// Round-robin display in fixed lane order, without language recognition.
    pub fn interleave(self, limit: usize) -> Vec<Candidate> {
        let mut lanes = [
            self.zh.into_iter(),
            self.ja.into_iter(),
            self.en.into_iter(),
        ];
        let mut result = Vec::new();
        while result.len() < limit {
            let before = result.len();
            for lane in &mut lanes {
                if let Some(candidate) = lane.next() {
                    result.push(candidate);
                    if result.len() == limit {
                        break;
                    }
                }
            }
            if result.len() == before {
                break;
            }
        }
        result
    }
}

pub(crate) struct LookupCaches<'a, 'd> {
    pub query: Option<&'a mut QueryCache<'d>>,
    pub prefixes: &'a PrefixMemo,
    pub sentence: Option<&'a mut SentenceCaches<'d>>,
}

pub(crate) struct LookupOptions<'a, 'd> {
    pub auxiliary: auxiliary::Lookup<'a, 'd>,
    pub forced_language: Option<Language>,
    pub selected_prefix: &'a str,
    pub paged: bool,
    pub memory: Option<&'a RankingMemory>,
    pub check_abbreviation_competitor: bool,
}

pub(crate) fn query<'d>(
    settings: &Settings,
    dicts: DictionarySet<'d>,
    query: Query<'_>,
    LookupOptions {
        auxiliary,
        forced_language,
        selected_prefix,
        paged,
        memory,
        check_abbreviation_competitor,
    }: LookupOptions<'_, 'd>,
    LookupCaches {
        query: mut cache,
        prefixes,
        mut sentence,
    }: LookupCaches<'_, 'd>,
) -> Lookup {
    let Query { keys, limit, .. } = query;
    let mut lookup = Lookup {
        paged,
        ..Lookup::default()
    };
    if keys.is_empty() || limit == 0 {
        return lookup;
    }
    let lattice = pinyin::parse(keys, settings).ok();
    lookup.pinyin = PinyinEvidence::from_lattice(lattice.as_ref(), &settings.input_mode);
    let context = context_language(query.context_before_cursor);
    let lanes = &mut lookup.lanes;
    if let (Some(lexicon), Some(lattice)) = (dicts.get(Kind::Chinese), &lattice) {
        let matching = || {
            memory.map_or_else(Vec::new, |memory| {
                chinese::learned::Phrase::matching(lattice, settings, memory)
            })
        };
        let uncached;
        let (learned, words, next_initial_cache) = if let Some(cache) = cache.as_deref_mut() {
            (
                cache.learned.get_or_insert_with(matching).as_slice(),
                Some(&mut cache.words),
                Some(&mut cache.next_initial_words),
            )
        } else {
            uncached = matching();
            (uncached.as_slice(), None, None)
        };
        let complete_long_word = settings.prediction.long_word
            && settings.ranking.page_size >= 2
            && limit >= settings.ranking.page_size;
        let reserve_after_foreign_context = forced_language.is_none()
            && lookup.pinyin.complete
            && limit.min(settings.ranking.page_size) > 1
            && matches!(context, Language::Japanese | Language::English)
            && settings.languages.enabled(context);
        (lanes.zh, lookup.chinese) = chinese::query(
            lattice,
            learned,
            lexicon,
            dicts,
            auxiliary,
            selected_prefix,
            Budget { limit, paged },
            settings,
            false,
            reserve_after_foreign_context,
            check_abbreviation_competitor,
            (complete_long_word || settings.languages.japanese)
                .then_some(&mut lookup.chinese_exact_text),
            words,
            sentence.as_deref_mut().map(|cache| &mut cache.decoder),
        );
        let long_word = |entries: &[Candidate]| {
            prediction::long_word(
                lattice,
                lexicon,
                &settings.chinese_script,
                settings.prediction.long_word_min_frequency_ppb,
                entries,
            )
        };
        if complete_long_word {
            // Use the same shortlist regardless of page depth. Placement merges
            // any later occurrence without expanding the rest of the lane.
            lookup.long_word =
                long_word(&lanes.zh[..lanes.zh.len().min(settings.ranking.page_size)]);
        }
        let vowel_tail = settings.input_mode == InputMode::FullPinyin
            && keys.ends_with(['a', 'e', 'o'])
            && !lookup.chinese.has_exact_word();
        let separated_vowel = vowel_tail && keys.as_bytes().iter().rev().nth(1) == Some(&b'\'');
        let next_initial = (!lookup.pinyin.complete || separated_vowel)
            .then(|| lattice.with_next_initial(vowel_tail))
            .flatten();
        lookup.next_initial_reading = next_initial.is_some();
        lookup.literal_chinese = !lanes.zh.is_empty()
            && (lookup.pinyin.complete
                || lookup.chinese.complete_word
                || lookup.chinese.direct_initials
                || lookup.next_initial_reading);
        if let Some((lattice, _)) = &next_initial {
            let mut complete = || {
                chinese::next_initial_words(
                    lattice,
                    lexicon,
                    dicts,
                    settings,
                    selected_prefix,
                    learned,
                    sentence.as_deref_mut().map(|cache| &mut cache.next_initial),
                )
            };
            lookup.next_initial_words = if let Some(cache) = next_initial_cache {
                cache.get_or_insert_with(complete).clone()
            } else {
                complete()
            };
        }
    }
    let mut borrowed_originals = Vec::new();
    if settings.languages.japanese {
        let readings = romaji::parse(keys).unwrap_or_default();
        let (ja, originals, evidence) = japanese::query(
            keys,
            &readings,
            lattice.as_ref(),
            dicts,
            settings,
            Budget { limit, paged },
            cache.as_ref().is_some_and(|cache| cache.full_japanese_tail),
            forced_language == Some(Language::Japanese) || context == Language::Japanese,
            (
                &lanes.zh[..lanes.zh.len().min(settings.ranking.page_size)],
                !lookup.chinese.weak_compositions.is_empty(),
            ),
            cache.as_deref_mut().map(|cache| &mut cache.romaji),
            dicts.prefix_memo.unwrap_or(prefixes),
        );
        lanes.ja = ja;
        lookup.japanese = evidence;
        borrowed_originals = originals;
    }
    if paged && let Some(cache) = cache.as_deref_mut() {
        // The merged tail can draw from behind the lane prefix for deferred
        // Han spellings or for originals below filtered English completions.
        cache.needs_full_tail |= lookup.japanese.pinyin_only
            || settings.languages.english && !borrowed_originals.is_empty();
    }
    if settings.languages.english {
        (lanes.en, lookup.english_frequency, lookup.english_name_only) = english(
            keys,
            dicts.get(Kind::English),
            limit,
            &settings.ranking,
            lookup.japanese.proper_name && !lookup.japanese.by_original,
        );
        if settings.input_mode == InputMode::FullPinyin
            && forced_language != Some(Language::English)
            && keys.len() == 2
            && keys.bytes().all(|key| key.is_ascii_alphabetic())
            && !settings
                .ranking
                .english_two_letter_words
                .split_ascii_whitespace()
                .any(|word| word.eq_ignore_ascii_case(keys))
            && !lanes.en.iter().any(|entry| {
                entry.source == CandidateSource::Dictionary && entry.reading.contains('\'')
            })
        {
            lookup.english_frequency = None;
            lookup.english_name_only = false;
            lanes
                .en
                .retain(|entry| entry.source != CandidateSource::Dictionary);
        }
        let raw = !keys.bytes().any(|byte| byte.is_ascii_uppercase())
            && lanes
                .en
                .last()
                .is_some_and(|c| c.source == CandidateSource::RawInput);
        let raw = raw.then(|| lanes.en.pop().expect("last candidate checked"));
        lanes.en.extend(borrowed_originals);
        lanes.en.extend(raw);
    }
    deduplicate(&mut lanes.en, limit);
    if settings.autocorrect {
        if settings.input_mode == InputMode::FullPinyin
            && lookup.english_frequency.is_none()
            && !lookup.chinese.complete_word
            && !lookup.chinese.strong(&settings.ranking)
        {
            let complete = lookup.pinyin.complete;
            let compose = !lookup.japanese.exact;
            let mut correct = || {
                autocorrect::chinese(
                    keys,
                    dicts,
                    settings,
                    complete,
                    compose,
                    selected_prefix,
                    sentence.as_deref_mut().map(|cache| &mut cache.correction),
                )
            };
            let hits = if let Some(cache) = cache {
                if let Some((old_complete, old_compose, entries)) = &cache.correction
                    && (*old_complete, *old_compose) == (complete, compose)
                {
                    entries.clone()
                } else {
                    let entries = correct();
                    cache.correction = Some((complete, compose, entries.clone()));
                    entries
                }
            } else {
                correct()
            };
            (lookup.zh_corrections, lookup.zh_full_finals) = autocorrect::filter_chinese_hits(
                hits,
                &mut lanes.zh,
                &mut lookup.chinese,
                keys.len(),
                lookup.literal_chinese,
                settings,
            );
        }
        if settings.languages.english
            && lookup.english_frequency.is_none()
            && let Some(lexicon) = dicts.get(Kind::English)
        {
            lookup.en_corrections = autocorrect::english(keys, lexicon, limit);
        }
    }
    lookup
}

fn english(
    keys: &str,
    lexicon: Option<Dictionary<'_>>,
    limit: usize,
    config: &crate::ranking::RankingConfig,
    japanese_proper_name: bool,
) -> (Vec<Candidate>, Option<u32>, bool) {
    if !keys
        .bytes()
        .all(|byte| byte.is_ascii_alphabetic() || byte == b'\'')
    {
        return (Vec::new(), None, false);
    }
    let lowercase = keys.to_ascii_lowercase();
    let exact = lexicon.filter(|_| keys.len() > 1).and_then(|dict| {
        let match_word = |spelling: &str| {
            dict.en_exact(spelling)
                .ok()?
                .flatten()
                .max_by_key(|word| word.frequency)
        };
        let mut best = match_word(&lowercase);
        if !lowercase.contains('\'')
            && best
                .as_ref()
                .is_none_or(|word| word.frequency < config.english_common_frequency)
        {
            let mut contraction = lowercase.clone();
            let mut contracted: Option<EnWord<'_>> = None;
            for offset in 1..lowercase.len() {
                contraction.insert(offset, '\'');
                if let Some(word) = match_word(&contraction)
                    && contracted
                        .as_ref()
                        .is_none_or(|current| word.frequency > current.frequency)
                {
                    contracted = Some(word);
                }
                contraction.remove(offset);
            }
            if let Some(word) = contracted
                && (best.is_none() || word.frequency >= config.english_common_frequency)
            {
                best = Some(word);
            }
        }
        best.filter(|word| {
            !japanese_proper_name
                || keys != lowercase
                || word.frequency >= config.english_common_frequency
        })
    });
    let mut hits: Vec<_> = lexicon
        .filter(|_| keys.len() >= config.english_prefix_min)
        .and_then(|dict| dict.en_prefix(&lowercase).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .collect();
    hits.sort_unstable_by_key(|hit| (std::cmp::Reverse(hit.frequency), hit.word));
    let mut results = Vec::new();
    if keys != lowercase {
        results.push(candidate(
            keys,
            Language::English,
            keys,
            CandidateSource::RawInput,
            0.0,
            keys.len(),
        ));
    }
    if let Some(word) = &exact {
        let first_person = word
            .word
            .strip_prefix("i'")
            .map(|ending| format!("I'{ending}"));
        results.push(candidate(
            first_person.as_deref().unwrap_or(word.word),
            Language::English,
            word.word,
            CandidateSource::Dictionary,
            word.frequency as f32,
            keys.len(),
        ));
    }
    let mut names: Vec<_> = lexicon
        .filter(|_| keys.len() > 1)
        .and_then(|dict| dict.en_names(&lowercase).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .collect();
    names.sort_unstable_by_key(|hit| (std::cmp::Reverse(hit.frequency), hit.word));
    let name_frequency = names.first().map(|_| 1);
    results.extend(names.into_iter().take(limit).map(|name| {
        candidate(
            name.word,
            Language::English,
            &lowercase,
            CandidateSource::Dictionary,
            // Keep an ordinary exact English word ahead of a homographic name.
            name.frequency.min(1000) as f32 / 1024.0,
            keys.len(),
        )
    }));
    results.extend(
        hits.into_iter()
            .filter(|hit| hit.word != lowercase)
            .take(limit)
            .map(|hit| {
                candidate(
                    hit.word,
                    Language::English,
                    hit.word,
                    CandidateSource::DictionaryPrefix,
                    hit.frequency as f32,
                    keys.len(),
                )
            }),
    );
    if exact.is_none() && name_frequency.is_none() && keys == lowercase {
        results.push(candidate(
            keys,
            Language::English,
            keys,
            CandidateSource::RawInput,
            0.0,
            keys.len(),
        ));
    }
    let name_only = exact.is_none() && name_frequency.is_some();
    (
        results,
        exact.map(|word| word.frequency).or(name_frequency),
        name_only,
    )
}

fn deduplicate(candidates: &mut Vec<Candidate>, limit: usize) {
    let mut seen = HashMap::<String, usize>::new();
    let mut output = Vec::<Candidate>::new();
    for candidate in candidates.drain(..) {
        if let Some(&index) = seen.get(&candidate.text) {
            for origin in candidate.origins() {
                output[index].add_origin(origin);
            }
        } else if output.len() < limit {
            seen.insert(candidate.text.clone(), output.len());
            output.push(candidate);
        }
    }
    *candidates = output;
}

pub(crate) fn candidate(
    text: &str,
    language: Language,
    reading: &str,
    source: CandidateSource,
    score: f32,
    covered_keys: usize,
) -> Candidate {
    Candidate {
        text: text.into(),
        language,
        reading: reading.into(),
        source,
        score,
        covered_keys,
        annotation: None,
        alternate_origins: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_ranges_keep_rare_candidates_after_short_regular_pages() {
        let regular = candidate(
            "通常",
            Language::Japanese,
            "",
            CandidateSource::Dictionary,
            0.0,
            6,
        );
        let rare = candidate(
            "創氏",
            Language::Japanese,
            "",
            CandidateSource::RareMixedReading,
            0.0,
            6,
        );
        let entries = [regular.clone(), regular, rare.clone(), rare];
        assert_eq!(page_range(&entries, 0, 9), 0..2);
        assert_eq!(page_range(&entries, 1, 9), 2..4);
        assert_eq!(page_range(&entries, 2, 9), 4..4);
        assert_eq!(page_range(&entries[2..], 0, 9), 0..2);
        assert_eq!(page_range(&entries, usize::MAX, 9), 4..4);
    }

    #[test]
    fn page_tail_preserves_exact_matches_at_capacity() {
        let exact = |text| {
            candidate(
                text,
                Language::Chinese,
                "",
                CandidateSource::Dictionary,
                0.0,
                8,
            )
        };
        let suggestion = candidate(
            "中华人民共和国",
            Language::Chinese,
            "",
            CandidateSource::LongWordPrediction,
            0.0,
            8,
        );
        let protected = HashSet::from(["中华".into(), "中画".into()]);
        let mut entries = vec![exact("中华"), exact("中画")];
        place_long_word(&mut entries, None, &protected, &suggestion, 2, 2);
        assert_eq!(entries, [exact("中华"), exact("中画")]);

        let japanese = candidate(
            "中華",
            Language::Japanese,
            "ちゅうか",
            CandidateSource::PinyinOnly,
            0.0,
            8,
        );
        let mut entries = vec![exact("中华"), japanese.clone()];
        place_long_word(&mut entries, None, &protected, &suggestion, 2, 2);
        assert_eq!(entries, [exact("中华"), japanese]);

        let mut entries = vec![exact("中华"), exact("中"), exact("中画")];
        place_long_word(&mut entries, None, &protected, &suggestion, 2, 3);
        assert_eq!(entries, [exact("中华"), suggestion.clone(), exact("中")]);
        let mut entries = vec![exact("中华"), exact("中"), exact("中画")];
        place_long_word(&mut entries, None, &protected, &suggestion, 2, 4);
        assert_eq!(
            entries,
            [
                exact("中华"),
                suggestion.clone(),
                exact("中"),
                exact("中画")
            ]
        );

        let mut entries = vec![exact("中华"), exact("中"), exact(&suggestion.text)];
        place_long_word(&mut entries, None, &protected, &suggestion, 2, 4);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>(),
            ["中华", suggestion.text.as_str(), "中"]
        );
        assert!(
            entries[1]
                .origins()
                .any(|origin| origin.source == CandidateSource::Dictionary)
        );
    }
}
