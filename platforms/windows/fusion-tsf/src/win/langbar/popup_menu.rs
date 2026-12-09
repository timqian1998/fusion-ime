use std::mem::{forget, size_of};

use windows::Win32::Foundation::{
    E_FAIL, ERROR_SUCCESS, GetLastError, HWND, POINT, RECT, SetLastError,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PWSTR, Result, w};

use crate::menu::{Item, Menu, MenuItem};

use super::super::{log_error, note_error};
use super::flyout::Focus;

pub(super) fn show(model: &Menu, point: POINT, area: Option<RECT>) -> Option<u32> {
    let menu = match PopupMenu::new(&model.items) {
        Ok(menu) => menu,
        Err(error) => {
            log_error("langbar-create-popup-menu", Some(error.code()));
            return None;
        }
    };
    let owner = match PopupOwner::new() {
        Ok(owner) => owner,
        Err(error) => {
            log_error("langbar-create-popup-owner", Some(error.code()));
            return None;
        }
    };
    let (anchor, alignment, exclude) = placement(point, area, monitor_work_area(point));
    let previous = Focus::get();

    if !unsafe { SetForegroundWindow(owner.0) }.as_bool() {
        // SetForegroundWindow does not guarantee an extended Win32 error code.
        log_error("langbar-set-popup-foreground", Some(E_FAIL));
    }
    let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | alignment;
    let (selection, error) = unsafe {
        SetLastError(ERROR_SUCCESS);
        let selection = TrackPopupMenuEx(
            menu.0,
            flags.0,
            anchor.x,
            anchor.y,
            owner.0,
            exclude.as_ref().map(std::ptr::from_ref),
        );
        (selection.0 as u32, GetLastError())
    };
    // Post to this thread's queue so the wake-up survives destruction of the temporary owner.
    note_error("langbar-post-popup-null", unsafe {
        PostMessageW(None, WM_NULL, Default::default(), Default::default())
    });
    if selection == 0 && error != ERROR_SUCCESS {
        log_error("langbar-track-popup-menu", Some(error.to_hresult()));
    }
    previous.restore(owner.0);
    (selection != 0).then_some(selection)
}

fn placement(
    point: POINT,
    area: Option<RECT>,
    work: Option<RECT>,
) -> (POINT, TRACK_POPUP_MENU_FLAGS, Option<TPMPARAMS>) {
    let area = area.filter(|rect| rect.left < rect.right && rect.top < rect.bottom);
    let exclude = area.map(|rect| TPMPARAMS {
        cbSize: size_of::<TPMPARAMS>() as u32,
        rcExclude: rect,
    });
    let Some(work) = work else {
        return (point, TPM_LEFTALIGN | TPM_TOPALIGN, exclude);
    };
    let align_right = point.x >= work.left.midpoint(work.right);
    let align_bottom = point.y >= work.top.midpoint(work.bottom);
    let y = area.map_or(
        point.y,
        |rect| if align_bottom { rect.top } else { rect.bottom },
    );
    let anchor = POINT {
        x: point.x.clamp(work.left, work.right - 1),
        y: y.clamp(work.top, work.bottom),
    };
    let horizontal = if align_right {
        TPM_RIGHTALIGN
    } else {
        TPM_LEFTALIGN
    };
    let vertical = if align_bottom {
        TPM_BOTTOMALIGN
    } else {
        TPM_TOPALIGN
    };
    (anchor, horizontal | vertical | TPM_VERTICAL, exclude)
}

pub(super) fn monitor_work_area(point: POINT) -> Option<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST), &mut info) }
        .as_bool()
        .then_some(info.rcWork)
        .filter(|work| work.left < work.right && work.top < work.bottom)
}

struct PopupOwner(HWND);

impl PopupOwner {
    fn new() -> Result<Self> {
        // A hidden top-level tool window on the caller's thread, using the system window class.
        unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("Static"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        }
        .map(Self)
    }
}

impl Drop for PopupOwner {
    fn drop(&mut self) {
        note_error("langbar-destroy-popup-owner", unsafe {
            DestroyWindow(self.0)
        });
    }
}

struct PopupMenu(HMENU);

impl PopupMenu {
    fn new(items: &[Item]) -> Result<Self> {
        let menu = Self(unsafe { CreatePopupMenu()? });
        for (index, item) in items.iter().enumerate() {
            menu.insert(index as u32, item.presentation())?;
        }
        Ok(menu)
    }

