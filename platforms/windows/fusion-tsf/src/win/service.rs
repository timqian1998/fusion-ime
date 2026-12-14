use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use fusion_core::ranking::{MemoryIssue, RankingMemory};
use fusion_session::{Context, PunctuationRepeat};
use windows::Win32::Foundation::{E_UNEXPECTED, LPARAM, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Variant::{VT_I4, VariantClear};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::TextServices::*;
use windows::core::{
    BOOL, GUID, HRESULT, IUnknown, IUnknownImpl, Interface, Ref, Result, implement,
};

use crate::key_input::{
    ShiftRejection, ShiftSide, ShiftTap, Stroke, caps_passes_through, other_key_held,
};
use crate::settings::{Config, Edit, KeySettings};
use crate::state::{Change, Key, State};

use super::composition::{self, Privacy};
use super::langbar::LanguageBar;
use super::memory_status::MemoryTimer;
use super::mouse::{self, MouseHook};
use super::popup::{Content, Popup, screen_anchor};
use super::resources::Resources;
use super::{DISPLAY_ATTRIBUTE, ModuleRef, attributes, boundary, log_error, note_error};

#[cfg(test)]
mod input_scope_tests;

#[implement(
    ITfTextInputProcessorEx,
    ITfKeyEventSink,
    ITfCompositionSink,
    ITfThreadMgrEventSink,
    ITfDisplayAttributeProvider,
    Agile = false
)]
struct Service {
    runtime: Rc<Runtime>,
    _module: ModuleRef,
}

pub fn create() -> ITfTextInputProcessorEx {
    Service {
        runtime: Rc::new(Runtime::default()),
        _module: ModuleRef::new(),
    }
    .into()
}

struct Connection {
    manager: ITfThreadMgr,
    keys: ITfKeystrokeMgr,
    client: u32,
    _threads: Subscriptions,
    display_atom: Option<u32>,
    resources: Resources,
    mouse: Option<MouseHook>,
}

impl Connection {
    fn can_cycle_punctuation(&self, stroke: Stroke) -> bool {
        !stroke.repeat && self.mouse.is_some() && self.resources.key_settings().punctuation_repeat
    }
}

struct Subscriptions {
    source: ITfSource,
    cookies: Vec<u32>,
}

impl Subscriptions {
    fn new(source: ITfSource) -> Self {
        Self {
            source,
            cookies: Vec::new(),
        }
    }

    fn add<T: Interface>(&mut self, listener: &T) -> Result<()> {
        let unknown: IUnknown = listener.cast()?;
        let cookie = unsafe { self.source.AdviseSink(&T::IID, &unknown)? };
        self.cookies.push(cookie);
        Ok(())
    }
}

impl Drop for Subscriptions {
    fn drop(&mut self) {
        let _ = boundary("unadvise-sinks", || {
            for cookie in self.cookies.drain(..) {
                note_error("unadvise-sink", unsafe { self.source.UnadviseSink(cookie) });
            }
            Ok(())
        });
    }
}

struct ActiveComposition {
    context: ITfContext,
    composition: ITfComposition,
    _subscriptions: Option<Subscriptions>,
}

struct ActivePrediction {
    context: ITfContext,
    committed: ITfRange,
    _subscriptions: Subscriptions,
}

struct LastPunctuation {
    context: ITfContext,
    range: ITfRange,
    key: char,
    stroke: Stroke,
    text: String,
    _subscription: Subscriptions,
}

impl LastPunctuation {
    fn continues(&self, context: &ITfContext, stroke: Stroke, keys: KeySettings) -> bool {
        self.context == *context
            && keys.punctuation_repeat
            && stroke.continues(
                self.stroke,
                Duration::from_millis(keys.punctuation_repeat_ms),
            )
    }
}

#[derive(Default)]
pub(super) struct Runtime {
    connection: RefCell<Option<Rc<Connection>>>,
    language_bar: RefCell<Option<LanguageBar>>,
    active: RefCell<Option<ActiveComposition>>,
    prediction: RefCell<Option<ActivePrediction>>,
    state: RefCell<State>,
    last_punctuation: RefCell<Option<LastPunctuation>>,
    shift: RefCell<ShiftTap>,
    popup: RefCell<Option<Rc<Popup>>>,
    mode_hint: RefCell<Option<Popup>>,
    generation: Cell<u64>,
    candidate_revision: Cell<u64>,
    busy: Cell<bool>,
    writing_key: Cell<bool>,
    memory: RankingMemory,
    memory_timer: RefCell<Option<MemoryTimer>>,
    memory_revision: Cell<Option<u64>>,
}

impl Runtime {
    #[cfg(test)]
    pub(super) fn for_language_bar_test(directory: &std::path::Path) -> Result<Rc<Self>> {
        let runtime = Rc::new(Self::default());
        let manager: ITfThreadMgr =
            unsafe { CoCreateInstance(&CLSID_TF_ThreadMgr, None, CLSCTX_INPROC_SERVER)? };
        runtime.connection.replace(Some(Rc::new(Connection {
            keys: manager.cast()?,
            _threads: Subscriptions::new(manager.cast()?),
            manager,
            client: 0,
            display_atom: None,
            resources: Resources::load_from(
                runtime.memory.clone(),
                Some(directory.join("dict")),
                Some(directory.to_owned()),
            ),
            mouse: None,
        })));
        Ok(runtime)
    }

    #[cfg(test)]
    pub(super) fn english_mode_for_test(&self) -> bool {
        self.state.borrow().english_mode()
    }

    fn bump_generation(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
    }

    fn current(&self, context: &ITfContext) -> Option<ITfComposition> {
        self.active
            .borrow()
            .as_ref()
            .filter(|active| active.context == *context)
            .map(|active| active.composition.clone())
    }

    fn reset(&self) -> Option<ActiveComposition> {
        self.state.borrow_mut().clear_composition();
        self.close_prediction();
        self.detach_composition()
    }

    fn prediction_range(&self, context: &ITfContext) -> Option<ITfRange> {
        self.prediction
            .borrow()
            .as_ref()
            .filter(|active| active.context == *context)
            .map(|active| active.committed.clone())
    }

    fn close_prediction(&self) {
        if let Some(prediction) = self.prediction.take() {
            self.bump_generation();
            drop(self.popup.take());
            drop(prediction);
        }
    }

    fn interrupt_input(&self) {
        self.state.borrow_mut().interrupt();
        self.close_prediction();
    }

    fn detach_composition(&self) -> Option<ActiveComposition> {
        self.bump_generation();
        let active = self.active.borrow_mut().take();
        let popup = self.popup.borrow_mut().take();
        drop(popup);
        self.update_indicator();
        active
    }

    fn retire(&self) {
        let active = self.reset();
        let connection = self.connection.borrow().clone();
        if let (Some(active), Some(connection)) = (active, connection) {
            retire_composition(active.context, active.composition, connection.client);
        }
    }

    fn deactivate(&self) {
        self.memory_timer.take();
        self.maintain_memory();
        let language_bar = self.language_bar.borrow_mut().take();
        drop(language_bar);
        self.memory_revision.set(None);
        self.retire();
        self.interrupt_gestures();
        self.mode_hint.take();
        *self.state.borrow_mut() = State::default();
        let connection = self.connection.borrow_mut().take();
        if let Some(connection) = connection {
            note_error("unadvise-keys", unsafe {
                connection.keys.UnadviseKeyEventSink(connection.client)
            });
        }
    }

    fn update_indicator(&self) {
        let indicator = self
            .language_bar
            .borrow()
            .as_ref()
            .map(LanguageBar::indicator);
        if let Some(indicator) = indicator {
            let state = self.state.borrow();
            let forced = state.forced_language();
            let english = state.english_mode();
            drop(state);
            let (mode, incognito) =
                self.connection
                    .borrow()
                    .as_ref()
                    .map_or_else(Default::default, |connection| {
                        (
                            connection.resources.appearance().1,
                            connection.resources.key_settings().incognito,
                        )
                    });
            indicator.update_mode(forced, mode, english, incognito);
        }
        self.update_memory_indicator();
    }

    fn update_memory_indicator(&self) {
        let indicator = self
            .language_bar
            .borrow()
            .as_ref()
            .map(LanguageBar::indicator);
        if let Some(indicator) = indicator {
            let revision = self.memory.status_revision();
            if self.memory_revision.replace(Some(revision)) != Some(revision) {
                indicator.update_memory(self.memory_error().map(|issue| issue.code));
            }
        }
    }

    pub fn poll_memory_indicator(&self) {
        self.memory.poll_status_revision();
        self.update_memory_indicator();
    }

    pub(super) fn maintain_memory(&self) {
        if !self.busy.get() && !self.writing_key.get() {
            if self.memory.maintain().is_err() {
                log_error("memory-maintenance", None);
            }
            self.update_memory_indicator();
        }
    }

    pub fn memory_error(&self) -> Option<MemoryIssue> {
        self.memory.status().last_error.map(|failure| failure.issue)
    }

    fn interrupt_gestures(&self) {
        self.shift.borrow_mut().cancel();
        self.last_punctuation.take();
    }

    fn refresh_key_settings(self: &Rc<Self>, connection: &Connection) -> KeySettings {
        self.refresh_key_settings_with(connection, Resources::refresh_settings)
    }

