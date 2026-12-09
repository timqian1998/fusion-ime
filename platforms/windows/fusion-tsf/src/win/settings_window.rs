use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;
use std::{fs, ptr};

use fusion_core::auxiliary::{TableFile, XIAOHE_FILENAME};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::ID2D1HwndRenderTarget;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, HSTRING, PCWSTR, Result, w};

use crate::settings::{Config, Edit, SettingsStore};
use crate::settings_form::{Action, Check, Dropdown, Page};

use super::dialogs::{self, notice};
use super::resources::{dictionary_directory, import_auxiliary_from_settings};
use super::{install_root, local_home, log_error, module_path, roaming_home};

mod icon;
pub(super) mod layout;
pub(super) mod paint;
#[cfg(test)]
mod screenshots;
pub(super) mod theme;
mod ui;

use icon::WindowIcons;
use layout::{HEIGHT, Layout, MIN_HEIGHT, MIN_WIDTH, Target, WIDTH, dips, pixels};
use paint::{Graphics, Hot, OpenList, View};
use theme::Theme;
use ui::{Hit, Slide, Ui, enabled, next_page};

const CLASS: PCWSTR = w!("FusionIme.SettingsWindow");
const TITLE: &str = "融合输入法设置";
const ACTIVATE: u32 = WM_APP + 1;
const SLIDE_TIMER: usize = 1;
const STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(usize)]
enum PageRequest {
    #[default]
    Current = 0,
    Guide = 1,
    Input = 2,
}

impl PageRequest {
    fn page(self) -> Option<Page> {
        match self {
            Self::Current => None,
            Self::Guide => Some(Page::Guide),
            Self::Input => Some(Page::Input),
        }
    }

    fn from_message(value: WPARAM) -> Self {
        match value.0 {
            value if value == Self::Guide as usize => Self::Guide,
            value if value == Self::Input as usize => Self::Input,
            _ => Self::Current,
        }
    }
}

pub(super) fn launch_from_menu(guide: bool) -> Result<()> {
    let page = if guide {
        PageRequest::Guide
    } else {
        PageRequest::Current
    };
    if activate_existing(CLASS, page) {
        return Ok(());
    }
    let dll = module_path()?;
    let root = install_root(&dll).ok_or(E_FAIL)?;
    let mut command = Command::new(root.join("fusion-settings.exe"));
    if guide {
        command.args(["--page", "guide"]);
    }
    let child = command.spawn()?;
    // The shell's activation permission can be passed on when this host owns it.
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    Ok(())
}

pub fn run_settings() {
    if let Err(error) = start() {
        notice(
            HWND::default(),
            &format!("无法打开设置窗口（{}）。", error.code()),
            true,
        );
    }
}

struct Paths {
    settings: PathBuf,
    auxiliary: PathBuf,
    dictionaries: PathBuf,
    logs: PathBuf,
    isolated: bool,
}

impl Paths {
    fn new(override_path: Option<OsString>) -> Result<Self> {
        let isolated = override_path.is_some();
        let (settings, local) = if let Some(path) = override_path {
            let settings = std::path::absolute(path)?;
            let directory = settings.parent().ok_or(E_INVALIDARG)?.to_owned();
            (settings, directory)
        } else {
            (
                roaming_home().ok_or(E_FAIL)?.join("settings.json"),
                local_home().ok_or(E_FAIL)?,
            )
        };
        let directory = settings.parent().ok_or(E_INVALIDARG)?;
        if settings == directory.join(XIAOHE_FILENAME)
            || settings
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lock"))
        {
            return Err(E_INVALIDARG.into());
        }
        Ok(Self {
            auxiliary: directory.join(XIAOHE_FILENAME),
            settings,
            dictionaries: if isolated {
                local.join("dict")
            } else {
                dictionary_directory(std::env::current_exe().ok().as_deref(), Some(&local))
                    .ok_or(E_FAIL)?
            },
            logs: local.join("logs"),
            isolated,
        })
    }

