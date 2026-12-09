use std::cell::Cell;
use std::time::Instant;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

use super::note_error;
use crate::key_input::InputTime;

thread_local! {
    static MOUSE_ACTIONS: Cell<u64> = const { Cell::new(0) };
}

pub fn now() -> InputTime {
    InputTime {
        at: Instant::now(),
        mouse: MOUSE_ACTIONS.get(),
    }
}

pub struct MouseHook(HHOOK);

impl MouseHook {
    pub fn attach() -> Result<Self> {
        let hook =
            unsafe { SetWindowsHookExW(WH_MOUSE, Some(mouse_proc), None, GetCurrentThreadId())? };
        Ok(Self(hook))
    }
}

impl Drop for MouseHook {
    fn drop(&mut self) {
        note_error("mouse-unhook", unsafe { UnhookWindowsHookEx(self.0) });
    }
}

unsafe extern "system" fn mouse_proc(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && matches!(
            message.0 as u32,
            WM_LBUTTONDOWN
                | WM_RBUTTONDOWN
                | WM_MBUTTONDOWN
                | WM_XBUTTONDOWN
                | WM_LBUTTONDBLCLK
                | WM_RBUTTONDBLCLK
                | WM_MBUTTONDBLCLK
                | WM_XBUTTONDBLCLK
                | WM_NCLBUTTONDOWN
                | WM_NCRBUTTONDOWN
                | WM_NCMBUTTONDOWN
                | WM_NCXBUTTONDOWN
                | WM_NCLBUTTONDBLCLK
                | WM_NCRBUTTONDBLCLK
                | WM_NCMBUTTONDBLCLK
                | WM_NCXBUTTONDBLCLK
                | WM_MOUSEWHEEL
                | WM_MOUSEHWHEEL
        )
    {
        // Track only interruptions to a gesture, without reading the mouse event payload.
        let _ = MOUSE_ACTIONS.try_with(|epoch| epoch.set(epoch.get().wrapping_add(1)));
    }
    unsafe { CallNextHookEx(None, code, message, data) }
}
