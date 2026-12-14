use std::sync::{Arc, LazyLock, Mutex};

use fusion_core::{Engine, punctuation::PunctuationMode};
use fusion_session::{
    Context, Key, Modifiers, PagingDirection, PunctuationRepeat, Session, View, candidate_note,
    needs_kana_note,
};

use super::{
    CandidateView, ENGINES, Registry, Status, Utf8, guard, language_code, output, with_engine,
};

const NO_CONTEXT: u32 = 1;
const ALLOW_LEARNING: u32 = 2;

#[repr(C)]
pub struct KeyEvent {
    pub kind: u32,
    pub character: u32,
    pub modifiers: u32,
}

impl KeyEvent {
    fn decode(self) -> Result<(Key, Modifiers), Status> {
        let key = match self.kind {
            0 => Key::Character(char::from_u32(self.character).ok_or(Status::InvalidArgument)?),
            1 => Key::Backspace,
            2 => Key::Escape,
            3 => Key::Enter,
            4 => Key::Tab,
            5 => Key::Left,
            6 => Key::Right,
            7 => Key::Up,
            8 => Key::Down,
            9 => Key::PageUp,
            10 => Key::PageDown,
            _ => return Err(Status::InvalidArgument),
        };
        let bits = self.modifiers;
        if bits & !31 != 0 || self.kind != 0 && self.character != 0 {
            return Err(Status::InvalidArgument);
        }
        let modifiers = Modifiers {
            shift: bits & 1 != 0,
            control: bits & 2 != 0,
            alt: bits & 4 != 0,
            command: bits & 8 != 0,
            repeat: bits & 16 != 0,
        };
        Ok((key, modifiers))
    }
}

#[repr(C)]
pub struct SessionView {
    pub commit: Utf8,
    pub selected: Utf8,
    pub remaining: Utf8,
    pub candidate_count: usize,
    pub page_index: usize,
    pub forced_language: u32,
    pub punctuation_mode: u32,
    pub handled: u8,
    pub has_previous: u8,
    pub has_next: u8,
}

impl From<View<'_>> for SessionView {
    fn from(view: View<'_>) -> Self {
        Self {
            commit: text_view(view.commit),
            selected: text_view(view.selected),
            remaining: text_view(view.remaining),
            candidate_count: view.candidates.len(),
            page_index: view.page.index,
            forced_language: view.forced_language.map_or(0, language_code),
            punctuation_mode: match view.punctuation_mode {
                PunctuationMode::FollowLanguage => 0,
                PunctuationMode::AlwaysHalfwidth => 1,
                PunctuationMode::AlwaysFullwidth => 2,
            },
            handled: u8::from(view.handled),
            has_previous: u8::from(view.page.has_previous),
            has_next: u8::from(view.page.has_next),
        }
    }
}

fn text_view(value: &str) -> Utf8 {
    if value.is_empty() {
        Utf8::default()
    } else {
        Utf8::view(value.as_bytes())
    }
}

#[repr(C)]
pub struct SessionEdit {
    pub view: SessionView,
    pub delete_before: usize,
    pub punctuation_suffix: Utf8,
}

#[repr(C)]
pub struct SessionCandidateView {
    pub candidate: CandidateView,
    pub needs_kana_note: u8,
}

struct SessionState {
    engine: u64,
    session: Session,
    memory_status_revision: u64,
}

static SESSIONS: LazyLock<Registry<Mutex<SessionState>>> = LazyLock::new(Registry::new);

