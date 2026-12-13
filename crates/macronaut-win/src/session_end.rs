// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows shutting down, restarting or signing out.
//!
//! Windows sends every top-level window `WM_ENDSESSION` (also a hidden one,
//! such as Macronaut sitting in the tray) and ends the process as soon as the
//! window answers it. winit does not handle the message, so eframe's
//! `on_exit` never runs and a session marker stays behind: the next start
//! reported every shutdown as "Process ended without shutting down" (Sentry
//! PYTHON-5, 2.5.0). [`watch`] subclasses the main window and calls back
//! once, before the answer, when the session really ends.

use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::WM_ENDSESSION;

/// What to do when the session ends; set once by [`watch`].
static ON_END: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// This module's subclass id on the window.
const SUBCLASS_ID: usize = 0x4d4e_4553; // "MNES"

/// True when `msg`/`wparam` say the session ends now. `WM_ENDSESSION` with
/// `wParam` false means a shutdown was cancelled: the app keeps running.
pub fn ends_session(msg: u32, wparam: usize) -> bool {
    msg == WM_ENDSESSION && wparam != 0
}

/// Call `on_end` when Windows ends the session while `hwnd` exists. Must be
/// called on the thread that owns the window. Returns false when the window
/// could not be subclassed or a callback was already set.
pub fn watch(hwnd: isize, on_end: impl Fn() + Send + Sync + 'static) -> bool {
    if ON_END.set(Box::new(on_end)).is_err() {
        return false;
    }
    // SAFETY: `proc` is a plain `extern "system"` function that lives for the
    // whole process; a stale or foreign handle makes the call fail, not fault.
    unsafe { SetWindowSubclass(HWND(hwnd as *mut _), Some(proc), SUBCLASS_ID, 0) }.as_bool()
}

unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if ends_session(msg, wparam.0)
        && let Some(f) = ON_END.get()
    {
        f();
    }
    // SAFETY: forwarding the message unchanged to the next procedure.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{WM_CLOSE, WM_QUERYENDSESSION};

    #[test]
    fn only_a_session_that_really_ends_counts() {
        assert!(ends_session(WM_ENDSESSION, 1));
        assert!(!ends_session(WM_ENDSESSION, 0), "a cancelled shutdown");
        assert!(!ends_session(WM_QUERYENDSESSION, 1), "only a question");
        assert!(!ends_session(WM_CLOSE, 1));
    }
}
