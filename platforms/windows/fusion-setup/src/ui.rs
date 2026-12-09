use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use windows::Win32::Foundation::{HWND, LPARAM, S_FALSE, S_OK, WPARAM};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::{
    IDOK, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW, SendMessageW,
};
use windows::core::{BOOL, HRESULT, HSTRING, PCWSTR, w};

use crate::{Result, desktop};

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
const INSTALLED: &str = "融合输入法已安装。";
const NEXT_STEPS: &str = "请在「设置 → 时间和语言 → 语言和区域」的中文（简体，中国）语言选项中添加「融合输入法」，然后按 Win+空格切换。";
const REBOOT: &str = "\n\n旧文件仍在使用，将在重启时清理。";
const LANGUAGE_SETTINGS: i32 = 100;
const USAGE_GUIDE: i32 = 101;
const LANGUAGE_FALLBACK: PCWSTR = w!(
    "无法以当前用户的普通权限打开语言设置。请从「开始」菜单打开「设置」，再进入「时间和语言 → 语言和区域」。"
);
const GUIDE_FALLBACK: PCWSTR = w!(
    "无法以当前用户的普通权限打开使用指南。请从「开始」菜单打开「融合输入法设置」，再选择「使用指南」。"
);
const FINISH_BUTTONS: &[TASKDIALOG_BUTTON] = &[
    TASKDIALOG_BUTTON {
        nButtonID: LANGUAGE_SETTINGS,
        pszButtonText: w!("打开语言设置"),
    },
    TASKDIALOG_BUTTON {
        nButtonID: USAGE_GUIDE,
        pszButtonText: w!("打开使用指南"),
    },
    TASKDIALOG_BUTTON {
        nButtonID: IDOK.0,
        pszButtonText: w!("完成"),
    },
];

pub fn confirm(
    root: &Path,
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

enum Completion {
    Notice(String),
    Install(String),
}

fn completion(uninstall: bool, silent: bool, real: bool, reboot: bool) -> Option<Completion> {
    if silent {
        return None;
    }
    let reboot = if reboot { REBOOT } else { "" };
    Some(if uninstall {
        Completion::Notice(format!("融合输入法已卸载。{reboot}"))
    } else if real {
        Completion::Install(format!("{NEXT_STEPS}{reboot}"))
    } else {
        Completion::Notice(format!("{INSTALLED}{NEXT_STEPS}{reboot}"))
    })
}

type Launcher<'a> = dyn Fn(&OsStr, &str) -> windows::core::Result<()> + 'a;

struct FinishActions<'a> {
    root: &'a Path,
    launch: &'a Launcher<'a>,
    show_error: &'a dyn Fn(HWND, PCWSTR),
}