    fn report(&self, operation: &'static str, code: Option<windows::core::HRESULT>) {
        if !self.isolated {
            log_error(operation, code);
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct SettingsArguments {
    path: Option<OsString>,
    page: PageRequest,
}

impl SettingsArguments {
    fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let mut parsed = Self::default();
        let mut arguments = arguments.into_iter().peekable();
        while let Some(flag) = arguments.next() {
            match flag.to_str() {
                Some("--settings") if parsed.path.is_none() => {
                    parsed.path = Some(arguments.next().ok_or(E_INVALIDARG)?);
                }
                Some("--settings") => return Err(E_INVALIDARG.into()),
                Some("--guide") => parsed.page = PageRequest::Guide,
                Some("--page") => {
                    let name = arguments.next_if(|arg| !arg.as_encoded_bytes().starts_with(b"--"));
                    parsed.page = if name.is_some_and(|name| name == "guide") {
                        PageRequest::Guide
                    } else {
                        PageRequest::Input
                    };
                }
                _ if parsed.page == PageRequest::Current => parsed.page = PageRequest::Input,
                _ => {}
            }
        }
        Ok(parsed)
    }
}

fn start() -> Result<()> {
    let SettingsArguments { path, page } = SettingsArguments::parse(std::env::args_os().skip(1))?;
    let paths = Paths::new(path.or_else(|| std::env::var_os("FUSION_IME_SETTINGS_PATH")))?;
    let mut hash = DefaultHasher::new();
    paths
        .settings
        .as_os_str()
        .to_ascii_lowercase()
        .hash(&mut hash);
    let override_class = HSTRING::from(format!("FusionIme.SettingsWindow.{:016x}", hash.finish()));
    let class = if paths.isolated {
        PCWSTR(override_class.as_ptr())
    } else {
        CLASS
    };
    let Some(_instance) = single_instance(class, page)? else {
        return Ok(());
    };

    let _apartment = Apartment::new()?;
    let form = Form::new(paths)?;
    let window = create_window(class, &form)?;
    if let Some(page) = page.page() {
        form.open_page(window.hwnd, page, false);
    }
    let foreground = unsafe { GetForegroundWindow() };
    let monitor = unsafe { MonitorFromWindow(foreground, MONITOR_DEFAULTTOPRIMARY) };
    let mut work = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut work) }.as_bool() {
        unsafe {
            SetWindowPos(
                window.hwnd,
                None,
                work.rcWork.left,
                work.rcWork.top,
                1,
                1,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        }?;
    }
    let window_dpi = dpi(window.hwnd);
    let (width, height) = (pixels(WIDTH, window_dpi), pixels(HEIGHT, window_dpi));
    let work = work.rcWork;
    let x = work.left + ((work.right - work.left - width) / 2).max(0);
    let y = work.top + ((work.bottom - work.top - height) / 2).max(0);
    unsafe {
        SetWindowPos(
            window.hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    }?;
    bring_forward(window.hwnd);
    message_loop()
}

fn activate_existing(class: PCWSTR, page: PageRequest) -> bool {
    unsafe {
        let Ok(window) = FindWindowW(class, PCWSTR::null()) else {
            return false;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        PostMessageW(Some(window), ACTIVATE, WPARAM(page as usize), LPARAM(0)).is_ok()
    }
}

struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn single_instance(class: PCWSTR, page: PageRequest) -> Result<Option<Instance>> {
    // Wait briefly if the first process acquired the mutex and is still building its form.
    let name = HSTRING::from(format!(r"Local\{}", unsafe { class.to_string()? }));
    let handle = unsafe { CreateMutexW(None, false, &name) }?;
    for _ in 0..100 {
        match unsafe { WaitForSingleObject(handle, 25) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => return Ok(Some(Instance(handle))),
            WAIT_TIMEOUT if !activate_existing(class, page) => continue,
            WAIT_TIMEOUT => {
                unsafe { CloseHandle(handle)? };
                return Ok(None);
            }
            _ => break,
        }
    }
    let _ = unsafe { CloseHandle(handle) };
    Err(E_FAIL.into())
}

fn bring_forward(hwnd: HWND) {
    unsafe {
        let command = if IsIconic(hwnd).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(hwnd, command);
        if !SetForegroundWindow(hwnd).as_bool() {
            let _ = FlashWindowEx(&FLASHWINFO {
                cbSize: size_of::<FLASHWINFO>() as u32,
                hwnd,
                dwFlags: FLASHW_TRAY,
                uCount: 3,
                ..Default::default()
            });
        }
    }
}

fn message_loop() -> Result<()> {
    let mut message = MSG::default();
    loop {
        match unsafe { GetMessageW(&mut message, None, 0, 0) }.0 {
            -1 => return Err(Error::from_thread()),
            0 => return Ok(()),
            _ => unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            },
        }
    }
}

struct Apartment;

impl Apartment {
    fn new() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct WindowClass {
    atom: u16,
    instance: HINSTANCE,
    _icons: WindowIcons,
}

impl WindowClass {
    fn register(name: PCWSTR, instance: HINSTANCE) -> Result<Self> {
        let icons = WindowIcons::load(unsafe { GetDpiForSystem() })?;
        let atom = unsafe {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                hInstance: instance,
                lpszClassName: name,
                lpfnWndProc: Some(window_proc),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: icons.large.0,
                hIconSm: icons.small.0,
                ..Default::default()
            })
        };
        if atom == 0 {
            return Err(Error::from_thread());
        }
        Ok(Self {
            atom,
            instance,
            _icons: icons,
        })
    }

    fn name(&self) -> PCWSTR {
        PCWSTR(usize::from(self.atom) as *const u16)
    }
}

impl Drop for WindowClass {
    fn drop(&mut self) {
        let _ = unsafe { UnregisterClassW(self.name(), Some(self.instance)) };
    }
}

struct Window<'a> {
    hwnd: HWND,
    _class: WindowClass,
    _form: std::marker::PhantomData<&'a Form>,
}

