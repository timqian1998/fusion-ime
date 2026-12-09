use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MessageBoxW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, Result, w};

use super::NAME;

pub(super) fn import_auxiliary(
    owner: HWND,
    import: impl FnOnce(&Path) -> std::result::Result<String, String>,
) -> Result<()> {
    match file_dialog(
        owner,
        false,
        w!("导入小鹤形码表"),
        w!("所有文件 (*.*)\0*.*\0\0"),
        PCWSTR::null(),
    ) {
        Ok(Some(path)) => match import(&path) {
            Ok(report) => notice(owner, &format!("小鹤形码表导入成功。\n\n{report}"), false),
            Err(error) => notice(owner, &format!("小鹤形码表导入失败。\n\n{error}"), true),
        },
        Ok(None) => {}
        Err(error) => {
            notice(owner, "无法打开小鹤形码表选择对话框。", true);
            return Err(error);
        }
    }
    Ok(())
}

pub(super) fn notice(owner: HWND, message: &str, failed: bool) {
    let message = HSTRING::from(message);
    let title = HSTRING::from(NAME);
    let icon = if failed {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    unsafe {
        MessageBoxW(
            (!owner.0.is_null()).then_some(owner),
            &message,
            &title,
            MB_OK | MB_SETFOREGROUND | icon,
        );
    }
}

pub(super) fn file_dialog(
    owner: HWND,
    save: bool,
    title: PCWSTR,
    filter: PCWSTR,
    default_extension: PCWSTR,
) -> Result<Option<PathBuf>> {
    let mut buffer = vec![0u16; 32768];
    if save {
        for (slot, value) in buffer.iter_mut().zip("fusion-ime.tsv".encode_utf16()) {
            *slot = value;
        }
    }
    let mode = if save {
        OFN_OVERWRITEPROMPT
    } else {
        OFN_FILEMUSTEXIST
    };
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrTitle: title,
        lpstrFilter: filter,
        nFilterIndex: 1,
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrDefExt: default_extension,
        Flags: OFN_EXPLORER | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | mode,
        ..OPENFILENAMEW::default()
    };
    let accepted = unsafe {
        if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if accepted.as_bool() {
        let end = buffer.iter().position(|&value| value == 0).ok_or(E_FAIL)?;
        // A successful single-file dialog returns a fully qualified path.
        // This also rejects an untouched buffer, including the default save name.
        let path = PathBuf::from(OsString::from_wide(&buffer[..end]));
        if !path.is_absolute() {
            return Err(E_FAIL.into());
        }
        Ok(Some(path))
    } else if unsafe { CommDlgExtendedError() }.0 == 0 {
        Ok(None)
    } else {
        Err(E_FAIL.into())
    }
}

pub(super) fn launch(program: &str, path: &Path) -> Result<()> {
    let windows = PathBuf::from(std::env::var_os("SystemRoot").ok_or(E_FAIL)?);
    Command::new(windows.join(program))
        .arg(path)
        .spawn()
        .map_err(|_| E_FAIL)?;
    Ok(())
}
