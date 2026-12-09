use std::{
    collections::HashMap,
    ffi::c_char,
    mem::size_of,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    ptr, slice, str,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use fusion_core::{
    Candidate, CandidateSource, Language, Query, SelectionFeedback,
    prediction::{Prediction, PredictionQuery},
    punctuation::{self, CompositionAction},
    ranking::{RankedCandidates, RankingOptions},
};

mod auxiliary;
mod dictionaries;
mod memory;
mod session;
mod settings;

pub use auxiliary::AuxImportView;
pub use dictionaries::DictBytes;
use dictionaries::EngineState;
pub use settings::AbiSettings;

#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Ok = 0,
    NullPointer = 1,
    InvalidArgument = 2,
    InvalidUtf8 = 3,
    AbiMismatch = 4,
    InvalidHandle = 5,
    IoError = 6,
    InvalidDictionary = 7,
    OutOfRange = 8,
    Panic = 9,
    InternalError = 10,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Utf8 {
    pub data: *const u8,
    pub len: usize,
}

impl Utf8 {
    fn view(bytes: &[u8]) -> Self {
        Self {
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }

    unsafe fn read<'a>(self) -> Result<&'a str, Status> {
        // SAFETY: The caller provides readable, immutable storage for the borrow.
        let bytes = unsafe { input_slice(self.data, self.len)? };
        str::from_utf8(bytes).map_err(|_| Status::InvalidUtf8)
    }
}

#[repr(C)]
pub struct CandidateView {
    pub text: Utf8,
    pub reading: Utf8,
    pub annotation: Utf8,
    pub language: u32,
    pub source: u32,
    pub covered_keys: usize,
}

impl From<&Candidate> for CandidateView {
    fn from(candidate: &Candidate) -> Self {
        Self {
            text: Utf8::view(candidate.text.as_bytes()),
            reading: Utf8::view(candidate.reading.as_bytes()),
            annotation: candidate
                .annotation
                .as_deref()
                .map_or_else(Utf8::default, |text| Utf8::view(text.as_bytes())),
            language: language_code(candidate.language),
            source: match candidate.source {
                CandidateSource::Dictionary => 1,
                CandidateSource::UserDictionary => 2,
                CandidateSource::MixedReading | CandidateSource::RareMixedReading => 3,
                CandidateSource::Loanword => 4,
                CandidateSource::Kana => 5,
                CandidateSource::RawInput => 6,
                CandidateSource::DictionaryPrefix => 7,
                CandidateSource::PinyinOnly => 8,
                CandidateSource::LoanwordByOriginal => 9,
                CandidateSource::LongWordPrediction => 10,
                CandidateSource::Autocorrect => 11,
                CandidateSource::Abbreviation => 12,
                CandidateSource::AfterCommitPrediction => 13,
            },
            covered_keys: candidate.covered_keys,
        }
    }
}

fn language_code(language: Language) -> u32 {
    match language {
        Language::Chinese => 1,
        Language::English => 2,
        Language::Japanese => 3,
        Language::Other => 4,
    }
}

fn punctuation_language(language: u32) -> Result<Option<Language>, Status> {
    match language {
        0 => Ok(None),
        1 => Ok(Some(Language::Chinese)),
        2 => Ok(Some(Language::English)),
        3 => Ok(Some(Language::Japanese)),
        4 => Ok(Some(Language::Other)),
        _ => Err(Status::InvalidArgument),
    }
}

fn prediction_language(code: u32) -> Result<Language, Status> {
    match code {
        1 => Ok(Language::Chinese),
        2 => Ok(Language::English),
        3 => Ok(Language::Japanese),
        _ => Err(Status::InvalidArgument),
    }
}

const NO_CONTEXT: u32 = 1;
const AUTOMATIC_SPACE: u32 = 2;
const DOUBLE_QUOTE_OPEN: u32 = 4;
const SINGLE_QUOTE_OPEN: u32 = 8;

#[repr(C)]
pub struct PunctuationView {
    pub text: [u8; 8],
    pub text_len: u32,
    pub delete_before: u32,
    pub language: u32,
    pub next_quote_flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AbiPredictionQuery {
    pub committed: Utf8,
    pub context_before_cursor: Utf8,
    pub limit: usize,
    pub language: u32,
    pub private_input: u8,
}

impl AbiPredictionQuery {
    unsafe fn read<'a>(input: *const Self) -> Result<PredictionQuery<'a>, Status> {
        check_pointer(input)?;
        // SAFETY: The caller supplies an initialized query and readable UTF-8 views.
        let query = unsafe { input.read() };
        if query.private_input > 1 {
            return Err(Status::InvalidArgument);
        }
        Ok(PredictionQuery {
            committed: unsafe { query.committed.read()? },
            context_before_cursor: unsafe { query.context_before_cursor.read()? },
            limit: query.limit,
            language: prediction_language(query.language)?,
            private_input: query.private_input == 1,
        })
    }
}

#[repr(C)]
pub struct PredictionView {
    pub text: Utf8,
    pub language: u32,
    pub corpus_count: u32,
    pub bigram_probability: f32,
    pub memory_boost: f32,
    pub score: f32,
}

enum EngineResult {
    Composition(Box<QueryResult>),
    Prediction(Vec<Prediction>),
}

impl EngineResult {
    fn composition(&self) -> Result<&QueryResult, Status> {
        match self {
            Self::Composition(result) => Ok(result),
            Self::Prediction(_) => Err(Status::InvalidArgument),
        }
    }

    fn predictions(&self) -> Result<&[Prediction], Status> {
        match self {
            Self::Composition(_) => Err(Status::InvalidArgument),
            Self::Prediction(results) => Ok(results),
        }
    }
}

struct QueryResult {
    engine: u64,
    keys: String,
    ranked: RankedCandidates,
    raw: Option<Candidate>,
}

impl QueryResult {
    fn list(&self, list: u32) -> Result<&[Candidate], Status> {
        match list {
            0 => Ok(&self.ranked.candidates),
            1 => Ok(&self.ranked.lanes.zh),
            2 => Ok(&self.ranked.lanes.en),
            3 => Ok(&self.ranked.lanes.ja),
            4 => Ok(self.raw.as_slice()),
            _ => Err(Status::InvalidArgument),
        }
    }

    fn candidate(&self, list: u32, index: usize) -> Result<&Candidate, Status> {
        self.list(list)?.get(index).ok_or(Status::OutOfRange)
    }
}

// Tokens are unique across all registries, even after a release.
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);
static ENGINES: LazyLock<Registry<Mutex<EngineState>>> = LazyLock::new(Registry::new);
static RESULTS: LazyLock<Registry<EngineResult>> = LazyLock::new(Registry::new);
static STRINGS: LazyLock<Registry<Vec<u8>>> = LazyLock::new(Registry::new);

struct Registry<T>(Mutex<HashMap<u64, Arc<T>>>);

impl<T> Registry<T> {
    fn new() -> Self {
        Self(Mutex::new(HashMap::new()))
    }

    fn insert(&self, value: Arc<T>) -> Result<u64, Status> {
        let handle = NEXT_HANDLE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| Status::InternalError)?;
        self.0
            .lock()
            .map_err(|_| Status::InternalError)?
            .insert(handle, value);
        Ok(handle)
    }

    fn get(&self, handle: u64) -> Result<Arc<T>, Status> {
        self.0
            .lock()
            .map_err(|_| Status::InternalError)?
            .get(&handle)
            .cloned()
            .ok_or(Status::InvalidHandle)
    }

    fn release(&self, handle: u64) -> Result<(), Status> {
        let mut entries = self.0.lock().map_err(|_| Status::InternalError)?;
        let value = entries.remove(&handle).ok_or(Status::InvalidHandle)?;
        if entries.is_empty() {
            *entries = HashMap::new();
        }
        drop(entries);
        drop(value);
        Ok(())
    }
}

fn guard(run: impl FnOnce() -> Result<(), Status>) -> Status {
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(())) => Status::Ok,
        Ok(Err(status)) => status,
        Err(_) => Status::Panic,
    }
}