impl Drop for Window<'_> {
    fn drop(&mut self) {
        if unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
        // The class and its icons are released after the HWND is destroyed.
    }
}

fn caption(page: Page) -> HSTRING {
    HSTRING::from(format!("{TITLE} — {}", page.title()))
}

fn create_window(class: PCWSTR, form: &Form) -> Result<Window<'_>> {
    let instance = HINSTANCE(unsafe { GetModuleHandleW(None) }?.0);
    let class = WindowClass::register(class, instance)?;
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.name(),
            &caption(Page::Input),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WIDTH,
            HEIGHT,
            None,
            None,
            Some(instance),
            Some(ptr::from_ref(form).cast()),
        )?
    };
    let window = Window {
        hwnd,
        _class: class,
        _form: std::marker::PhantomData,
    };
    form.update_icons(hwnd, dpi(hwnd))?;
    form.apply_theme(hwnd);
    form.reload(hwnd);
    Ok(window)
}

struct Form {
    paths: Paths,
    settings: RefCell<SettingsStore>,
    auxiliary: RefCell<TableFile>,
    dictionary: RefCell<String>,
    ui: RefCell<Ui>,
    theme: RefCell<Theme>,
    mica: Cell<bool>,
    animations: Cell<bool>,
    graphics: Graphics,
    icons: RefCell<Option<WindowIcons>>,
    render_target: RefCell<Option<ID2D1HwndRenderTarget>>,
    active: Cell<bool>,
}

impl Form {
    fn new(paths: Paths) -> Result<Self> {
        let graphics = Graphics::new()?;
        Ok(Self {
            settings: RefCell::new(SettingsStore::new(paths.settings.clone())),
            auxiliary: RefCell::new(TableFile::new(paths.auxiliary.clone())),
            dictionary: RefCell::new(String::new()),
            paths,
            ui: RefCell::new(Ui::new(&graphics)),
            theme: RefCell::new(Theme::standard(false)),
            mica: Cell::new(false),
            animations: Cell::new(false),
            graphics,
            icons: RefCell::default(),
            render_target: RefCell::default(),
            active: Cell::new(false),
        })
    }

    fn update_icons(&self, hwnd: HWND, dpi: u32) -> Result<()> {
        let icons = WindowIcons::load(dpi)?;
        icons.apply(hwnd);
        self.icons.replace(Some(icons));
        Ok(())
    }