    fn refresh_key_settings_with(
        self: &Rc<Self>,
        connection: &Connection,
        refresh: impl FnOnce(&Resources),
    ) -> KeySettings {
        let before = connection.resources.key_settings();
        let punctuation = connection.resources.appearance().1;
        refresh(&connection.resources);
        let keys = connection.resources.key_settings();
        if keys.incognito && !before.incognito {
            self.mode_hint.take();
        }
        if self.state.borrow().english_mode() != keys.english_mode {
            self.mode_hint.take();
            note_error(
                "sync-english-mode",
                self.set_english_mode(connection, keys.english_mode),
            );
        } else if keys != before || punctuation != connection.resources.appearance().1 {
            self.last_punctuation.take();
            if self.state.borrow().is_predicting() {
                self.interrupt_input();
            }
            self.update_indicator();
        }
        keys
    }

    pub fn menu_config(self: &Rc<Self>) -> Config {
        let connection = self.connection.borrow().clone();
        connection.map_or_else(Config::default, |connection| {
            self.refresh_key_settings_with(&connection, Resources::refresh_settings_from_disk);
            self.poll_memory_indicator();
            connection.resources.menu_config()
        })
    }

    pub fn dictionary_status(&self) -> (Option<PathBuf>, bool) {
        self.connection
            .borrow()
            .as_ref()
            .map_or((None, false), |connection| {
                let (path, loaded) = connection.resources.dictionary_status();
                (path.map(PathBuf::from), loaded)
            })
    }

    pub fn save_setting(self: &Rc<Self>, edit: Edit) -> Result<()> {
        let connection = self.connection.borrow().clone().ok_or(E_UNEXPECTED)?;
        if let Err(kind) = connection.resources.save_setting(edit) {
            log_error(kind, None);
            return Ok(());
        }
        self.refresh_after_menu(&connection)
    }

    pub fn memory_menu<T>(
        self: &Rc<Self>,
        edit: impl FnOnce(&RankingMemory) -> T,
        refresh: bool,
    ) -> Result<T> {
        let connection = self.connection.borrow().clone().ok_or(E_UNEXPECTED)?;
        self.refresh_key_settings(&connection);
        let result = edit(&self.memory);
        self.update_memory_indicator();
        if refresh {
            note_error("memory-menu-refresh", self.refresh_after_menu(&connection));
        }
        Ok(result)
    }

    fn refresh_after_menu(self: &Rc<Self>, connection: &Rc<Connection>) -> Result<()> {
        if connection.resources.key_settings().incognito {
            self.mode_hint.take();
        }
        self.interrupt_gestures();
        if self.state.borrow().is_predicting() {
            self.interrupt_input();
        }
        self.update_indicator();
        let context = self
            .active
            .borrow()
            .as_ref()
            .map(|active| active.context.clone());
        if let Some(context) = context {
            let target = context.clone();
            let connection = Rc::clone(connection);
            let runtime = Rc::downgrade(self);
            let generation = self.generation.get();
            request_edit(
                &context,
                connection.client,
                TF_ES_ASYNCDONTCARE | TF_ES_READWRITE,
                move |cookie| {
                    if let Some(runtime) = runtime.upgrade()
                        && runtime.generation.get() == generation
                    {
                        runtime.refresh_active_candidates(&target, &connection, cookie)?;
                    }
                    Ok(())
                },
            )?;
        }
        Ok(())
    }

    fn refresh_active_candidates(
        self: &Rc<Self>,
        context: &ITfContext,
        connection: &Connection,
        cookie: u32,
    ) -> Result<()> {
        let Some(composition) = self.current(context) else {
            return Ok(());
        };
        if self.busy.replace(true) {
            return Ok(());
        }
        let _busy = Editing(&self.busy);
        let generation = self.generation.get();
        let selection = composition::selection(context, cookie)?;
        let privacy = composition::privacy(context, &selection, cookie);
        if privacy == Privacy::Protected
            || !composition::at_composition_end(&selection, cookie, &composition)?
        {
            return Ok(());
        }
        let pack = connection.resources.dictionary_pack();
        let (engine, revision) = connection.resources.engine(&pack);
        if revision != self.candidate_revision.get() {
            let preceding = preceding_text(privacy, Some(&composition), &selection, cookie);
            if self.generation.get() == generation {
                let mut next = self.state.borrow().clone();
                if next.refresh_candidates(&engine, preceding.as_deref()) {
                    let _writing = Editing(&self.writing_key);
                    self.writing_key.set(true);
                    composition::replace(
                        context,
                        cookie,
                        &composition,
                        &next.preedit,
                        connection.display_atom,
                    )?;
                }
                if self.generation.get() == generation {
                    self.show_candidates(context, cookie, &composition, next, revision);
                }
            }
        }
        Ok(())
    }

    fn context_is_editable(context: &ITfContext) -> bool {
        let status = unsafe { context.GetStatus() };
        if !status.is_ok_and(|status| status.dwDynamicFlags & TS_SD_READONLY == 0) {
            return false;
        }
        let Ok(compartments) = context.cast::<ITfCompartmentMgr>() else {
            return true;
        };
        // Chromium password fields report IS_PRIVATE and disable their TSF context.
        [
            GUID_COMPARTMENT_KEYBOARD_DISABLED,
            GUID_COMPARTMENT_EMPTYCONTEXT,
        ]
        .iter()
        .all(|guid| {
            let value = unsafe {
                compartments
                    .GetCompartment(guid)
                    .and_then(|compartment| compartment.GetValue())
            };
            let Ok(mut value) = value else { return true };
            unsafe {
                let inner = &*value.Anonymous.Anonymous;
                let enabled = inner.vt != VT_I4 || inner.Anonymous.lVal == 0;
                let _ = VariantClear(&mut value);
                enabled
            }
        })
    }

    fn handles(&self, context: &ITfContext, key: Key) -> bool {
        if self.connection.borrow().is_none()
            || self.busy.get()
            || !Self::context_is_editable(context)
        {
            return false;
        }
        if self.current(context).is_some()
            || self.prediction_range(context).is_some()
                && self
                    .popup
                    .borrow()
                    .as_ref()
                    .is_some_and(|popup| popup.is_visible())
        {
            self.state.borrow().handles(key)
        } else {
            State::default().handles(key)
        }
    }

    fn set_english_mode(self: &Rc<Self>, connection: &Connection, enabled: bool) -> Result<()> {
        if self.state.borrow().english_mode() == enabled {
            return Ok(());
        }
        self.interrupt_gestures();
        let active_context = self
            .active
            .borrow()
            .as_ref()
            .map(|active| active.context.clone());
        if let Some(context) = active_context {
            self.on_key(&context, Key::EnglishMode(enabled), None)?;
        }
        if self.active.borrow().is_none() && self.state.borrow().english_mode() != enabled {
            let pack = connection.resources.dictionary_pack();
            let (mut engine, _) = connection.resources.engine(&pack);
            self.state.borrow_mut().apply_with_context(
                Key::EnglishMode(enabled),
                &mut engine,
                Context::default(),
                PunctuationRepeat::Disabled,
            );
            self.close_prediction();
            self.update_indicator();
        }
        Ok(())
    }

    pub(super) fn toggle_english(self: &Rc<Self>, context: Option<&ITfContext>) -> Result<()> {
        let Some(connection) = self.connection.borrow().clone() else {
            return Ok(());
        };
        if let Err(kind) = connection.resources.save_setting(Edit::ToggleEnglishMode) {
            log_error(kind, None);
            return Ok(());
        }
        let english = connection.resources.key_settings().english_mode;
        self.set_english_mode(&connection, english)?;
        self.mode_hint.take();
        let Some(target) = context.cloned().or_else(|| unsafe {
            connection
                .manager
                .GetFocus()
                .and_then(|focus| focus.GetTop())
                .ok()
        }) else {
            return Ok(());
        };
        let context = target.clone();
        let runtime = Rc::downgrade(self);
        let size = connection.resources.appearance().0;
        let generation = self.generation.get();
        request_edit(
            &context,
            connection.client,
            TF_ES_ASYNCDONTCARE | TF_ES_READ,
            move |cookie| {
                let Some(runtime) = runtime.upgrade().filter(|rt| {
                    rt.generation.get() == generation && rt.state.borrow().english_mode() == english
                }) else {
                    return Ok(());
                };
                let selection = composition::selection(&target, cookie)?;
                if let Some((view, anchor)) =
                    composition::range_anchor(&target, cookie, &selection)?
                {
                    let (owner, anchor) = screen_anchor(view, anchor);
                    let hint = Popup::new(owner, anchor, |_, _| Ok(()), || Ok(()))?;
                    hint.show_hint(anchor, if english { "英" } else { "中" }, size)?;
                    runtime.mode_hint.replace(Some(hint));
                }
                Ok(())
            },
        )
    }

    fn show_guide_hint(&self, resources: &Resources, privacy: Privacy) -> Result<()> {
        let allows_context = privacy.allows_context();
        if !resources.guide_hint_pending(allows_context) {
            return Ok(());
        }
        let position = self.popup.borrow().as_ref().and_then(|popup| {
            popup
                .guide_hint_anchor()
                .map(|anchor| (popup.owner(), anchor))
        });
        let Some((owner, anchor)) = position else {
            return Ok(());
        };
        let hint = Popup::new(owner, anchor, |_, _| Ok(()), || Ok(()))?;
        if hint.prepare_hint(
            anchor,
            crate::guide::FIRST_USE_HINT,
            resources.appearance().0,
            3_000,
        )? {
            match resources.claim_guide_hint(allows_context) {
                Ok(true) => {
                    hint.show_prepared_hint();
                    self.mode_hint.replace(Some(hint));
                }
                Ok(false) => {}
                Err(kind) => log_error(kind, None),
            }
        }
        Ok(())
    }

