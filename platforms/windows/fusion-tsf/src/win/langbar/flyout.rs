mod paint;
#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct2D::Common::D2D_SIZE_U, Direct2D::*, Dwm::*, Gdi::*};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HRESULT;
use windows::core::{BOOL, Error, HSTRING, Result, w};

use crate::menu::flyout::{Effect, Group, Hit, Key, Navigation, Panel, Rect, Target};
use crate::menu::{Action, Menu};
use crate::settings::{Config, Edit};
use crate::settings_form::Check;

use super::super::settings_window::{
    paint::{Graphics, target_properties},
    theme::{Theme, animations_enabled},
};
use super::{
    Indicator, ModuleRef, Runtime, boundary, dispatch, log_error, module_handle, popup_menu,
};

const TIMER: usize = 1;
const REDRAW_FAILED: u32 = WM_APP + 1;
const APPEARANCE: Duration = Duration::from_millis(160);
const TOGGLE: Duration = Duration::from_millis(150);
const TOOLTIP: Duration = Duration::from_millis(500);
const SUBMENU_GRACE: Duration = Duration::from_millis(160);
const ACTIVE_TICK: u32 = 16;
const IDLE_TICK: u32 = 50;

thread_local! {
    static ACTIVE: RefCell<Option<Rc<Flyout>>> = const { RefCell::new(None) };
}

fn active() -> Option<Rc<Flyout>> {
    ACTIVE
        .try_with(|active| active.borrow().clone())
        .ok()
        .flatten()
}

pub(super) fn dismiss(indicator: Option<&Indicator>) -> bool {
    if let Some(flyout) = active()
        && indicator.is_none_or(|indicator| std::ptr::eq(indicator, &*flyout.indicator))
    {
        flyout.close(true);
        return true;
    }
    false
}

pub(super) fn show(
    runtime: Weak<Runtime>,
    indicator: Rc<Indicator>,
    point: POINT,
    area: Option<RECT>,
) {
    let started = Instant::now();
    let presentation = Presentation::load(&runtime, &indicator);
    let previous = Focus::get();
    open_or_fallback(
        || {
            Flyout::open(
                runtime.clone(),
                indicator,
                presentation.clone(),
                point,
                area,
                previous,
                started,
            )
        },
        || run_native(&runtime, &presentation.menu, point, area),
    );
}

fn open_or_fallback(open: impl FnOnce() -> Result<()>, fallback: impl FnOnce()) {
    if let Err(error) = open() {
        log_error("langbar-fluent-open", Some(error.code()));
        fallback();
    }
}

fn run_native(runtime: &Weak<Runtime>, menu: &Menu, point: POINT, area: Option<RECT>) {
    let selection = popup_menu::show(menu, point, area);
    if let (Some(runtime), Some(action)) =
        (runtime.upgrade(), selection.and_then(|id| menu.action(id)))
    {
        let _ = boundary("LanguageBarNativeSelection", || dispatch(&runtime, action));
    }
}

struct Presentation {
    config: Config,
    menu: Menu,
}

impl Presentation {
    fn load(runtime: &Weak<Runtime>, indicator: &Indicator) -> Rc<Self> {
        let config = runtime
            .upgrade()
            .as_ref()
            .map_or_else(Config::default, Runtime::menu_config);
        let menu = Menu::new(
            &config,
            indicator.memory_error.get(),
            config.keys.english_mode,
        );
        Rc::new(Self { config, menu })
    }
}

struct Class {
    name: HSTRING,
    instance: HINSTANCE,
}

impl Class {
    fn register() -> Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = HSTRING::from(format!(
            "FusionIme.TaskbarFlyout.{}",
            NEXT.fetch_add(1, Relaxed)
        ));
        let instance = HINSTANCE(module_handle()?.0);
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: windows::core::PCWSTR(name.as_ptr()),
            lpfnWndProc: Some(window_proc),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(Error::from_thread());
        }
        Ok(Self { name, instance })
    }
}

impl Drop for Class {
    fn drop(&mut self) {
        let _ = unsafe { UnregisterClassW(&self.name, Some(self.instance)) };
    }
}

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

