//! One browser-local input session per WebAssembly instance.

use std::cell::RefCell;

use fusion_core::{
    Engine, InputMode, Settings,
    dictionary::{Dictionary, DictionaryData, DictionarySet, Kind},
    ranking::with_learning_time,
};
use fusion_session::{
    Context, DisplayNote, Key, Modifiers, Session, View, candidate_display_note,
    composition_reading,
};
use serde::Deserialize;
use serde_json::{Value, json};

const MAX_DICTIONARY_BYTES: usize = 20_000_000;
const MAX_REQUEST_BYTES: usize = 16_384;
const MAX_CONTEXT_CHARS: usize = 256;

#[derive(Default)]
struct Bridge {
    input: Option<Vec<u8>>,
    output: Vec<u8>,
    dictionaries: Vec<DictionaryData>,
    trial: Option<Trial<'static>>,
}

thread_local! {
    static BRIDGE: RefCell<Bridge> = RefCell::default();
}

/// Allocate the staging buffer, valid until the next alloc, dealloc, or consuming call.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    BRIDGE.with_borrow_mut(|bridge| {
        bridge.input = None;
        if !(1..=MAX_DICTIONARY_BYTES).contains(&len) {
            return std::ptr::null_mut();
        }
        let input = bridge.input.insert(vec![0; len]);
        input.as_mut_ptr()
    })
}

/// Discard the staging buffer if it has not been consumed.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn dealloc() {
    BRIDGE.with_borrow_mut(|bridge| bridge.input = None);
}

/// Consume dictionary bytes and return the address of a JSON response.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn load_dict(kind_id: u32) -> *const u8 {
    BRIDGE.with_borrow_mut(|bridge| {
        let result = bridge.load_dict(kind_id);
        bridge.respond(result)
    })
}

/// Consume a UTF-8 JSON request and return the address of a JSON response.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn call() -> *const u8 {
    BRIDGE.with_borrow_mut(|bridge| {
        let result = bridge.call();
        bridge.respond(result)
    })
}

/// Length of the most recent response. Read the response before the next call.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn result_len() -> usize {
    BRIDGE.with_borrow(|bridge| bridge.output.len())
}

impl Bridge {
    fn load_dict(&mut self, kind_id: u32) -> Result<Value, String> {
        let bytes = self.input.take().ok_or("missing input buffer")?;
        if self.trial.is_some() {
            return Err("dictionaries are already initialized".into());
        }
        let expected = Kind::ALL
            .into_iter()
            .find(|&kind| kind as u32 == kind_id)
            .ok_or("unknown dictionary kind")?;
        if self
            .dictionaries
            .iter()
            .any(|dict| dict.view().kind() == expected)
        {
            return Err(format!("duplicate dictionary: {}", expected.file_name()));
        }
        let view = Dictionary::from_bytes_verified(&bytes).map_err(|err| err.to_string())?;
        if view.kind() != expected {
            return Err(format!(
                "incorrect dictionary kind for {}",
                expected.file_name()
            ));
        }
        let data = DictionaryData::new(bytes).map_err(|err| err.to_string())?;
        self.dictionaries.push(data);
        Ok(json!({"ok": true}))
    }

    fn call(&mut self) -> Result<Value, String> {
        let bytes = self.input.take().ok_or("missing input buffer")?;
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err("request is too large".into());
        }
        let Request { now_ms, action } =
            serde_json::from_slice(&bytes).map_err(|err| format!("invalid request: {err}"))?;
        match action {
            Action::Init { scheme } => self.init(scheme),
            action => with_learning_time(now_ms as f64 / 1_000.0, || {
                self.trial
                    .as_mut()
                    .ok_or("engine is not initialized")?
                    .apply(action)
            }),
        }
    }

    fn init(&mut self, scheme: Scheme) -> Result<Value, String> {
        if self.trial.is_some() {
            return Err("engine is already initialized".into());
        }
        let set = DictionarySet::from_data(&self.dictionaries).map_err(|err| err.to_string())?;
        for kind in Kind::ALL.into_iter().filter(|kind| !kind.is_optional()) {
            if set.get(kind).is_none() {
                return Err(format!("missing dictionary: {}", kind.file_name()));
            }
        }
        // The host drops the whole Wasm instance. Stable backing storage lets the
        // engine keep its borrowed decoder caches across keystrokes.
        let pack = Box::leak(std::mem::take(&mut self.dictionaries).into_boxed_slice());
        let set = DictionarySet::from_data(pack).expect("validated dictionary pack");
        let trial = self.trial.insert(Trial::new(set, scheme));
        Ok(view_json(
            &trial.engine,
            trial.session.view(&trial.engine, false),
        ))
    }

    fn respond(&mut self, result: Result<Value, String>) -> *const u8 {
        let value = result.unwrap_or_else(|error| json!({"error": error}));
        self.output.clear();
        serde_json::to_writer(&mut self.output, &value).expect("serializing into a buffer");
        self.output.as_ptr()
    }
}