    fn test_key(self: &Rc<Self>, context: &ITfContext, key: Key, stroke: Stroke) -> Result<bool> {
        if !self.handles(context, key) {
            return Ok(false);
        }
        let prediction_selection = self
            .prediction_range(context)
            .filter(|_| key == Key::Escape || self.state.borrow().selection_index(key).is_some());
        let idle_punctuation = match key {
            Key::Character(c) if c.is_ascii_punctuation() && self.current(context).is_none() => {
                Some(c)
            }
            Key::TogglePunctuation { .. } => None,
            _ if prediction_selection.is_some() => None,
            _ => return Ok(true),
        };
        let connection = self.connection.borrow().clone().ok_or(E_UNEXPECTED)?;
        let eaten = Rc::new(Cell::new(false));
        let result = eaten.clone();
        let runtime = self.clone();
        let target = context.clone();
        request_edit(
            context,
            connection.client,
            TF_ES_SYNC | TF_ES_READ,
            move |cookie| {
                let selection = composition::selection(&target, cookie)?;
                let privacy = composition::privacy(&target, &selection, cookie);
                if privacy == Privacy::Protected {
                    log_protected_input();
                    return Ok(());
                }
                if let Some(committed) = &prediction_selection {
                    result.set(
                        privacy.allows_context()
                            && composition::at_range_end(&selection, cookie, committed)?,
                    );
                    return Ok(());
                }
                result.set(match idle_punctuation {
                    Some(c) => {
                        let repeat = runtime.punctuation_repeat(
                            &target,
                            &connection,
                            &selection,
                            cookie,
                            privacy,
                            c,
                            Some(stroke),
                        );
                        let preceding = if repeat == PunctuationRepeat::Continue {
                            None
                        } else {
                            preceding_text(privacy, None, &selection, cookie)
                        };
                        let pack = connection.resources.dictionary_pack();
                        let (engine, _) = connection.resources.engine(&pack);
                        runtime.state.borrow().needs_idle_punctuation_edit(
                            &engine,
                            c,
                            preceding.as_deref(),
                            repeat,
                        )
                    }
                    None => true,
                });
                Ok(())
            },
        )?;
        Ok(eaten.get())
    }

    #[allow(clippy::too_many_arguments)]
    fn punctuation_repeat(
        &self,
        context: &ITfContext,
        connection: &Connection,
        selection: &ITfRange,
        cookie: u32,
        privacy: Privacy,
        key: char,
        stroke: Option<Stroke>,
    ) -> PunctuationRepeat {
        let Some(stroke) = stroke.filter(|stroke| connection.can_cycle_punctuation(*stroke)) else {
            return PunctuationRepeat::Disabled;
        };
        let suffix = self.last_punctuation.borrow().as_ref().and_then(|last| {
            (last.key == key
                && last.continues(context, stroke, connection.resources.key_settings()))
            .then(|| (last.range.clone(), last.text.clone()))
        });
        if suffix.is_some_and(|(range, text)| {
            composition::at_punctuation_end(
                selection,
                cookie,
                &range,
                &text,
                privacy.allows_context(),
            )
            .unwrap_or(false)
        }) {
            PunctuationRepeat::Continue
        } else {
            PunctuationRepeat::Track
        }
    }

    fn on_key(
        self: &Rc<Self>,
        context: &ITfContext,
        key: Key,
        stroke: Option<Stroke>,
    ) -> Result<bool> {
        if !self.handles(context, key) {
            return Ok(false);
        }
        let connection = self.connection.borrow().clone().ok_or(E_UNEXPECTED)?;
        if self.current(context).is_none() && self.active.borrow().is_some() {
            self.retire();
        }
        let eaten = Rc::new(Cell::new(false));
        let result = Rc::clone(&eaten);
        let runtime = Rc::clone(self);
        let context = context.clone();
        let target = context.clone();
        if self.writing_key.replace(true) {
            return Ok(false);
        }
        let _writing = Editing(&self.writing_key);
        request_edit(
            &context,
            connection.client,
            TF_ES_SYNC | TF_ES_READWRITE,
            move |cookie| {
                result.set(runtime.apply(&target, &connection, cookie, key, stroke)?);
                Ok(())
            },
        )?;
        Ok(eaten.get())
    }

    fn apply(
        self: &Rc<Self>,
        context: &ITfContext,
        connection: &Connection,
        cookie: u32,
        key: Key,
        stroke: Option<Stroke>,
    ) -> Result<bool> {
        if self.busy.replace(true) {
            return Ok(false);
        }
        let _busy = Editing(&self.busy);
        let selection = composition::selection(context, cookie)?;
        let privacy = composition::privacy(context, &selection, cookie);
        let current = self.current(context);
        if privacy == Privacy::Protected {
            log_protected_input();
            self.mode_hint.take();
            self.interrupt_gestures();
            self.interrupt_input();
            if let Some(composition) = current {
                self.finish(context, connection.client, cookie, &composition);
            }
            return Ok(false);
        }
        if let Key::TogglePunctuation { .. } = key {
            self.interrupt_gestures();
            let edit = self.state.borrow().punctuation_shortcut(key);
            if let Some(edit) = edit {
                if let Err(kind) = connection.resources.save_setting(edit) {
                    log_error(kind, None);
                }
                self.update_indicator();
            }
            return Ok(true);
        }
        if let Some(composition) = &current
            && !composition::at_composition_end(&selection, cookie, composition)?
        {
            self.finish(context, connection.client, cookie, composition);
            return Ok(false);
        }
        if self.state.borrow().is_predicting()
            && (!privacy.allows_context()
                || !self.prediction_range(context).is_some_and(|committed| {
                    composition::at_range_end(&selection, cookie, &committed).unwrap_or(false)
                }))
        {
            self.interrupt_input();
        }
        let generation = self.generation.get();
        let repeat = match key {
            Key::Character(c) if c.is_ascii_punctuation() => {
                self.punctuation_repeat(context, connection, &selection, cookie, privacy, c, stroke)
            }
            _ => PunctuationRepeat::Disabled,
        };
        let last = self.last_punctuation.take();
        let mut next = self.state.borrow().clone();
        if current.is_none() && !next.preedit.is_empty() {
            next.clear_composition();
        }
        let pack = connection.resources.dictionary_pack();
        let (mut engine, revision) = connection.resources.engine(&pack);
        let settings_changed = current.is_some()
            && revision != self.candidate_revision.get()
            && !matches!(key, Key::EnglishMode(_));
        let preceding = if settings_changed
            || (repeat != PunctuationRepeat::Continue
                && !matches!(key, Key::Escape | Key::Enter | Key::EnglishMode(_)))
        {
            preceding_text(privacy, current.as_ref(), &selection, cookie)
        } else {
            None
        };
        if self.generation.get() != generation {
            return Ok(false);
        }
        let selection_index = next.selection_index(key);
        let refreshed_preedit =
            settings_changed && next.refresh_candidates(&engine, preceding.as_deref());
        let change = if settings_changed
            && selection_index.is_some_and(|index| {
                next.candidates().get(index) != self.state.borrow().candidates().get(index)
            }) {
            // A number or click must still refer to the entry shown in the old display.
            Change::Unchanged
        } else {
            next.apply_with_context(
                key,
                &mut engine,
                Context {
                    before: preceding.as_deref(),
                    allow_learning: privacy.allows_context(),
                },
                repeat,
            )
        };
        let change = match change {
            Change::Unchanged if settings_changed && refreshed_preedit => Change::Preedit,
            Change::Unchanged if settings_changed => Change::Candidates,
            Change::Candidates if refreshed_preedit => Change::Preedit,
            change => change,
        };
        match change {
            Change::Unchanged => {
                *self.state.borrow_mut() = next;
                self.update_memory_indicator();
                return Ok(current.is_some());
            }
            Change::Candidates => {
                self.show_candidates(
                    context,
                    cookie,
                    current.as_ref().ok_or(E_UNEXPECTED)?,
                    next,
                    revision,
                );
            }
            Change::DismissPrediction { handled } => {
                *self.state.borrow_mut() = next;
                self.close_prediction();
                self.update_memory_indicator();
                return Ok(handled);
            }
            Change::Preedit => {
                let new = current.is_none();
                let composition = match current {
                    Some(composition) => composition,
                    None => composition::start(context, cookie, &observer(self).cast()?)?,
                };
                if self.generation.get() != generation {
                    if new {
                        note_error("composition-end", unsafe {
                            composition.EndComposition(cookie)
                        });
                    }
                    return Ok(false);
                }
                if let Err(error) = composition::replace(
                    context,
                    cookie,
                    &composition,
                    &next.preedit,
                    connection.display_atom,
                ) {
                    if new {
                        note_error("composition-end", unsafe {
                            composition.EndComposition(cookie)
                        });
                    }
                    return Err(error);
                }
                if self.generation.get() != generation {
                    if new {
                        note_error("composition-end", unsafe {
                            composition.EndComposition(cookie)
                        });
                    }
                    return Ok(true);
                }
                if new {
                    self.close_prediction();
                    let subscriptions = boundary("subscribe-context", || {
                        subscribe_context(self, context, true)
                    })
                    .ok();
                    *self.active.borrow_mut() = Some(ActiveComposition {
                        context: context.clone(),
                        composition: composition.clone(),
                        _subscriptions: subscriptions,
                    });
                }
                self.show_candidates(context, cookie, &composition, next, revision);
                if self.current(context).as_ref() == Some(&composition) {
                    let _ = boundary("show-guide-hint", || {
                        self.show_guide_hint(&connection.resources, privacy)
                    });
                }
            }
            Change::Cancel => {
                let composition = current.ok_or(E_UNEXPECTED)?;
                composition::replace(context, cookie, &composition, "", None)?;
                if self.generation.get() == generation {
                    *self.state.borrow_mut() = next;
                    self.detach_composition();
                    self.end_composition(context, connection.client, cookie, &composition);
                }
            }
            Change::Commit {
                text,
                delete_before,
                punctuation_suffix,
            } => {
                let edit_range = match &current {
                    Some(composition) => unsafe { composition.GetRange()? },
                    None => selection,
                };
                let delete_units = if delete_before == 0 {
                    0
                } else {
                    let previous = last.as_ref().ok_or(E_UNEXPECTED)?;
                    if repeat != PunctuationRepeat::Continue
                        || previous.text.chars().count() != delete_before
                    {
                        return Err(E_UNEXPECTED.into());
                    }
                    previous.text.encode_utf16().count()
                };
                let committed =
                    composition::write(context, cookie, &edit_range, &text, None, delete_units)?;
                let _ = boundary("record-selection", || {
                    next.learn(&mut engine);
                    Ok(())
                });
                if self.generation.get() == generation {
                    *self.state.borrow_mut() = next;
                    if let Some(composition) = current {
                        self.detach_composition();
                        self.end_composition(context, connection.client, cookie, &composition);
                    } else {
                        self.update_indicator();
                    }
                    if self.state.borrow().is_predicting() {
                        if boundary("show-prediction", || {
                            self.show_prediction(context, cookie, &committed)
                        })
                        .is_err()
                        {
                            self.interrupt_input();
                        }
                    } else {
                        self.close_prediction();
                    }
                    if let (Key::Character(key), Some(stroke), Some(text)) =
                        (key, stroke, punctuation_suffix)
                    {
                        let _ = boundary("track-punctuation", || {
                            let range = composition::punctuation_suffix(&committed, cookie, &text)?;
                            let subscription = if delete_before != 0 {
                                last.ok_or(E_UNEXPECTED)?._subscription
                            } else {
                                subscribe_context(self, context, false)?
                            };
                            self.last_punctuation.replace(Some(LastPunctuation {
                                context: context.clone(),
                                range,
                                key,
                                stroke,
                                text,
                                _subscription: subscription,
                            }));
                            Ok(())
                        });
                    }
                }
                self.update_memory_indicator();
            }
        }
        Ok(true)
    }

