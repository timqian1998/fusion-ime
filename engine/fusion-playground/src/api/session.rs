use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use fusion_core::prediction::PredictionMemory;
use fusion_core::punctuation::{self, CompositionAction, PunctuationMode};
use fusion_session::{
    Context, Key, Modifiers, Page, Session, candidate_shape_note, needs_kana_note,
};

use super::{
    App, BAD_REQUEST, DictionaryPack, DictionarySet, Engine, Error, Inputs, Settings, Value,
    auxiliary_status, candidate_json, json, romaji,
};

const SESSION_CAPACITY: usize = 64;
const SESSION_IDLE: Duration = Duration::from_secs(30 * 60);
const SESSION_BUSY: Error = Error("503 Service Unavailable", "试打会话暂不可用。");
const SESSION_EXPIRED: Error = Error("409 Conflict", "试打会话已过期，请重新输入。");

#[derive(Default)]
pub(super) struct Sessions(Mutex<HashMap<String, Entry>>);

struct Entry {
    last_used: Instant,
    session: Arc<Mutex<PageSession>>,
}

#[derive(Default)]
struct PageSession {
    session: Session,
    prediction_memory: PredictionMemory,
    settings: Option<Settings>,
    auxiliary_revision: u64,
    full_dictionary: bool,
    punctuation_mode: PunctuationMode,
    remaining: String,
    page: Page,
}

impl Sessions {
    fn get(&self, id: &str, now: Instant, create: bool) -> Result<Arc<Mutex<PageSession>>, Error> {
        let mut entries = self.0.lock().map_err(|_| SESSION_BUSY)?;
        let busy = |entry: &Entry| Arc::strong_count(&entry.session) > 1;
        entries
            .retain(|_, entry| busy(entry) || now.duration_since(entry.last_used) < SESSION_IDLE);
        if let Some(entry) = entries.get_mut(id) {
            entry.last_used = now;
            return Ok(Arc::clone(&entry.session));
        }
        if !create {
            return Err(SESSION_EXPIRED);
        }
        if entries.len() == SESSION_CAPACITY {
            let oldest = entries
                .iter()
                .filter(|(_, entry)| !busy(entry))
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(id, _)| id.clone())
                .ok_or(SESSION_BUSY)?;
            entries.remove(&oldest);
        }
        let session = Arc::new(Mutex::new(PageSession::default()));
        entries.insert(
            id.into(),
            Entry {
                last_used: now,
                session: Arc::clone(&session),
            },
        );
        Ok(session)
    }
}

enum Action {
    Key(Key, Modifiers),
    Select(usize),
    Clear,
    Interrupt,
    Refresh,
}

impl Action {
    fn parse(posted: &Value) -> Result<Self, Error> {
        match posted["action"].as_str() {
            Some("key") => {
                let name = posted["key"].as_str().ok_or(BAD_REQUEST)?;
                let key = match name {
                    "Backspace" => Key::Backspace,
                    "Escape" => Key::Escape,
                    "Enter" => Key::Enter,
                    "Tab" => Key::Tab,
                    "ArrowLeft" => Key::Left,
                    "ArrowRight" => Key::Right,
                    "ArrowUp" => Key::Up,
                    "ArrowDown" => Key::Down,
                    "PageUp" => Key::PageUp,
                    "PageDown" => Key::PageDown,
                    _ => match name.as_bytes() {
                        [key @ b' '..=b'~'] => Key::Character(char::from(*key)),
                        _ => return Err(BAD_REQUEST),
                    },
                };
                let modifiers = posted.get("modifiers");
                if modifiers.is_some_and(|value| !value.is_object()) {
                    return Err(BAD_REQUEST);
                }
                let flag = |name| match modifiers.and_then(|value| value.get(name)) {
                    Some(value) => value.as_bool().ok_or(BAD_REQUEST),
                    None => Ok(false),
                };
                Ok(Self::Key(
                    key,
                    Modifiers {
                        shift: flag("shift")?,
                        control: flag("control")?,
                        alt: flag("alt")?,
                        command: flag("command")?,
                        repeat: flag("repeat")?,
                    },
                ))
            }
            Some("select") => {
                let index = posted["index"].as_u64().ok_or(BAD_REQUEST)?;
                if index >= fusion_session::PAGE_SIZE as u64 {
                    return Err(BAD_REQUEST);
                }
                Ok(Self::Select(index as usize))
            }
            Some("clear") => Ok(Self::Clear),
            Some("interrupt") => Ok(Self::Interrupt),
            Some("refresh") => Ok(Self::Refresh),
            _ => Err(BAD_REQUEST),
        }
    }
}