#[derive(Clone, Copy)]
pub(super) struct Focus {
    foreground: HWND,
    active: HWND,
    keyboard: HWND,
}

impl Focus {
    pub(super) fn get() -> Self {
        unsafe {
            Self {
                foreground: GetForegroundWindow(),
                active: GetActiveWindow(),
                keyboard: GetFocus(),
            }
        }
    }

    pub(super) fn restore(self, popup: HWND) {
        unsafe {
            if GetForegroundWindow() != popup {
                return;
            }
            let window = if IsWindow(Some(self.foreground)).as_bool() {
                self.foreground
            } else {
                self.active
            };
            if IsWindow(Some(window)).as_bool() {
                let _ = SetForegroundWindow(window);
                if GetForegroundWindow() == window
                    && IsWindow(Some(self.keyboard)).as_bool()
                    && GetWindowThreadProcessId(self.keyboard, None) == GetCurrentThreadId()
                    && GetAncestor(self.keyboard, GA_ROOT) == window
                {
                    let _ = SetFocus(Some(self.keyboard));
                }
            }
        }
    }

    fn host_gone(self) -> bool {
        !self.active.0.is_null() && !unsafe { IsWindow(Some(self.active)) }.as_bool()
    }
}

#[derive(Default)]
struct Surface {
    hwnd: Cell<HWND>,
    target: RefCell<Option<ID2D1HwndRenderTarget>>,
    rect: Cell<Option<Rect>>,
    acrylic: Cell<bool>,
}

impl Surface {
    fn set_position(&self, rect: Rect, dpi: u32, flags: SET_WINDOW_POS_FLAGS) -> Result<()> {
        let hwnd = self.hwnd.get();
        let (x, y, width, height) = (
            px(rect.x, dpi),
            px(rect.y, dpi),
            px(rect.w, dpi),
            px(rect.h, dpi),
        );
        let (old_width, old_height) = self
            .rect
            .get()
            .map_or((0, 0), |old| (px(old.w, dpi), px(old.h, dpi)));
        if (width, height) != (old_width, old_height) {
            self.target.borrow_mut().take();
        }
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x,
                y,
                width,
                height,
                flags | SWP_NOACTIVATE,
            )?
        };
        self.rect.set(Some(rect));
        Ok(())
    }

    fn invalidate(&self) {
        let hwnd = self.hwnd.get();
        if !hwnd.0.is_null() {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
        }
    }

    fn destroy(&self) {
        let hwnd = self.hwnd.get();
        if !hwnd.0.is_null() {
            let _ = unsafe { DestroyWindow(hwnd) };
        }
    }
}

#[derive(Clone, Copy)]
struct Slide {
    check: Check,
    start: Instant,
    from: f32,
    to: f32,
}

impl Slide {
    fn value(self) -> f32 {
        self.from + (self.to - self.from) * progress(self.start, TOGGLE)
    }
}

fn progress(start: Instant, duration: Duration) -> f32 {
    (start.elapsed().as_secs_f32() / duration.as_secs_f32()).min(1.0)
}

struct Flyout {
    class: Class,
    graphics: Graphics,
    theme: RefCell<Theme>,
    previous: Focus,
    runtime: Weak<Runtime>,
    indicator: Rc<Indicator>,
    presentation: RefCell<Rc<Presentation>>,
    navigation: RefCell<Navigation>,
    root: Surface,
    child: Surface,
    child_group: Cell<Option<Group>>,
    point: POINT,
    area: Option<RECT>,
    monitor: RECT,
    dpi: Cell<u32>,
    animations: Cell<bool>,
    appearance: Cell<Option<Instant>>,
    slides: RefCell<Vec<Slide>>,
    chinese_hover: Cell<Option<Instant>>,
    tooltip: Cell<bool>,
    submenu_leave: Cell<Option<Instant>>,
    timer_period: Cell<u32>,
    closing: Cell<bool>,
    initializing: Cell<bool>,
    paint_error: Cell<Option<HRESULT>>,
    started: Instant,
    first_paint: Cell<Option<Duration>>,
    _module: ModuleRef,
}