    fn show_candidates(
        self: &Rc<Self>,
        context: &ITfContext,
        cookie: u32,
        composition: &ITfComposition,
        next: State,
        revision: u64,
    ) {
        *self.state.borrow_mut() = next;
        self.candidate_revision.set(revision);
        self.bump_generation();
        // A window failure must not re-deliver a key already written into the document.
        let _ = boundary("candidate-update", || {
            self.present(context, cookie, Some(composition))
        });
        self.update_indicator();
    }

    fn finish(&self, context: &ITfContext, client: u32, cookie: u32, composition: &ITfComposition) {
        let _ = self.reset();
        self.end_composition(context, client, cookie, composition);
    }

    fn end_composition(
        &self,
        context: &ITfContext,
        client: u32,
        cookie: u32,
        composition: &ITfComposition,
    ) {
        if let Err(error) = unsafe { composition.EndComposition(cookie) } {
            log_error("composition-end", Some(error.code()));
            retire_composition(context.clone(), composition.clone(), client);
        }
    }

    fn terminated(&self, cookie: u32, composition: &ITfComposition) {
        let matches = self
            .active
            .borrow()
            .as_ref()
            .is_some_and(|active| active.composition == *composition);
        if matches && let Some(active) = self.reset() {
            note_error(
                "composition-clear-underline",
                composition::clear_attribute(&active.context, cookie, composition),
            );
        }
    }

    fn hide(&self) {
        let popup = self.popup.borrow().clone();
        if let Some(popup) = popup {
            popup.hide();
        }
    }

    fn show_prediction(
        self: &Rc<Self>,
        context: &ITfContext,
        cookie: u32,
        committed: &ITfRange,
    ) -> Result<()> {
        let mut prediction = self.prediction.borrow_mut();
        if let Some(active) = prediction.as_mut() {
            active.committed = committed.clone();
        } else {
            drop(prediction);
            let generation = self.generation.get();
            let subscriptions = subscribe_context(self, context, true)?;
            if self.generation.get() != generation {
                return Ok(());
            }
            prediction = self.prediction.borrow_mut();
            *prediction = Some(ActivePrediction {
                context: context.clone(),
                committed: committed.clone(),
                _subscriptions: subscriptions,
            });
        }
        drop(prediction);
        self.bump_generation();
        self.present(context, cookie, None)
    }

    fn present(
        self: &Rc<Self>,
        context: &ITfContext,
        cookie: u32,
        composition: Option<&ITfComposition>,
    ) -> Result<()> {
        let generation = self.generation.get();
        let anchor = if let Some(composition) = composition {
            composition::start_anchor(context, cookie, composition)
        } else {
            let Some(committed) = self.prediction_range(context) else {
                return Ok(());
            };
            let selection = composition::selection(context, cookie)?;
            if !composition::at_range_end(&selection, cookie, &committed)? {
                self.interrupt_input();
                return Ok(());
            }
            composition::range_anchor(context, cookie, &selection)
        };
        if self.generation.get() != generation {
            return Ok(());
        }
        let (owner, rect) = match anchor {
            Ok(Some((view, rect))) => screen_anchor(view, rect),
            Ok(None) => {
                self.hide();
                return Ok(());
            }
            Err(error) if error.code() == TS_E_NOLAYOUT => {
                let popup = self.popup.borrow();
                let Some(position) = popup
                    .as_ref()
                    .and_then(|window| window.last_anchor().map(|anchor| (window.owner(), anchor)))
                else {
                    return Ok(());
                };
                position
            }
            Err(error) => {
                self.hide();
                return Err(error);
            }
        };
        let popup = self
            .popup
            .borrow()
            .clone()
            .filter(|popup| popup.owner() == owner);
        let popup = match popup {
            Some(popup) => popup,
            None => {
                let click_runtime = Rc::downgrade(self);
                let layout_runtime = Rc::downgrade(self);
                let target = context.clone();
                let popup = Rc::new(Popup::new(
                    owner,
                    rect,
                    move |index, generation| {
                        if let Some(runtime) = click_runtime.upgrade() {
                            runtime.click(index, generation)?;
                        }
                        Ok(())
                    },
                    move || {
                        if let Some(runtime) = layout_runtime.upgrade() {
                            runtime.reposition(&target)?;
                        }
                        Ok(())
                    },
                )?);
                let previous = self.popup.replace(Some(popup.clone()));
                drop(previous);
                popup
            }
        };
        let state = self.state.borrow().clone();
        let connection = self.connection.borrow().clone();
        let resources = connection.as_ref().map(|connection| &connection.resources);
        let size = resources.map_or_else(Default::default, |resources| resources.appearance().0);
        let note_resources = resources.filter(|resources| resources.shows_shape_codes());
        let pack = note_resources.and_then(Resources::dictionary_pack);
        let engine = note_resources.map(|resources| resources.engine(&pack).0);
        let mut content = Content::from(&state);
        content.note_engine = engine.as_ref();
        let result = popup.show(rect, content, generation, size);
        if result.is_err() {
            popup.hide();
        }
        result
    }

    fn reposition(self: &Rc<Self>, context: &ITfContext) -> Result<()> {
        if self.busy.get()
            || self.current(context).is_none() && self.prediction_range(context).is_none()
        {
            return Ok(());
        }
        let connection = self.connection.borrow().clone().ok_or(E_UNEXPECTED)?;
        let target = context.clone();
        let runtime = Rc::downgrade(self);
        request_edit(
            context,
            connection.client,
            TF_ES_ASYNCDONTCARE | TF_ES_READ,
            move |cookie| {
                if let Some(runtime) = runtime.upgrade() {
                    let current = runtime.current(&target);
                    runtime.present(&target, cookie, current.as_ref())?;
                }
                Ok(())
            },
        )
    }

    fn click(self: &Rc<Self>, index: usize, generation: u64) -> Result<()> {
        self.interrupt_gestures();
        if self.generation.get() != generation {
            return Ok(());
        }
        let context = self
            .active
            .borrow()
            .as_ref()
            .map(|active| active.context.clone())
            .or_else(|| {
                self.prediction
                    .borrow()
                    .as_ref()
                    .map(|active| active.context.clone())
            });
        let connection = self.connection.borrow().clone();
        if let (Some(context), Some(connection)) = (context, connection) {
            self.refresh_key_settings(&connection);
            if self.state.borrow().english_mode() {
                return Ok(());
            }
            let runtime = Rc::downgrade(self);
            let target = context.clone();
            request_edit(
                &context,
                connection.client,
                TF_ES_ASYNCDONTCARE | TF_ES_READWRITE,
                move |cookie| {
                    if let Some(runtime) = runtime.upgrade()
                        && runtime.generation.get() == generation
                        && (runtime.current(&target).is_some()
                            || runtime.prediction_range(&target).is_some())
                    {
                        runtime.apply(&target, &connection, cookie, Key::Select(index), None)?;
                    }
                    Ok(())
                },
            )?;
        }
        Ok(())
    }
}