    fn reload(&self, hwnd: HWND) {
        let mut store = self.settings.borrow_mut();
        let revision = store.current().1;
        if let Err(kind) = store.refresh() {
            self.paths.report(kind, None);
        }
        let config = store.current().0;
        let mut ui = self.ui.borrow_mut();
        if ui.page == Page::Guide && revision != store.current().1 {
            let (dpi, viewport) = (ui.dpi, ui.layout.viewport);
            ui.relayout(dpi, viewport.right(), viewport.h, &self.graphics, config);
        }
        if !enabled(ui.focus, config) {
            let (page, show_focus) = (ui.page, ui.show_focus);
            ui.focus(Target::Nav(page), show_focus);
        }
        if let Target::Size(_) = ui.focus {
            ui.focus = Target::Size(Dropdown::CandidateSize.selection(config));
        }
        self.auxiliary.borrow_mut().refresh();
        if ui.page == Page::About {
            self.refresh_dictionary();
        }
        invalidate(hwnd);
    }

    fn refresh_dictionary(&self) {
        let path = &self.paths.dictionaries;
        *self.dictionary.borrow_mut() = format!(
            "{} · {}",
            path.display(),
            if path.is_dir() {
                "目录存在"
            } else {
                "目录不存在"
            }
        );
    }

    fn save(&self, hwnd: HWND, choose: impl FnOnce(&Config) -> Option<Edit>) {
        let result = self.settings.borrow_mut().update(choose);
        self.reload(hwnd);
        if let Err(kind) = result {
            self.paths.report(kind, None);
            notice(hwnd, "无法保存设置。请检查设置文件是否有效或可写。", true);
        }
    }

    fn choice(&self, hwnd: HWND, dropdown: Dropdown, index: usize) {
        if let Some((_, edit)) = dropdown.choice(index) {
            self.save(hwnd, |_| Some(edit));
        }
    }

    fn toggle(&self, hwnd: HWND, check: Check) {
        let before = check.checked(self.settings.borrow().current().0);
        self.save(hwnd, |config| check.edit(!before, config));
        let after = check.checked(self.settings.borrow().current().0);
        if self.animations.get() && before != after && !matches!(check, Check::Fuzzy(_)) {
            let previous = self.ui.borrow().slide.filter(|slide| slide.check == check);
            let from = previous.map_or(f32::from(before), Slide::position);
            self.ui.borrow_mut().slide = Some(Slide {
                check,
                from,
                to: f32::from(after),
                started: Instant::now(),
            });
            if unsafe { SetTimer(Some(hwnd), SLIDE_TIMER, 15, None) } == 0 {
                self.ui.borrow_mut().slide = None;
            }
        }
    }

    fn open_page(&self, hwnd: HWND, page: Page, keyboard: bool) {
        let mut ui = self.ui.borrow_mut();
        ui.list = None;
        ui.hot = Hot::default();
        let changed = page != ui.page;
        if changed {
            ui.page = page;
            ui.scroll = 0.0;
            ui.layout = Layout::new(
                page,
                ui.layout.viewport.right(),
                ui.layout.viewport.h,
                &self.graphics,
                self.settings.borrow().current().0,
            );
        }
        ui.focus(Target::Nav(page), keyboard);
        drop(ui);
        if changed {
            if page == Page::About {
                self.refresh_dictionary();
            }
            // USER32 exposes this caption as the standard accessible window name.
            let _ = unsafe { SetWindowTextW(hwnd, &caption(page)) };
        }
    }

    fn activate(&self, hwnd: HWND, target: Target, keyboard: bool) {
        if !enabled(target, self.settings.borrow().current().0) {
            return;
        }
        match target {
            Target::Nav(page) => self.open_page(hwnd, page, keyboard),
            Target::Select(dropdown) => {
                let cursor = dropdown.selection(self.settings.borrow().current().0);
                self.ui.borrow_mut().list = Some(OpenList {
                    dropdown,
                    cursor,
                    hovered: None,
                    from_keyboard: keyboard,
                });
            }
            Target::Toggle(check) => self.toggle(hwnd, check),
            Target::Size(i) => self.choice(hwnd, Dropdown::CandidateSize, i),
            Target::Fuzzy(i) => self.toggle(hwnd, Check::Fuzzy(i)),
            Target::All(on) => self.save(hwnd, |_| Some(Edit::SetAllFuzzy(on))),
            Target::Button(action) => self.button(hwnd, action),
        }
        invalidate(hwnd);
    }