#[derive(Deserialize)]
struct Request {
    now_ms: u64,
    #[serde(flatten)]
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Action {
    Init { scheme: Scheme },
    Key { key: String },
    Select { index: usize },
    Page { delta: i32 },
    Clear,
    SetScheme { scheme: Scheme },
    SetContext { text: String },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scheme {
    Quanpin,
    Xiaohe,
    Weiruan,
}

impl Scheme {
    fn settings(self) -> Settings {
        let input_mode = match self {
            Self::Quanpin => InputMode::FullPinyin,
            Self::Xiaohe => InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            },
            Self::Weiruan => InputMode::Shuangpin {
                scheme_id: "weiruan".into(),
            },
        };
        Settings {
            input_mode,
            paging_keys: fusion_core::PagingKeys {
                minus_equal: true,
                ..Default::default()
            },
            ..Settings::default()
        }
    }
}

struct Trial<'dict> {
    engine: Engine<'dict>,
    session: Session,
    before: String,
}

impl<'dict> Trial<'dict> {
    fn new(dictionaries: DictionarySet<'dict>, scheme: Scheme) -> Self {
        let mut engine = Engine::new(scheme.settings());
        engine.attach_dictionaries(dictionaries);
        Self {
            engine,
            session: Session::default(),
            before: String::new(),
        }
    }

    fn apply(&mut self, action: Action) -> Result<Value, String> {
        let context = Context {
            before: Some(&self.before),
            allow_learning: true,
        };
        let view = match action {
            Action::Init { .. } => unreachable!("initialization is handled by Bridge"),
            Action::Key { key } => self.session.key(
                &mut self.engine,
                parse_key(&key)?,
                Modifiers::default(),
                context,
            ),
            Action::Select { index } => self
                .session
                .select(
                    &mut self.engine,
                    index.checked_sub(1).ok_or("candidate index starts at 1")?,
                    context,
                )
                .ok_or("candidate index is outside the current page")?,
            Action::Page { delta } => self.session.key(
                &mut self.engine,
                match delta {
                    -1 => Key::PageUp,
                    1 => Key::PageDown,
                    _ => return Err("page delta must be -1 or 1".into()),
                },
                Modifiers::default(),
                context,
            ),
            Action::Clear => self.session.clear(&self.engine),
            Action::SetScheme { scheme } => {
                self.engine.update_settings(scheme.settings());
                self.session.refresh(&self.engine, context.before)
            }
            Action::SetContext { mut text } => {
                if let Some((offset, c)) = text.char_indices().rev().nth(MAX_CONTEXT_CHARS) {
                    text.drain(..offset + c.len_utf8());
                }
                self.before = text;
                self.session.view(&self.engine, false)
            }
        };
        Ok(view_json(&self.engine, view))
    }
}

fn parse_key(key: &str) -> Result<Key, String> {
    Ok(match key {
        "Backspace" => Key::Backspace,
        "Esc" | "Escape" => Key::Escape,
        "Enter" => Key::Enter,
        "Tab" => Key::Tab,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "ArrowLeft" => Key::Left,
        "ArrowRight" => Key::Right,
        "ArrowUp" => Key::Up,
        "ArrowDown" => Key::Down,
        _ => match key.as_bytes() {
            &[byte] if byte.is_ascii_graphic() || byte == b' ' => Key::Character(byte as char),
            _ => return Err("unsupported key".into()),
        },
    })
}

fn view_json(engine: &Engine<'_>, view: View<'_>) -> Value {
    let reading = if view.remaining.is_empty() {
        String::new()
    } else {
        composition_reading(
            engine,
            view.remaining,
            view.forced_language,
            view.candidates.first(),
        )
    };
    let composition = if view.selected.is_empty() {
        reading.clone()
    } else {
        format!("{} {reading}", view.selected)
    };
    let candidates: Vec<_> = view
        .candidates
        .iter()
        .enumerate()
        .map(|(i, candidate)| {
            let (note, note_kind) = match candidate_display_note(candidate) {
                Some(DisplayNote::Kana(note)) => (Some(note), Some("kana")),
                Some(DisplayNote::Loanword(note)) => (Some(note), Some("loanword")),
                None => (None, None),
            };
            json!({
                "index": i + 1, "text": candidate.text, "language": candidate.language,
                "source": candidate.source, "note": note, "noteKind": note_kind,
            })
        })
        .collect();
    json!({
        "handled": view.handled, "commit": if view.handled { view.commit } else { "" },
        "selected": view.selected, "remaining": view.remaining, "reading": reading,
        "composition": composition, "compositionFull": view.composition_full,
        "candidates": candidates, "page": view.page.index + 1,
        "hasPrevious": view.page.has_previous, "hasNext": view.page.has_next,
        "forcedLanguage": view.forced_language,
    })
}

#[cfg(test)]
mod tests;