fn preceding_text(
    privacy: Privacy,
    composition: Option<&ITfComposition>,
    selection: &ITfRange,
    cookie: u32,
) -> Option<String> {
    if !privacy.allows_context() {
        return None;
    }
    let range = match composition {
        Some(composition) => unsafe { composition.GetRange() }.ok(),
        None => Some(selection.clone()),
    };
    range.and_then(|range| composition::before(&range, cookie).ok())
}

fn log_protected_input() {
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if !LOGGED.swap(true, Ordering::Relaxed) {
        log_error("input-protected", None);
    }
}

struct Editing<'a>(&'a Cell<bool>);

impl Drop for Editing<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

fn retire_composition(context: ITfContext, composition: ITfComposition, client: u32) {
    let target = context.clone();
    note_error(
        "retire-composition",
        request_edit(
            &context,
            client,
            TF_ES_ASYNCDONTCARE | TF_ES_READWRITE,
            move |cookie| {
                note_error(
                    "composition-clear-underline",
                    composition::clear_attribute(&target, cookie, &composition),
                );
                unsafe { composition.EndComposition(cookie) }
            },
        ),
    );
}

#[implement(ITfEditSession, Agile = false)]
struct EditSession {
    edit: Box<dyn Fn(u32) -> Result<()>>,
    _module: ModuleRef,
}

impl ITfEditSession_Impl for EditSession_Impl {
    fn DoEditSession(&self, cookie: u32) -> Result<()> {
        boundary("DoEditSession", || (self.edit)(cookie))
    }
}

fn request_edit(
    context: &ITfContext,
    client: u32,
    flags: TF_CONTEXT_EDIT_CONTEXT_FLAGS,
    edit: impl Fn(u32) -> Result<()> + 'static,
) -> Result<()> {
    let session: ITfEditSession = EditSession {
        edit: Box::new(edit),
        _module: ModuleRef::new(),
    }
    .into();
    unsafe { context.RequestEditSession(client, &session, flags)? }.ok()
}

#[implement(ITfTextLayoutSink, ITfTextEditSink, ITfCompositionSink, Agile = false)]
struct Observer {
    runtime: Weak<Runtime>,
    _module: ModuleRef,
}

fn observer(runtime: &Rc<Runtime>) -> ITfTextLayoutSink {
    Observer {
        runtime: Rc::downgrade(runtime),
        _module: ModuleRef::new(),
    }
    .into()
}

fn subscribe_context(
    runtime: &Rc<Runtime>,
    context: &ITfContext,
    layout: bool,
) -> Result<Subscriptions> {
    let mut subscriptions = Subscriptions::new(context.cast()?);
    let observer = observer(runtime);
    if layout {
        subscriptions.add(&observer)?;
    }
    subscriptions.add(&observer.cast::<ITfTextEditSink>()?)?;
    Ok(subscriptions)
}

impl ITfCompositionSink_Impl for Observer_Impl {
    fn OnCompositionTerminated(&self, cookie: u32, composition: Ref<ITfComposition>) -> Result<()> {
        boundary("OnCompositionTerminated", || {
            if let Some(runtime) = self.runtime.upgrade() {
                runtime.terminated(cookie, composition.ok()?);
            }
            Ok(())
        })
    }
}

impl ITfTextLayoutSink_Impl for Observer_Impl {
    fn OnLayoutChange(
        &self,
        context: Ref<ITfContext>,
        code: TfLayoutCode,
        _: Ref<ITfContextView>,
    ) -> Result<()> {
        boundary("OnLayoutChange", || {
            let Some(runtime) = self.runtime.upgrade() else {
                return Ok(());
            };
            let context = context.ok()?;
            if runtime.busy.get()
                || runtime.current(context).is_none() && runtime.prediction_range(context).is_none()
            {
                return Ok(());
            }
            if code == TF_LC_DESTROY {
                if runtime.prediction_range(context).is_some() {
                    runtime.interrupt_input();
                } else {
                    runtime.hide();
                }
                return Ok(());
            }
            runtime.reposition(context)
        })
    }
}

impl ITfTextEditSink_Impl for Observer_Impl {
    fn OnEndEdit(
        &self,
        context: Ref<ITfContext>,
        cookie: u32,
        record: Ref<ITfEditRecord>,
    ) -> Result<()> {
        boundary("OnEndEdit", || {
            let Some(runtime) = self.runtime.upgrade() else {
                return Ok(());
            };
            let context = context.ok()?;
            if !runtime.writing_key.get()
                && let Some(committed) = runtime.prediction_range(context)
                && unsafe { record.ok()?.GetSelectionStatus()? }.as_bool()
                && !composition::selection(context, cookie)
                    .and_then(|selection| composition::at_range_end(&selection, cookie, &committed))
                    .unwrap_or(false)
            {
                runtime.interrupt_input();
            }
            if !runtime.writing_key.get()
                && runtime
                    .last_punctuation
                    .borrow()
                    .as_ref()
                    .is_some_and(|last| last.context == *context)
                && edit_interrupts_punctuation(record.ok()?).unwrap_or(true)
            {
                runtime.last_punctuation.take();
                runtime.state.borrow_mut().interrupt();
            }
            if !runtime.busy.get()
                && let Some(composition) = runtime.current(context)
                && unsafe { record.ok()?.GetSelectionStatus()? }.as_bool()
                && !composition::at_composition_end(
                    &composition::selection(context, cookie)?,
                    cookie,
                    &composition,
                )?
            {
                runtime.retire();
            }
            Ok(())
        })
    }
}

fn edit_interrupts_punctuation(record: &ITfEditRecord) -> Result<bool> {
    unsafe {
        if record.GetSelectionStatus()?.as_bool() {
            return Ok(true);
        }
        let mut fetched = 0;
        record
            .GetTextAndPropertyUpdates(TF_GTP_INCL_TEXT, &[])?
            .Next(&mut [None], &mut fetched)?;
        Ok(fetched != 0)
    }
}

impl Service_Impl {
    fn activate(&self, manager: &ITfThreadMgr, client: u32, flags: u32) -> Result<()> {
        if flags & (TF_TMAE_SECUREMODE | TF_TMAE_UIELEMENTENABLEDONLY | TF_TMAE_COMLESS) != 0 {
            return Ok(());
        }
        if self.runtime.connection.borrow().is_some() {
            return Err(E_UNEXPECTED.into());
        }
        let keys: ITfKeystrokeMgr = manager.cast()?;
        let display_atom = boundary("RegisterDisplayAttribute", || {
            let categories: ITfCategoryMgr =
                unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };
            unsafe { categories.RegisterGUID(&DISPLAY_ATTRIBUTE) }
        })
        .ok();
        let resources = Resources::load(self.runtime.memory.clone());
        let pack = resources.dictionary_pack();
        let (mut engine, _) = resources.engine(&pack);
        self.runtime.state.borrow_mut().apply_with_context(
            Key::EnglishMode(resources.key_settings().english_mode),
            &mut engine,
            Context::default(),
            PunctuationRepeat::Disabled,
        );
        let mut threads = Subscriptions::new(manager.cast()?);
        threads.add(&self.to_interface::<ITfThreadMgrEventSink>())?;
        unsafe { keys.AdviseKeyEventSink(client, &self.to_interface::<ITfKeyEventSink>(), true)? };
        self.runtime.connection.replace(Some(Rc::new(Connection {
            manager: manager.clone(),
            keys,
            client,
            _threads: threads,
            display_atom,
            resources,
            mouse: boundary("mouse-hook", MouseHook::attach).ok(),
        })));
        let language_bar = boundary("add-language-bar-item", || {
            LanguageBar::attach(manager, &self.runtime)
        })
        .ok();
        if self.runtime.connection.borrow().is_some() {
            self.runtime.language_bar.replace(language_bar);
            match MemoryTimer::new(Rc::downgrade(&self.runtime)) {
                Ok(timer) => {
                    self.runtime.memory_timer.replace(Some(timer));
                }
                Err(error) => log_error("memory-timer-start", Some(error.code())),
            }
            self.runtime.update_indicator();
        }
        Ok(())
    }
}

impl ITfTextInputProcessor_Impl for Service_Impl {
    fn Activate(&self, manager: Ref<ITfThreadMgr>, client: u32) -> Result<()> {
        boundary("Activate", || self.activate(manager.ok()?, client, 0))
    }

    fn Deactivate(&self) -> Result<()> {
        boundary("Deactivate", || {
            self.runtime.deactivate();
            Ok(())
        })
    }
}

impl ITfTextInputProcessorEx_Impl for Service_Impl {
    fn ActivateEx(&self, manager: Ref<ITfThreadMgr>, client: u32, flags: u32) -> Result<()> {
        boundary("ActivateEx", || self.activate(manager.ok()?, client, flags))
    }
}

fn keyboard_state() -> Result<[u8; 256]> {
    let mut keyboard = [0; 256];
    unsafe {
        GetKeyboardState(&mut keyboard)?;
    }
    Ok(keyboard)
}

fn is_shift_key(key: VIRTUAL_KEY) -> bool {
    matches!(key, VK_SHIFT | VK_LSHIFT | VK_RSHIFT)
}

