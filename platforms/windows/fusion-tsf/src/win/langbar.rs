mod flyout;
mod popup_menu;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::ptr;
use std::rc::{Rc, Weak};
use std::sync::Once;

use fusion_core::{Language, ranking::MemoryErrorCode};
use windows::Win32::Foundation::{E_FAIL, E_POINTER, HINSTANCE, POINT, RECT};
use windows::Win32::System::Ole::{
    CONNECT_E_ADVISELIMIT, CONNECT_E_CANNOTCONNECT, CONNECT_E_NOCONNECTION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, HICON, IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONQUESTION, MB_SETFOREGROUND,
    MB_YESNO, MessageBoxW,
};
use windows::core::{BOOL, BSTR, GUID, HSTRING, IUnknown, Interface, Ref, Result, implement, w};

use crate::menu::{Action, Item, Menu, MenuItem};
use crate::settings::PunctuationSetting;

use super::dialogs::{self, launch};
use super::memory_status::{export_summary, import_summary, issue_text};
use super::popup::theme::taskbar_prefers_dark;
use super::service::Runtime;
use super::{
    CLSID, ModuleRef, NAME, boundary, install_root, log_error, module_handle, module_path,
    note_error,
};

pub struct LanguageBar {
    manager: ITfLangBarItemMgr,
    item: ITfLangBarItemButton,
    indicator: Rc<Indicator>,
}

impl LanguageBar {
    pub fn attach(manager: &ITfThreadMgr, runtime: &Rc<Runtime>) -> Result<Self> {
        let manager: ITfLangBarItemMgr = manager.cast()?;
        let (item, indicator) = create(Rc::downgrade(runtime));
        unsafe { manager.AddItem(&item)? };
        Ok(Self {
            manager,
            item,
            indicator,
        })
    }

    pub fn indicator(&self) -> Rc<Indicator> {
        self.indicator.clone()
    }
}

impl Drop for LanguageBar {
    fn drop(&mut self) {
        let _ = boundary("remove-language-bar-item", || unsafe {
            self.manager.RemoveItem(&self.item)
        });
        self.indicator.detach();
    }
}

#[derive(Default)]
pub struct Indicator {
    forced: Cell<Option<Language>>,
    punctuation: Cell<PunctuationSetting>,
    english: Cell<bool>,
    incognito: Cell<bool>,
    memory_error: Cell<Option<MemoryErrorCode>>,
    hidden: Cell<bool>,
    // The taskbar mode the current icon was drawn for.
    taskbar_dark: Cell<bool>,
    sink: RefCell<Option<(u32, ITfLangBarItemSink)>>,
    next_cookie: Cell<u32>,
}

impl Indicator {
    pub fn update_memory(&self, error: Option<MemoryErrorCode>) {
        if self.memory_error.replace(error) != error {
            self.notify(TF_LBI_ICON | TF_LBI_TEXT | TF_LBI_TOOLTIP);
        }
    }

    pub fn update_mode(
        &self,
        forced: Option<Language>,
        punctuation: PunctuationSetting,
        english: bool,
        incognito: bool,
    ) {
        let old_forced = self.forced.replace(forced);
        let old_punctuation = self.punctuation.replace(punctuation);
        let old_english = self.english.replace(english);
        let old_incognito = self.incognito.replace(incognito);
        // Mode updates follow focus and key handling, so a switch between the light
        // and dark taskbar is picked up without listening for theme messages.
        let theme_changed = self.taskbar_dark.get() != taskbar_prefers_dark();
        if old_forced != forced
            || old_punctuation != punctuation
            || old_english != english
            || old_incognito != incognito
            || theme_changed
        {
            self.notify(TF_LBI_ICON | TF_LBI_TEXT | TF_LBI_TOOLTIP);
        }
    }

    fn notify(&self, flags: u32) {
        let sink = self.sink.borrow().as_ref().map(|(_, sink)| sink.clone());
        if let Some(sink) = sink {
            note_error("language-bar-update", unsafe { sink.OnUpdate(flags) });
        }
    }

    fn detach(&self) {
        flyout::dismiss(Some(self));
        let previous = self.sink.borrow_mut().take();
        drop(previous);
    }

    fn text(&self) -> &'static str {
        match self.icon_language() {
            Some(Language::Chinese) => "中",
            Some(Language::Japanese) => "日",
            Some(Language::English) => "英",
            _ => "自动",
        }
    }

    fn icon_language(&self) -> Option<Language> {
        if self.english.get() {
            Some(Language::English)
        } else {
            self.forced.get()
        }
    }

    fn fullwidth(&self) -> bool {
        !self.english.get() && self.punctuation.get() == PunctuationSetting::AlwaysFullwidth
    }
}

