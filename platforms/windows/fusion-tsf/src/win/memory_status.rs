use std::rc::Weak;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use fusion_core::ranking::{MemoryImportReport, MemoryIssue};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, HSTRING, PCWSTR, Result};

use crate::menu::memory_reason;

use super::{ModuleRef, boundary, module_handle, note_error, service::Runtime};

const TIMER_ID: usize = 1;
const MAINTENANCE_TICK_MS: u32 = 1000;
static NEXT_CLASS: AtomicUsize = AtomicUsize::new(0);

pub(super) struct MemoryTimer {
    window: HWND,
    class: HSTRING,
    instance: HINSTANCE,
    // The window procedure borrows this allocation until DestroyWindow returns.
    _runtime: Box<Weak<Runtime>>,
    _module: ModuleRef,
}

impl MemoryTimer {
    pub fn new(runtime: Weak<Runtime>) -> Result<Self> {
        let runtime = Box::new(runtime);
        let instance = HINSTANCE(module_handle()?.0);
        let class = HSTRING::from(format!(
            "FusionImeMemoryMaintenance{}",
            NEXT_CLASS.fetch_add(1, Relaxed)
        ));
        let registration = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        if unsafe { RegisterClassW(&registration) } == 0 {
            return Err(Error::from_thread());
        }
        let mut timer = Self {
            window: HWND::default(),
            class,
            instance,
            _runtime: runtime,
            _module: ModuleRef::new(),
        };
        timer.window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                &timer.class,
                PCWSTR::null(),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance),
                Some((&*timer._runtime as *const Weak<Runtime>).cast()),
            )?
        };
        if unsafe { SetTimer(Some(timer.window), TIMER_ID, MAINTENANCE_TICK_MS, None) } == 0 {
            return Err(Error::from_thread());
        }
        Ok(timer)
    }
}

impl Drop for MemoryTimer {
    fn drop(&mut self) {
        unsafe {
            if !self.window.0.is_null() {
                let _ = KillTimer(Some(self.window), TIMER_ID);
                note_error("memory-timer-destroy", DestroyWindow(self.window));
            }
            note_error(
                "memory-timer-unregister",
                UnregisterClassW(&self.class, Some(self.instance)),
            );
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    boundary("memory-timer-message", || {
        match message {
            WM_NCCREATE => {
                let create = lparam.0 as *const CREATESTRUCTW;
                unsafe { super::set_window_data(window, (*create).lpCreateParams) };
                return Ok(LRESULT(1));
            }
            WM_TIMER if wparam.0 == TIMER_ID => {
                let runtime = unsafe { super::window_data::<Weak<Runtime>>(window) };
                if let Some(runtime) = unsafe { runtime.as_ref() }.and_then(Weak::upgrade) {
                    runtime.maintain_memory();
                }
                return Ok(LRESULT(0));
            }
            _ => {}
        }
        Ok(unsafe { DefWindowProcW(window, message, wparam, lparam) })
    })
    .unwrap_or_default()
}

pub(super) fn issue_text(issue: MemoryIssue) -> String {
    let reason = memory_reason(issue.code);
    if issue.line == 0 {
        reason.into()
    } else {
        format!("第 {} 行，{reason}", issue.line)
    }
}

pub(super) fn import_summary(report: MemoryImportReport) -> String {
    let mut message = format!(
        "已导入词库。\n新增 {} 条，合并 {} 条，跳过 {} 条。",
        report.added, report.merged, report.skipped
    );
    if let Some(issue) = report.first_issue {
        message.push_str(&format!("\n首处异常在{}。", issue_text(issue)));
    }
    message
}

pub(super) fn export_summary(written: u32) -> String {
    format!("已导出词库，共 {written} 条。")
}