fn shift_scan_code(flags: LPARAM) -> u32 {
    let scan = ((flags.0 >> 16) & 0xff) as u32;
    if flags.0 & (1 << 24) != 0 {
        0xe000 | scan
    } else {
        scan
    }
}

fn shift_side(key: VIRTUAL_KEY, scan: u32, keyboard: &[u8; 256]) -> Option<ShiftSide> {
    match key {
        VK_LSHIFT => Some(ShiftSide::Left),
        VK_RSHIFT => Some(ShiftSide::Right),
        VK_SHIFT => match scan {
            0x2a => Some(ShiftSide::Left),
            0x36 => Some(ShiftSide::Right),
            _ => match unsafe { MapVirtualKeyW(scan, MAPVK_VSC_TO_VK_EX) } {
                key if key == u32::from(VK_LSHIFT.0) => Some(ShiftSide::Left),
                key if key == u32::from(VK_RSHIFT.0) => Some(ShiftSide::Right),
                _ => match (
                    keyboard[usize::from(VK_LSHIFT.0)] & 0x80 != 0,
                    keyboard[usize::from(VK_RSHIFT.0)] & 0x80 != 0,
                ) {
                    (true, false) => Some(ShiftSide::Left),
                    (false, true) => Some(ShiftSide::Right),
                    _ => None,
                },
            },
        },
        _ => None,
    }
}

fn first_shift_diagnostic(
    seen: &AtomicU8,
    reason: ShiftRejection,
    scan: u32,
) -> Option<(&'static str, Option<HRESULT>)> {
    let (index, operation, code) = match reason {
        ShiftRejection::OtherHeld(key) => (0, "shift-tap-other-held", Some(i32::from(key))),
        ShiftRejection::OtherKeyDown => (1, "shift-tap-other-key-down", None),
        ShiftRejection::DifferentShift => (2, "shift-tap-different-shift", None),
        ShiftRejection::UnknownSide => (3, "shift-tap-unknown-side", Some(scan as i32)),
        ShiftRejection::DisabledSide => (4, "shift-tap-disabled-side", None),
        ShiftRejection::Timeout => (5, "shift-tap-timeout", None),
        ShiftRejection::Mouse => (6, "shift-tap-mouse", None),
        ShiftRejection::MissingDown => (7, "shift-tap-missing-down", None),
    };
    let bit = 1 << index;
    (seen.fetch_or(bit, Ordering::Relaxed) & bit == 0).then_some((operation, code.map(HRESULT)))
}

fn log_shift_rejection(reason: ShiftRejection, scan: u32) {
    static SEEN: AtomicU8 = AtomicU8::new(0);
    if let Some((operation, code)) = first_shift_diagnostic(&SEEN, reason, scan) {
        log_error(operation, code);
    }
}

impl Service_Impl {
    fn key_down(
        &self,
        context: &ITfContext,
        key: WPARAM,
        flags: LPARAM,
        test: bool,
    ) -> Result<bool> {
        let runtime = &self.runtime;
        let Some(connection) = runtime.connection.borrow().clone() else {
            return Ok(false);
        };
        let virtual_key = VIRTUAL_KEY(key.0 as u16);
        let is_shift = is_shift_key(virtual_key);
        let keys = if test || is_shift {
            runtime.refresh_key_settings(&connection)
        } else {
            connection.resources.key_settings()
        };
        let stroke = Stroke {
            physical_key: key.0 as u32 | ((flags.0 as u32) & 0x01ff_0000),
            time: mouse::now(),
            repeat: (flags.0 >> 30) & 1 != 0,
        };
        if runtime
            .last_punctuation
            .borrow()
            .as_ref()
            .is_some_and(|last| {
                !connection.can_cycle_punctuation(stroke) || !last.continues(context, stroke, keys)
            })
        {
            runtime.last_punctuation.take();
        }
        if is_shift {
            if connection.mouse.is_some() {
                let scan = shift_scan_code(flags);
                let keyboard = keyboard_state()?;
                let side = shift_side(virtual_key, scan, &keyboard);
                if let Err(reason) = runtime.shift.borrow_mut().down(
                    side,
                    stroke.repeat,
                    other_key_held(&keyboard, side),
                    stroke.time,
                    keys.shift_toggle,
                ) {
                    log_shift_rejection(reason, scan);
                }
            }
            return Ok(false);
        }
        if let Err(reason) = runtime.shift.borrow_mut().other_key_down() {
            log_shift_rejection(reason, 0);
        }
        if runtime.state.borrow().english_mode() {
            return Ok(false);
        }
        let keyboard = keyboard_state()?;
        let caps_lock = keyboard[VK_CAPITAL.0 as usize] & 1 != 0;
        let translated = translate_with_keyboard(key, flags, keyboard);
        let letter = (usize::from(b'A')..=usize::from(b'Z')).contains(&key.0)
            || matches!(translated, Some(Key::Character(c)) if c.is_ascii_alphabetic());
        if caps_passes_through(caps_lock, letter) {
            if runtime.current(context).is_some() {
                runtime.retire();
            }
            runtime.interrupt_input();
            return Ok(false);
        }
        let handled = match translated {
            Some(Key::Select(0) | Key::TogglePunctuation { .. })
                if runtime.state.borrow().is_predicting() =>
            {
                false
            }
            Some(Key::Tab) if !keys.languages().has_multiple() => false,
            Some(key) if test => runtime.test_key(context, key, stroke)?,
            Some(key) => runtime.on_key(context, key, Some(stroke))?,
            None => false,
        };
        if !handled {
            runtime.interrupt_input();
            runtime.last_punctuation.take();
        }
        Ok(handled)
    }

    fn key_up(&self, context: &ITfContext, key: WPARAM, flags: LPARAM, test: bool) -> Result<bool> {
        let runtime = &self.runtime;
        let virtual_key = VIRTUAL_KEY(key.0 as u16);
        if !is_shift_key(virtual_key) {
            return Ok(false);
        }
        let Some(connection) = runtime
            .connection
            .borrow()
            .clone()
            .filter(|c| c.mouse.is_some())
        else {
            return Ok(false);
        };
        let keys = runtime.refresh_key_settings(&connection);
        let scan = shift_scan_code(flags);
        let keyboard = keyboard_state()?;
        let side = shift_side(virtual_key, scan, &keyboard);
        let ready = match runtime.shift.borrow_mut().up(
            side,
            other_key_held(&keyboard, side),
            mouse::now(),
            keys.shift_toggle,
            test,
        ) {
            Ok(ready) => ready,
            Err(reason) => {
                log_shift_rejection(reason, scan);
                false
            }
        };
        if ready && !test {
            runtime.toggle_english(Some(context))?;
        }
        // The host still receives Shift-up, matching the Shift-down we passed through.
        Ok(ready && test)
    }
}

fn translate_with_keyboard(wparam: WPARAM, lparam: LPARAM, mut keyboard: [u8; 256]) -> Option<Key> {
    let down = |key: VIRTUAL_KEY| keyboard[key.0 as usize] & 0x80 != 0;
    if [VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN]
        .into_iter()
        .any(down)
        || (lparam.0 >> 29) & 1 != 0
    {
        return None;
    }
    let virtual_key = u16::from(u8::try_from(wparam.0).ok()?);
    let control = down(VK_CONTROL) || down(VK_LCONTROL) || down(VK_RCONTROL);
    let shift = down(VK_SHIFT);
    if control {
        if shift && (u16::from(b'1')..=u16::from(b'9')).contains(&virtual_key) {
            return Some(Key::DeleteLearning {
                digit: char::from(virtual_key as u8),
                repeat: (lparam.0 >> 30) & 1 != 0,
            });
        }
        for key in [VK_CONTROL, VK_LCONTROL, VK_RCONTROL] {
            keyboard[key.0 as usize] = 0;
        }
        return (translated_character(virtual_key, lparam, &keyboard) == Some('.')).then_some(
            Key::TogglePunctuation {
                repeat: (lparam.0 >> 30) & 1 != 0,
            },
        );
    }
    let key = match VIRTUAL_KEY(virtual_key) {
        VK_BACK => Key::Backspace,
        VK_ESCAPE => Key::Escape,
        VK_RETURN => Key::Enter,
        VK_SPACE => Key::Select(0),
        VK_LEFT if !shift => Key::Left,
        VK_RIGHT if !shift => Key::Right,
        VK_PRIOR if !shift => Key::PreviousPage,
        VK_NEXT if !shift => Key::NextPage,
        VK_UP | VK_DOWN if !shift => Key::VerticalArrow,
        VK_TAB if !shift => Key::Tab,
        VK_TAB | VK_LEFT | VK_PRIOR | VK_RIGHT | VK_NEXT | VK_UP | VK_DOWN => return None,
        _ => translated_character(virtual_key, lparam, &keyboard).and_then(key_from_character)?,
    };
    Some(key)
}

fn translated_character(virtual_key: u16, lparam: LPARAM, keyboard: &[u8; 256]) -> Option<char> {
    let mut text = [0; 8];
    // Flag 4 keeps test-key calls from changing the keyboard's dead-key state.
    let count = unsafe {
        ToUnicodeEx(
            u32::from(virtual_key),
            ((lparam.0 >> 16) & 0xff) as u32,
            keyboard,
            &mut text,
            4,
            Some(GetKeyboardLayout(0)),
        )
    };
    (count == 1)
        .then(|| char::from_u32(u32::from(text[0])))
        .flatten()
}