    fn button(&self, hwnd: HWND, action: Action) {
        match action {
            Action::ImportAuxiliary => {
                let result = dialogs::import_auxiliary(hwnd, |source| {
                    import_auxiliary_from_settings(
                        source,
                        &self.paths.auxiliary,
                        &self.paths.dictionaries,
                    )
                    .map(|report| report.to_string())
                });
                if let Err(error) = result {
                    self.paths.report("auxiliary-dialog", Some(error.code()));
                }
                self.reload(hwnd);
            }
            Action::OpenSettings => {
                let file = self.settings.borrow().ensure_file().map(Path::to_owned);
                let result = file
                    .map_err(|kind| self.paths.report(kind, None))
                    .and_then(|path| {
                        dialogs::launch("System32/notepad.exe", &path).map_err(|error| {
                            self.paths.report("settings-editor", Some(error.code()));
                        })
                    });
                if result.is_err() {
                    notice(hwnd, "无法打开设置文件。", true);
                }
            }
            Action::OpenLogs => {
                let result = fs::create_dir_all(&self.paths.logs)
                    .map_err(Error::from)
                    .and_then(|()| dialogs::launch("explorer.exe", &self.paths.logs));
                if let Err(error) = result {
                    self.paths.report("settings-open-logs", Some(error.code()));
                    notice(hwnd, "无法打开日志目录。", true);
                }
            }
            Action::Notices => {
                let result = std::env::current_exe()
                    .map_err(Error::from)
                    .and_then(|exe| {
                        let path = exe.with_file_name("THIRD_PARTY_NOTICES.md");
                        fs::metadata(&path)?;
                        dialogs::launch("System32/notepad.exe", &path)
                    });
                if let Err(error) = result {
                    self.paths
                        .report("settings-open-notices", Some(error.code()));
                    notice(hwnd, "无法打开程序目录中的第三方声明。", true);
                }
            }
        }
    }

    fn keyboard(
        &self,
        hwnd: HWND,
        key: VIRTUAL_KEY,
        ctrl: bool,
        shift: bool,
        repeat: bool,
    ) -> bool {
        let mut ui = self.ui.borrow_mut();
        if key == VK_TAB && ctrl {
            let page = next_page(ui.page, if shift { -1 } else { 1 });
            drop(ui);
            self.open_page(hwnd, page, true);
        } else if let Some(list) = ui.list {
            match key {
                VK_ESCAPE => ui.list = None,
                VK_RETURN | VK_SPACE if !repeat => {
                    ui.list = None;
                    drop(ui);
                    self.choice(hwnd, list.dropdown, list.cursor);
                }
                VK_UP | VK_DOWN => ui.shift_list(if key == VK_UP { -1 } else { 1 }),
                VK_HOME | VK_END => ui.shift_list(if key == VK_HOME {
                    isize::MIN
                } else {
                    isize::MAX
                }),
                VK_TAB => {
                    ui.list = None;
                    ui.next_tab(self.settings.borrow().current().0, shift);
                }
                _ => {}
            }
        } else {
            let focus = ui.focus;
            ui.show_focus = true;
            match key {
                VK_ESCAPE if !repeat => {
                    drop(ui);
                    let _ = unsafe { DestroyWindow(hwnd) };
                    return true;
                }
                VK_TAB => ui.next_tab(self.settings.borrow().current().0, shift),
                VK_RETURN | VK_SPACE if !repeat => {
                    ui.focus(focus, true);
                    drop(ui);
                    self.activate(hwnd, focus, true);
                }
                VK_PRIOR | VK_NEXT | VK_HOME | VK_END => {
                    let by = ui.layout.viewport.h * 0.9;
                    let dest = match key {
                        VK_PRIOR => ui.scroll - by,
                        VK_NEXT => ui.scroll + by,
                        VK_HOME => 0.0,
                        _ => ui.layout.max_scroll(),
                    };
                    ui.scroll_to(dest);
                }
                VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT => {
                    let step = if matches!(key, VK_UP | VK_LEFT) {
                        -1
                    } else {
                        1
                    };
                    match focus {
                        Target::Nav(page) => {
                            drop(ui);
                            self.open_page(hwnd, next_page(page, step), true);
                        }
                        Target::Size(i) => {
                            let next = (i as isize + step).rem_euclid(4) as usize;
                            ui.focus(Target::Size(next), true);
                            drop(ui);
                            self.choice(hwnd, Dropdown::CandidateSize, next);
                        }
                        Target::Select(_) if matches!(key, VK_UP | VK_DOWN) => {
                            ui.focus(focus, true);
                            drop(ui);
                            self.activate(hwnd, focus, true);
                        }
                        _ => return false,
                    }
                }
                _ => return false,
            }
        }
        invalidate(hwnd);
        true
    }