impl Flyout {
    fn open(
        runtime: Weak<Runtime>,
        indicator: Rc<Indicator>,
        presentation: Rc<Presentation>,
        point: POINT,
        area: Option<RECT>,
        previous: Focus,
        started: Instant,
    ) -> Result<()> {
        let _dpi = DpiContext::enter();
        let flyout = Self::prepare(
            runtime,
            indicator,
            presentation,
            point,
            area,
            previous,
            started,
        )?;
        let result = flyout.start();
        if result.is_err() {
            flyout.close(true);
        }
        result
    }

    fn prepare(
        runtime: Weak<Runtime>,
        indicator: Rc<Indicator>,
        presentation: Rc<Presentation>,
        point: POINT,
        area: Option<RECT>,
        previous: Focus,
        started: Instant,
    ) -> Result<Rc<Self>> {
        if active().is_some() {
            return Err(E_UNEXPECTED.into());
        }
        let monitor = popup_menu::monitor_work_area(point).ok_or(E_FAIL)?;
        let flyout = Rc::new(Self {
            class: Class::register()?,
            graphics: Graphics::new()?,
            theme: RefCell::new(Theme::system()),
            previous,
            runtime,
            indicator,
            presentation: RefCell::new(presentation),
            navigation: RefCell::default(),
            root: Surface::default(),
            child: Surface::default(),
            child_group: Cell::new(None),
            point,
            area,
            monitor,
            dpi: Cell::new(96),
            animations: Cell::new(animations_enabled()),
            appearance: Cell::new(None),
            slides: RefCell::default(),
            chinese_hover: Cell::new(None),
            tooltip: Cell::new(false),
            submenu_leave: Cell::new(None),
            timer_period: Cell::new(0),
            closing: Cell::new(false),
            initializing: Cell::new(true),
            paint_error: Cell::new(None),
            started,
            first_paint: Cell::new(None),
            _module: ModuleRef::new(),
        });
        ACTIVE.with(|active| active.replace(Some(flyout.clone())));
        Ok(flyout)
    }

    fn create_window(&self, child: bool) -> Result<HWND> {
        let _dpi = DpiContext::enter();
        let x = self
            .point
            .x
            .clamp(self.monitor.left, self.monitor.right - 1);
        let y = self
            .point
            .y
            .clamp(self.monitor.top, self.monitor.bottom - 1);
        let extended = WS_EX_TOOLWINDOW
            | WS_EX_TOPMOST
            | if child {
                WS_EX_NOACTIVATE
            } else {
                WINDOW_EX_STYLE::default()
            };
        unsafe {
            CreateWindowExW(
                extended,
                &self.class.name,
                w!("融合输入法"),
                WS_POPUP,
                x,
                y,
                1,
                1,
                child.then(|| self.root.hwnd.get()),
                None,
                Some(self.class.instance),
                child.then_some(std::ptr::dangling()),
            )
        }
    }

    fn work(&self) -> Rect {
        let dpi = self.dpi.get();
        Rect::new(
            dip(self.monitor.left, dpi),
            dip(self.monitor.top, dpi),
            dip(self.monitor.right - self.monitor.left, dpi),
            dip(self.monitor.bottom - self.monitor.top, dpi),
        )
    }

    fn root_rect(&self, menu: &Menu) -> Result<Rect> {
        let dpi = self.dpi.get();
        let panel = Panel::new(menu, None);
        let rect = panel
            .bounds
            .root_at(
                (dip(self.point.x, dpi), dip(self.point.y, dpi)),
                self.work(),
            )
            .ok_or(E_FAIL)?;
        for group in [Group::Scheme, Group::Dictionary] {
            let child = Panel::new(menu, Some(group));
            child
                .bounds
                .child_at(rect, panel.anchor(group).ok_or(E_FAIL)?, group, self.work())
                .ok_or(E_FAIL)?;
        }
        Ok(rect)
    }