fn check_pointer<T>(ptr: *const T) -> Result<(), Status> {
    if ptr.is_null() {
        Err(Status::NullPointer)
    } else if !ptr.is_aligned() {
        Err(Status::InvalidArgument)
    } else {
        Ok(())
    }
}

unsafe fn input_slice<'a, T>(data: *const T, len: usize) -> Result<&'a [T], Status> {
    if len == 0 {
        return Ok(&[]);
    }
    check_pointer(data)?;
    if len > isize::MAX as usize / size_of::<T>() {
        return Err(Status::InvalidArgument);
    }
    // SAFETY: The caller provides a single readable, immutable allocation.
    Ok(unsafe { slice::from_raw_parts(data, len) })
}

unsafe fn output<T>(out: *mut T, value: impl FnOnce() -> Result<T, Status>) -> Result<(), Status> {
    check_pointer(out)?;
    // SAFETY: The caller supplies aligned, writable storage separate from inputs.
    unsafe { out.write(value()?) };
    Ok(())
}

fn with_engine<T>(
    handle: u64,
    run: impl FnOnce(&mut EngineState) -> Result<T, Status>,
) -> Result<T, Status> {
    let engine = ENGINES.get(handle)?;
    let mut state = engine.lock().map_err(|_| Status::InternalError)?;
    run(&mut state)
}