#[implement(ITfLangBarItemButton, ITfSource, Agile = false)]
struct LanguageButton {
    runtime: Weak<Runtime>,
    indicator: Rc<Indicator>,
    menu: RefCell<Option<Menu>>,
    _module: ModuleRef,
}

fn create(runtime: Weak<Runtime>) -> (ITfLangBarItemButton, Rc<Indicator>) {
    let button = LanguageButton::new(runtime);
    let indicator = button.indicator.clone();
    (button.into(), indicator)
}

impl LanguageButton {
    fn new(runtime: Weak<Runtime>) -> Self {
        Self {
            runtime,
            indicator: Rc::new(Indicator::default()),
            menu: RefCell::new(None),
            _module: ModuleRef::new(),
        }
    }

    fn menu_model(&self) -> Menu {
        let runtime = self.runtime.upgrade();
        let config = runtime
            .as_ref()
            .map_or_else(Default::default, Runtime::menu_config);
        Menu::new(
            &config,
            self.indicator.memory_error.get(),
            config.keys.english_mode,
        )
    }

    fn dispatch_selection(&self, action: Option<Action>) -> Result<()> {
        if let (Some(runtime), Some(action)) = (self.runtime.upgrade(), action) {
            dispatch(&runtime, action)?;
        }
        Ok(())
    }

    fn on_click(
        &self,
        click: TfLBIClick,
        point: POINT,
        area: Option<RECT>,
        popup: impl FnOnce(POINT, Option<RECT>) -> Result<()>,
    ) -> Result<()> {
        static LEFT: Once = Once::new();
        static RIGHT: Once = Once::new();
        if matches!(click, TF_LBI_CLK_LEFT | TF_LBI_CLK_RIGHT) && flyout::dismiss(None) {
            return Ok(());
        }
        match click {
            TF_LBI_CLK_LEFT => {
                LEFT.call_once(|| log_error("langbar-click-left", None));
                if let Some(runtime) = self.runtime.upgrade() {
                    runtime.toggle_english(None)?;
                }
            }
            TF_LBI_CLK_RIGHT => {
                RIGHT.call_once(|| log_error("langbar-click-right", None));
                popup(point, area)?;
            }
            _ => {}
        }
        Ok(())
    }
}

impl ITfLangBarItem_Impl for LanguageButton_Impl {
    fn GetInfo(&self, info: *mut TF_LANGBARITEMINFO) -> Result<()> {
        boundary("LanguageBarGetInfo", || {
            if info.is_null() {
                return Err(E_POINTER.into());
            }
            let mut value = TF_LANGBARITEMINFO {
                clsidService: CLSID,
                // Modern input indicators look up the mode item by this system-defined GUID.
                guidItem: GUID_LBI_INPUTMODE,
                // Taskbar clicks use OnClick; the classic split button keeps its menu arrow.
                dwStyle: TF_LBI_STYLE_BTN_BUTTON
                    | TF_LBI_STYLE_BTN_MENU
                    | TF_LBI_STYLE_SHOWNINTRAY
                    | TF_LBI_STYLE_TEXTCOLORICON
                    | TF_LBI_STYLE_HIDDENSTATUSCONTROL,
                ..Default::default()
            };
            for (target, unit) in value.szDescription.iter_mut().zip(NAME.encode_utf16()) {
                *target = unit;
            }
            unsafe { info.write(value) };
            Ok(())
        })
    }

    fn GetStatus(&self) -> Result<u32> {
        boundary("LanguageBarGetStatus", || {
            Ok(if self.indicator.hidden.get() {
                TF_LBI_STATUS_HIDDEN
            } else {
                0
            })
        })
    }

    fn Show(&self, show: BOOL) -> Result<()> {
        boundary("LanguageBarShow", || {
            let hidden = !show.as_bool();
            if self.indicator.hidden.replace(hidden) != hidden {
                self.indicator.notify(TF_LBI_STATUS);
            }
            Ok(())
        })
    }