    fn start(&self) -> Result<()> {
        let rect = self.create_root()?;
        let hwnd = self.root.hwnd.get();
        if self.animations.get() && set_opacity(hwnd, 38).is_ok() {
            self.appearance.set(Some(Instant::now()));
        }
        self.root.set_position(
            self.animated_rect(rect),
            self.dpi.get(),
            SET_WINDOW_POS_FLAGS::default(),
        )?;
        self.apply_frame(&self.root, self.appearance.get().is_some());
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            if !SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() != hwnd {
                return Err(E_FAIL.into());
            }
            let _ = SetFocus(Some(hwnd));
            SetCapture(hwnd);
            if GetCapture() != hwnd {
                return Err(E_FAIL.into());
            }
            self.root.invalidate();
        }
        if let Some(code) = self.paint_error.get() {
            return Err(code.into());
        }
        if self.closing.get() {
            return Err(E_FAIL.into());
        }
        self.set_timer()?;
        self.initializing.set(false);
        Ok(())
    }

    fn create_root(&self) -> Result<Rect> {
        let hwnd = self.create_window(false)?;
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        self.dpi.set(if dpi == 0 { 96 } else { dpi });
        self.root_rect(&self.presentation.borrow().menu)
    }

    fn animated_rect(&self, mut rect: Rect) -> Rect {
        if let Some(start) = self.appearance.get() {
            let remaining = if self.first_paint.get().is_some() {
                (1.0 - progress(start, APPEARANCE)).powi(3)
            } else {
                1.0
            };
            // During the slide the window must remain inside the work area.
            rect.y = (rect.y + 12.0 * remaining).min(self.work().bottom() - rect.h);
        }
        rect
    }

    fn set_timer(&self) -> Result<()> {
        let period = if self.appearance.get().is_some() || !self.slides.borrow().is_empty() {
            ACTIVE_TICK
        } else {
            IDLE_TICK
        };
        if self.timer_period.get() != period {
            if unsafe { SetTimer(Some(self.root.hwnd.get()), TIMER, period, None) } == 0 {
                return Err(Error::from_thread());
            }
            self.timer_period.set(period);
        }
        Ok(())
    }

    fn apply_frame(&self, surface: &Surface, layered: bool) {
        let hwnd = surface.hwnd.get();
        let theme = self.theme.borrow();
        let acrylic = !layered && !theme.high_contrast;
        let mode = if acrylic {
            DWMSBT_TRANSIENTWINDOW
        } else {
            DWMSBT_NONE
        };
        let dark = BOOL::from(theme.dark);
        drop(theme);
        let enabled = set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark)
            .and_then(|_| set_attribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &mode))
            .is_ok()
            && acrylic;
        let rounded = set_attribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND).is_ok();
        let _ = set_attribute(hwnd, DWMWA_BORDER_COLOR, &DWMWA_COLOR_NONE);
        let margin = if enabled { -1 } else { 0 };
        let extended = unsafe {
            DwmExtendFrameIntoClientArea(
                hwnd,
                &MARGINS {
                    cxLeftWidth: margin,
                    cxRightWidth: margin,
                    cyTopHeight: margin,
                    cyBottomHeight: margin,
                },
            )
        }
        .is_ok();
        let acrylic = enabled && extended;
        if surface.acrylic.replace(acrylic) != acrylic {
            surface.target.borrow_mut().take();
        }
        let _ = unsafe { SetWindowRgn(hwnd, None, true) };
        // DWM cannot round layered windows. Round the temporary surface explicitly.
        if (layered || !rounded)
            && let Some(rect) = surface.rect.get()
        {
            let dpi = self.dpi.get();
            let radius = px(16.0, dpi);
            let region = unsafe {
                CreateRoundRectRgn(
                    0,
                    0,
                    px(rect.w, dpi) + 1,
                    px(rect.h, dpi) + 1,
                    radius,
                    radius,
                )
            };
            if !region.0.is_null() && unsafe { SetWindowRgn(hwnd, Some(region), true) } == 0 {
                let _ = unsafe { DeleteObject(HGDIOBJ(region.0)) };
            }
        }
    }

    fn update_child(&self) -> Result<()> {
        let open = self.navigation.borrow().open;
        if self.child_group.get() == open {
            return Ok(());
        }
        if open.is_none() {
            self.child_group.set(None);
            self.child.destroy();
            return Ok(());
        }
        let group = open.unwrap();
        let presentation = self.presentation.borrow().clone();
        let root = Panel::new(&presentation.menu, None);
        let panel = Panel::new(&presentation.menu, open);
        let position = panel
            .bounds
            .child_at(
                self.root.rect.get().ok_or(E_FAIL)?,
                root.anchor(group).ok_or(E_FAIL)?,
                group,
                self.work(),
            )
            .ok_or(E_FAIL)?;
        if self.child.hwnd.get().0.is_null() {
            self.create_window(true)?;
        }
        self.child_group.set(open);
        let dpi = self.dpi.get();
        self.child
            .set_position(position, dpi, SET_WINDOW_POS_FLAGS::default())?;
        self.apply_frame(&self.child, false);
        if unsafe { IsWindowVisible(self.root.hwnd.get()) }.as_bool() {
            self.child.set_position(position, dpi, SWP_SHOWWINDOW)?;
        }
        self.child.invalidate();
        Ok(())
    }

    fn tick(&self) -> Result<()> {
        if self.previous.host_gone() || self.runtime.strong_count() == 0 {
            self.close(true);
            return Ok(());
        }
        if self.closing.get() {
            return Ok(());
        }
        if !self.initializing.get() && self.paint_error.get().is_some() {
            self.fallback();
            return Ok(());
        }
        if let Some(start) = self.appearance.get()
            && self.first_paint.get().is_some()
        {
            let value = progress(start, APPEARANCE);
            let remaining = (1.0 - value).powi(3);
            let hwnd = self.root.hwnd.get();
            let rect = self.root_rect(&self.presentation.borrow().menu)?;
            if value < 1.0 && self.animations.get() {
                set_opacity(hwnd, (255.0 - remaining * 217.0) as u8)?;
                self.root.set_position(
                    self.animated_rect(rect),
                    self.dpi.get(),
                    SET_WINDOW_POS_FLAGS::default(),
                )?;
            } else {
                self.appearance.set(None);
                set_opacity(hwnd, 255)?;
                layered(hwnd, false)?;
                self.root.target.borrow_mut().take();
                self.root
                    .set_position(rect, self.dpi.get(), SWP_FRAMECHANGED)?;
                self.apply_frame(&self.root, false);
                self.root.invalidate();
            }
            if let Some(group) = self.child_group.get() {
                let presentation = self.presentation.borrow().clone();
                let root = Panel::new(&presentation.menu, None);
                let child = Panel::new(&presentation.menu, Some(group));
                if let Some(rect) = child.bounds.child_at(
                    self.root.rect.get().ok_or(E_FAIL)?,
                    root.anchor(group).ok_or(E_FAIL)?,
                    group,
                    self.work(),
                ) {
                    self.child.set_position(
                        rect,
                        self.dpi.get(),
                        SET_WINDOW_POS_FLAGS::default(),
                    )?;
                }
            }
        }
        if !self.slides.borrow().is_empty() {
            self.slides
                .borrow_mut()
                .retain(|slide| self.animations.get() && slide.start.elapsed() < TOGGLE);
            self.root.invalidate();
        }
        let tooltip = self
            .chinese_hover
            .get()
            .is_some_and(|start| start.elapsed() >= TOOLTIP);
        if self.tooltip.replace(tooltip) != tooltip {
            self.root.invalidate();
        }
        if self
            .submenu_leave
            .get()
            .is_some_and(|started| started.elapsed() >= SUBMENU_GRACE)
        {
            self.submenu_leave.set(None);
            self.navigation.borrow_mut().open = None;
            self.update()?;
        }
        self.set_timer()
    }

    fn cursor(&self, hwnd: HWND, lparam: LPARAM) -> (Option<Hit>, bool, bool) {
        let mut screen = POINT {
            x: lparam.0 as i16 as i32,
            y: (lparam.0 >> 16) as i16 as i32,
        };
        if !unsafe { ClientToScreen(hwnd, &mut screen) }.as_bool() {
            return (None, false, false);
        }
        let dpi = self.dpi.get();
        let (x, y) = (dip(screen.x, dpi), dip(screen.y, dpi));
        let presentation = self.presentation.borrow().clone();
        for (surface, pane) in [(&self.child, self.child_group.get()), (&self.root, None)] {
            if let Some(rect) = surface.rect.get().filter(|rect| rect.contains(x, y)) {
                let panel = Panel::new(&presentation.menu, pane);
                return (panel.hit(x - rect.x, y - rect.y), pane.is_none(), true);
            }
        }
        (None, false, false)
    }

    fn mouse_move(&self, hit: Option<Hit>, in_root: bool, in_child: bool, allow_grace: bool) {
        let mut navigation = self.navigation.borrow_mut();
        if hit.is_some_and(|hit| hit.target == Target::Chinese) {
            if self.chinese_hover.get().is_none() {
                self.chinese_hover.set(Some(Instant::now()));
            }
        } else {
            self.chinese_hover.set(None);
            self.tooltip.set(false);
        }
        let keeps_submenu =
            in_child || hit.is_some_and(|hit| matches!(hit.target, Target::Group(_)));
        if allow_grace && navigation.open.is_some() && !keeps_submenu {
            self.submenu_leave
                .set(self.submenu_leave.get().or_else(|| Some(Instant::now())));
            navigation.mouse_move(hit, false);
        } else {
            self.submenu_leave.set(None);
            navigation.mouse_move(hit, in_root);
        }
    }

    fn update(&self) -> Result<()> {
        self.update_child()?;
        self.root.invalidate();
        self.child.invalidate();
        Ok(())
    }

    fn effect(&self, effect: Effect) -> Result<()> {
        let Effect::Dispatch { action, keep_open } = effect else {
            if effect == Effect::Close {
                self.close(true);
            }
            return Ok(());
        };
        if !keep_open {
            self.close(true);
        }
        let Some(runtime) = self.runtime.upgrade() else {
            self.close(true);
            return Ok(());
        };
        let result = dispatch(&runtime, action);
        if keep_open && !self.closing.get() {
            let old = self.presentation.borrow().clone();
            let next = Presentation::load(&self.runtime, &self.indicator);
            if let Some(check) = toggle(action)
                && self.animations.get()
                && check.checked(&old.config) != check.checked(&next.config)
            {
                let mut slides = self.slides.borrow_mut();
                let from = slides
                    .iter()
                    .find(|slide| slide.check == check)
                    .map_or(f32::from(check.checked(&old.config)), |slide| slide.value());
                slides.retain(|slide| slide.check != check);
                slides.push(Slide {
                    check,
                    start: Instant::now(),
                    from,
                    to: f32::from(check.checked(&next.config)),
                });
                drop(slides);
                self.set_timer()?;
            }
            let next_rect = self.root_rect(&next.menu)?;
            self.navigation.borrow_mut().refresh(&next.menu);
            self.presentation.replace(next);
            let rect = self.animated_rect(next_rect);
            if Some(rect) != self.root.rect.get() {
                self.root
                    .set_position(rect, self.dpi.get(), SET_WINDOW_POS_FLAGS::default())?;
                self.apply_frame(&self.root, self.appearance.get().is_some());
            }
        }
        if let Err(error) = result {
            log_error("langbar-fluent-action", Some(error.code()));
        }
        Ok(())
    }

    fn draw(&self, surface: &Surface, pane: Option<Group>) -> Result<()> {
        let hwnd = surface.hwnd.get();
        let presentation = self.presentation.borrow().clone();
        let panel = Panel::new(&presentation.menu, pane);
        let dpi = self.dpi.get();
        let target = {
            let mut cached = surface.target.borrow_mut();
            if let Some(target) = cached.as_ref() {
                target.clone()
            } else {
                let mut properties = target_properties(dpi);
                if !surface.acrylic.get() {
                    properties.r#type = D2D1_RENDER_TARGET_TYPE_SOFTWARE;
                }
                let target = unsafe {
                    self.graphics.factory.CreateHwndRenderTarget(
                        &properties,
                        &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                            hwnd,
                            pixelSize: D2D_SIZE_U {
                                width: px(panel.bounds.w, dpi) as u32,
                                height: px(panel.bounds.h, dpi) as u32,
                            },
                            presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
                        },
                    )?
                };
                *cached = Some(target.clone());
                target
            }
        };
        let nav = self.navigation.borrow();
        let theme = self.theme.borrow();
        let slides = self.slides.borrow();
        paint::draw(
            &self.graphics,
            &target,
            paint::View {
                panel: &panel,
                pane,
                config: &presentation.config,
                dpi,
                theme: &theme,
                acrylic: surface.acrylic.get(),
                navigation: &nav,
                slides: &slides,
                tooltip: self.tooltip.get(),
                child_at_left: self
                    .child
                    .rect
                    .get()
                    .zip(self.root.rect.get())
                    .is_none_or(|(child, root)| child.x < root.x),
            },
        )?;
        if pane.is_none() && self.first_paint.get().is_none() {
            self.first_paint.set(Some(self.started.elapsed()));
            if self.appearance.get().is_some() {
                self.appearance.set(Some(Instant::now()));
            }
        }
        Ok(())
    }

    fn fail(&self, error: Error) {
        if self.closing.get() || self.paint_error.get().is_some() {
            return;
        }
        self.paint_error.set(Some(error.code()));
        if !self.initializing.get() {
            let _ = unsafe {
                PostMessageW(
                    Some(self.root.hwnd.get()),
                    REDRAW_FAILED,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }

    fn fallback(&self) {
        if let Some(code) = self.paint_error.take() {
            log_error("langbar-fluent-redraw", Some(code));
        }
        self.close(true);
        let presentation = self.presentation.borrow().clone();
        run_native(&self.runtime, &presentation.menu, self.point, self.area);
    }

    fn close(&self, restore: bool) {
        if self.closing.replace(true) {
            return;
        }
        let hwnd = self.root.hwnd.get();
        if !hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER);
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                }
            }
            if restore {
                self.previous.restore(hwnd);
            }
        }
        self.child.destroy();
        self.root.destroy();
        let _ = ACTIVE.try_with(|active| active.borrow_mut().take());
    }

    fn message(
        &self,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Result<Option<LRESULT>> {
        let main = hwnd == self.root.hwnd.get();
        let surface = if main { &self.root } else { &self.child };
        match message {
            WM_NCDESTROY => {
                surface.hwnd.set(HWND::default());
                surface.target.borrow_mut().take();
                surface.rect.set(None);
                if main {
                    self.close(false);
                }
                return Ok(None);
            }
            WM_ERASEBKGND => return Ok(Some(LRESULT(1))),
            WM_MOUSEACTIVATE if !main => return Ok(Some(LRESULT(MA_NOACTIVATE as isize))),
            _ if self.closing.get() => return Ok(None),
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                unsafe { BeginPaint(hwnd, &mut paint) };
                let result = self.draw(surface, if main { None } else { self.child_group.get() });
                unsafe {
                    let _ = EndPaint(hwnd, &paint);
                }
                result?;
            }
            WM_MOUSEMOVE if main => {
                let (hit, in_root, inside) = self.cursor(hwnd, lparam);
                self.mouse_move(hit, in_root, inside && !in_root, true);
                self.update()?;
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN if main => {
                let (hit, in_root, inside) = self.cursor(hwnd, lparam);
                if !inside {
                    self.close(true);
                } else if message == WM_LBUTTONDOWN {
                    self.mouse_move(hit, in_root, !in_root, false);
                    self.navigation.borrow_mut().mouse_down(hit);
                    self.update()?;
                }
            }
            WM_LBUTTONUP if main => {
                let (hit, _, _) = self.cursor(hwnd, lparam);
                let effect = self.navigation.borrow_mut().mouse_up(hit);
                self.effect(effect)?;
                if !self.closing.get() {
                    self.update()?;
                }
            }
            WM_KEYDOWN if main => {
                let key = match VIRTUAL_KEY(wparam.0 as u16) {
                    VK_DOWN => Key::Next,
                    VK_UP => Key::Previous,
                    VK_LEFT => Key::Left,
                    VK_RIGHT => Key::Right,
                    VK_RETURN | VK_SPACE if lparam.0 & (1 << 30) == 0 => Key::Accept,
                    VK_ESCAPE => Key::Escape,
                    _ => return Ok(Some(LRESULT(0))),
                };
                self.chinese_hover.set(None);
                self.tooltip.set(false);
                self.submenu_leave.set(None);
                let effect = self
                    .navigation
                    .borrow_mut()
                    .key(key, &self.presentation.borrow().menu);
                self.effect(effect)?;
                if !self.closing.get() {
                    self.update()?;
                }
            }
            WM_ACTIVATE if main && wparam.0 as u16 == WA_INACTIVE as u16 => self.close(false),
            WM_CAPTURECHANGED if main => self.close(true),
            WM_CANCELMODE | WM_CLOSE if main => self.close(true),
            WM_TIMER if main && wparam.0 == TIMER => self.tick()?,
            WM_THEMECHANGED | WM_SETTINGCHANGE | WM_DWMCOMPOSITIONCHANGED if main => {
                self.theme.replace(Theme::system());
                self.animations.set(animations_enabled());
                self.apply_frame(&self.root, self.appearance.get().is_some());
                if !self.child.hwnd.get().0.is_null() {
                    self.apply_frame(&self.child, false);
                }
                self.update()?;
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED if main && !self.initializing.get() => {
                self.close(true)
            }
            REDRAW_FAILED if main => self.fallback(),
            _ => return Ok(None),
        }
        Ok(Some(LRESULT(0)))
    }
}

fn toggle(action: Action) -> Option<Check> {
    match action {
        Action::Edit(Edit::ToggleAutocorrect) => Some(Check::Autocorrect),
        Action::Edit(Edit::ToggleIncognito) => Some(Check::Incognito),
        _ => None,
    }
}

fn dip(value: i32, dpi: u32) -> f32 {
    value as f32 * 96.0 / dpi as f32
}

fn px(value: f32, dpi: u32) -> i32 {
    (value * dpi as f32 / 96.0).round() as i32
}

fn set_opacity(hwnd: HWND, alpha: u8) -> Result<()> {
    layered(hwnd, true)?;
    let result = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA) };
    if result.is_err() {
        let _ = layered(hwnd, false);
    }
    result
}