fn key_from_character(character: char) -> Option<Key> {
    (character.is_ascii_alphanumeric() || character.is_ascii_punctuation())
        .then_some(Key::Character(character))
}

impl ITfKeyEventSink_Impl for Service_Impl {
    fn OnSetFocus(&self, foreground: BOOL) -> Result<()> {
        boundary("OnKeyFocus", || {
            if !foreground.as_bool() {
                self.runtime.interrupt_gestures();
                self.runtime.mode_hint.take();
                self.runtime.retire();
            }
            Ok(())
        })
    }

    fn OnTestKeyDown(&self, context: Ref<ITfContext>, key: WPARAM, flags: LPARAM) -> Result<BOOL> {
        Ok(BOOL::from(
            boundary("OnTestKeyDown", || {
                let Some(context) = context.as_ref() else {
                    return Ok(false);
                };
                self.key_down(context, key, flags, true)
            })
            .unwrap_or(false),
        ))
    }

    fn OnKeyDown(&self, context: Ref<ITfContext>, key: WPARAM, flags: LPARAM) -> Result<BOOL> {
        Ok(BOOL::from(
            boundary("OnKeyDown", || {
                let Some(context) = context.as_ref() else {
                    return Ok(false);
                };
                self.key_down(context, key, flags, false)
            })
            .unwrap_or(false),
        ))
    }

    fn OnTestKeyUp(&self, context: Ref<ITfContext>, key: WPARAM, flags: LPARAM) -> Result<BOOL> {
        Ok(BOOL::from(
            boundary("OnTestKeyUp", || {
                let Some(context) = context.as_ref() else {
                    return Ok(false);
                };
                self.key_up(context, key, flags, true)
            })
            .unwrap_or(false),
        ))
    }

    fn OnKeyUp(&self, context: Ref<ITfContext>, key: WPARAM, flags: LPARAM) -> Result<BOOL> {
        Ok(BOOL::from(
            boundary("OnKeyUp", || {
                let Some(context) = context.as_ref() else {
                    return Ok(false);
                };
                self.key_up(context, key, flags, false)
            })
            .unwrap_or(false),
        ))
    }

    fn OnPreservedKey(&self, _: Ref<ITfContext>, _: *const GUID) -> Result<BOOL> {
        boundary("OnPreservedKey", || Ok(BOOL(0)))
    }
}

impl ITfCompositionSink_Impl for Service_Impl {
    fn OnCompositionTerminated(&self, cookie: u32, composition: Ref<ITfComposition>) -> Result<()> {
        boundary("OnServiceCompositionTerminated", || {
            self.runtime.terminated(cookie, composition.ok()?);
            Ok(())
        })
    }
}

impl ITfThreadMgrEventSink_Impl for Service_Impl {
    fn OnInitDocumentMgr(&self, _: Ref<ITfDocumentMgr>) -> Result<()> {
        boundary("OnInitDocumentMgr", || Ok(()))
    }

    fn OnUninitDocumentMgr(&self, document: Ref<ITfDocumentMgr>) -> Result<()> {
        boundary("OnUninitDocumentMgr", || {
            let active = self
                .runtime
                .active
                .borrow()
                .as_ref()
                .map(|active| active.context.clone());
            if let Some(active) = active
                && unsafe { active.GetDocumentMgr() }.ok().as_ref() == document.as_ref()
            {
                self.runtime.retire();
            }
            let prediction = self
                .runtime
                .prediction
                .borrow()
                .as_ref()
                .map(|active| active.context.clone());
            if let Some(context) = prediction
                && unsafe { context.GetDocumentMgr() }.ok().as_ref() == document.as_ref()
            {
                self.runtime.interrupt_input();
            }
            Ok(())
        })
    }

    fn OnSetFocus(&self, focused: Ref<ITfDocumentMgr>, _: Ref<ITfDocumentMgr>) -> Result<()> {
        boundary("OnDocumentFocus", || {
            self.runtime.interrupt_gestures();
            self.runtime.interrupt_input();
            self.runtime.mode_hint.take();
            let current = focused
                .as_ref()
                .and_then(|focused| unsafe { focused.GetTop() }.ok());
            if self
                .runtime
                .active
                .borrow()
                .as_ref()
                .is_some_and(|active| Some(&active.context) != current.as_ref())
            {
                self.runtime.retire();
            }
            Ok(())
        })
    }

    fn OnPushContext(&self, _: Ref<ITfContext>) -> Result<()> {
        boundary("OnPushContext", || {
            self.runtime.interrupt_gestures();
            self.runtime.interrupt_input();
            self.runtime.mode_hint.take();
            let active = self
                .runtime
                .active
                .borrow()
                .as_ref()
                .map(|active| active.context.clone());
            let connection = self.runtime.connection.borrow().clone();
            if let (Some(active), Some(connection)) = (active, connection) {
                let current = unsafe {
                    connection
                        .manager
                        .GetFocus()
                        .and_then(|focused| focused.GetTop())
                }
                .ok();
                if current.as_ref() != Some(&active) {
                    self.runtime.retire();
                }
            }
            Ok(())
        })
    }

    fn OnPopContext(&self, context: Ref<ITfContext>) -> Result<()> {
        boundary("OnPopContext", || {
            self.runtime.interrupt_gestures();
            self.runtime.interrupt_input();
            self.runtime.mode_hint.take();
            if let Some(context) = context.as_ref()
                && self.runtime.current(context).is_some()
            {
                self.runtime.retire();
            }
            Ok(())
        })
    }
}

impl ITfDisplayAttributeProvider_Impl for Service_Impl {
    fn EnumDisplayAttributeInfo(&self) -> Result<IEnumTfDisplayAttributeInfo> {
        boundary("EnumDisplayAttributeInfo", || {
            Ok(attributes::enumerate(false))
        })
    }