    fn GetTooltipString(&self) -> Result<BSTR> {
        boundary("LanguageBarGetTooltipString", || {
            let privacy = if self.indicator.incognito.get() {
                " · 无痕模式"
            } else {
                ""
            };
            let warning = if self.indicator.memory_error.get().is_some() {
                " · 学习记录没能保存"
            } else {
                ""
            };
            if self.indicator.english.get() {
                return Ok(BSTR::from(format!(
                    "{NAME} · 英文直输 · 标点用半角{privacy}{warning}"
                )));
            }
            Ok(BSTR::from(format!(
                "{NAME} · {} · 标点{}{privacy}{warning}",
                self.indicator.text(),
                if self.indicator.fullwidth() {
                    "总是全角"
                } else {
                    "跟着语言"
                },
            )))
        })
    }
}

impl ITfLangBarItemButton_Impl for LanguageButton_Impl {
    fn OnClick(&self, click: TfLBIClick, point: &POINT, area: *const RECT) -> Result<()> {
        boundary("LanguageBarOnClick", || {
            self.on_click(
                click,
                *point,
                unsafe { area.as_ref() }.copied(),
                |point, area| {
                    flyout::show(self.runtime.clone(), self.indicator.clone(), point, area);
                    Ok(())
                },
            )
        })
    }

    fn InitMenu(&self, menu: Ref<ITfMenu>) -> Result<()> {
        boundary("LanguageBarInitMenu", || {
            static INIT: Once = Once::new();
            INIT.call_once(|| log_error("langbar-init-menu", None));
            let model = self.menu_model();
            add_items(menu.ok()?, &model.items)?;
            self.menu.replace(Some(model));
            Ok(())
        })
    }

    fn OnMenuSelect(&self, id: u32) -> Result<()> {
        boundary("LanguageBarOnMenuSelect", || {
            let action = self.menu.borrow().as_ref().and_then(|menu| menu.action(id));
            self.dispatch_selection(action)
        })
    }

    fn GetIcon(&self) -> Result<HICON> {
        boundary("LanguageBarGetIcon", || {
            let dark = taskbar_prefers_dark();
            self.indicator.taskbar_dark.set(dark);
            mode_icon(
                self.indicator.icon_language(),
                self.indicator.fullwidth(),
                self.indicator.incognito.get(),
                self.indicator.memory_error.get().is_some(),
                dark,
            )
        })
    }

    fn GetText(&self) -> Result<BSTR> {
        boundary("LanguageBarGetText", || {
            let text = self.indicator.text();
            let punctuation = if self.indicator.fullwidth() { "." } else { "" };
            let warning = if self.indicator.memory_error.get().is_some() {
                "!"
            } else {
                ""
            };
            Ok(BSTR::from(format!("{text}{punctuation}{warning}")))
        })
    }
}

impl ITfSource_Impl for LanguageButton_Impl {
    fn AdviseSink(&self, iid: *const GUID, sink: Ref<IUnknown>) -> Result<u32> {
        boundary("LanguageBarAdviseSink", || {
            if *unsafe { iid.as_ref() }.ok_or(E_POINTER)? != ITfLangBarItemSink::IID {
                return Err(CONNECT_E_CANNOTCONNECT.into());
            }
            let sink = sink
                .ok()?
                .cast::<ITfLangBarItemSink>()
                .map_err(|_| CONNECT_E_CANNOTCONNECT)?;
            let mut connection = self.indicator.sink.borrow_mut();
            if connection.is_some() {
                return Err(CONNECT_E_ADVISELIMIT.into());
            }
            let cookie = self.indicator.next_cookie.get().wrapping_add(1).max(1);
            self.indicator.next_cookie.set(cookie);
            *connection = Some((cookie, sink));
            Ok(cookie)
        })
    }

    fn UnadviseSink(&self, cookie: u32) -> Result<()> {
        boundary("LanguageBarUnadviseSink", || {
            if self
                .indicator
                .sink
                .borrow()
                .as_ref()
                .is_none_or(|(id, _)| *id != cookie)
            {
                return Err(CONNECT_E_NOCONNECTION.into());
            }
            self.indicator.detach();
            Ok(())
        })
    }
}

fn add_items(menu: &ITfMenu, items: &[Item]) -> Result<()> {
    for item in items {
        let (id, text, flags, children) = match item.presentation() {
            MenuItem::Submenu(text, children) => (0, text, TF_LBMENUF_SUBMENU, Some(children)),
            MenuItem::Separator => (0, "", TF_LBMENUF_SEPARATOR, None),
            MenuItem::Entry(entry) => {
                let flags = (u32::from(entry.checked) * TF_LBMENUF_CHECKED)
                    | (u32::from(entry.radio) * TF_LBMENUF_RADIOCHECKED)
                    | (u32::from(entry.disabled) * TF_LBMENUF_GRAYED);
                (entry.id, entry.text, flags, None)
            }
        };
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut submenu = None;
        unsafe {
            menu.AddMenuItem(
                id,
                flags,
                Default::default(),
                Default::default(),
                &text,
                if flags == TF_LBMENUF_SUBMENU {
                    &mut submenu
                } else {
                    ptr::null_mut()
                },
            )?;
        }
        if let Some(children) = children {
            add_items(&submenu.ok_or(E_FAIL)?, children)?;
        }
    }
    Ok(())
}