const VERSION: &[u8] = env!("CARGO_PKG_VERSION").as_bytes();

/// Legacy NUL-terminated version symbol.
#[unsafe(no_mangle)]
pub extern "C" fn fusion_ime_version() -> *const c_char {
    catch_unwind(|| concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()).unwrap_or(ptr::null())
}

/// # Safety
/// `out` must be writable as specified in fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_version_utf8(out: *mut Utf8) -> Status {
    // SAFETY: The caller supplies the output slot.
    guard(|| unsafe { output(out, || Ok(Utf8::view(VERSION))) })
}

/// # Safety
/// `out` must be writable up to the declared size.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_settings_default(
    out_size: u32,
    out: *mut AbiSettings,
) -> Status {
    guard(|| {
        check_pointer(out)?;
        if out_size < AbiSettings::SIZE {
            return Err(Status::AbiMismatch);
        }
        // SAFETY: The output buffer has space for the current settings.
        unsafe { out.write(AbiSettings::defaults()) };
        Ok(())
    })
}

/// # Safety
/// Settings, its scheme bytes, and the output slot follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_create(
    settings: *const AbiSettings,
    out: *mut u64,
) -> Status {
    // SAFETY: The caller provides the settings and output storage.
    guard(|| unsafe {
        output(out, || {
            let settings = AbiSettings::read(settings)?;
            ENGINES.insert(Arc::new(Mutex::new(EngineState::new(settings))))
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fusion_ime_engine_destroy(engine: u64) -> Status {
    guard(|| {
        let state = ENGINES.get(engine)?;
        if state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .sessions
            != 0
        {
            return Err(Status::InvalidArgument);
        }
        ENGINES.release(engine)
    })
}

/// # Safety
/// Settings and its scheme bytes follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_update_settings(
    engine: u64,
    settings: *const AbiSettings,
) -> Status {
    guard(|| {
        with_engine(engine, |state| {
            // SAFETY: The caller provides the settings for this call.
            state.update_settings(unsafe { AbiSettings::read(settings)? })
        })
    })
}

/// # Safety
/// The context bytes and output slot follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_punctuate(
    engine: u64,
    key: u32,
    before: Utf8,
    last_language: u32,
    candidate_language: u32,
    flags: u32,
    out: *mut PunctuationView,
) -> Status {
    // SAFETY: The caller supplies readable bytes and writable output storage.
    guard(|| unsafe {
        output(out, || {
            let key = char::from_u32(key).ok_or(Status::InvalidArgument)?;
            let before = before.read()?;
            if flags & !(NO_CONTEXT | AUTOMATIC_SPACE | DOUBLE_QUOTE_OPEN | SINGLE_QUOTE_OPEN) != 0
                || flags & NO_CONTEXT != 0 && !before.is_empty()
            {
                return Err(Status::InvalidArgument);
            }
            let context = punctuation::Context {
                before: (flags & NO_CONTEXT == 0).then_some(before),
                last_language: punctuation_language(last_language)?,
                candidate_language: punctuation_language(candidate_language)?,
            };
            let shell = punctuation::State {
                automatic_space: flags & AUTOMATIC_SPACE != 0,
                double_quote_open: flags & DOUBLE_QUOTE_OPEN != 0,
                single_quote_open: flags & SINGLE_QUOTE_OPEN != 0,
            };
            with_engine(engine, |state| {
                let result = punctuation::punctuate(key, context, state.engine.settings(), shell);
                let mut text = [0; 8];
                text.get_mut(..result.text.len())
                    .ok_or(Status::InternalError)?
                    .copy_from_slice(result.text.as_bytes());
                let double = u32::from(result.next_state.double_quote_open) * DOUBLE_QUOTE_OPEN;
                let single = u32::from(result.next_state.single_quote_open) * SINGLE_QUOTE_OPEN;
                Ok(PunctuationView {
                    text,
                    text_len: result.text.len() as u32,
                    delete_before: result.delete_before as u32,
                    language: language_code(result.language),
                    next_quote_flags: double | single,
                })
            })
        })
    })
}

/// # Safety
/// The composition bytes and output slot follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_composition_action(
    engine: u64,
    key: u32,
    keys: Utf8,
    out: *mut u32,
) -> Status {
    // SAFETY: The caller supplies readable bytes and writable output storage.
    guard(|| unsafe {
        output(out, || {
            let key = char::from_u32(key).ok_or(Status::InvalidArgument)?;
            let keys = keys.read()?;
            with_engine(engine, |state| {
                Ok(
                    match punctuation::composition_action(key, keys, state.engine.settings()) {
                        CompositionAction::Punctuation => 0,
                        CompositionAction::SchemeKey => 1,
                        CompositionAction::PinyinSeparator => 2,
                        CompositionAction::AuxiliaryGuide => 3,
                        CompositionAction::RomajiLongVowel => 4,
                        CompositionAction::Verbatim => 5,
                        CompositionAction::CandidateSelection => 6,
                    },
                )
            })
        })
    })
}

/// # Safety
/// Directory bytes and the mapped files follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_attach_directory(
    engine: u64,
    directory: Utf8,
) -> Status {
    guard(|| {
        with_engine(engine, |state| {
            // SAFETY: Directory bytes are valid for this call.
            let directory = unsafe { directory.read()? };
            if directory.is_empty() || directory.contains('\0') {
                return Err(Status::InvalidArgument);
            }
            // SAFETY: The caller keeps attached files immutable while mapped.
            unsafe { state.attach_directory(Path::new(directory)) }
        })
    })
}

/// # Safety
/// The array and its dictionary blocks follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_attach_bytes(
    engine: u64,
    blocks: *const DictBytes,
    count: usize,
) -> Status {
    guard(|| {
        with_engine(engine, |state| {
            if count > fusion_core::dictionary::Kind::ALL.len() {
                return Err(Status::InvalidArgument);
            }
            // SAFETY: The descriptor array is readable for this call, and the
            // attached blocks are kept alive by the caller after success.
            unsafe { state.attach_bytes(input_slice(blocks, count)?) }
        })
    })
}

