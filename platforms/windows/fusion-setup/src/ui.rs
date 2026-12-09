use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use windows::Win32::Foundation::{HWND, LPARAM, S_FALSE, S_OK, WPARAM};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::{
    IDOK, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW, SendMessageW,
};
use windows::core::{BOOL, HRESULT, HSTRING, PCWSTR, w};

use crate::Result;

pub const NAME: &str = "融合输入法";
pub const SHORTCUT: &str = "融合输入法设置.lnk";
pub const BAD_PAYLOAD: &str = "安装包缺少文件或完整性检查失败。";
pub const BAD_ARGUMENTS: &str =
    "参数无效。测试模式必须同时指定 --no-system 和 --install-dir <绝对路径>。";
pub const INVALID_PATH: &str = "此路径包含不受支持的文件、目录或重解析点。";
pub const NOT_INSTALLED: &str = "指定位置没有融合输入法的安装记录。";
pub const OCCUPIED: &str = "另一个融合输入法安装或卸载正在运行。";
pub const MISSING_ACL: &str = "安装目录或文件缺少 ALL APPLICATION PACKAGES 的读取和执行权限。";
pub const REGISTER_FAILED: &str = "Windows 注册或注销输入法失败。";
pub const WRONG_ARCH: &str = "此安装包需要 x64 Windows。";
const TITLE: PCWSTR = w!("融合输入法");
const DEVELOPMENT: &str = "\n\n检测到开发版注册。继续安装会将其替换为 Program Files 中的版本。";

pub fn confirm(
    root: &std::path::Path,
    uninstall: bool,
    upgrade: bool,
    development: bool,
) -> Result<Option<bool>> {
    let root = root.display();
    let (heading, action, content, check) = if uninstall {
        (
            w!("卸载融合输入法"),
            w!("卸载"),
            format!(
                "安装位置：{root}\n\n请先切换到其他输入法。默认保留本 Windows 账户的设置和学习记录。"
            ),
            w!("删除本 Windows 账户的设置、学习记录及日志"),
        )
    } else {
        let (heading, action) = if upgrade {
            (w!("升级融合输入法"), w!("升级"))
        } else {
            (w!("安装融合输入法"), w!("安装"))
        };
        let development = if development { DEVELOPMENT } else { "" };
        (
            heading,
            action,
            format!(
                "安装位置：{root}\n\n融合输入法按 GPL-3.0-only 授权。安装目录包含完整许可证和第三方署名。{development}"
            ),
            PCWSTR::null(),
        )
    };
    let content = HSTRING::from(content);
    let buttons = [TASKDIALOG_BUTTON {
        nButtonID: IDOK.0,
        pszButtonText: action,
    }];
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: TITLE,
        pszMainInstruction: heading,
        pszContent: PCWSTR(content.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        pszVerificationText: check,
        ..Default::default()
    };
    let mut button = 0;
    let mut checked = BOOL::default();
    unsafe { TaskDialogIndirect(&config, Some(&mut button), None, Some(&mut checked))? };
    Ok((button == IDOK.0).then_some(checked.as_bool()))
}

#[derive(Default)]
struct Progress {
    percent: AtomicU32,
    done: AtomicBool,
}

unsafe extern "system" fn update(
    window: HWND,
    event: TASKDIALOG_NOTIFICATIONS,
    _: WPARAM,
    _: LPARAM,
    context: isize,
) -> HRESULT {
    let state = unsafe { &*(context as *const Progress) };
    match event {
        TDN_TIMER => unsafe {
            SendMessageW(
                window,
                TDM_SET_PROGRESS_BAR_POS.0 as u32,
                Some(WPARAM(state.percent.load(Relaxed) as usize)),
                None,
            );
            if state.done.load(Relaxed) {
                SendMessageW(
                    window,
                    TDM_ENABLE_BUTTON.0 as u32,
                    Some(WPARAM(IDOK.0 as usize)),
                    Some(LPARAM(1)),
                );
                SendMessageW(
                    window,
                    TDM_CLICK_BUTTON.0 as u32,
                    Some(WPARAM(IDOK.0 as usize)),
                    None,
                );
            }
        },
        TDN_CREATED => unsafe {
            SendMessageW(
                window,
                TDM_ENABLE_BUTTON.0 as u32,
                Some(WPARAM(IDOK.0 as usize)),
                Some(LPARAM(0)),
            );
        },
        TDN_BUTTON_CLICKED if !state.done.load(Relaxed) => return S_FALSE,
        _ => {}
    }
    S_OK
}

pub fn execute(
    uninstall: bool,
    silent: bool,
    task: impl FnOnce(&dyn Fn(u32)) -> Result<()> + Send,
) -> Result<()> {
    if silent {
        return task(&|_| {});
    }
    let state = Progress::default();
    std::thread::scope(|scope| {
        let state = &state;
        let worker = scope.spawn(move || {
            struct Signal<'a>(&'a AtomicBool);
            impl Drop for Signal<'_> {
                fn drop(&mut self) {
                    self.0.store(true, Relaxed);
                }
            }
            let _signal = Signal(&state.done);
            task(&|percent| state.percent.store(percent, Relaxed))
        });
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            dwFlags: TDF_SHOW_PROGRESS_BAR | TDF_CALLBACK_TIMER,
            dwCommonButtons: TDCBF_OK_BUTTON,
            pszWindowTitle: TITLE,
            pszMainInstruction: if uninstall {
                w!("正在卸载融合输入法")
            } else {
                w!("正在安装融合输入法")
            },
            pszContent: w!("请稍候。"),
            pfCallback: Some(update),
            lpCallbackData: state as *const Progress as isize,
            ..Default::default()
        };
        let _ = unsafe { TaskDialogIndirect(&config, None, None, None) };
        worker.join().map_err(|_| "安装程序意外退出。")?
    })
}

pub fn complete(uninstall: bool, reboot: bool) {
    let text = if uninstall {
        "融合输入法已卸载。"
    } else {
        "融合输入法已安装。请在「设置 → 时间和语言 → 语言和区域」的中文（简体，中国）语言选项中添加「融合输入法」，然后按 Win+空格切换。"
    };
    let reboot = if reboot {
        "\n\n旧文件仍在使用，将在重启时清理。"
    } else {
        ""
    };
    message(&format!("{text}{reboot}"), false);
}

pub fn failure(error: &dyn std::error::Error, silent: bool) {
    if silent {
        eprintln!("{error}");
    } else {
        message(&format!("操作未完成。\n\n{error}"), true);
    }
}

fn message(text: &str, error: bool) {
    let flag = if error {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    unsafe { MessageBoxW(None, &HSTRING::from(text), TITLE, MB_OK | flag) };
}