fn with_session<T>(
    handle: u64,
    run: impl FnOnce(&mut Session, &mut Engine<'_>) -> Result<T, Status>,
) -> Result<T, Status> {
    let session = SESSIONS.get(handle)?;
    let mut state = session.lock().map_err(|_| Status::InternalError)?;
    with_engine(state.engine, |engine| {
        run(&mut state.session, &mut engine.engine)
    })
}

unsafe fn context<'a>(before: Utf8, flags: u32) -> Result<Context<'a>, Status> {
    if flags & !(NO_CONTEXT | ALLOW_LEARNING) != 0 || flags & NO_CONTEXT != 0 && before.len != 0 {
        return Err(Status::InvalidArgument);
    }
    // SAFETY: The caller supplies readable context bytes for this call.
    let before = unsafe { before.read()? };
    Ok(Context {
        before: (flags & NO_CONTEXT == 0).then_some(before),
        allow_learning: flags & ALLOW_LEARNING != 0,
    })
}

/// # Safety
/// The caller supplies a writable token slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_create(engine: u64, out: *mut u64) -> Status {
    // SAFETY: The caller supplies the writable token slot.
    unsafe { create_session(engine, Session::default(), out) }
}

/// # Safety
/// The caller supplies a writable token slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_create_staged(engine: u64, out: *mut u64) -> Status {
    // SAFETY: The caller supplies the writable token slot.
    unsafe { create_session(engine, Session::with_staged_commits(), out) }
}

unsafe fn create_session(engine: u64, session: Session, out: *mut u64) -> Status {
    guard(|| unsafe {
        output(out, || {
            with_engine(engine, |state| {
                let count = state.sessions.checked_add(1).ok_or(Status::InternalError)?;
                let session = SESSIONS.insert(Arc::new(Mutex::new(SessionState {
                    engine,
                    session,
                    memory_status_revision: 0,
                })))?;
                state.sessions = count;
                Ok(session)
            })
        })
    })
}

/// # Safety
/// The caller supplies a writable output slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_accept_commit(session: u64, out: *mut u8) -> Status {
    guard(|| unsafe {
        output(out, || {
            with_session(session, |session, engine| {
                Ok(u8::from(session.accept_commit(engine)))
            })
        })
    })
}

/// # Safety
/// The caller supplies a writable output slot and follows the view lifetime in fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_publish_prediction(
    session: u64,
    out: *mut SessionView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            with_session(session, |session, engine| {
                Ok(session.publish_prediction(engine).into())
            })
        })
    })
}

/// # Safety
/// `out` must be writable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_take_memory_status_changed(
    session: u64,
    out: *mut u8,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let session = SESSIONS.get(session)?;
            let mut state = session.lock().map_err(|_| Status::InternalError)?;
            let revision = with_engine(state.engine, |state| {
                Ok(state.engine.poll_memory_status_revision())
            })?;
            let previous = std::mem::replace(&mut state.memory_status_revision, revision);
            Ok(u8::from(previous != revision))
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fusion_ime_session_destroy(session: u64) -> Status {
    guard(|| {
        let state = SESSIONS.get(session)?;
        let state = state.lock().unwrap_or_else(|error| error.into_inner());
        let engine = ENGINES.get(state.engine)?;
        let mut engine = engine.lock().unwrap_or_else(|error| error.into_inner());
        SESSIONS.release(session)?;
        engine.sessions -= 1;
        Ok(())
    })
}

/// # Safety
/// The caller supplies a writable output slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_paging_direction(
    session: u64,
    event: KeyEvent,
    host_has_previous: u8,
    out: *mut u32,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let (key, modifiers) = event.decode()?;
            if host_has_previous > 1 {
                return Err(Status::InvalidArgument);
            }
            with_session(session, |session, engine| {
                Ok(
                    match session.paging_direction(engine, key, modifiers, host_has_previous != 0) {
                        None => 0,
                        Some(PagingDirection::Previous) => 1,
                        Some(PagingDirection::Next) => 2,
                    },
                )
            })
        })
    })
}

/// # Safety
/// The UTF-8 input and writable output slot must follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_key(
    session: u64,
    event: KeyEvent,
    before: Utf8,
    flags: u32,
    out: *mut SessionView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let (key, modifiers) = event.decode()?;
            let context = context(before, flags)?;
            with_session(session, |session, engine| {
                Ok(session.key(engine, key, modifiers, context).into())
            })
        })
    })
}