/// # Safety
/// The UTF-8 inputs and the output slot follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_query(
    engine: u64,
    keys: Utf8,
    context_before_cursor: Utf8,
    selected_prefix: Utf8,
    limit: usize,
    forced_language: u32,
    out: *mut u64,
) -> Status {
    // SAFETY: The caller supplies the inputs and output as required.
    guard(|| unsafe {
        output(out, || {
            let forced_language = match forced_language {
                0 => None,
                1 => Some(Language::Chinese),
                2 => Some(Language::English),
                3 => Some(Language::Japanese),
                _ => return Err(Status::InvalidArgument),
            };
            let keys = keys.read()?;
            let context_before_cursor = context_before_cursor.read()?;
            let selected_prefix = selected_prefix.read()?;
            let result = with_engine(engine, |state| {
                let ranked = state.engine.ranked_candidates_with_prefix(
                    Query {
                        keys,
                        context_before_cursor,
                        limit,
                    },
                    RankingOptions {
                        forced_language,
                        app_id: None,
                    },
                    selected_prefix,
                );
                Ok(QueryResult {
                    engine,
                    keys: keys.to_owned(),
                    ranked,
                    raw: state.engine.raw_input_candidate(keys),
                })
            })?;
            RESULTS.insert(Arc::new(EngineResult::Composition(Box::new(result))))
        })
    })
}

/// # Safety
/// `out` must be writable as specified in fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_result_count(
    result: u64,
    list: u32,
    out: *mut usize,
) -> Status {
    // SAFETY: The caller supplies the output slot.
    guard(|| unsafe {
        output(out, || {
            Ok(RESULTS.get(result)?.composition()?.list(list)?.len())
        })
    })
}