unsafe extern "system" fn finish_button(
    window: HWND,
    event: TASKDIALOG_NOTIFICATIONS,
    button: WPARAM,
    _: LPARAM,
    context: isize,
) -> HRESULT {
    if event != TDN_BUTTON_CLICKED {
        return S_OK;
    }
    // The context stays alive for the entire synchronous TaskDialogIndirect call.
    let actions = unsafe { &*(context as *const FinishActions<'_>) };
    let (result, fallback) = match button.0 as i32 {
        LANGUAGE_SETTINGS => (
            (actions.launch)(OsStr::new("ms-settings:regionlanguage"), ""),
            LANGUAGE_FALLBACK,
        ),
        USAGE_GUIDE => (
            (actions.launch)(
                actions.root.join("fusion-settings.exe").as_os_str(),
                "--page guide",
            ),
            GUIDE_FALLBACK,
        ),
        _ => return S_OK,
    };
    if result.is_err() {
        (actions.show_error)(window, fallback);
    }
    S_FALSE
}

// The dialog borrows the content and callback context until TaskDialogIndirect returns.
fn finish_dialog(content: &HSTRING, actions: &FinishActions<'_>) -> TASKDIALOGCONFIG {
    TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION,
        pszWindowTitle: TITLE,
        pszMainInstruction: w!("融合输入法已安装。"),
        pszContent: PCWSTR(content.as_ptr()),
        cButtons: FINISH_BUTTONS.len() as u32,
        pButtons: FINISH_BUTTONS.as_ptr(),
        nDefaultButton: IDOK.0,
        pfCallback: Some(finish_button),
        lpCallbackData: actions as *const FinishActions<'_> as isize,
        ..Default::default()
    }
}

pub fn complete(root: &Path, uninstall: bool, silent: bool, real: bool, reboot: bool) {
    match completion(uninstall, silent, real, reboot) {
        None => {}
        Some(Completion::Notice(text)) => message(&text, false),
        Some(Completion::Install(text)) => {
            let content = HSTRING::from(&text);
            let actions = FinishActions {
                root,
                launch: &desktop::open,
                show_error: &|window, text| unsafe {
                    MessageBoxW(Some(window), text, TITLE, MB_OK | MB_ICONINFORMATION);
                },
            };
            let config = finish_dialog(&content, &actions);
            if unsafe { TaskDialogIndirect(&config, None, None, None) }.is_err() {
                message(&format!("{INSTALLED}{text}"), false);
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use windows::Win32::Foundation::E_ACCESSDENIED;
    use windows::Win32::UI::WindowsAndMessaging::IDCANCEL;

    use super::*;

    #[test]
    fn completion_only_offers_actions_for_interactive_system_install() {
        assert!(completion(false, true, true, false).is_none());
        assert!(completion(true, true, true, true).is_none());
        assert!(completion(false, true, false, true).is_none());
        assert!(
            matches!(completion(true, false, true, true), Some(Completion::Notice(text))
            if text == format!("融合输入法已卸载。{REBOOT}"))
        );
        assert!(matches!(
            completion(false, false, false, false),
            Some(Completion::Notice(_))
        ));
        assert!(
            matches!(completion(false, false, true, false), Some(Completion::Install(text))
            if text == NEXT_STEPS)
        );
    }

    #[test]
    fn finish_dialog_has_three_buttons_and_keeps_reboot_instructions() {
        let Some(Completion::Install(text)) = completion(false, false, true, true) else {
            panic!("missing install dialog");
        };
        let content = HSTRING::from(text);
        let actions = FinishActions {
            root: Path::new("unused"),
            launch: &|_, _| panic!("unexpected launch"),
            show_error: &|_, _| panic!("unexpected error"),
        };
        let config = finish_dialog(&content, &actions);
        let buttons =
            unsafe { std::slice::from_raw_parts(config.pButtons, config.cButtons as usize) };
        let labels: Vec<_> = buttons
            .iter()
            .map(|button| {
                let label = button.pszButtonText;
                (button.nButtonID, unsafe { label.to_string().unwrap() })
            })
            .collect();
        assert_eq!(
            labels,
            [
                (LANGUAGE_SETTINGS, "打开语言设置".into()),
                (USAGE_GUIDE, "打开使用指南".into()),
                (IDOK.0, "完成".into()),
            ]
        );
        let heading = config.pszMainInstruction;
        let text = config.pszContent;
        let default_button = config.nDefaultButton;
        let flags = config.dwFlags;
        assert_eq!(unsafe { heading.to_string().unwrap() }, INSTALLED);
        let text = unsafe { text.to_string().unwrap() };
        assert!(text.contains("中文（简体，中国）") && text.contains("Win+空格"));
        assert!(text.ends_with(REBOOT));
        assert_eq!(default_button, IDOK.0);
        assert!(flags.contains(TDF_ALLOW_DIALOG_CANCELLATION));
    }

    #[test]
    fn only_finish_or_cancel_closes_and_failed_launches_give_manual_paths() {
        for fail in [false, true] {
            let root = Path::new(r"C:\Program Files\Fusion IME");
            let launched = RefCell::new(Vec::new());
            let errors = RefCell::new(Vec::new());
            let actions = FinishActions {
                root,
                launch: &|file, args| {
                    launched
                        .borrow_mut()
                        .push((file.to_owned(), args.to_owned()));
                    if fail {
                        Err(E_ACCESSDENIED.into())
                    } else {
                        Ok(())
                    }
                },
                show_error: &|_, text| {
                    errors
                        .borrow_mut()
                        .push(unsafe { text.to_string().unwrap() })
                },
            };
            let content = HSTRING::from(NEXT_STEPS);
            let config = finish_dialog(&content, &actions);
            let callback = config.pfCallback.unwrap();
            let event = |notification, button| unsafe {
                callback(
                    HWND::default(),
                    notification,
                    WPARAM(button as usize),
                    LPARAM(0),
                    config.lpCallbackData,
                )
            };
            assert_eq!(event(TDN_CREATED, 0), S_OK);
            assert_eq!(event(TDN_BUTTON_CLICKED, LANGUAGE_SETTINGS), S_FALSE);
            assert_eq!(event(TDN_BUTTON_CLICKED, USAGE_GUIDE), S_FALSE);
            assert_eq!(event(TDN_BUTTON_CLICKED, IDOK.0), S_OK);
            assert_eq!(event(TDN_BUTTON_CLICKED, IDCANCEL.0), S_OK);
            assert_eq!(
                *launched.borrow(),
                [
                    ("ms-settings:regionlanguage".into(), String::new()),
                    (
                        root.join("fusion-settings.exe").into_os_string(),
                        "--page guide".into()
                    ),
                ]
            );
            let errors = errors.borrow();
            if fail {
                assert_eq!(errors.len(), 2);
                assert!(errors[0].contains("「开始」菜单") && errors[0].contains("语言和区域"));
                assert!(
                    errors[1].contains("「融合输入法设置」") && errors[1].contains("「使用指南」")
                );
            } else {
                assert!(errors.is_empty());
            }
        }
    }
}