    fn pointer_move(&self, hwnd: HWND, x: f32, y: f32) {
        let mut ui = self.ui.borrow_mut();
        if let Some(grab) = ui.dragging
            && let Some((track, thumb)) = ui.layout.scrollbar(ui.scroll)
        {
            let scroll =
                (y - track.y - grab) * ui.layout.max_scroll() / (track.h - thumb.h).max(1.0);
            ui.scroll_to(scroll);
        }
        ui.hover(x, y);
        invalidate(hwnd);
    }

    fn pointer_down(&self, hwnd: HWND, x: f32, y: f32) {
        let mut ui = self.ui.borrow_mut();
        let hit = ui.hit(x, y);
        match hit {
            Hit::Control(target) if enabled(target, self.settings.borrow().current().0) => {
                ui.focus(target, false);
                ui.hot.pressed = Some(target);
            }
            Hit::Thumb(grab) => ui.dragging = Some(grab),
            Hit::Track => {
                if let Some((_, thumb)) = ui.layout.scrollbar(ui.scroll) {
                    let step = ui.layout.viewport.h * 0.9;
                    let scroll = ui.scroll + if y < thumb.y { -step } else { step };
                    ui.scroll_to(scroll);
                }
            }
            Hit::Outside => {
                ui.list = None;
                ui.show_focus = false;
            }
            _ => {}
        }
        ui.pressed = Some(hit);
        drop(ui);
        unsafe { SetCapture(hwnd) };
        invalidate(hwnd);
    }

    fn pointer_up(&self, hwnd: HWND, x: f32, y: f32) {
        let mut ui = self.ui.borrow_mut();
        let hit = ui.hit(x, y);
        let matched = ui.pressed.take() == Some(hit);
        ui.hot.pressed = None;
        ui.dragging = None;
        let list = if matched && matches!(hit, Hit::Choice(_)) {
            ui.list.take()
        } else {
            None
        };
        drop(ui);
        let _ = unsafe { ReleaseCapture() };
        if matched {
            match hit {
                Hit::Control(target) => self.activate(hwnd, target, false),
                Hit::Choice(i) => {
                    if let Some(list) = list {
                        self.choice(hwnd, list.dropdown, i);
                    }
                }
                _ => {}
            }
        }
        invalidate(hwnd);
    }

    fn wheel(&self, hwnd: HWND, delta: i16, screen: POINT) {
        let mut point = screen;
        let _ = unsafe { ScreenToClient(hwnd, &mut point) };
        let mut ui = self.ui.borrow_mut();
        let (x, y) = (dips(point.x, ui.dpi), dips(point.y, ui.dpi));
        if ui.list.is_some() {
            ui.shift_list(if delta > 0 { -1 } else { 1 });
        } else {
            let scroll = ui.scroll - f32::from(delta) * 0.5;
            ui.scroll_to(scroll);
            ui.hover(x, y);
        }
        invalidate(hwnd);
    }