/// # Safety
/// The UTF-8 input and writable output slot must follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_key_with_punctuation(
    session: u64,
    event: KeyEvent,
    before: Utf8,
    flags: u32,
    punctuation_repeat: u32,
    out: *mut SessionEdit,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let repeat = match punctuation_repeat {
                0 => PunctuationRepeat::Disabled,
                1 => PunctuationRepeat::Track,
                2 => PunctuationRepeat::Continue,
                _ => return Err(Status::InvalidArgument),
            };
            let (key, modifiers) = event.decode()?;
            let context = context(before, flags)?;
            with_session(session, |session, engine| {
                let view = session.key_with_punctuation(engine, key, modifiers, context, repeat);
                Ok(SessionEdit {
                    delete_before: view.delete_before,
                    punctuation_suffix: text_view(view.punctuation_suffix.unwrap_or_default()),
                    view: view.into(),
                })
            })
        })
    })
}

/// # Safety
/// The caller supplies a writable output slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_set_english_mode(
    session: u64,
    enabled: u8,
    out: *mut SessionView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            if enabled > 1 {
                return Err(Status::InvalidArgument);
            }
            with_session(session, |session, engine| {
                Ok(session.set_english_mode(engine, enabled != 0).into())
            })
        })
    })
}

/// # Safety
/// The UTF-8 input and writable output slot must follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_select(
    session: u64,
    index: usize,
    before: Utf8,
    flags: u32,
    out: *mut SessionView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let context = context(before, flags)?;
            with_session(session, |session, engine| {
                session
                    .select(engine, index, context)
                    .map(SessionView::from)
                    .ok_or(Status::OutOfRange)
            })
        })
    })
}

/// # Safety
/// The caller supplies a writable output slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_is_predicting(session: u64, out: *mut u8) -> Status {
    guard(|| unsafe {
        output(out, || {
            with_session(session, |session, _| Ok(u8::from(session.is_predicting())))
        })
    })
}

/// # Safety
/// The caller supplies a writable output slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_is_composition_full(
    session: u64,
    out: *mut u8,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            with_session(session, |session, _| {
                Ok(u8::from(session.is_composition_full()))
            })
        })
    })
}

/// # Safety
/// The caller supplies a writable output slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_clear(session: u64, out: *mut SessionView) -> Status {
    guard(|| unsafe {
        output(out, || {
            with_session(session, |session, engine| Ok(session.clear(engine).into()))
        })
    })
}

/// # Safety
/// The UTF-8 input and writable output slot must follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_refresh(
    session: u64,
    before: Utf8,
    flags: u32,
    out: *mut SessionView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let context = context(before, flags)?;
            with_session(session, |session, engine| {
                Ok(session.refresh(engine, context.before).into())
            })
        })
    })
}

/// # Safety
/// The caller supplies a writable output slot and follows the view lifetime in fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_candidate(
    session: u64,
    index: usize,
    out: *mut SessionCandidateView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let session = SESSIONS.get(session)?;
            let state = session.lock().map_err(|_| Status::InternalError)?;
            let candidate = state
                .session
                .candidates()
                .get(index)
                .ok_or(Status::OutOfRange)?;
            Ok(SessionCandidateView {
                candidate: candidate.into(),
                needs_kana_note: u8::from(needs_kana_note(candidate)),
            })
        })
    })
}

/// # Safety
/// The note buffer and output slot must follow fusion_ime.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_session_candidate_note(
    session: u64,
    index: usize,
    bytes: *mut u8,
    capacity: usize,
    out_len: *mut usize,
) -> Status {
    guard(|| unsafe {
        output(out_len, || {
            with_session(session, |session, engine| {
                let candidate = session.candidates().get(index).ok_or(Status::OutOfRange)?;
                let note = candidate_note(engine, candidate);
                if note.len() > capacity {
                    return Err(Status::OutOfRange);
                }
                if !note.is_empty() {
                    if bytes.is_null() {
                        return Err(Status::NullPointer);
                    }
                    // SAFETY: The caller supplies a disjoint writable buffer of sufficient size.
                    bytes.copy_from_nonoverlapping(note.as_ptr(), note.len());
                }
                Ok(note.len())
            })
        })
    })
}