/// # Safety
/// `out` and the lifetime of the result and views follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_result_candidate(
    result: u64,
    list: u32,
    index: usize,
    out: *mut CandidateView,
) -> Status {
    // SAFETY: The caller supplies the output slot and retains the result while using it.
    guard(|| unsafe {
        output(out, || {
            Ok(RESULTS
                .get(result)?
                .composition()?
                .candidate(list, index)?
                .into())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fusion_ime_result_release(result: u64) -> Status {
    guard(|| RESULTS.release(result))
}

/// # Safety
/// The input bytes and lifetime of the result follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_record_selection(
    engine: u64,
    result: u64,
    list: u32,
    index: usize,
    keys: Utf8,
    allow_learning: u8,
) -> Status {
    guard(|| {
        with_engine(engine, |state| {
            let result = RESULTS.get(result)?;
            let result = result.composition()?;
            // SAFETY: The caller provides readable key bytes for this call.
            let keys = unsafe { keys.read()? };
            if result.engine != engine || result.keys != keys || allow_learning > 1 {
                return Err(Status::InvalidArgument);
            }
            let candidate = result.candidate(list, index)?;
            if candidate.covered_keys == keys.len() {
                state
                    .engine
                    .try_record_selection(
                        SelectionFeedback {
                            keys,
                            candidate,
                            allow_learning: allow_learning == 1,
                        },
                        None,
                    )
                    .map_err(|_| Status::IoError)?;
            }
            Ok(())
        })
    })
}

/// # Safety
/// Both output slots and the lifetime of the result and JSON view follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_result_explain(
    result: u64,
    out_string: *mut u64,
    out_json: *mut Utf8,
) -> Status {
    guard(|| {
        check_pointer(out_string)?;
        check_pointer(out_json)?;
        let result = RESULTS.get(result)?;
        let bytes = serde_json::to_vec(&result.composition()?.ranked.explanation)
            .map_err(|_| Status::InternalError)?;
        let view = Utf8::view(&bytes);
        let string = STRINGS.insert(Arc::new(bytes))?;
        // SAFETY: The two output slots are writable and non-overlapping.
        unsafe {
            out_string.write(string);
            out_json.write(view);
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fusion_ime_string_release(string: u64) -> Status {
    guard(|| STRINGS.release(string))
}

/// # Safety
/// The query and output pointers follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_predict(
    engine: u64,
    query: *const AbiPredictionQuery,
    out: *mut u64,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let query = AbiPredictionQuery::read(query)?;
            let predictions = with_engine(engine, |state| Ok(state.engine.predict(query)))?;
            RESULTS.insert(Arc::new(EngineResult::Prediction(predictions)))
        })
    })
}

/// # Safety
/// `out` must be writable as specified in fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_prediction_count(result: u64, out: *mut usize) -> Status {
    guard(|| unsafe { output(out, || Ok(RESULTS.get(result)?.predictions()?.len())) })
}

/// # Safety
/// The output slot and result lifetime follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_prediction_candidate(
    result: u64,
    index: usize,
    out: *mut PredictionView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let result = RESULTS.get(result)?;
            let entry = result.predictions()?.get(index).ok_or(Status::OutOfRange)?;
            Ok(PredictionView {
                text: Utf8::view(entry.text.as_bytes()),
                language: language_code(entry.language),
                corpus_count: entry.corpus_count,
                bigram_probability: entry.bigram_probability,
                memory_boost: entry.memory_boost,
                score: entry.score(),
            })
        })
    })
}

/// # Safety
/// The query and selected UTF-8 input follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_record_prediction(
    engine: u64,
    query: *const AbiPredictionQuery,
    selected: Utf8,
    selected_language: u32,
) -> Status {
    guard(|| {
        // SAFETY: The caller retains the inputs for the call.
        let (query, selected) = unsafe { (AbiPredictionQuery::read(query)?, selected.read()?) };
        let selected_language = prediction_language(selected_language)?;
        with_engine(engine, |state| {
            state
                .engine
                .record_prediction_selection(query, selected, selected_language);
            Ok(())
        })
    })
}

#[cfg(test)]
mod tests;