    fn resized(&self, hwnd: HWND, dpi: u32) {
        let mut area = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut area) }.is_err() || area.right <= 0 || area.bottom <= 0
        {
            return;
        }
        self.ui.borrow_mut().relayout(
            dpi,
            dips(area.right, dpi),
            dips(area.bottom, dpi),
            &self.graphics,
            self.settings.borrow().current().0,
        );
        let mut target = self.render_target.borrow_mut();
        if let Some(current) = target.as_ref() {
            let size = D2D_SIZE_U {
                width: area.right as u32,
                height: area.bottom as u32,
            };
            unsafe {
                current.SetDpi(dpi as f32, dpi as f32);
                if current.Resize(&size).is_err() {
                    *target = None;
                }
            }
        }
        invalidate(hwnd);
    }

    fn apply_theme(&self, hwnd: HWND) {
        let theme = Theme::system();
        self.mica.set(theme.apply_frame(hwnd));
        *self.theme.borrow_mut() = theme;
        let animate = theme::animations_enabled();
        self.animations.set(animate);
        if !animate {
            self.ui.borrow_mut().slide = None;
            let _ = unsafe { KillTimer(Some(hwnd), SLIDE_TIMER) };
        }
        invalidate(hwnd);
    }

    fn paint(&self, hwnd: HWND) -> Result<()> {
        let mut area = RECT::default();
        unsafe { GetClientRect(hwnd, &mut area)? };
        if area.right <= 0 || area.bottom <= 0 {
            return Ok(());
        }
        let ui = self.ui.borrow();
        let mut target = self.render_target.borrow_mut();
        if target.is_none() {
            *target = Some(self.graphics.window_target(
                hwnd,
                area.right as u32,
                area.bottom as u32,
                ui.dpi,
            )?);
        }
        let store = self.settings.borrow();
        let view = View {
            dpi: ui.dpi,
            mica: self.mica.get(),
            theme: &self.theme.borrow(),
            page: ui.page,
            layout: &ui.layout,
            config: store.current().0,
            scroll: ui.scroll,
            hot: ui.hot,
            focus: (ui.show_focus && self.active.get()).then_some(ui.focus),
            list: ui.list,
            slide: ui.slide.map(|slide| (slide.check, slide.position())),
            auxiliary_loaded: self.auxiliary.borrow().table().is_some(),
            dictionary: &self.dictionary.borrow(),
        };
        let result = self.graphics.draw(target.as_ref().unwrap(), &view);
        if result.is_err() {
            *target = None;
        }
        result
    }
}

fn invalidate(hwnd: HWND) {
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

fn dpi(hwnd: HWND) -> u32 {
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => 96,
        dpi => dpi,
    }
}

fn signed_point(lparam: LPARAM) -> POINT {
    POINT {
        x: i32::from(lparam.0 as i16),
        y: i32::from((lparam.0 >> 16) as i16),
    }
}

