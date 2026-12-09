mod geometry;
mod paint;
mod shapes;
pub(super) mod theme;

#[cfg(test)]
pub(super) mod screenshots;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use windows::Win32::Foundation::{E_FAIL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::{Dwm::*, Gdi::*};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_CANCEL, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

use super::{ModuleRef, boundary, module_handle, note_error, roaming_home};
use crate::settings::{CandidateSize, SettingsStore};
use geometry::Placement;
pub(super) use paint::Content;
use paint::{Fonts, Layout, LayoutHistory};
use shapes::GdiPlus;
use theme::Palette;

static NEXT_CLASS: AtomicUsize = AtomicUsize::new(0);
const STYLE: WINDOW_STYLE = WS_POPUP;
const REFLOW_FOR_DPI: u32 = WM_APP + 1;
const MODE_HINT_TIMER: usize = 1;
const MODE_HINT_MS: u32 = 800;
const EXTENDED_STYLE: WINDOW_EX_STYLE =
    WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0);

struct DpiContext(DPI_AWARENESS_CONTEXT);

impl DpiContext {
    fn enter() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for DpiContext {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

struct WindowClass {
    name: HSTRING,
    instance: HINSTANCE,
}

impl Drop for WindowClass {
    fn drop(&mut self) {
        note_error("popup-unregister-class", unsafe {
            UnregisterClassW(&self.name, Some(self.instance))
        });
    }
}

pub fn screen_anchor(view: HWND, rect: RECT) -> (HWND, RECT) {
    if view.0.is_null() {
        return (view, rect);
    }
    let mut start = POINT {
        x: rect.left,
        y: rect.top,
    };
    let mut end = POINT {
        x: rect.right,
        y: rect.bottom,
    };
    let scaled = unsafe {
        LogicalToPhysicalPointForPerMonitorDPI(Some(view), &mut start).as_bool()
            && LogicalToPhysicalPointForPerMonitorDPI(Some(view), &mut end).as_bool()
    };
    let owner = unsafe { GetAncestor(view, GA_ROOT) };
    if scaled {
        (
            owner,
            RECT {
                left: start.x,
                top: start.y,
                right: end.x,
                bottom: end.y,
            },
        )
    } else {
        (owner, rect)
    }
}

pub struct Popup {
    window: HWND,
    owner: HWND,
    data: Rc<WindowData>,
    placed: Cell<Option<Placement>>,
    region_size: Cell<Option<(i32, i32)>>,
    settings: RefCell<Option<SettingsStore>>,
    #[cfg(test)]
    calls: Cell<WindowCalls>,
    _class: WindowClass,
}

struct WindowData {
    layout: RefCell<Option<Layout>>,
    buffer: RefCell<Option<BackBuffer>>,
    gdiplus: GdiPlus,
    dwm_frame: Cell<bool>,
    #[cfg(test)]
    paints: Cell<u32>,
    palette: Cell<Palette>,
    refresh_fonts: Cell<bool>,
    tracking_mouse: Cell<bool>,
    hovered: Cell<Option<usize>>,
    pressed: Cell<Option<usize>>,
    mode_hint: Cell<bool>,
    visible: Cell<bool>,
    select: Box<dyn Fn(usize, u64) -> Result<()>>,
    reflow: Box<dyn Fn() -> Result<()>>,
    _module: ModuleRef,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg(test)]
struct WindowCalls {
    position: u32,
    region: u32,
    show: u32,
    invalidate: u32,
}

impl Popup {
    pub fn new(
        owner: HWND,
        anchor: RECT,
        select: impl Fn(usize, u64) -> Result<()> + 'static,
        reflow: impl Fn() -> Result<()> + 'static,
    ) -> Result<Self> {
        let settings = roaming_home().map(|home| SettingsStore::new(home.join("settings.json")));
        Self::new_with_settings(owner, anchor, select, reflow, settings)
    }

    fn new_with_settings(
        owner: HWND,
        anchor: RECT,
        select: impl Fn(usize, u64) -> Result<()> + 'static,
        reflow: impl Fn() -> Result<()> + 'static,
        settings: Option<SettingsStore>,
    ) -> Result<Self> {
        let _dpi = DpiContext::enter();
        let instance = HINSTANCE(module_handle()?.0);
        let name = HSTRING::from(format!(
            "FusionImeCandidates{}",
            NEXT_CLASS.fetch_add(1, Relaxed)
        ));
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: windows::core::PCWSTR(name.as_ptr()),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let window_class = WindowClass { name, instance };
        let data = Rc::new(WindowData {
            layout: RefCell::new(None),
            buffer: RefCell::new(None),
            gdiplus: GdiPlus::new()?,
            dwm_frame: Cell::new(false),
            #[cfg(test)]
            paints: Cell::new(0),
            palette: Cell::new(Palette::system()),
            refresh_fonts: Cell::new(false),
            tracking_mouse: Cell::new(false),
            hovered: Cell::new(None),
            pressed: Cell::new(None),
            mode_hint: Cell::new(false),
            visible: Cell::new(false),
            select: Box::new(select),
            reflow: Box::new(reflow),
            _module: ModuleRef::new(),
        });
        let window = unsafe {
            CreateWindowExW(
                EXTENDED_STYLE,
                &window_class.name,
                &HSTRING::from("融合输入法候选"),
                STYLE,
                anchor.left,
                anchor.top,
                1,
                1,
                (!owner.0.is_null()).then_some(owner),
                None,
                Some(instance),
                Some(Rc::as_ptr(&data).cast()),
            )?
        };
        data.dwm_frame.set(unsafe {
            DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&DWMWCP_ROUND as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
                size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            )
            .is_ok()
        });
        Ok(Self {
            window,
            owner,
            data,
            placed: Cell::new(None),
            region_size: Cell::new(None),
            settings: RefCell::new(settings),
            #[cfg(test)]
            calls: Cell::new(WindowCalls::default()),
            _class: window_class,
        })
    }

    pub fn owner(&self) -> HWND {
        self.owner
    }

    pub fn last_anchor(&self) -> Option<RECT> {
        self.placed.get().map(|placement| placement.anchor)
    }

    pub fn guide_hint_anchor(&self) -> Option<RECT> {
        self.placed
            .get()
            .filter(|_| self.is_visible())
            .map(|place| RECT {
                top: place.anchor.top.min(place.rect.top),
                bottom: place.anchor.bottom.max(place.rect.bottom),
                ..place.anchor
            })
    }

    pub fn is_visible(&self) -> bool {
        self.data.visible.get()
    }

    pub fn hide(&self) {
        self.data.pressed.set(None);
        self.data.hovered.set(None);
        if self.data.tracking_mouse.replace(false) {
            track_mouse(self.window, true);
        }
        self.set_visible(false);
    }

    fn set_visible(&self, visible: bool) {
        if self.data.visible.replace(visible) != visible {
            #[cfg(test)]
            self.record_call(|calls| calls.show += 1);
            unsafe {
                let _ = ShowWindow(
                    self.window,
                    if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
                );
            }
        }
    }

    #[cfg(test)]
    fn record_call(&self, record: impl FnOnce(&mut WindowCalls)) {
        let mut calls = self.calls.get();
        record(&mut calls);
        self.calls.set(calls);
    }

    pub fn show(
        &self,
        anchor: RECT,
        mut content: Content<'_>,
        generation: u64,
        size: CandidateSize,
    ) -> Result<()> {
        let predicting = content.is_predicting();
        if self.show_layout(
            anchor,
            generation,
            size,
            predicting,
            |dc, fonts, width, previous| {
                // An existing note engine already reserves the row for shape codes.
                if !predicting
                    && content.note_engine.is_none()
                    && let Some(settings) = self.settings.borrow_mut().as_mut()
                {
                    let _ = settings.refresh();
                    content.japanese = settings.current().0.keys.japanese;
                }
                Layout::new(dc, fonts, width, previous, content, generation)
            },
        )? {
            self.set_visible(true);
        }
        Ok(())
    }

    pub fn show_hint(&self, anchor: RECT, label: &str, size: CandidateSize) -> Result<()> {
        if self.prepare_hint(anchor, label, size, MODE_HINT_MS)? {
            self.show_prepared_hint();
        }
        Ok(())
    }

    pub fn prepare_hint(
        &self,
        anchor: RECT,
        label: &str,
        size: CandidateSize,
        millis: u32,
    ) -> Result<bool> {
        if !self.show_layout(anchor, 0, size, false, |dc, fonts, width, _| {
            Layout::hint(dc, fonts, label, width)
        })? {
            return Ok(false);
        }
        self.data.mode_hint.set(true);
        if unsafe { SetTimer(Some(self.window), MODE_HINT_TIMER, millis, None) } == 0 {
            return Err(windows::core::Error::from_thread());
        }
        Ok(true)
    }

    pub fn show_prepared_hint(&self) {
        self.set_visible(true);
    }

    fn show_layout(
        &self,
        anchor: RECT,
        generation: u64,
        size: CandidateSize,
        predicting: bool,
        layout: impl FnOnce(HDC, Rc<Fonts>, i32, LayoutHistory) -> Layout,
    ) -> Result<bool> {
        let _dpi = DpiContext::enter();
        let monitor = unsafe {
            MonitorFromPoint(
                POINT {
                    x: anchor.left,
                    y: anchor.top,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        };
        let mut monitor_info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !unsafe { GetMonitorInfoW(monitor, &mut monitor_info) }.as_bool() {
            return Err(E_FAIL.into());
        }
        let work = monitor_info.rcWork;
        let dpi = unsafe { GetDpiForWindow(self.window) };
        let dpi = if dpi == 0 { 96 } else { dpi };
        let previous = self.placed.get();
        let frame = if self.data.dwm_frame.get() { 2 } else { 0 };
        let max_width = Placement::max_width(previous, work) - frame;
        if max_width <= 0 {
            return Ok(false);
        }
        let reload_fonts = self.data.refresh_fonts.replace(false);
        let (cached, history, changed) = {
            let layout = self.data.layout.borrow();
            let cached = layout.as_ref().filter(|layout| {
                !reload_fonts
                    && layout.fonts.dpi == dpi
                    && layout.fonts.size == size
                    && layout.fonts.predicting == predicting
            });
            (
                cached.map(|layout| layout.fonts.clone()),
                layout
                    .as_ref()
                    .map_or_else(LayoutHistory::default, Layout::history),
                !previous.is_some_and(|last| last.in_work(work))
                    || !cached.is_some_and(|layout| layout.generation == generation),
            )
        };
        if changed {
            let dc = MeasureDc::new(self.window)?;
            let fonts =
                cached.unwrap_or_else(|| Rc::new(Fonts::for_popup(dc.0, dpi, size, predicting)));
            let layout = layout(dc.0, fonts, max_width, history);
            let Some(placement) = Placement::place(
                previous,
                anchor,
                work,
                layout.width + frame,
                layout.height + frame,
                size.pixels(dpi, 3),
                layout.width / 3,
            ) else {
                return Ok(false);
            };
            let diameter = layout.corner_diameter();
            self.data.pressed.set(None);
            self.data.hovered.set(None);
            self.apply_placement(placement, diameter)?;
            self.data.layout.replace(Some(layout));
            #[cfg(test)]
            self.record_call(|calls| calls.invalidate += 1);
            unsafe {
                let _ = InvalidateRect(Some(self.window), None, false);
            }
        }
        Ok(true)
    }

    fn apply_placement(&self, next: Placement, diameter: i32) -> Result<()> {
        let first = self.placed.get().is_none();
        let rect = next.rect;
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let previous = self.placed.get().map(|last| last.rect);
        if previous != Some(rect) {
            let mut flags = SWP_NOACTIVATE | SWP_NOZORDER;
            if first && self.data.dwm_frame.get() {
                flags |= SWP_FRAMECHANGED;
            }
            if let Some(previous) = previous {
                if (previous.left, previous.top) == (rect.left, rect.top) {
                    flags |= SWP_NOMOVE;
                }
                if (
                    previous.right - previous.left,
                    previous.bottom - previous.top,
                ) == (width, height)
                {
                    flags |= SWP_NOSIZE;
                }
            }
            #[cfg(test)]
            self.record_call(|calls| calls.position += 1);
            unsafe {
                SetWindowPos(self.window, None, rect.left, rect.top, width, height, flags)?;
            }
        }
        if !self.data.dwm_frame.get() && self.region_size.get() != Some((width, height)) {
            let region = unsafe { CreateRoundRectRgn(0, 0, width, height, diameter, diameter) };
            if !region.0.is_null() {
                #[cfg(test)]
                self.record_call(|calls| calls.region += 1);
                if unsafe { SetWindowRgn(self.window, Some(region), false) } != 0 {
                    self.region_size.set(Some((width, height)));
                } else {
                    unsafe {
                        let _ = DeleteObject(HGDIOBJ(region.0));
                    }
                }
            }
        }
        self.placed.set(Some(next));
        Ok(())
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        let _ = boundary("popup-destroy", || unsafe { DestroyWindow(self.window) });
    }
}

fn track_mouse(window: HWND, cancel: bool) -> bool {
    let mut tracking = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: if cancel {
            TME_LEAVE | TME_CANCEL
        } else {
            TME_LEAVE
        },
        hwndTrack: window,
        dwHoverTime: 0,
    };
    unsafe { TrackMouseEvent(&mut tracking) }.is_ok()
}

struct MeasureDc(HDC, HWND);

impl MeasureDc {
    fn new(window: HWND) -> Result<Self> {
        let dc = unsafe { GetDC(Some(window)) };
        if dc.0.is_null() {
            Err(E_FAIL.into())
        } else {
            Ok(Self(dc, window))
        }
    }
}

impl Drop for MeasureDc {
    fn drop(&mut self) {
        unsafe { ReleaseDC(Some(self.1), self.0) };
    }
}

struct PaintDc(HWND, PAINTSTRUCT);

impl Drop for PaintDc {
    fn drop(&mut self) {
        unsafe {
            let _ = EndPaint(self.0, &self.1);
        }
    }
}

struct BackBuffer {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    size: (i32, i32),
}

impl BackBuffer {
    fn new(target: HDC, width: i32, height: i32) -> Result<Self> {
        let dc = unsafe { CreateCompatibleDC(Some(target)) };
        if dc.0.is_null() {
            return Err(E_FAIL.into());
        }
        let mut buffer = Self {
            dc,
            bitmap: HBITMAP::default(),
            previous: HGDIOBJ::default(),
            size: (width, height),
        };
        buffer.bitmap = unsafe { CreateCompatibleBitmap(target, width, height) };
        if buffer.bitmap.0.is_null() {
            return Err(E_FAIL.into());
        }
        buffer.previous = unsafe { SelectObject(dc, HGDIOBJ(buffer.bitmap.0)) };
        if buffer.previous.0.is_null() {
            return Err(E_FAIL.into());
        }
        Ok(buffer)
    }
}

impl Drop for BackBuffer {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.0.is_null() {
                SelectObject(self.dc, self.previous);
            }
            let _ = DeleteDC(self.dc);
            if !self.bitmap.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
            }
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    boundary("candidate-window-message", || {
        if message == WM_NCCREATE {
            let create = unsafe { (lparam.0 as *const CREATESTRUCTW).as_ref() }.ok_or(E_FAIL)?;
            let pointer = create.lpCreateParams.cast::<WindowData>();
            if pointer.is_null() {
                return Ok(LRESULT(0));
            }
            unsafe {
                Rc::increment_strong_count(pointer);
                super::set_window_data(window, pointer.cast());
            }
            return Ok(LRESULT(1));
        }
        let pointer = unsafe { super::window_data::<WindowData>(window) };
        if !pointer.is_null() {
            // A click can synchronously end the composition and destroy this window.
            let data = unsafe {
                Rc::increment_strong_count(pointer);
                Rc::from_raw(pointer)
            };
            match message {
                WM_NCDESTROY => unsafe {
                    super::set_window_data(window, std::ptr::null());
                    Rc::decrement_strong_count(pointer);
                },
                WM_NCCALCSIZE if data.dwm_frame.get() => {
                    // In both forms of WM_NCCALCSIZE, the proposed window RECT is first.
                    // A one-pixel native frame gives DWM a border for rounding and shadow.
                    let rect = unsafe { (lparam.0 as *mut RECT).as_mut() }.ok_or(E_FAIL)?;
                    rect.left += 1;
                    rect.top += 1;
                    rect.right -= 1;
                    rect.bottom -= 1;
                    return Ok(LRESULT(0));
                }
                WM_MOUSEACTIVATE => return Ok(LRESULT(MA_NOACTIVATE as isize)),
                WM_NCHITTEST if data.mode_hint.get() => return Ok(LRESULT(HTTRANSPARENT as isize)),
                WM_TIMER if data.mode_hint.get() && wparam.0 == MODE_HINT_TIMER => {
                    data.visible.set(false);
                    unsafe {
                        let _ = KillTimer(Some(window), MODE_HINT_TIMER);
                        let _ = ShowWindow(window, SW_HIDE);
                    }
                    return Ok(LRESULT(0));
                }
                WM_MOUSEMOVE => {
                    if !data.tracking_mouse.get() {
                        data.tracking_mouse.set(track_mouse(window, false));
                    }
                    let hovered = data
                        .layout
                        .borrow()
                        .as_ref()
                        .and_then(|layout| layout.hit(lparam));
                    if data.hovered.replace(hovered) != hovered {
                        unsafe {
                            let _ = InvalidateRect(Some(window), None, false);
                        }
                    }
                    return Ok(LRESULT(0));
                }
                WM_MOUSELEAVE => {
                    data.tracking_mouse.set(false);
                    data.pressed.set(None);
                    if data.hovered.take().is_some() {
                        unsafe {
                            let _ = InvalidateRect(Some(window), None, false);
                        }
                    }
                    return Ok(LRESULT(0));
                }
                WM_SETTINGCHANGE
                | WM_THEMECHANGED
                | WM_SYSCOLORCHANGE
                | WM_DWMCOLORIZATIONCOLORCHANGED => {
                    let palette = Palette::system();
                    data.palette.set(palette);
                    data.refresh_fonts.set(true);
                    unsafe {
                        let _ = InvalidateRect(Some(window), None, false);
                    }
                }
                WM_DPICHANGED => {
                    // A move initiated by show() can send this message synchronously.
                    unsafe { PostMessageW(Some(window), REFLOW_FOR_DPI, WPARAM(0), LPARAM(0))? };
                    return Ok(LRESULT(0));
                }
                REFLOW_FOR_DPI => {
                    let dpi = unsafe { GetDpiForWindow(window) };
                    let outdated = data
                        .layout
                        .borrow()
                        .as_ref()
                        .is_some_and(|layout| layout.fonts.dpi != dpi);
                    if outdated {
                        (data.reflow)()?;
                    }
                    return Ok(LRESULT(0));
                }
                WM_LBUTTONDOWN => {
                    let item = data
                        .layout
                        .borrow()
                        .as_ref()
                        .and_then(|layout| layout.hit(lparam));
                    data.pressed.set(item);
                    return Ok(LRESULT(0));
                }
                WM_LBUTTONUP => {
                    let pressed = data.pressed.take();
                    let target = data.layout.borrow().as_ref().and_then(|layout| {
                        layout
                            .hit(lparam)
                            .filter(|&index| Some(index) == pressed)
                            .map(|index| (index, layout.generation))
                    });
                    if let Some((index, generation)) = target {
                        (data.select)(index, generation)?;
                    }
                    return Ok(LRESULT(0));
                }
                WM_ERASEBKGND => return Ok(LRESULT(1)),
                WM_PAINT => {
                    let mut paint = PaintDc(window, PAINTSTRUCT::default());
                    let dc = unsafe { BeginPaint(window, &mut paint.1) };
                    let layout = data.layout.borrow();
                    if let Some(layout) = layout.as_ref() {
                        let palette = data.palette.get();
                        let mut buffer = data.buffer.borrow_mut();
                        if !buffer
                            .as_ref()
                            .is_some_and(|buffer| buffer.size == (layout.width, layout.height))
                        {
                            *buffer = Some(BackBuffer::new(dc, layout.width, layout.height)?);
                        }
                        let buffer = buffer.as_ref().ok_or(E_FAIL)?;
                        layout.paint(
                            buffer.dc,
                            &data.gdiplus,
                            palette,
                            data.hovered.get(),
                            (!data.dwm_frame.get()).then_some(palette.background),
                        )?;
                        unsafe {
                            BitBlt(
                                dc,
                                0,
                                0,
                                layout.width,
                                layout.height,
                                Some(buffer.dc),
                                0,
                                0,
                                SRCCOPY,
                            )?;
                        }
                        #[cfg(test)]
                        data.paints.set(data.paints.get() + 1);
                    }
                    return Ok(LRESULT(0));
                }
                _ => {}
            }
        }
        Ok(unsafe { DefWindowProcW(window, message, wparam, lparam) })
    })
    .unwrap_or(LRESULT(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Key, State};
    use fusion_core::{Engine, InputMode, Settings};

    #[test]
    fn popup_clamps_to_work_area_and_moves_above_caret_at_bottom() {
        let work = RECT {
            left: -1200,
            top: 10,
            right: 0,
            bottom: 800,
        };
        let anchor = RECT {
            left: -10,
            top: 770,
            right: -10,
            bottom: 790,
        };
        assert_eq!(
            Placement::place(None, anchor, work, 400, 60, 4, 0)
                .unwrap()
                .rect,
            RECT {
                left: -400,
                top: 706,
                right: 0,
                bottom: 766
            }
        );
        let anchor = RECT {
            left: -1100,
            top: 100,
            right: -1100,
            bottom: 120,
        };
        assert_eq!(
            Placement::place(None, anchor, work, 400, 60, 4, 0)
                .unwrap()
                .rect,
            RECT {
                left: -1100,
                top: 124,
                right: -700,
                bottom: 184
            }
        );
        assert!(Placement::place(None, anchor, work, 400, 700, 4, 0).is_none());
    }

    #[test]
    fn typing_keeps_width_and_anchor_until_commit_then_starts_over() {
        let pack = fusion_cli::DictionaryPack::fixtures().unwrap();
        let dc = MeasureDc::new(HWND::default()).unwrap();
        let fonts = Rc::new(Fonts::new(dc.0, 96, CandidateSize::Medium));
        let work = RECT {
            right: 2200,
            bottom: 800,
            ..Default::default()
        };
        for (keys, input_mode) in [
            ("nihaoshijie", InputMode::FullPinyin),
            (
                "nihcuijp",
                InputMode::Shuangpin {
                    scheme_id: "xiaohe".into(),
                },
            ),
        ] {
            let mut engine = Engine::new(Settings {
                input_mode,
                ..Settings::default()
            });
            engine.attach_dictionaries(pack.views());
            let mut state = State::default();
            let mut previous: Option<Placement> = None;
            let mut history = LayoutHistory::default();
            let mut first_height = None;
            for (index, c) in keys.chars().enumerate() {
                state.apply(Key::Character(c), &mut engine, "");
                let layout = Layout::new(
                    dc.0,
                    fonts.clone(),
                    work.right,
                    history,
                    Content::from(&state),
                    0,
                );
                let anchor = RECT {
                    left: 80 + index as i32 * 10,
                    top: 100,
                    bottom: 120,
                    ..Default::default()
                };
                let next =
                    Placement::place(previous, anchor, work, layout.width, layout.height, 4, 0)
                        .unwrap();
                assert_eq!(next.rect.left, 80);
                assert_eq!(next.rect.top, 124);
                assert!(layout.width >= history.width);
                assert!(layout.has_note_row(), "{keys}: {}", state.preedit);
                assert_eq!(
                    layout.height,
                    *first_height.get_or_insert(layout.height),
                    "{keys}: {}",
                    state.preedit
                );
                previous = Some(next);
                history = layout.history();
            }
            assert!(matches!(
                state.apply(Key::Enter, &mut engine, ""),
                crate::state::Change::Commit { .. }
            ));
            state.apply(Key::Character('n'), &mut engine, "");
            let layout = Layout::new(
                dc.0,
                fonts.clone(),
                work.right,
                LayoutHistory::default(),
                Content::from(&state),
                0,
            );
            let anchor = RECT {
                left: 200,
                top: 200,
                bottom: 220,
                ..Default::default()
            };
            let next =
                Placement::place(None, anchor, work, layout.width, layout.height, 4, 0).unwrap();
            assert_eq!(next.rect.left, 200);
            assert_eq!(next.rect.top, 224);
            let previous = previous.unwrap().rect;
            if keys == "nihaoshijie" {
                assert!(layout.width < previous.right - previous.left);
            }
        }
    }

    #[test]
    fn popup_reads_japanese_setting_on_its_first_frame() {
        use crate::settings::tests::Scratch;

        let scratch = Scratch::new();
        let anchor = RECT {
            left: 48,
            top: 48,
            right: 48,
            bottom: 68,
        };
        for japanese in [false, true] {
            scratch.external_save(
                &format!(r#"{{"japanese":{japanese}}}"#),
                u64::from(japanese),
            );
            let popup = Popup::new_with_settings(
                HWND::default(),
                anchor,
                |_, _| Ok(()),
                || Ok(()),
                Some(scratch.store()),
            )
            .unwrap();
            let mut engine = Engine::new(Settings::default());
            let mut state = State::default();
            state.apply(Key::Character('n'), &mut engine, "");
            let mut content = Content::from(&state);
            content.candidates = &[];
            popup
                .show(anchor, content, 1, CandidateSize::Small)
                .unwrap();
            let layout = popup.data.layout.borrow();
            assert_eq!(layout.as_ref().unwrap().has_note_row(), japanese);
        }
    }

    #[test]
    fn right_and_bottom_edge_adjustments_hold_during_growth() {
        let work = RECT {
            right: 1200,
            bottom: 800,
            ..Default::default()
        };
        let anchor = RECT {
            left: 480,
            top: 750,
            bottom: 770,
            ..Default::default()
        };
        let mut previous = None;
        let mut moves = 0;
        for requested_width in [700, 730, 705, 780, 1100] {
            let last_width = previous.map_or(0, |last: Placement| last.rect.right - last.rect.left);
            let width = requested_width
                .max(last_width)
                .min(Placement::max_width(previous, work));
            let next = Placement::place(previous, anchor, work, width, 81, 4, width / 3).unwrap();
            moves += u32::from(previous.is_some_and(|last| last.rect.left != next.rect.left));
            assert_eq!(next.rect.top, 665);
            assert!(next.rect.right <= work.right);
            assert!(width >= last_width);
            previous = Some(next);
        }
        assert_eq!(moves, 1);
    }

    #[test]
    fn window_calls_follow_geometry_visibility_and_one_refresh_per_key() {
        let _dpi = DpiContext::enter();
        let pack = fusion_cli::DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let anchor = RECT {
            left: 48,
            top: 48,
            right: 48,
            bottom: 68,
        };
        for force_region in [false, true] {
            let popup =
                Popup::new_with_settings(HWND::default(), anchor, |_, _| Ok(()), || Ok(()), None)
                    .unwrap();
            if force_region {
                popup.data.dwm_frame.set(false);
            }
            let mut state = State::default();
            let mut previous = None;
            let mut geometry_changes = 0;
            for (index, c) in "nihaoshijie".chars().enumerate() {
                let generation = index as u64 + 1;
                state.apply(Key::Character(c), &mut engine, "");
                let mut content = Content::from(&state);
                if index == 5 {
                    content.candidates = &[];
                }
                popup
                    .show(anchor, content, generation, CandidateSize::Medium)
                    .unwrap();
                let calls = popup.calls.get();
                let rect = popup.placed.get().unwrap().rect;
                geometry_changes += u32::from(previous != Some(rect));
                assert_eq!(calls.position, geometry_changes);
                assert_eq!(
                    calls.region,
                    if popup.data.dwm_frame.get() {
                        0
                    } else {
                        geometry_changes
                    }
                );
                assert_eq!(calls.show, 1);
                assert_eq!(calls.invalidate, generation as u32);
                assert!(popup.data.visible.get());
                popup
                    .show(anchor, content, generation, CandidateSize::Medium)
                    .unwrap();
                assert_eq!(popup.calls.get(), calls);
                unsafe {
                    let _ = UpdateWindow(popup.window);
                }
                assert_eq!(popup.data.paints.get(), generation as u32);
                previous = Some(rect);
            }
            let layout = popup.data.layout.borrow();
            let layout = layout.as_ref().unwrap();
            let mut client = RECT::default();
            unsafe { GetClientRect(popup.window, &mut client).unwrap() };
            assert_eq!((client.right, client.bottom), (layout.width, layout.height));
            assert!(popup.data.buffer.borrow().is_some());
            popup.hide();
            popup.hide();
            assert_eq!(popup.calls.get().show, 2);
        }
    }

    #[test]
    fn resizing_in_either_direction_updates_the_visible_window_once() {
        use fusion_core::{Candidate, CandidateSource, Language};

        let _dpi = DpiContext::enter();
        let anchor = RECT {
            left: 48,
            top: 48,
            right: 48,
            bottom: 68,
        };
        let long = [Candidate {
            text: "W".repeat(256),
            reading: String::new(),
            language: Language::English,
            source: CandidateSource::Loanword,
            score: 0.0,
            annotation: Some("large note".into()),
            covered_keys: 1,
            alternate_origins: Vec::new(),
        }];
        let mut state = State::default();
        state.apply(
            Key::Character('n'),
            &mut Engine::new(Settings::default()),
            "",
        );
        for force_region in [false, true] {
            let popup =
                Popup::new_with_settings(HWND::default(), anchor, |_, _| Ok(()), || Ok(()), None)
                    .unwrap();
            if force_region {
                popup.data.dwm_frame.set(false);
            }
            let mut frames = Vec::new();
            for (index, candidates) in [state.candidates(), &long, state.candidates()]
                .into_iter()
                .enumerate()
            {
                let content = Content {
                    candidates,
                    ..Content::from(&state)
                };
                let generation = index as u64 + 1;
                popup
                    .show(anchor, content, generation, CandidateSize::Small)
                    .unwrap();
                let calls = WindowCalls {
                    position: generation as u32,
                    region: if popup.data.dwm_frame.get() {
                        0
                    } else {
                        generation as u32
                    },
                    show: 1,
                    invalidate: generation as u32,
                };
                assert_eq!(popup.calls.get(), calls);
                popup
                    .show(anchor, content, generation, CandidateSize::Small)
                    .unwrap();
                assert_eq!(popup.calls.get(), calls);
                unsafe {
                    let _ = UpdateWindow(popup.window);
                }
                assert_eq!(popup.data.paints.get(), generation as u32);
                frames.push(popup.placed.get().unwrap().rect);
            }
            let [short, wide, shrunk] = frames.try_into().unwrap();
            assert!(wide.right - wide.left > short.right - short.left);
            assert_eq!(shrunk.right - shrunk.left, short.right - short.left);
            assert_eq!(wide.bottom - wide.top, short.bottom - short.top);
            assert_eq!(shrunk.bottom - shrunk.top, wide.bottom - wide.top);
            assert_eq!((shrunk.left, shrunk.top), (wide.left, wide.top));
        }
    }

    #[test]
    fn hidden_popup_tracks_candidate_hover_and_clicks_without_activation() {
        let clicked = Rc::new(Cell::new(None));
        let selection = clicked.clone();
        let popup = Popup::new(
            HWND::default(),
            RECT::default(),
            move |index, generation| {
                selection.set(Some((index, generation)));
                Ok(())
            },
            || Ok(()),
        )
        .unwrap();
        let mut state = State::default();
        state.apply(
            Key::Character('a'),
            &mut Engine::new(Settings::default()),
            "",
        );
        let dc = MeasureDc::new(popup.window).unwrap();
        let fonts = Rc::new(Fonts::new(dc.0, 96, CandidateSize::Small));
        let layout = Layout::new(
            dc.0,
            fonts,
            320,
            LayoutHistory::default(),
            Content::from(&state),
            42,
        );
        let item = LPARAM(((layout.height as isize - 8) << 16) | 12);
        assert_eq!(layout.hit(item), Some(0));
        popup.data.layout.replace(Some(layout));
        let send =
            |message, point| unsafe { SendMessageW(popup.window, message, None, Some(point)) };
        assert_eq!(
            send(WM_MOUSEACTIVATE, LPARAM(0)),
            LRESULT(MA_NOACTIVATE as isize)
        );
        send(WM_MOUSEMOVE, item);
        assert_eq!(popup.data.hovered.get(), Some(0));
        send(WM_LBUTTONDOWN, item);
        send(WM_MOUSELEAVE, LPARAM(0));
        send(WM_LBUTTONUP, item);
        assert_eq!(popup.data.hovered.get(), None);
        assert_eq!(clicked.get(), None);
        send(WM_LBUTTONDOWN, item);
        send(WM_LBUTTONUP, item);
        assert_eq!(clicked.get(), Some((0, 42)));
    }

    #[test]
    fn shift_hint_is_compact_mouse_transparent_and_expires() {
        let anchor = RECT {
            left: 48,
            top: 48,
            right: 48,
            bottom: 68,
        };
        let popup = Popup::new(
            HWND::default(),
            anchor,
            |_, _| panic!("hint is not clickable"),
            || Ok(()),
        )
        .unwrap();
        popup
            .show_hint(anchor, "英", CandidateSize::Medium)
            .unwrap();
        {
            let layout = popup.data.layout.borrow();
            let layout = layout.as_ref().unwrap();
            assert!((20..100).contains(&layout.width));
            assert!((20..100).contains(&layout.height));
        }
        unsafe {
            assert!(IsWindowVisible(popup.window).as_bool());
            assert_eq!(
                SendMessageW(popup.window, WM_MOUSEACTIVATE, None, None),
                LRESULT(MA_NOACTIVATE as isize)
            );
            assert_eq!(
                SendMessageW(popup.window, WM_NCHITTEST, None, None),
                LRESULT(HTTRANSPARENT as isize)
            );
        }
        let expiry = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut message = MSG::default();
        while unsafe { IsWindowVisible(popup.window) }.as_bool()
            && std::time::Instant::now() < expiry
        {
            if unsafe {
                PeekMessageW(
                    &mut message,
                    Some(popup.window),
                    WM_TIMER,
                    WM_TIMER,
                    PM_REMOVE,
                )
            }
            .as_bool()
            {
                unsafe { DispatchMessageW(&message) };
            } else {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        assert!(!unsafe { IsWindowVisible(popup.window) }.as_bool());
    }
}