fn dispatch(runtime: &Rc<Runtime>, action: Action) -> Result<()> {
    match action {
        Action::Edit(edit) => runtime.save_setting(edit)?,
        Action::InputMode(english) => {
            if runtime.menu_config().keys.english_mode != english {
                runtime.toggle_english(None)?;
            }
        }
        Action::OpenSettingsWindow | Action::OpenUsageGuide => {
            if let Err(error) =
                super::settings_window::launch_from_menu(action == Action::OpenUsageGuide)
            {
                log_error("settings-window-launch", Some(error.code()));
                notice("无法打开设置窗口。请检查输入法安装是否完整。", true);
            }
        }
        Action::ExportMemory | Action::ImportMemory | Action::ClearMemory | Action::RetryMemory => {
            if let Err(error) = dispatch_memory(runtime, action) {
                log_error("memory-menu", Some(error.code()));
                notice("无法打开词库操作对话框。", true);
            }
        }
        Action::About => {
            let (path, loaded) = runtime.dictionary_status();
            let directory = path.as_deref().map_or("未知".into(), Path::to_string_lossy);
            let status = if loaded {
                "加载成功"
            } else {
                "加载失败"
            };
            let message = HSTRING::from(format!(
                "{NAME} {}\n许可证：GNU GPL-3.0-only\n词典：{status}\n词典目录：{directory}\n\n打开「第三方声明」？",
                env!("CARGO_PKG_VERSION"),
            ));
            let title = HSTRING::from(format!("关于{NAME}"));
            let answer = unsafe {
                let owner = GetActiveWindow();
                MessageBoxW(
                    (!owner.0.is_null()).then_some(owner),
                    &message,
                    &title,
                    MB_YESNO | MB_DEFBUTTON2 | MB_ICONINFORMATION | MB_SETFOREGROUND,
                )
            };
            if answer.0 == 0 {
                return Err(windows::core::Error::from_thread());
            }
            if answer == IDYES {
                let module = module_path()?;
                let path = install_root(&module)
                    .ok_or(E_FAIL)?
                    .join("THIRD_PARTY_NOTICES.md");
                if !path.is_file() || launch("System32/notepad.exe", &path).is_err() {
                    notice("无法打开第三方声明。请检查输入法安装目录。", true);
                }
            }
        }
    }
    Ok(())
}

fn dispatch_memory(runtime: &Rc<Runtime>, action: Action) -> Result<()> {
    if action != Action::RetryMemory && runtime.menu_config().keys.incognito {
        return Ok(());
    }
    match action {
        Action::ExportMemory => {
            if let Some(path) = memory_file_dialog(true)? {
                let report =
                    runtime.memory_menu(|memory| memory.export_tsv_report(&path), false)?;
                if let Some(issue) = report.error {
                    notice(&format!("导出失败。{}。", issue_text(issue)), true);
                } else {
                    notice(&export_summary(report.written), false);
                }
            }
        }
        Action::ImportMemory => {
            if let Some(path) = memory_file_dialog(false)? {
                let report = runtime.memory_menu(|memory| memory.import_tsv_report(&path), true)?;
                if let Some(issue) = report.error {
                    notice(&format!("导入失败。{}。", issue_text(issue)), true);
                } else {
                    notice(&import_summary(report), false);
                }
            }
        }
        Action::RetryMemory => {
            if let Err(issue) = runtime.memory_menu(
                fusion_core::ranking::RankingMemory::retry_persistence,
                false,
            )? {
                notice(&format!("重试失败。{}。", issue_text(issue)), true);
            }
        }
        Action::ClearMemory => {
            let owner = unsafe { GetActiveWindow() };
            let title = HSTRING::from(NAME);
            let answer = unsafe {
                MessageBoxW(
                    (!owner.0.is_null()).then_some(owner),
                    w!("确定清除本机所有应用共享的选词记录和用户词吗？此操作无法撤销。"),
                    &title,
                    MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION | MB_SETFOREGROUND,
                )
            };
            if answer.0 == 0 {
                return Err(windows::core::Error::from_thread());
            }
            if answer == IDYES
                && let Err(error) =
                    runtime.memory_menu(fusion_core::ranking::RankingMemory::clear, true)?
            {
                let status = runtime.memory_error();
                let reason = status.map_or_else(|| error.to_string(), issue_text);
                notice(&format!("清除失败。{reason}。"), true);
            }
        }
        _ => unreachable!("only memory commands use this dispatcher"),
    }
    Ok(())
}