fn key_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(i32::from(key.0)) < 0 }
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            super::set_window_data(hwnd, create.lpCreateParams);
        }
        let form = super::window_data::<Form>(hwnd).as_ref();
        if let Some(form) = form {
            match message {
                WM_ACTIVATE => {
                    let active = wparam.0 as u16 != WA_INACTIVE as u16;
                    form.active.set(active);
                    if active {
                        form.reload(hwnd);
                    } else {
                        let mut ui = form.ui.borrow_mut();
                        ui.list = None;
                        ui.hot = Hot::default();
                    }
                    invalidate(hwnd);
                }
                ACTIVATE => {
                    form.reload(hwnd);
                    if let Some(page) = PageRequest::from_message(wparam).page() {
                        form.open_page(hwnd, page, false);
                        invalidate(hwnd);
                    }
                    bring_forward(hwnd);
                    return LRESULT(0);
                }
                WM_GETMINMAXINFO => {
                    let info = &mut *(lparam.0 as *mut MINMAXINFO);
                    let dpi = dpi(hwnd);
                    info.ptMinTrackSize.x = pixels(MIN_WIDTH, dpi);
                    info.ptMinTrackSize.y = pixels(MIN_HEIGHT, dpi);
                    return LRESULT(0);
                }
                WM_SIZE => form.resized(hwnd, dpi(hwnd)),
                WM_DPICHANGED => {
                    let rect = &*(lparam.0 as *const RECT);
                    let dpi = (wparam.0 & 0xffff) as u32;
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                    form.resized(hwnd, dpi);
                    if let Err(error) = form.update_icons(hwnd, dpi) {
                        form.paths
                            .report("settings-window-icon", Some(error.code()));
                    }
                    return LRESULT(0);
                }
                WM_SETTINGCHANGE
                | WM_SYSCOLORCHANGE
                | WM_THEMECHANGED
                | WM_DWMCOLORIZATIONCOLORCHANGED
                | WM_DWMCOMPOSITIONCHANGED => {
                    form.apply_theme(hwnd);
                }
                WM_KEYDOWN => {
                    if form.keyboard(
                        hwnd,
                        VIRTUAL_KEY(wparam.0 as u16),
                        key_down(VK_CONTROL),
                        key_down(VK_SHIFT),
                        lparam.0 & (1 << 30) != 0,
                    ) {
                        return LRESULT(0);
                    }
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    let point = signed_point(lparam);
                    let dpi = form.ui.borrow().dpi;
                    let (x, y) = (dips(point.x, dpi), dips(point.y, dpi));
                    match message {
                        WM_MOUSEMOVE => {
                            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            });
                            form.pointer_move(hwnd, x, y);
                        }
                        WM_LBUTTONDOWN => form.pointer_down(hwnd, x, y),
                        _ => form.pointer_up(hwnd, x, y),
                    }
                    return LRESULT(0);
                }
                WM_MOUSELEAVE => {
                    let mut ui = form.ui.borrow_mut();
                    ui.hot.target = None;
                    ui.hot.card = None;
                    if let Some(list) = &mut ui.list {
                        list.hovered = None;
                    }
                    invalidate(hwnd);
                    return LRESULT(0);
                }
                WM_CAPTURECHANGED | WM_CANCELMODE => {
                    let mut ui = form.ui.borrow_mut();
                    ui.pressed = None;
                    ui.dragging = None;
                    ui.hot.pressed = None;
                    if message == WM_CANCELMODE {
                        ui.list = None;
                    }
                    invalidate(hwnd);
                }
                WM_MOUSEWHEEL => {
                    form.wheel(hwnd, (wparam.0 >> 16) as i16, signed_point(lparam));
                    return LRESULT(0);
                }
                WM_TIMER if wparam.0 == SLIDE_TIMER => {
                    let mut ui = form.ui.borrow_mut();
                    if ui.slide.is_none_or(|slide| slide.linear() >= 1.0) {
                        ui.slide = None;
                        let _ = KillTimer(Some(hwnd), SLIDE_TIMER);
                    }
                    invalidate(hwnd);
                    return LRESULT(0);
                }
                WM_PAINT => {
                    let mut paint = PAINTSTRUCT::default();
                    BeginPaint(hwnd, &mut paint);
                    let result = form.paint(hwnd);
                    let _ = EndPaint(hwnd, &paint);
                    if let Err(error) = result {
                        if error.code() == D2DERR_RECREATE_TARGET {
                            invalidate(hwnd);
                        } else {
                            form.paths.report("settings-paint", Some(error.code()));
                        }
                    }
                    return LRESULT(0);
                }
                WM_ERASEBKGND => return LRESULT(1),
                WM_DESTROY => PostQuitMessage(0),
                WM_NCDESTROY => {
                    super::set_window_data(hwnd, ptr::null());
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<SettingsArguments> {
        SettingsArguments::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn settings_arguments_keep_the_default_or_select_the_guide() {
        assert_eq!(parse(&[]).unwrap(), SettingsArguments::default());
        for args in [&["--page", "guide"][..], &["--guide"]] {
            assert_eq!(parse(args).unwrap().page.page(), Some(Page::Guide));
        }
        for args in [&["--page", "unknown"][..], &["--page"], &["--unknown"]] {
            assert_eq!(parse(args).unwrap().page.page(), Some(Page::Input));
        }
    }

    #[test]
    fn page_selection_preserves_the_settings_path_option() {
        let path = r"C:\Temp Folder\settings.json";
        assert_eq!(
            parse(&["--settings", path, "--page", "guide"]).unwrap(),
            SettingsArguments {
                path: Some(path.into()),
                page: PageRequest::Guide
            }
        );
        assert_eq!(
            parse(&["--page", "--settings", path]).unwrap(),
            SettingsArguments {
                path: Some(path.into()),
                page: PageRequest::Input
            }
        );
        assert!(parse(&["--settings"]).is_err());
        assert!(parse(&["--settings", path, "--settings", path]).is_err());
    }

    #[test]
    fn activation_forwards_the_requested_page_to_the_existing_window() {
        for (request, expected) in [
            (PageRequest::Current, None),
            (PageRequest::Input, Some(Page::Input)),
            (PageRequest::Guide, Some(Page::Guide)),
        ] {
            assert_eq!(
                PageRequest::from_message(WPARAM(request as usize)).page(),
                expected
            );
        }
    }
}