    fn insert(&self, index: u32, item: MenuItem<'_>) -> Result<()> {
        let mut info = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE,
            ..Default::default()
        };
        let mut submenu = None;
        let label = match item {
            MenuItem::Separator => {
                info.fType = MFT_SEPARATOR;
                ""
            }
            MenuItem::Submenu(text, children) => {
                let child = Self::new(children)?;
                info.fMask |= MIIM_SUBMENU | MIIM_STRING;
                info.hSubMenu = child.0;
                submenu = Some(child);
                text
            }
            MenuItem::Entry(entry) => {
                info.fMask |= MIIM_ID | MIIM_STATE | MIIM_STRING;
                info.wID = entry.id;
                if entry.checked {
                    info.fState |= MFS_CHECKED;
                }
                if entry.radio {
                    info.fType |= MFT_RADIOCHECK;
                }
                if entry.disabled {
                    info.fState |= MFS_DISABLED;
                }
                entry.text
            }
        };
        let mut label: Vec<_> = label.encode_utf16().chain([0]).collect();
        info.dwTypeData = PWSTR(label.as_mut_ptr());
        unsafe { InsertMenuItemW(self.0, index, true, &info)? };
        // DestroyMenu on the parent now owns destruction of the entire subtree.
        forget(submenu);
        Ok(())
    }
}

impl Drop for PopupMenu {
    fn drop(&mut self) {
        note_error("langbar-destroy-popup-menu", unsafe { DestroyMenu(self.0) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::Mark;
    use windows::Win32::System::Threading::GetCurrentThreadId;

    #[test]
    fn native_menu_preserves_text_ids_submenus_and_states() {
        let command = |id, text, mark| Item::Command { id, text, mark };
        let menu = PopupMenu::new(&[
            command(1, "设置…", Mark::None),
            Item::Submenu(
                "拼音方案",
                vec![Item::Submenu(
                    "更多方案",
                    vec![
                        command(2, "单选", Mark::Radio),
                        command(3, "已勾选", Mark::Check),
                        command(4, "禁用且已勾选", Mark::DisabledCheck),
                    ],
                )],
            ),
            Item::Separator,
            Item::Status("词库状态".into()),
        ])
        .unwrap();

        let info = |menu, index| {
            let mut label = [0u16; 32];
            let mut item = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_ID | MIIM_FTYPE | MIIM_STATE | MIIM_SUBMENU | MIIM_STRING,
                dwTypeData: PWSTR(label.as_mut_ptr()),
                cch: label.len() as u32,
                ..Default::default()
            };
            unsafe { GetMenuItemInfoW(menu, index, true, &mut item) }.unwrap();
            (
                item,
                String::from_utf16(&label[..item.cch as usize]).unwrap(),
            )
        };
        let (settings, text) = info(menu.0, 0);
        assert_eq!((settings.wID, text.as_str()), (1, "设置…"));
        let (schemes, text) = info(menu.0, 1);
        assert_eq!(text, "拼音方案");
        let (more, text) = info(schemes.hSubMenu, 0);
        assert_eq!(text, "更多方案");
        for (index, id, label, kind, state) in [
            (0, 2, "单选", MFT_RADIOCHECK, MFS_CHECKED),
            (1, 3, "已勾选", MFT_STRING, MFS_CHECKED),
            (2, 4, "禁用且已勾选", MFT_STRING, MFS_DISABLED | MFS_CHECKED),
        ] {
            let (item, text) = info(more.hSubMenu, index);
            assert_eq!(
                (item.wID, text.as_str(), item.fType, item.fState),
                (id, label, kind, state)
            );
        }
        assert_eq!(info(menu.0, 2).0.fType, MFT_SEPARATOR);
        let (status, text) = info(menu.0, 3);
        assert_eq!(
            (status.wID, text.as_str(), status.fState),
            (0, "词库状态", MFS_DISABLED)
        );
    }

    #[test]
    fn menu_placement_reserves_the_icon_rect_and_aligns_inside_the_monitor() {
        let work = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        let icon = RECT {
            left: -150,
            top: 1040,
            right: -100,
            bottom: 1080,
        };
        let (anchor, align, exclude) =
            placement(POINT { x: -125, y: 1055 }, Some(icon), Some(work));
        assert_eq!(anchor, POINT { x: -125, y: 1040 });
        assert_eq!(align, TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_VERTICAL);
        assert_eq!(exclude.unwrap().rcExclude, icon);

        let work = RECT {
            left: 0,
            top: 40,
            right: 1920,
            bottom: 1080,
        };
        let icon = RECT {
            left: 20,
            top: 0,
            right: 50,
            bottom: 40,
        };
        let (anchor, align, _) = placement(POINT { x: 30, y: 20 }, Some(icon), Some(work));
        assert_eq!(anchor, POINT { x: 30, y: 40 });
        assert_eq!(align, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_VERTICAL);

        let point = POINT { x: 12, y: 34 };
        let (anchor, _, exclude) = placement(point, Some(RECT::default()), None);
        assert_eq!(anchor, point);
        assert!(exclude.is_none());
    }

    #[test]
    fn owner_is_hidden_and_belongs_to_the_calling_thread() {
        let owner = PopupOwner::new().unwrap();
        unsafe {
            assert_eq!(
                GetWindowThreadProcessId(owner.0, None),
                GetCurrentThreadId()
            );
            assert!(!IsWindowVisible(owner.0).as_bool());
            assert_ne!(
                GetWindowLongW(owner.0, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0,
                0
            );
        }
    }
}