fn notice(message: &str, failed: bool) {
    dialogs::notice(unsafe { GetActiveWindow() }, message, failed);
}

fn memory_file_dialog(save: bool) -> Result<Option<PathBuf>> {
    let title = if save {
        w!("导出词库")
    } else {
        w!("导入词库")
    };
    dialogs::file_dialog(
        unsafe { GetActiveWindow() },
        save,
        title,
        w!("融合输入法词库 (*.tsv)\0*.tsv\0\0"),
        w!("tsv"),
    )
}

pub(super) fn mode_icon(
    forced: Option<Language>,
    fullwidth: bool,
    incognito: bool,
    memory_warning: bool,
    dark_taskbar: bool,
) -> Result<HICON> {
    let (and_mask, xor_bitmap) =
        icon_bits(forced, fullwidth, incognito, memory_warning, dark_taskbar);
    unsafe {
        CreateIcon(
            Some(HINSTANCE(module_handle()?.0)),
            16,
            16,
            1,
            32,
            and_mask.as_ptr(),
            xor_bitmap.as_ptr(),
        )
    }
}

fn icon_bits(
    forced: Option<Language>,
    fullwidth: bool,
    incognito: bool,
    memory_warning: bool,
    dark_taskbar: bool,
) -> ([u8; 32], [u8; 16 * 16 * 4]) {
    // Center a 12x12 glyph in a 16x16 icon: black on a light taskbar, white on a dark one.
    // Supply both color and mask bitmaps for the language bar. The shell owns the handle.
    let ink: [u8; 4] = if dark_taskbar {
        [0xff, 0xff, 0xff, 0xff]
    } else {
        [0x00, 0x00, 0x00, 0xff]
    };
    let glyph: [u16; 12] = match forced {
        Some(Language::Chinese) => [
            0x060, 0x060, 0x7fe, 0x666, 0x666, 0x666, 0x7fe, 0x060, 0x060, 0x060, 0x060, 0x060,
        ],
        Some(Language::Japanese) => [
            0x3fc, 0x304, 0x304, 0x304, 0x304, 0x3fc, 0x304, 0x304, 0x304, 0x304, 0x3fc, 0x304,
        ],
        Some(Language::English) => [
            0x18c, 0xfff, 0x18c, 0x060, 0x3fc, 0x264, 0x264, 0xfff, 0x060, 0x0f0, 0x19c, 0xe07,
        ],
        _ => [
            0x060, 0x0c0, 0x3fc, 0x304, 0x304, 0x3fc, 0x304, 0x304, 0x3fc, 0x304, 0x3fc, 0x304,
        ],
    };
    let mut and_mask = [0xff; 32];
    let mut xor_bitmap = [0; 16 * 16 * 4];
    for (row, bits) in glyph.into_iter().enumerate() {
        let offset = (row + 2) * 2;
        and_mask[offset..offset + 2].copy_from_slice(&(!(bits << 2)).to_be_bytes());
        for column in 0..12 {
            if bits & (1 << (11 - column)) != 0 {
                let pixel = ((row + 2) * 16 + column + 2) * 4;
                xor_bitmap[pixel..pixel + 4].copy_from_slice(&ink);
            }
        }
    }
    if fullwidth {
        for row in 14..16 {
            and_mask[row * 2 + 1] &= !0b11;
            for column in 14..16 {
                let pixel = (row * 16 + column) * 4;
                xor_bitmap[pixel..pixel + 4].copy_from_slice(&ink);
            }
        }
    }
    if incognito {
        for (row, columns) in [(0, 13..16), (1, 13..16), (2, 14..15)] {
            for column in columns {
                and_mask[row * 2 + 1] &= !(0x80 >> (column - 8));
                let pixel = (row * 16 + column) * 4;
                xor_bitmap[pixel..pixel + 4].copy_from_slice(&[0xc0, 0x52, 0x30, 0xff]);
            }
        }
    }
    if memory_warning {
        for row in 8..16 {
            for column in 0..5 {
                and_mask[row * 2] &= !(0x80 >> column);
                let pixel = (row * 16 + column) * 4;
                let color = if column == 2 && matches!(row, 9..=12 | 14) {
                    [0xff, 0xff, 0xff, 0xff]
                } else {
                    [0x15, 0x35, 0xbe, 0xff]
                };
                xor_bitmap[pixel..pixel + 4].copy_from_slice(&color);
            }
        }
    }
    (and_mask, xor_bitmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_glyph_contrasts_with_the_taskbar() {
        // The first glyph row (0x060) of automatic mode is icon row 2; column 5 lands at 7.
        let pixel = (2 * 16 + 7) * 4;
        let (mask, light) = icon_bits(None, true, false, false, false);
        assert_eq!(mask[4..6], (!(0x060u16 << 2)).to_be_bytes());
        assert_eq!(light[pixel..pixel + 4], [0, 0, 0, 0xff]);
        let (_, dark) = icon_bits(None, true, false, false, true);
        assert_eq!(dark[pixel..pixel + 4], [0xff, 0xff, 0xff, 0xff]);
        // The full-width dot uses the same ink as the glyph.
        let dot = (15 * 16 + 15) * 4;
        assert_eq!(light[dot..dot + 4], [0, 0, 0, 0xff]);
        assert_eq!(dark[dot..dot + 4], [0xff, 0xff, 0xff, 0xff]);
        // Transparent pixels stay transparent in both modes.
        assert_eq!(dark[..4], [0, 0, 0, 0]);
    }
    use crate::settings::{Edit, ShiftToggle, tests::Scratch};
    use windows::Win32::Graphics::Gdi::{DeleteObject, HBITMAP, HGDIOBJ};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
    use windows::core::{ComObject, OutRef, PCWSTR};

    struct ComApartment;

    impl ComApartment {
        fn new() -> Self {
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }.unwrap();
            Self
        }
    }

    impl Drop for ComApartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    #[implement(ITfLangBarItemSink, Agile = false)]
    struct Sink(Rc<Cell<u32>>);

    impl ITfLangBarItemSink_Impl for Sink_Impl {
        fn OnUpdate(&self, flags: u32) -> Result<()> {
            boundary("test-language-bar-update", || {
                self.0.set(flags);
                Ok(())
            })
        }
    }

    type Items = Rc<RefCell<Vec<(String, u32, u32)>>>;

    #[implement(ITfMenu, Agile = false)]
    struct TestMenu(Items);

    impl ITfMenu_Impl for TestMenu_Impl {
        fn AddMenuItem(
            &self,
            id: u32,
            flags: u32,
            _: HBITMAP,
            _: HBITMAP,
            text: &PCWSTR,
            len: u32,
            submenu: OutRef<ITfMenu>,
        ) -> Result<()> {
            boundary("test-language-bar-menu-item", || {
                let text = String::from_utf16_lossy(unsafe {
                    std::slice::from_raw_parts(text.as_ptr(), len as usize)
                });
                self.0.borrow_mut().push((text, flags, id));
                if flags == TF_LBMENUF_SUBMENU {
                    submenu.write(Some(TestMenu(self.0.clone()).into()))?;
                }
                Ok(())
            })
        }
    }

    #[test]
    fn left_click_toggles_runtime_and_persisted_english_even_when_shift_is_disabled() {
        let _com = ComApartment::new();
        let scratch = Scratch::new();
        let mut settings = scratch.store();
        settings.save(Edit::ShiftToggle(ShiftToggle::Off)).unwrap();
        let file = settings.ensure_file().unwrap();
        let runtime = Runtime::for_language_bar_test(file.parent().unwrap()).unwrap();
        let (button, _) = create(Rc::downgrade(&runtime));
        for english in [true, false] {
            unsafe { button.OnClick(TF_LBI_CLK_LEFT, POINT::default(), ptr::null()) }.unwrap();
            assert_eq!(runtime.english_mode_for_test(), english);
            settings.refresh().unwrap();
            assert_eq!(settings.current().0.keys.english_mode, english);
        }
    }

    #[test]
    fn right_click_refreshes_menu_and_dispatches_selection_like_classic_language_bar() {
        let _com = ComApartment::new();
        let scratch = Scratch::new();
        let mut settings = scratch.store();
        scratch.external_save(r#"{"scheme":"quanpin"}"#, 1);
        let file = settings.ensure_file().unwrap();
        let runtime = Runtime::for_language_bar_test(file.parent().unwrap()).unwrap();
        let object = ComObject::new(LanguageButton::new(Rc::downgrade(&runtime)));
        let button: ITfLangBarItemButton = object.to_interface();
        let items = Items::default();
        let menu: ITfMenu = TestMenu(items.clone()).into();
        unsafe { button.InitMenu(&menu) }.unwrap();
        let classic_id = items
            .borrow()
            .iter()
            .find(|(text, _, _)| text == "微软双拼")
            .unwrap()
            .2;

        scratch.external_save(r#"{"scheme":"weiruan"}"#, 1);
        let point = POINT { x: 45, y: 78 };
        object.on_click(TF_LBI_CLK_RIGHT, point, None, |clicked, area| {
            let model = object.menu_model();
            assert_eq!((clicked.x, clicked.y), (point.x, point.y));
            assert!(area.is_none());
            assert!(model.items.iter().any(|item| matches!(item.presentation(), MenuItem::Entry(entry)
                if entry.text == "设置…" && model.action(entry.id) == Some(Action::OpenSettingsWindow))));
            let choices = model.items.iter().find_map(|item| match item.presentation() {
                MenuItem::Submenu("拼音方案", children) => Some(children),
                _ => None,
            }).unwrap();
            assert!(choices.iter().any(|item| matches!(item.presentation(), MenuItem::Entry(entry)
                if entry.text == "微软双拼" && entry.radio && entry.id == classic_id)));
            let id = choices.iter().find_map(|item| match item.presentation() {
                MenuItem::Entry(entry) if entry.text == "小鹤双拼" => Some(entry.id),
                _ => None,
            }).expect("Xiaohe command");
            object.dispatch_selection(model.action(id))
        }).unwrap();
        settings.refresh().unwrap();
        assert_eq!(settings.current().0.scheme(), "xiaohe");

        object
            .on_click(TF_LBI_CLK_RIGHT, point, None, |_, _| Ok(()))
            .unwrap();
        settings.refresh().unwrap();
        assert_eq!(settings.current().0.scheme(), "xiaohe");

        unsafe { button.OnMenuSelect(classic_id) }.unwrap();
        settings.refresh().unwrap();
        assert_eq!(settings.current().0.scheme(), "weiruan");
    }

    #[test]
    fn unregistered_button_supports_tsf_interfaces_menu_updates_and_release() {
        let (button, indicator) = create(Weak::new());
        let item = button.cast::<ITfLangBarItem>().unwrap();
        let source = button.cast::<ITfSource>().unwrap();
        let updates = Rc::new(Cell::new(0));
        let sink: ITfLangBarItemSink = Sink(updates.clone()).into();
        let items = Items::default();
        let menu: ITfMenu = TestMenu(items.clone()).into();
        unsafe {
            let mut info = TF_LANGBARITEMINFO::default();
            item.GetInfo(&mut info).unwrap();
            assert_eq!(info.clsidService, CLSID);
            assert_eq!(info.guidItem, GUID_LBI_INPUTMODE);
            assert_ne!(info.dwStyle & TF_LBI_STYLE_BTN_BUTTON, 0);
            assert_ne!(info.dwStyle & TF_LBI_STYLE_BTN_MENU, 0);
            assert_eq!(item.GetStatus().unwrap(), 0);
            let cookie = source.AdviseSink(&ITfLangBarItemSink::IID, &sink).unwrap();
            item.Show(false).unwrap();
            assert_eq!(item.GetStatus().unwrap(), TF_LBI_STATUS_HIDDEN);
            assert_eq!(updates.get(), TF_LBI_STATUS);
            item.Show(true).unwrap();

            // Before the service syncs, the indicator shows the default: always full width.
            assert_eq!(button.GetText().unwrap().to_string(), "自动.");
            let icon = button.GetIcon().unwrap();
            let mut icon_info = ICONINFO::default();
            GetIconInfo(icon, &mut icon_info).unwrap();
            let has_both_bitmaps =
                !icon_info.hbmColor.0.is_null() && !icon_info.hbmMask.0.is_null();
            let _ = DeleteObject(HGDIOBJ(icon_info.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(icon_info.hbmMask.0));
            DestroyIcon(icon).unwrap();
            assert!(has_both_bitmaps);
            for (mode, text) in [
                (Some(Language::Chinese), "中"),
                (Some(Language::Japanese), "日"),
                (Some(Language::English), "英"),
                (None, "自动"),
            ] {
                updates.set(0);
                indicator.update_mode(mode, PunctuationSetting::FollowLanguage, false, false);
                assert_eq!(updates.get(), TF_LBI_ICON | TF_LBI_TEXT | TF_LBI_TOOLTIP);
                assert_eq!(button.GetText().unwrap().to_string(), text);
                DestroyIcon(button.GetIcon().unwrap()).unwrap();
            }
            indicator.update_mode(None, PunctuationSetting::AlwaysFullwidth, false, true);
            assert_eq!(button.GetText().unwrap().to_string(), "自动.");
            assert!(
                item.GetTooltipString()
                    .unwrap()
                    .to_string()
                    .contains("总是全角")
            );
            assert!(
                item.GetTooltipString()
                    .unwrap()
                    .to_string()
                    .contains("无痕模式")
            );
            DestroyIcon(button.GetIcon().unwrap()).unwrap();
            indicator.update_mode(None, PunctuationSetting::AlwaysFullwidth, true, false);
            assert_eq!(button.GetText().unwrap().to_string(), "英");
            assert!(
                item.GetTooltipString()
                    .unwrap()
                    .to_string()
                    .contains("英文直输")
            );
            DestroyIcon(button.GetIcon().unwrap()).unwrap();
            source.UnadviseSink(cookie).unwrap();
            updates.set(0);
            indicator.update_mode(
                Some(Language::Japanese),
                PunctuationSetting::FollowLanguage,
                false,
                false,
            );
            assert_eq!(updates.get(), 0);

            button.InitMenu(&menu).unwrap();
            let items = items.borrow();
            assert!(
                items
                    .iter()
                    .any(|(text, flags, id)| text == "设置…" && *flags == 0 && *id != 0)
            );
            for name in ["输入模式", "拼音方案", "语言", "词库"] {
                assert!(
                    items
                        .iter()
                        .any(|(text, flags, _)| text == name && *flags == TF_LBMENUF_SUBMENU)
                );
            }
            assert!(
                items
                    .iter()
                    .any(|(text, flags, _)| text == "全拼" && flags & TF_LBMENUF_RADIOCHECKED != 0)
            );
            assert!(
                items
                    .iter()
                    .any(|(text, flags, _)| text == "更多方案…" && *flags == 0)
            );
            for removed in [
                "模糊音",
                "辅助码",
                "候选字号",
                "标点",
                "Shift 切换中英文",
                "打开设置文件",
                "打开日志目录",
            ] {
                assert!(items.iter().all(|(text, _, _)| text != removed));
            }
            assert!(items.iter().any(|(text, flags, id)| text == "中文"
                && *flags == (TF_LBMENUF_CHECKED | TF_LBMENUF_GRAYED)
                && *id == 0));
            for name in ["日语", "英文"] {
                assert!(items.iter().any(|(text, flags, id)| text == name
                    && *flags == TF_LBMENUF_CHECKED
                    && *id != 0));
            }
            button.OnMenuSelect(0).unwrap(); // The service is inactive and has no disk state.
            // Other unit tests can hold their own DLL references concurrently.
            let button_indicator = Rc::downgrade(&indicator);
            drop(indicator);
            assert!(button_indicator.upgrade().is_some());
            drop((button, item, source));
            assert!(button_indicator.upgrade().is_none());
        }
    }

    #[test]
    fn persistence_warning_changes_the_tooltip_and_menu_until_recovery() {
        let (button, indicator) = create(Weak::new());
        let item = button.cast::<ITfLangBarItem>().unwrap();
        let items = Items::default();
        let menu: ITfMenu = TestMenu(items.clone()).into();
        indicator.update_memory(Some(MemoryErrorCode::LockTimeout));
        unsafe {
            assert_eq!(button.GetText().unwrap().to_string(), "自动.!");
            assert!(
                item.GetTooltipString()
                    .unwrap()
                    .to_string()
                    .contains("学习记录没能保存")
            );
            button.InitMenu(&menu).unwrap();
            assert!(items.borrow().iter().any(|(text, flags, id)| text
                == "学习记录没能保存：等待词库文件锁超时"
                && *flags == TF_LBMENUF_GRAYED
                && *id == 0));
            let retry = items
                .borrow()
                .iter()
                .find(|(text, _, _)| text == "重试")
                .cloned()
                .unwrap();
            assert_eq!(retry.1, 0);
            assert_ne!(retry.2, 0);
            indicator.update_memory(None);
            items.borrow_mut().clear();
            button.InitMenu(&menu).unwrap();
            assert_eq!(button.GetText().unwrap().to_string(), "自动.");
            assert!(
                items
                    .borrow()
                    .iter()
                    .all(|(text, _, _)| !text.contains("没能保存") && text != "重试")
            );
        }
    }
}