fn layered(hwnd: HWND, enabled: bool) -> Result<()> {
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let next = if enabled {
            style | WS_EX_LAYERED.0
        } else {
            style & !WS_EX_LAYERED.0
        };
        if style != next {
            SetLastError(ERROR_SUCCESS);
            if SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32) == 0
                && GetLastError() != ERROR_SUCCESS
            {
                return Err(Error::from_thread());
            }
        }
    }
    Ok(())
}

fn set_attribute<T>(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) -> Result<()> {
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute,
            std::ptr::from_ref(value).cast(),
            size_of::<T>() as u32,
        )
    }
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let default = || unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    let Some(flyout) = active() else {
        return default();
    };
    if message == WM_NCCREATE {
        let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        let surface = if create.lpCreateParams.is_null() {
            &flyout.root
        } else {
            &flyout.child
        };
        surface.hwnd.set(hwnd);
        return default();
    }
    if hwnd != flyout.root.hwnd.get() && hwnd != flyout.child.hwnd.get() {
        return default();
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        flyout.message(hwnd, message, wparam, lparam)
    })) {
        Ok(Ok(Some(result))) => result,
        Ok(Ok(None)) => default(),
        Ok(Err(error)) => {
            flyout.fail(error);
            LRESULT(0)
        }
        Err(_) => {
            flyout.fail(E_UNEXPECTED.into());
            LRESULT(0)
        }
    }
}
