//! Platform-independent engine API.

pub mod auxiliary;
pub mod candidates;
pub mod composition;
pub mod dictionary;
pub mod pinyin;
pub mod prediction;
pub mod punctuation;
pub mod ranking;
pub mod romaji;
mod variants;

use std::{io, path::Path, sync::Mutex};

pub use candidates::CandidateLanes;
use dictionary::DictionarySet;
use punctuation::PunctuationMode;
use ranking::{
    Learning, MemoryExportReport, MemoryImportReport, MemoryIssue, MemoryStatus, RankedCandidates,
    RankingConfig, RankingMemory, RankingOptions, SyncStatus,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    FullPinyin,
    Shuangpin {
        scheme_id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuzzyPair {
    ZZh,
    CCh,
    SSh,
    NL,
    HF,
    RL,
    AnAng,
    EnEng,
    InIng,
    IanIang,
    UanUang,
    FaHua,
    FanHuan,
    FangHuang,
    FeiHui,
    FenHun,
    FengHong,
    FoHuo,
    FuHu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LanguageOptions {
    pub english: bool,
    pub japanese: bool,
}

impl Default for LanguageOptions {
    fn default() -> Self {
        Self {
            english: true,
            japanese: true,
        }
    }
}

impl LanguageOptions {
    pub fn enabled(self, language: Language) -> bool {
        match language {
            Language::Chinese => true,
            Language::Japanese => self.japanese,
            Language::English => self.english,
            Language::Other => false,
        }
    }

    pub fn has_multiple(self) -> bool {
        self.japanese || self.english
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PagingKeys {
    pub arrows: bool,
    pub minus_equal: bool,
    pub brackets: bool,
}

impl Default for PagingKeys {
    fn default() -> Self {
        Self {
            arrows: true,
            minus_equal: false,
            brackets: true,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Settings {
    pub input_mode: InputMode,
    pub fuzzy_pairs: Vec<FuzzyPair>,
    pub languages: LanguageOptions,
    pub pinyin: pinyin::PinyinOptions,
    pub ranking: RankingConfig,
    pub chinese_script: ChineseScript,
    pub punctuation_mode: PunctuationMode,
    pub prediction: prediction::PredictionSettings,
    pub autocorrect: bool,
    pub paging_keys: PagingKeys,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input_mode: InputMode::default(),
            fuzzy_pairs: Vec::new(),
            languages: LanguageOptions::default(),
            pinyin: pinyin::PinyinOptions::default(),
            ranking: RankingConfig::default(),
            chinese_script: ChineseScript::default(),
            punctuation_mode: PunctuationMode::default(),
            prediction: prediction::PredictionSettings::default(),
            autocorrect: true,
            paging_keys: PagingKeys::default(),
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub enum ChineseScript {
    #[default]
    Simplified,
    /// Reserved for traditional output. Currently accepts the dictionary's original forms.
    Traditional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Language {
    #[serde(rename = "zh")]
    Chinese,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "other")]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CandidateSource {
    Dictionary,
    DictionaryPrefix,
    UserDictionary,
    MixedReading,
    PinyinOnly,
    RareMixedReading,
    Loanword,
    LoanwordByOriginal,
    Kana,
    RawInput,
    LongWordPrediction,
    Autocorrect,
    Abbreviation,
    AfterCommitPrediction,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Candidate {
    pub text: String,
    pub language: Language,
    pub reading: String,
    pub source: CandidateSource,
    pub score: f32,
    /// Exclusive end of the consumed prefix, in UTF-8 bytes of the query keys.
    pub covered_keys: usize,
    pub annotation: Option<String>,
    pub alternate_origins: Vec<CandidateOrigin>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CandidateOrigin {
    pub language: Language,
    pub reading: String,
    pub source: CandidateSource,
    pub annotation: Option<String>,
}

impl Candidate {
    /// Marks the English lane's English entries, including case-preserving spellings.
    pub fn is_english_word(&self) -> bool {
        self.language == Language::English
    }

    pub fn origins(&self) -> impl Iterator<Item = CandidateOrigin> + '_ {
        std::iter::once(self.primary_origin()).chain(self.alternate_origins.iter().cloned())
    }

    fn primary_origin(&self) -> CandidateOrigin {
        CandidateOrigin {
            language: self.language,
            reading: self.reading.clone(),
            source: self.source,
            annotation: self.annotation.clone(),
        }
    }

    pub(crate) fn add_origin(&mut self, origin: CandidateOrigin) {
        if origin != self.primary_origin() && !self.alternate_origins.contains(&origin) {
            self.alternate_origins.push(origin);
        }
    }

    pub(crate) fn merge_origins(&mut self, other: &Self) {
        if self.covered_keys == other.covered_keys {
            for origin in other.origins() {
                self.add_origin(origin);
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Query<'a> {
    pub keys: &'a str,
    pub context_before_cursor: &'a str,
    pub limit: usize,
}

#[derive(Debug)]
pub struct SelectionFeedback<'a> {
    pub keys: &'a str,
    pub candidate: &'a Candidate,
    pub allow_learning: bool,
}

pub struct Engine<'dict> {
    settings: Settings,
    dictionaries: DictionarySet<'dict>,
    xiaohe_auxiliary: Option<std::sync::Arc<auxiliary::Table>>,
    memory: RankingMemory,
    prediction_memory: prediction::PredictionMemory,
    prefix_memo: candidates::PrefixMemo,
    decoder_revision: u64,
    sentence_cache: Mutex<candidates::SentenceCaches<'dict>>,
}

impl<'dict> Engine<'dict> {
    pub fn new(settings: Settings) -> Self {
        Self::with_ranking_memory(settings, RankingMemory::default())
    }

    /// Reuse selection feedback across engines that share a local session.
    pub fn with_ranking_memory(settings: Settings, memory: RankingMemory) -> Self {
        Self::with_session_memories(settings, memory, prediction::PredictionMemory::default())
    }

    /// Preserve both kinds of feedback when a host rebuilds the engine for each edit.
    pub fn with_session_memories(
        settings: Settings,
        memory: RankingMemory,
        prediction_memory: prediction::PredictionMemory,
    ) -> Self {
        Self {
            settings,
            dictionaries: DictionarySet::default(),
            xiaohe_auxiliary: None,
            memory,
            prediction_memory,
            prefix_memo: candidates::PrefixMemo::default(),
            decoder_revision: 0,
            sentence_cache: Mutex::default(),
        }
    }

    pub fn attach_dictionaries(&mut self, dictionaries: DictionarySet<'dict>) {
        self.dictionaries = dictionaries;
        self.prefix_memo = candidates::PrefixMemo::default();
        self.advance_decoder_revision();
    }

    /// Whether any dictionary is attached, including a partial dictionary pack.
    pub fn has_dictionaries(&self) -> bool {
        dictionary::Kind::ALL
            .into_iter()
            .any(|kind| self.dictionaries.get(kind).is_some())
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn set_xiaohe_auxiliary(&mut self, table: Option<std::sync::Arc<auxiliary::Table>>) {
        self.xiaohe_auxiliary = table;
        self.advance_decoder_revision();
    }

    /// Reload the user's table. A missing or invalid file restores the radical fallback.
    pub fn load_xiaohe_auxiliary(&mut self, path: &std::path::Path) -> io::Result<()> {
        let table = auxiliary::Table::load(path).map(std::sync::Arc::new);
        self.set_xiaohe_auxiliary(table.as_ref().ok().cloned());
        table.map(|_| ())
    }

    pub fn auxiliary_source(&self) -> auxiliary::Source {
        self.auxiliary_lookup().source()
    }

    /// Shape codes for a single Han character, from the active auxiliary source.
    pub fn auxiliary_hint(&self, text: &str) -> Option<std::borrow::Cow<'dict, str>> {
        let options = &self.settings.pinyin.auxiliary;
        if !options.enabled || !options.show_shape_codes {
            return None;
        }
        self.auxiliary_lookup().hint(text)
    }

    pub fn import_xiaohe_auxiliary(
        &self,
        source: &std::path::Path,
        destination: &std::path::Path,
    ) -> (
        auxiliary::ImportReport,
        Result<auxiliary::Table, auxiliary::ImportError>,
    ) {
        auxiliary::import(source, destination, self.dictionaries)
    }

    pub fn import_xiaohe_auxiliary_with_directory(
        &self,
        source: &Path,
        destination: &Path,
        dictionary_directory: Option<&Path>,
    ) -> (
        auxiliary::ImportReport,
        Result<auxiliary::Table, auxiliary::ImportError>,
    ) {
        auxiliary::import_with_directory(
            source,
            destination,
            self.dictionaries,
            dictionary_directory,
        )
    }

    fn auxiliary_lookup(&self) -> auxiliary::Lookup<'_, 'dict> {
        auxiliary::Lookup::new(
            &self.settings.pinyin.auxiliary,
            self.xiaohe_auxiliary.as_deref(),
            self.dictionaries.get(dictionary::Kind::Auxiliary),
        )
    }

    pub fn update_settings(&mut self, settings: Settings) {
        self.settings = settings;
        self.advance_decoder_revision();
    }

    fn advance_decoder_revision(&mut self) {
        self.decoder_revision = self.decoder_revision.wrapping_add(1);
    }

    /// Release the decoder's checkpoints when the host ends a composition.
    pub fn clear_composition_cache(&self) {
        if let Ok(mut cache) = self.sentence_cache.lock() {
            *cache = candidates::SentenceCaches::default();
        }
    }

    pub fn set_punctuation_mode(&mut self, mode: punctuation::PunctuationMode) {
        self.settings.punctuation_mode = mode;
    }

    pub fn parse_pinyin<'a>(
        &self,
        keys: &'a str,
    ) -> Result<pinyin::Lattice<'a>, pinyin::ParseError> {
        pinyin::parse(keys, &self.settings)
    }

    pub fn candidate_lanes(&self, query: Query<'_>) -> CandidateLanes {
        if punctuation::is_verbatim_composition(query.keys) {
            return CandidateLanes::default();
        }
        let abbreviation = candidates::abbreviations::Abbreviation::lookup(&self.settings, query);
        let mut lookup = candidates::query(
            &self.settings,
            self.dictionaries,
            query,
            candidates::LookupOptions {
                auxiliary: self.auxiliary_lookup(),
                forced_language: None,
                selected_prefix: "",
                paged: query.limit == usize::MAX,
                memory: None,
                check_abbreviation_competitor: abbreviation
                    .as_ref()
                    .is_some_and(|entry| entry.can_follow_dictionary_word(&self.settings)),
            },
            candidates::LookupCaches {
                query: None,
                prefixes: &self.prefix_memo,
                sentence: None,
            },
        );
        lookup.place_chinese_long_word(self.settings.ranking.page_size, query.limit);
        lookup.place_next_initial_words(query.limit);
        lookup.place_corrections(query.limit);
        if let Some(abbreviation) = abbreviation {
            abbreviation.place_in_lanes(
                &mut lookup.lanes,
                lookup.chinese.abbreviation_competitor.as_ref(),
                self.settings.ranking.page_size,
                query.limit,
            );
        }
        lookup.lanes
    }

    pub fn candidates(&self, query: Query<'_>) -> Vec<Candidate> {
        self.ranked_candidates(query, RankingOptions::default())
            .candidates
    }

    pub fn ranked_candidates(
        &self,
        query: Query<'_>,
        options: RankingOptions<'_>,
    ) -> RankedCandidates {
        self.ranked_candidates_with_prefix(query, options, "")
    }

    /// Query the unselected keys with already selected text as immediate context.
    pub fn ranked_candidates_with_prefix(
        &self,
        query: Query<'_>,
        options: RankingOptions<'_>,
        selected_prefix: &str,
    ) -> RankedCandidates {
        self.memory.refresh();
        self.ranked_query(
            query,
            options,
            false,
            selected_prefix,
            query.limit == usize::MAX,
            None,
        )
    }

    fn ranked_query(
        &self,
        query: Query<'_>,
        mut options: RankingOptions<'_>,
        complete_english_only: bool,
        selected_prefix: &str,
        paged: bool,
        cache: Option<&mut candidates::QueryCache<'dict>>,
    ) -> RankedCandidates {
        options.forced_language = options
            .forced_language
            .filter(|&lang| self.settings.languages.enabled(lang));
        let context;
        let query = if selected_prefix.is_empty() {
            query
        } else {
            context = [query.context_before_cursor, selected_prefix].concat();
            Query {
                context_before_cursor: &context,
                ..query
            }
        };
        if punctuation::is_verbatim_composition(query.keys) {
            return ranking::verbatim(
                &self.settings,
                query.context_before_cursor,
                (query.limit != 0)
                    .then(|| self.raw_input_candidate(query.keys))
                    .flatten(),
            );
        }
        let mut sentence = (!paged
            && (candidates::SENTENCE_CACHE_MIN_KEYS..=128).contains(&query.keys.len())
            && !(self.settings.pinyin.auxiliary.enabled
                && query.keys.contains(self.settings.pinyin.auxiliary.guide)))
        .then(|| self.sentence_cache.lock().ok())
        .flatten();
        if let Some(cache) = &mut sentence {
            cache.validate((self.decoder_revision, self.memory.content_revision()));
        }
        let abbreviation = selected_prefix
            .is_empty()
            .then(|| candidates::abbreviations::Abbreviation::lookup(&self.settings, query))
            .flatten();
        let mut lookup = candidates::query(
            &self.settings,
            self.dictionaries,
            query,
            candidates::LookupOptions {
                auxiliary: self.auxiliary_lookup(),
                forced_language: options.forced_language,
                selected_prefix,
                paged,
                memory: options
                    .forced_language
                    .is_none_or(|language| language == Language::Chinese)
                    .then_some(&self.memory),
                check_abbreviation_competitor: abbreviation
                    .as_ref()
                    .is_some_and(|entry| entry.can_follow_dictionary_word(&self.settings)),
            },
            candidates::LookupCaches {
                query: cache,
                prefixes: &self.prefix_memo,
                sentence: sentence.as_deref_mut(),
            },
        );
        drop(sentence);
        let strong_pinyin = lookup.pinyin.complete && lookup.chinese.strong(&self.settings.ranking);
        let competitor = lookup.chinese.abbreviation_competitor.take();
        let mut ranked = ranking::rank(
            &self.settings,
            lookup,
            query,
            options,
            &self.memory,
            complete_english_only,
        );
        if query.limit != 0 && query.keys.len() >= 2 {
            let words = self.memory.user_words(&self.settings, query.keys);
            ranked.place_user_words(words, query.limit, options.forced_language);
        }
        if let Some(abbreviation) = abbreviation {
            abbreviation.place_ranked(
                &mut ranked,
                options.forced_language,
                strong_pinyin,
                competitor.as_ref(),
                self.settings.ranking.page_size,
                query.limit,
            );
        }
        ranked
    }

    /// Return an ordered candidate list that callers can slice into pages.
    ///
    /// The three lanes remain available for inspection. With a forced language,
    /// the display list contains only that language's candidates, in lane order.
    pub fn candidate_list(
        &self,
        keys: &str,
        context_before_cursor: &str,
        options: RankingOptions<'_>,
    ) -> RankedCandidates {
        self.candidate_list_with_prefix(keys, context_before_cursor, options, "")
    }

    pub fn candidate_list_with_prefix(
        &self,
        keys: &str,
        context_before_cursor: &str,
        options: RankingOptions<'_>,
        selected_prefix: &str,
    ) -> RankedCandidates {
        self.candidate_list_to(
            keys,
            context_before_cursor,
            options,
            selected_prefix,
            usize::MAX,
        )
    }

    /// Return the candidate prefix needed to display a zero-based page and
    /// determine whether it has a successor. Use `candidates::page_range` on
    /// each returned list to account for the separate rare-reading pages.
    pub fn candidate_page_with_prefix(
        &self,
        keys: &str,
        context_before_cursor: &str,
        options: RankingOptions<'_>,
        selected_prefix: &str,
        page: usize,
    ) -> RankedCandidates {
        let end = page
            .saturating_add(1)
            .saturating_mul(self.settings.ranking.page_size.max(1));
        self.candidate_list_to(
            keys,
            context_before_cursor,
            options,
            selected_prefix,
            end.saturating_add(1),
        )
    }

    fn candidate_list_to(
        &self,
        keys: &str,
        context_before_cursor: &str,
        options: RankingOptions<'_>,
        selected_prefix: &str,
        limit: usize,
    ) -> RankedCandidates {
        let query = Query {
            keys,
            context_before_cursor,
            limit,
        };
        self.memory.refresh();
        let mut cache = candidates::QueryCache::default();
        let mut list = self.ranked_query(
            query,
            options,
            true,
            selected_prefix,
            true,
            Some(&mut cache),
        );
        if let Some(language) = options
            .forced_language
            .filter(|&lang| self.settings.languages.enabled(lang))
        {
            list.restrict_to_language(language);
            // The English lane can also contain originals in other languages.
            let mut budget = limit;
            while language == Language::English
                && list.lanes.en.len() == budget
                && list.candidates.len() < limit
                && budget < usize::MAX
            {
                budget = budget.saturating_mul(2);
                list = self.ranked_query(
                    Query {
                        limit: budget,
                        ..query
                    },
                    options,
                    true,
                    selected_prefix,
                    true,
                    Some(&mut cache),
                );
                list.restrict_to_language(language);
            }
        } else if !list.candidates.is_empty() {
            let page_size = self.settings.ranking.page_size.max(1);
            if cache.needs_full_tail && limit > page_size.saturating_add(1) && limit < usize::MAX {
                // Japanese tail entries can come from below that lane's shortlist.
                // A spare page covers the candidates moved by keep_first_page.
                drop(list);
                cache.full_japanese_tail = true;
                list = self.ranked_query(
                    Query {
                        limit: limit.saturating_add(page_size),
                        ..query
                    },
                    options,
                    true,
                    selected_prefix,
                    true,
                    Some(&mut cache),
                );
                cache.full_japanese_tail = false;
            }
            let first = self.ranked_query(
                Query {
                    limit: page_size.saturating_add(1),
                    ..query
                },
                options,
                true,
                selected_prefix,
                false,
                Some(&mut cache),
            );
            list.keep_first_page(first, page_size);
        }
        list.candidates.truncate(limit);
        list.explanation.placements.truncate(limit);
        list
    }

    /// Return a verbatim commit option, independent of enabled language lanes.
    pub fn raw_input_candidate(&self, keys: &str) -> Option<Candidate> {
        (!keys.is_empty()).then(|| {
            candidates::candidate(
                keys,
                Language::Other,
                keys,
                CandidateSource::RawInput,
                0.0,
                keys.len(),
            )
        })
    }

    pub fn record_selection(&mut self, feedback: SelectionFeedback<'_>) {
        self.record_selection_for_app(feedback, None);
    }

    pub fn record_selection_for_app(
        &mut self,
        feedback: SelectionFeedback<'_>,
        app_id: Option<&str>,
    ) {
        let _ = self.try_record_selection(feedback, app_id);
    }

    pub fn try_record_selection(
        &mut self,
        feedback: SelectionFeedback<'_>,
        app_id: Option<&str>,
    ) -> io::Result<()> {
        let mut learning = Learning::new();
        learning.selection(&self.settings.input_mode, feedback, app_id);
        self.memory.learn(learning)
    }

    pub fn set_memory_file(&self, path: Option<&Path>) -> io::Result<()> {
        self.memory.set_file(path)
    }

    /// Configure a user-selected directory and attempt the initial sync.
    /// Attach a local memory file first. Call this from outside input handling.
    pub fn set_sync_folder(&self, path: Option<&Path>) -> SyncStatus {
        self.memory.set_sync_folder(path)
    }

    pub fn sync_now(&self) -> SyncStatus {
        self.memory.sync_now()
    }

    pub fn sync_status(&self) -> SyncStatus {
        self.memory.sync_status()
    }

    /// Pause publication and delete this device's snapshot.
    pub fn delete_sync_file(&self) -> io::Result<()> {
        self.memory.delete_sync_file()
    }

    pub fn set_incognito(&self, enabled: bool) {
        self.memory.set_incognito(enabled);
    }

    pub fn incognito(&self) -> bool {
        self.memory.incognito()
    }

    pub fn delete_learning(&self, keys: &str, candidate: &Candidate) -> io::Result<bool> {
        self.memory
            .delete(&self.settings.input_mode, keys, candidate)
    }

    pub fn export_memory(&self, path: &Path) -> io::Result<()> {
        self.memory.export_tsv(path)
    }

    pub fn import_memory(&self, path: &Path) -> io::Result<()> {
        self.memory.import_tsv(path)
    }

    pub fn export_memory_report(&self, path: &Path) -> MemoryExportReport {
        self.memory.export_tsv_report(path)
    }

    pub fn import_memory_report(&self, path: &Path) -> MemoryImportReport {
        self.memory.import_tsv_report(path)
    }

    pub fn memory_status(&self) -> MemoryStatus {
        self.memory.status()
    }

    pub fn poll_memory_status_revision(&self) -> u64 {
        self.memory.poll_status_revision()
    }

    pub fn memory_status_revision(&self) -> u64 {
        self.memory.status_revision()
    }

    pub fn ranking_memory(&self) -> RankingMemory {
        self.memory.clone()
    }

    /// Compact the learning journal and reconcile folder sync when due.
    /// Call from an idle host callback.
    pub fn maintain_memory(&self) -> io::Result<bool> {
        self.memory.maintain()
    }

    pub fn retry_memory(&self) -> Result<(), MemoryIssue> {
        self.memory.retry_persistence()
    }

    pub fn clear_memory(&self) -> io::Result<()> {
        self.memory.clear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_use_full_pinyin_with_all_languages_and_no_fuzzy_pairs() {
        let settings = Settings::default();
        assert_eq!(settings.input_mode, InputMode::FullPinyin);
        assert!(settings.fuzzy_pairs.is_empty());
        assert!(settings.languages.enabled(Language::Chinese));
        assert!(settings.languages.english);
        assert!(settings.languages.japanese);
    }

    #[test]
    fn engines_keep_separate_settings() {
        let mut first = Engine::new(Settings::default());
        let second = Engine::new(Settings::default());
        first.update_settings(Settings {
            input_mode: InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            fuzzy_pairs: vec![FuzzyPair::ZZh],
            languages: LanguageOptions {
                english: false,
                ..LanguageOptions::default()
            },
            ..Settings::default()
        });

        assert_eq!(
            first.settings().input_mode,
            InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            }
        );
        assert_eq!(first.settings().fuzzy_pairs, [FuzzyPair::ZZh]);
        assert!(!first.settings().languages.english);
        assert_eq!(second.settings(), &Settings::default());
    }

    #[test]
    fn queries_without_a_dictionary_keep_raw_input() {
        let engine = Engine::new(Settings::default());
        let candidates = engine.candidates(Query {
            keys: "chengri",
            context_before_cursor: "ご注文を",
            limit: 3,
        });
        assert_eq!(candidates[0].text, "chengri");
        assert_eq!(candidates[0].source, CandidateSource::RawInput);
    }

    #[test]
    fn selection_feedback_leaves_settings_intact() {
        let mut engine = Engine::new(Settings::default());
        let candidate = Candidate {
            text: "承り".into(),
            language: Language::Japanese,
            reading: "うけたまわり".into(),
            source: CandidateSource::MixedReading,
            score: 1.0,
            covered_keys: "chengri".len(),
            annotation: None,
            alternate_origins: Vec::new(),
        };

        engine.record_selection(SelectionFeedback {
            keys: "chengri",
            candidate: &candidate,
            allow_learning: false,
        });
        assert_eq!(engine.settings(), &Settings::default());
    }
}