    fn GetDisplayAttributeInfo(&self, guid: *const GUID) -> Result<ITfDisplayAttributeInfo> {
        boundary("GetDisplayAttributeInfo", || {
            attributes::attribute_info(guid)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_composition_hint_only_shows_in_normal_input_and_only_once() {
        use crate::settings::tests::Scratch;
        use windows::Win32::Foundation::{HWND, RECT};

        let scratch = Scratch::new();
        let path = scratch.store().ensure_file().unwrap().to_owned();
        let runtime = Rc::new(Runtime::default());
        let resources = Resources::load_from(
            runtime.memory.clone(),
            None,
            Some(path.parent().unwrap().to_owned()),
        );
        let anchor = RECT {
            left: 48,
            top: 48,
            right: 48,
            bottom: 68,
        };
        let popup = Rc::new(Popup::new(HWND::default(), anchor, |_, _| Ok(()), || Ok(())).unwrap());
        let mut state = State::default();
        let (mut engine, _) = resources.engine(&None);
        assert!(matches!(
            state.apply(Key::Character('a'), &mut engine, ""),
            Change::Preedit
        ));
        popup
            .show(anchor, Content::from(&state), 0, resources.appearance().0)
            .unwrap();
        runtime.popup.replace(Some(popup));

        for privacy in [Privacy::Protected, Privacy::Unknown] {
            runtime.show_guide_hint(&resources, privacy).unwrap();
            assert!(runtime.mode_hint.borrow().is_none());
        }
        resources.save_setting(Edit::ToggleIncognito).unwrap();
        runtime
            .show_guide_hint(&resources, Privacy::Normal)
            .unwrap();
        assert!(runtime.mode_hint.borrow().is_none());
        resources.save_setting(Edit::ToggleIncognito).unwrap();

        runtime
            .show_guide_hint(&resources, Privacy::Normal)
            .unwrap();
        assert!(runtime.mode_hint.take().unwrap().is_visible());
        runtime
            .show_guide_hint(&resources, Privacy::Normal)
            .unwrap();
        assert!(runtime.mode_hint.borrow().is_none());
        let mut reopened = scratch.store();
        reopened.refresh().unwrap();
        assert!(!reopened.guide_hint_pending(true));
    }

    #[test]
    fn memory_timer_recovers_an_idle_runtime_without_a_keystroke() {
        use crate::settings::tests::Scratch;
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
        };

        let scratch = Scratch::new();
        let path = scratch
            .store()
            .ensure_file()
            .unwrap()
            .with_file_name("memory.log");
        std::fs::write(&path, b"damaged").unwrap();
        let runtime = Rc::new(Runtime::default());
        assert!(runtime.memory.set_file(Some(&path)).is_err());
        assert!(runtime.memory_error().is_some());
        let _timer = MemoryTimer::new(Rc::downgrade(&runtime)).unwrap();
        std::fs::remove_file(&path).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        let mut message = MSG::default();
        while runtime.memory_error().is_some() && std::time::Instant::now() < deadline {
            unsafe {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(runtime.memory_error().is_none());
        assert!(runtime.memory.status().file_attached);
    }

    #[test]
    fn maps_typed_characters_and_all_nine_candidate_keys() {
        for char in ('0'..='9').chain(['a', 'Z', '\'', ';', '[', '-', '!', ']']) {
            assert_eq!(key_from_character(char), Some(Key::Character(char)));
        }
        for char in [' ', '啊'] {
            assert_eq!(key_from_character(char), None);
        }
    }

    #[test]
    fn maps_unmodified_navigation_keys_for_composition() {
        for (virtual_key, key) in [
            (VK_LEFT, Key::Left),
            (VK_PRIOR, Key::PreviousPage),
            (VK_RIGHT, Key::Right),
            (VK_NEXT, Key::NextPage),
            (VK_UP, Key::VerticalArrow),
            (VK_DOWN, Key::VerticalArrow),
        ] {
            let wparam = WPARAM(usize::from(virtual_key.0));
            let mut keyboard = [0; 256];
            assert_eq!(
                translate_with_keyboard(wparam, LPARAM(0), keyboard),
                Some(key)
            );
            keyboard[VK_SHIFT.0 as usize] = 0x80;
            assert_eq!(translate_with_keyboard(wparam, LPARAM(0), keyboard), None);
        }
    }

    #[test]
    fn guide_paging_keys_turn_the_real_candidate_page() {
        let pack = fusion_cli::DictionaryPack::fixtures().unwrap();
        let config: Config =
            serde_json::from_value(serde_json::json!({"scheme": "xiaohe"})).unwrap();
        let mut engine = fusion_core::Engine::new(config.engine_settings());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        for c in "jpgz".chars() {
            assert!(matches!(
                state.apply(Key::Character(c), &mut engine, ""),
                Change::Preedit
            ));
        }
        assert!(state.page().has_next);
        let keyboard_layout = unsafe { GetKeyboardLayout(0) };
        let symbol = |c| {
            let code = unsafe { VkKeyScanExW(c as u16, keyboard_layout) };
            assert_ne!(code, -1);
            let mut keyboard = [0; 256];
            if code & 0x100 != 0 {
                keyboard[VK_SHIFT.0 as usize] = 0x80;
            }
            (WPARAM(usize::from(code as u8)), keyboard)
        };
        let nav = |vk: VIRTUAL_KEY| (WPARAM(usize::from(vk.0)), [0; 256]);
        for (next, previous) in [
            (nav(VK_RIGHT), nav(VK_LEFT)),
            (nav(VK_NEXT), nav(VK_PRIOR)),
            (symbol('>'), symbol('<')),
            (symbol('='), symbol('-')),
        ] {
            for ((vk, keyboard), index) in [(next, 1), (previous, 0)] {
                let key = translate_with_keyboard(vk, LPARAM(0), keyboard).unwrap();
                assert!(matches!(
                    state.apply(key, &mut engine, ""),
                    Change::Candidates
                ));
                assert_eq!(state.page().index, index);
                assert_eq!(state.preedit, "jpgz");
            }
        }
    }

    #[test]
    fn shift_sides_caps_and_shift_chords_use_windows_key_translation() {
        let mut keyboard = [0; 256];
        assert_eq!(
            shift_side(VK_SHIFT, shift_scan_code(LPARAM(0x2a << 16)), &keyboard),
            Some(ShiftSide::Left)
        );
        assert_eq!(
            shift_side(VK_SHIFT, shift_scan_code(LPARAM(0x36 << 16)), &keyboard),
            Some(ShiftSide::Right)
        );
        keyboard[VK_SHIFT.0 as usize] = 0x80;
        keyboard[VK_LSHIFT.0 as usize] = 0x80;
        assert_eq!(
            translate_with_keyboard(WPARAM(VK_A.0.into()), LPARAM(0), keyboard),
            Some(Key::Character('A'))
        );
        assert_eq!(
            translate_with_keyboard(WPARAM(VK_U.0.into()), LPARAM(0), keyboard),
            Some(Key::Character('U'))
        );
        assert_eq!(
            translate_with_keyboard(WPARAM(VK_V.0.into()), LPARAM(0), keyboard),
            Some(Key::Character('V'))
        );
        assert_eq!(
            translate_with_keyboard(WPARAM(VK_TAB.0.into()), LPARAM(0), keyboard),
            None
        );
        keyboard[VK_SHIFT.0 as usize] = 0;
        keyboard[VK_LSHIFT.0 as usize] = 0;
        keyboard[VK_CAPITAL.0 as usize] = 1;
        assert_eq!(
            translate_with_keyboard(WPARAM(VK_A.0.into()), LPARAM(0), keyboard),
            Some(Key::Character('A'))
        );
    }

    #[test]
    fn generic_shift_falls_back_to_the_only_held_side() {
        let mut keyboard = [0; 256];
        assert_eq!(shift_side(VK_SHIFT, 0, &keyboard), None);
        keyboard[usize::from(VK_RSHIFT.0)] = 0x80;
        assert_eq!(shift_side(VK_SHIFT, 0, &keyboard), Some(ShiftSide::Right));
        assert_eq!(shift_side(VK_SHIFT, 0x2a, &keyboard), Some(ShiftSide::Left));
        assert_eq!(shift_side(VK_LSHIFT, 0, &keyboard), Some(ShiftSide::Left));
        keyboard[usize::from(VK_LSHIFT.0)] = 0x80;
        assert_eq!(shift_side(VK_SHIFT, 0, &keyboard), None);
        keyboard[usize::from(VK_RSHIFT.0)] = 0;
        assert_eq!(shift_side(VK_SHIFT, 0, &keyboard), Some(ShiftSide::Left));
    }

    #[test]
    fn shift_diagnostics_are_deduplicated_by_reason() {
        let seen = AtomicU8::new(0);
        for (reason, expected) in [
            (
                ShiftRejection::OtherHeld(0xa2),
                ("shift-tap-other-held", Some(HRESULT(0xa2))),
            ),
            (
                ShiftRejection::OtherKeyDown,
                ("shift-tap-other-key-down", None),
            ),
            (
                ShiftRejection::DifferentShift,
                ("shift-tap-different-shift", None),
            ),
            (
                ShiftRejection::UnknownSide,
                ("shift-tap-unknown-side", Some(HRESULT(0x7f))),
            ),
            (
                ShiftRejection::DisabledSide,
                ("shift-tap-disabled-side", None),
            ),
            (ShiftRejection::Timeout, ("shift-tap-timeout", None)),
            (ShiftRejection::Mouse, ("shift-tap-mouse", None)),
            (
                ShiftRejection::MissingDown,
                ("shift-tap-missing-down", None),
            ),
        ] {
            assert_eq!(first_shift_diagnostic(&seen, reason, 0x7f), Some(expected));
            assert_eq!(first_shift_diagnostic(&seen, reason, 0), None);
        }
        assert_eq!(
            first_shift_diagnostic(&seen, ShiftRejection::OtherHeld(0x5b), 0),
            None
        );
    }

    #[test]
    fn control_period_toggles_and_other_modifier_combinations_pass_through() {
        let layout = unsafe { GetKeyboardLayout(0) };
        let period = unsafe { VkKeyScanExW(u16::from(b'.'), layout) };
        assert_ne!(period, -1);
        let virtual_key = WPARAM(usize::from(period as u8));
        let mut keys = [0; 256];
        if period & 0x0100 != 0 {
            keys[VK_SHIFT.0 as usize] = 0x80;
        }
        keys[VK_CONTROL.0 as usize] = 0x80;
        assert_eq!(
            translate_with_keyboard(virtual_key, LPARAM(0), keys),
            Some(Key::TogglePunctuation { repeat: false })
        );
        assert_eq!(
            translate_with_keyboard(virtual_key, LPARAM(1 << 30), keys),
            Some(Key::TogglePunctuation { repeat: true })
        );
        assert_eq!(translate_with_keyboard(WPARAM(65), LPARAM(0), keys), None);
        for modifier in [VK_MENU, VK_LWIN, VK_RWIN] {
            let mut chord = keys;
            chord[modifier.0 as usize] = 0x80;
            assert_eq!(translate_with_keyboard(virtual_key, LPARAM(0), chord), None);
        }

        let scratch = crate::settings::tests::Scratch::new();
        let mut store = scratch.store();
        let state = State::default();
        let pressed = translate_with_keyboard(virtual_key, LPARAM(0), keys).unwrap();
        let repeated = translate_with_keyboard(virtual_key, LPARAM(1 << 30), keys).unwrap();
        assert_eq!(state.punctuation_shortcut(repeated), None);
        for expected in [",", "，", ","] {
            let mut state = state.clone();
            let mut engine = fusion_core::Engine::new(store.current().0.engine_settings());
            if expected == "," {
                assert!(!state.needs_idle_punctuation_edit(
                    &engine,
                    ',',
                    Some("hello"),
                    PunctuationRepeat::Disabled
                ));
            } else {
                assert!(
                    matches!(state.apply(Key::Character(','), &mut engine, "hello"),
                    Change::Commit { ref text, .. } if text == expected)
                );
            }
            store
                .save(state.punctuation_shortcut(pressed).unwrap())
                .unwrap();
        }
    }

    #[test]
    fn control_shift_digits_use_the_physical_number_and_ignore_alt() {
        let mut keys = [0; 256];
        keys[VK_SHIFT.0 as usize] = 0x80;
        keys[VK_CONTROL.0 as usize] = 0x80;
        for digit in b'1'..=b'9' {
            assert_eq!(
                translate_with_keyboard(WPARAM(usize::from(digit)), LPARAM(0), keys),
                Some(Key::DeleteLearning {
                    digit: char::from(digit),
                    repeat: false
                }),
            );
        }
        assert_eq!(
            translate_with_keyboard(WPARAM(usize::from(b'2')), LPARAM(1 << 30), keys),
            Some(Key::DeleteLearning {
                digit: '2',
                repeat: true
            }),
        );
        keys[VK_MENU.0 as usize] = 0x80;
        assert_eq!(
            translate_with_keyboard(WPARAM(usize::from(b'2')), LPARAM(0), keys),
            None
        );
    }
}