impl App {
    pub(super) fn session_action(
        &self,
        inputs: &Inputs<'_>,
        posted: &Value,
    ) -> Result<Value, Error> {
        let id = posted["id"]
            .as_str()
            .filter(|id| {
                (1..=64).contains(&id.len())
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            })
            .ok_or(BAD_REQUEST)?;
        let action = Action::parse(posted)?;
        let context = Context {
            before: Some(inputs.context),
            allow_learning: match posted.get("allow_learning") {
                Some(value) => value.as_bool().ok_or(BAD_REQUEST)?,
                None => true,
            },
        };
        let session =
            self.sessions
                .get(id, Instant::now(), !matches!(action, Action::Select(_)))?;
        let mut slot = session.lock().map_err(|_| SESSION_BUSY)?;
        let predict_after_commit = match posted.get("predict_after_commit") {
            Some(value) => value.as_bool().ok_or(BAD_REQUEST)?,
            None => false,
        };
        let engine_settings = || {
            let mut settings = inputs.engine_settings();
            settings.prediction.after_commit = predict_after_commit;
            settings
        };
        let mut settings = engine_settings();
        let (auxiliary, auxiliary_revision) = self.auxiliary_for(inputs);
        let full_dictionary = inputs.dict == "full";
        let changed = slot.settings.as_ref() != Some(&settings)
            || slot.full_dictionary != full_dictionary
            || slot.auxiliary_revision != auxiliary_revision;
        if changed {
            slot.settings = Some(engine_settings());
            slot.full_dictionary = full_dictionary;
            slot.auxiliary_revision = auxiliary_revision;
        }
        settings.punctuation_mode = slot.punctuation_mode;
        let (dictionaries, dictionary) = self.dictionaries.get(inputs.dict, settings.languages);
        let mut engine = Engine::with_session_memories(
            settings,
            self.memory.clone(),
            slot.prediction_memory.clone(),
        );
        engine.set_xiaohe_auxiliary(auxiliary);
        engine.attach_dictionaries(
            dictionaries
                .as_deref()
                .map_or_else(DictionarySet::default, DictionaryPack::views),
        );
        let PageSession {
            session,
            punctuation_mode,
            remaining,
            page,
            ..
        } = &mut *slot;
        if changed && !matches!(action, Action::Clear | Action::Refresh) {
            let view = session.refresh(&engine, context.before);
            view.remaining.clone_into(remaining);
            *page = view.page;
        }
        let view = match action {
            Action::Clear => session.clear(&engine),
            Action::Interrupt => {
                session.interrupt();
                session.view(&engine, false)
            }
            Action::Refresh => session.refresh(&engine, context.before),
            Action::Select(index) => session
                .select(&mut engine, index, context)
                .ok_or(BAD_REQUEST)?,
            Action::Key(key, modifiers) => {
                let key = paging_alias(key, modifiers, remaining, *page, engine.settings());
                session.key(&mut engine, key, modifiers, context)
            }
        };
        view.remaining.clone_into(remaining);
        *page = view.page;
        *punctuation_mode = view.punctuation_mode;
        let candidates: Vec<_> = view
            .candidates
            .iter()
            .map(|candidate| {
                let mut row = candidate_json(candidate);
                row["needs_kana_note"] = json!(needs_kana_note(candidate));
                row["shape_note"] = json!(candidate_shape_note(&engine, candidate));
                row
            })
            .collect();
        Ok(json!({
            "handled": view.handled,
            "memory_status_changed": view.memory_status_changed,
            "commit": if matches!(action, Action::Interrupt) { "" } else { view.commit },
            "selected": view.selected,
            "remaining": view.remaining,
            "composition_full": view.composition_full,
            "candidates": candidates,
            "predicting": view.predicting,
            "page": {"index": view.page.index, "has_previous": view.page.has_previous, "has_next": view.page.has_next},
            "forced_language": view.forced_language,
            "punctuation_mode": match view.punctuation_mode {
                PunctuationMode::FollowLanguage => "follow_language",
                PunctuationMode::AlwaysHalfwidth => "always_halfwidth",
                PunctuationMode::AlwaysFullwidth => "always_fullwidth",
            },
            "dictionary": dictionary,
            "auxiliary": auxiliary_status(engine.auxiliary_source()),
        }))
    }
}

// The web shell's existing -/= aliases forward the same page keys as the buttons.
fn paging_alias(
    key: Key,
    modifiers: Modifiers,
    remaining: &str,
    page: Page,
    settings: &Settings,
) -> Key {
    if remaining.is_empty()
        || modifiers.shift
        || modifiers.control
        || modifiers.alt
        || modifiers.command
    {
        return key;
    }
    match key {
        Key::Character('=')
            if punctuation::composition_action('=', remaining, settings)
                == CompositionAction::Punctuation =>
        {
            Key::PageDown
        }
        Key::Character('-')
            if punctuation::composition_action('-', remaining, settings)
                == CompositionAction::Punctuation =>
        {
            Key::PageUp
        }
        Key::Character('-')
            if punctuation::composition_action('-', remaining, settings)
                == CompositionAction::RomajiLongVowel =>
        {
            if page.has_previous
                || !romaji::parse_with_limit(remaining, 5).is_ok_and(|readings| {
                    readings
                        .iter()
                        .any(|reading| !reading.hiragana.is_empty() && reading.incomplete.is_none())
                })
            {
                Key::PageUp
            } else {
                key
            }
        }
        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_idle_sessions_and_limits_the_number_of_pages() {
        let sessions = Sessions::default();
        let start = Instant::now();
        for i in 0..SESSION_CAPACITY {
            drop(
                sessions
                    .get(&i.to_string(), start + Duration::from_secs(i as u64), true)
                    .unwrap(),
            );
        }
        let now = start + Duration::from_secs(SESSION_CAPACITY as u64);
        let active = sessions.get("0", now, false).unwrap();
        drop(sessions.get("new", now, true).unwrap());
        assert_eq!(sessions.0.lock().unwrap().len(), SESSION_CAPACITY);
        assert_eq!(sessions.get("1", now, false).err(), Some(SESSION_EXPIRED));
        assert!(Arc::ptr_eq(
            &active,
            &sessions.get("0", now, false).unwrap()
        ));
        drop(active);
        drop(sessions.get("fresh", now + SESSION_IDLE, true).unwrap());
        assert_eq!(sessions.0.lock().unwrap().len(), 1);
    }
}
