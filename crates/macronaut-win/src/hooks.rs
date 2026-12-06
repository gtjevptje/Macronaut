// SPDX-License-Identifier: GPL-3.0-or-later
//! Low-level keyboard and mouse hooks, for the hotkeys and the recorder.
//!
//! The hooks run on a thread of their own with its own message loop (a
//! low-level hook is called on the thread that installed it, and only
//! while that thread pumps messages), and hand typed events to the app
//! over a channel. They never swallow an event: the key or click always
//! reaches the window it was meant for. Every event says whether it was
//! injected, so the recorder can skip the app's own playback.

use macronaut_core::script::Button;

use crate::keys;

/// `WM_KEYDOWN`.
pub const WM_KEYDOWN: u32 = 0x0100;
/// `WM_KEYUP`.
pub const WM_KEYUP: u32 = 0x0101;
/// `WM_SYSKEYDOWN` (a key while Alt is held).
pub const WM_SYSKEYDOWN: u32 = 0x0104;
/// `WM_SYSKEYUP`.
pub const WM_SYSKEYUP: u32 = 0x0105;
/// `LLKHF_EXTENDED`.
pub const LLKHF_EXTENDED: u32 = 0x01;
/// `LLKHF_INJECTED`.
pub const LLKHF_INJECTED: u32 = 0x10;
/// `LLMHF_INJECTED`.
pub const LLMHF_INJECTED: u32 = 0x01;

/// A key going down or up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// Virtual key.
    pub vk: u16,
    /// Hardware scancode.
    pub scan: u16,
    /// Extended (E0) key.
    pub extended: bool,
    /// Down (true) or up.
    pub down: bool,
    /// Sent by software (SendInput, this app's playback), not a keyboard.
    pub injected: bool,
    /// The event's time stamp, milliseconds (the system tick, wraps).
    pub time_ms: u32,
    /// The key's name (sides kept: `shift_l`, `ctrl_r`),
    /// or the lowercase character for a character key; `None` for a key
    /// with no name (an OEM key the layout types nothing with).
    pub name: Option<String>,
}

/// What the mouse did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    /// The pointer moved.
    Move,
    /// A button went down.
    Down(Button),
    /// A button came up.
    Up(Button),
    /// The wheel turned: `delta` in 1/120 notches, positive up or right.
    Wheel {
        /// The tilt wheel rather than the scroll wheel.
        horizontal: bool,
        /// Signed delta; 120 is one notch.
        delta: i32,
    },
}

/// A mouse event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseEvent {
    /// Pointer x, virtual-desktop pixels.
    pub x: i32,
    /// Pointer y.
    pub y: i32,
    /// What happened.
    pub action: MouseAction,
    /// Sent by software, not a mouse.
    pub injected: bool,
    /// The event's time stamp, milliseconds.
    pub time_ms: u32,
}

/// One hook event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HookEvent {
    /// From the keyboard hook.
    Key(KeyEvent),
    /// From the mouse hook.
    Mouse(MouseEvent),
}

/// The name of a virtual key: its spec name, the letter or digit it is,
/// or `layout_char` (what the active layout types with it).
pub fn key_name(vk: u16, layout_char: Option<char>) -> Option<String> {
    if let Some(n) = keys::name_for_vk(vk) {
        return Some(n.to_string());
    }
    if let Some(c) = keys::char_for_vk(vk) {
        return Some(c.to_string());
    }
    layout_char
        .filter(|c| !c.is_control())
        .map(|c| c.to_lowercase().collect())
}

/// A keyboard hook record as a [`KeyEvent`]; `None` for a message that is
/// not a key going down or up.
pub fn decode_key(
    msg: u32,
    vk: u32,
    scan: u32,
    flags: u32,
    time_ms: u32,
    layout_char: Option<char>,
) -> Option<KeyEvent> {
    let down = match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => true,
        WM_KEYUP | WM_SYSKEYUP => false,
        _ => return None,
    };
    let vk = u16::try_from(vk).ok()?;
    Some(KeyEvent {
        vk,
        scan: u16::try_from(scan).unwrap_or(0),
        extended: flags & LLKHF_EXTENDED != 0,
        down,
        injected: flags & LLKHF_INJECTED != 0,
        time_ms,
        name: key_name(vk, layout_char),
    })
}

/// A mouse hook record as a [`MouseEvent`]; `None` for messages the app
/// has no use for (double-click messages never reach a low-level hook).
pub fn decode_mouse(
    msg: u32,
    x: i32,
    y: i32,
    mouse_data: u32,
    flags: u32,
    time_ms: u32,
) -> Option<MouseEvent> {
    let high = (mouse_data >> 16) as u16;
    let xbutton = || match high {
        1 => Some(Button::X1),
        2 => Some(Button::X2),
        _ => None,
    };
    let action = match msg {
        0x0200 => MouseAction::Move,
        0x0201 => MouseAction::Down(Button::Left),
        0x0202 => MouseAction::Up(Button::Left),
        0x0204 => MouseAction::Down(Button::Right),
        0x0205 => MouseAction::Up(Button::Right),
        0x0207 => MouseAction::Down(Button::Middle),
        0x0208 => MouseAction::Up(Button::Middle),
        0x020B => MouseAction::Down(xbutton()?),
        0x020C => MouseAction::Up(xbutton()?),
        0x020A => MouseAction::Wheel {
            horizontal: false,
            delta: i32::from(high as i16),
        },
        0x020E => MouseAction::Wheel {
            horizontal: true,
            delta: i32::from(high as i16),
        },
        _ => return None,
    };
    Some(MouseEvent {
        x,
        y,
        action,
        injected: flags & LLMHF_INJECTED != 0,
        time_ms,
    })
}

#[cfg(windows)]
pub use sys::{HookError, Hooks};

#[cfg(windows)]
mod sys {
    use std::cell::RefCell;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread::JoinHandle;

    use thiserror::Error;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyExW};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT,
        PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
        WH_KEYBOARD_LL, WH_MOUSE_LL, WM_QUIT,
    };

    use super::{HookEvent, decode_key, decode_mouse};

    /// Why the hooks could not be installed.
    #[derive(Clone, Debug, PartialEq, Eq, Error)]
    pub enum HookError {
        /// Windows refused a hook.
        #[error("could not install the {0} hook: {1}")]
        Install(&'static str, String),
        /// The hook thread could not be started or died before reporting.
        #[error("the hook thread did not start")]
        Thread,
    }

    thread_local! {
        /// Where this hook thread's callbacks send their events. Each hook
        /// thread has its own; the callbacks run on that thread only.
        static SINK: RefCell<Option<Sender<HookEvent>>> = const { RefCell::new(None) };
    }

    fn emit(ev: HookEvent) {
        SINK.with(|s| {
            if let Some(tx) = s.borrow().as_ref() {
                // A gone receiver means the app stopped listening; the hook
                // is about to be removed, so the event is simply dropped.
                let _ = tx.send(ev);
            }
        });
    }

    fn layout_char(vk: u32) -> Option<char> {
        let hkl = crate::win_os::active_layout();
        // SAFETY: MapVirtualKeyExW reads only its arguments.
        let c = unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, Some(hkl)) };
        // The top bit marks a dead key; the character is the rest.
        char::from_u32(c & 0x7FFF_FFFF).filter(|c| *c != '\0')
    }

    unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            // SAFETY: for HC_ACTION, lparam points at a KBDLLHOOKSTRUCT that
            // is valid for the duration of this call.
            let k = unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let ch = if crate::keys::name_for_vk(k.vkCode as u16).is_none() {
                layout_char(k.vkCode)
            } else {
                None
            };
            if let Some(ev) =
                decode_key(wparam.0 as u32, k.vkCode, k.scanCode, k.flags.0, k.time, ch)
            {
                emit(HookEvent::Key(ev));
            }
        }
        // Always passed on: a hotkey listener must never eat the key.
        // SAFETY: the arguments are the ones this hook was called with.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            // SAFETY: for HC_ACTION, lparam points at an MSLLHOOKSTRUCT that
            // is valid for the duration of this call.
            let m = unsafe { *(lparam.0 as *const MSLLHOOKSTRUCT) };
            if let Some(ev) = decode_mouse(
                wparam.0 as u32,
                m.pt.x,
                m.pt.y,
                m.mouseData,
                m.flags,
                m.time,
            ) {
                emit(HookEvent::Mouse(ev));
            }
        }
        // SAFETY: the arguments are the ones this hook was called with.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// Installed hooks. Dropping this removes them and joins the thread.
    pub struct Hooks {
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
    }

    impl Hooks {
        /// Install the keyboard hook, the mouse hook, or both, on a new
        /// thread. Events arrive on the returned receiver until this value
        /// is dropped.
        pub fn install(
            keyboard: bool,
            mouse: bool,
        ) -> Result<(Hooks, Receiver<HookEvent>), HookError> {
            let (tx, rx) = mpsc::channel();
            let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, HookError>>();
            let thread = std::thread::Builder::new()
                .name("macronaut-hooks".into())
                .spawn(move || run(tx, keyboard, mouse, &ready_tx))
                .map_err(|_| HookError::Thread)?;
            match ready_rx.recv() {
                Ok(Ok(thread_id)) => Ok((
                    Hooks {
                        thread_id,
                        thread: Some(thread),
                    },
                    rx,
                )),
                Ok(Err(e)) => {
                    let _ = thread.join();
                    Err(e)
                }
                Err(_) => {
                    let _ = thread.join();
                    Err(HookError::Thread)
                }
            }
        }
    }

    fn set_hook(
        kind: &'static str,
        id: windows::Win32::UI::WindowsAndMessaging::WINDOWS_HOOK_ID,
    ) -> Result<HHOOK, HookError> {
        let proc_: unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT =
            if id == WH_KEYBOARD_LL {
                keyboard_proc
            } else {
                mouse_proc
            };
        // SAFETY: `None` asks for this executable's own module handle.
        let module =
            unsafe { GetModuleHandleW(None) }.map_err(|e| HookError::Install(kind, e.message()))?;
        // SAFETY: the procedure is a valid hook procedure for this hook type
        // that lives for the whole program; thread id 0 makes it global, as
        // a low-level hook must be.
        unsafe { SetWindowsHookExW(id, Some(proc_), Some(module.into()), 0) }
            .map_err(|e| HookError::Install(kind, e.message()))
    }

    fn unhook(h: HHOOK) {
        // SAFETY: `h` was returned by SetWindowsHookExW on this thread and
        // is removed once.
        let _ = unsafe { UnhookWindowsHookEx(h) };
    }

    fn run(
        tx: Sender<HookEvent>,
        keyboard: bool,
        mouse: bool,
        ready: &Sender<Result<u32, HookError>>,
    ) {
        SINK.with(|s| *s.borrow_mut() = Some(tx));
        let mut msg = MSG::default();
        // Make sure the thread has a message queue before anyone posts to it.
        // SAFETY: `msg` is a valid, writable MSG.
        let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE) };
        let mut hooks = Vec::new();
        let wanted = [
            (keyboard, "keyboard", WH_KEYBOARD_LL),
            (mouse, "mouse", WH_MOUSE_LL),
        ];
        for (on, kind, id) in wanted {
            if !on {
                continue;
            }
            match set_hook(kind, id) {
                Ok(h) => hooks.push(h),
                Err(e) => {
                    hooks.into_iter().for_each(unhook);
                    let _ = ready.send(Err(e));
                    return;
                }
            }
        }
        // SAFETY: takes no arguments.
        let tid = unsafe { GetCurrentThreadId() };
        if ready.send(Ok(tid)).is_err() {
            hooks.into_iter().for_each(unhook);
            return;
        }
        loop {
            // SAFETY: `msg` is a valid, writable MSG; no window filter.
            let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            // 0 is WM_QUIT, -1 an error: both end the loop.
            if r.0 <= 0 {
                break;
            }
        }
        hooks.into_iter().for_each(unhook);
        SINK.with(|s| *s.borrow_mut() = None);
    }

    impl Drop for Hooks {
        fn drop(&mut self) {
            // SAFETY: posting to a thread id is harmless even if the thread
            // has already ended.
            let posted =
                unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            if let Err(e) = posted {
                tracing::warn!("could not stop the hook thread: {e}");
                return;
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_decode_with_names_and_flags() {
        let e = decode_key(WM_KEYDOWN, 0x41, 0x1E, 0, 7, None);
        assert_eq!(
            e,
            Some(KeyEvent {
                vk: 0x41,
                scan: 0x1E,
                extended: false,
                down: true,
                injected: false,
                time_ms: 7,
                name: Some("a".into())
            })
        );
        let up = decode_key(
            WM_SYSKEYUP,
            0xA5,
            0x38,
            LLKHF_EXTENDED | LLKHF_INJECTED,
            0,
            None,
        );
        let up = up.unwrap_or_else(|| unreachable!());
        assert!(!up.down && up.extended && up.injected);
        assert_eq!(up.name.as_deref(), Some("alt_r"));
        assert_eq!(decode_key(0x0102, 0x41, 0, 0, 0, None), None);
        // An OEM key takes the layout's character, lowercased.
        assert_eq!(key_name(0xBA, Some(';')).as_deref(), Some(";"));
        assert_eq!(key_name(0xDE, Some('Ä')).as_deref(), Some("ä"));
        assert_eq!(key_name(0xFF, None), None);
        assert_eq!(key_name(0x77, None).as_deref(), Some("f8"));
    }

    #[test]
    fn mouse_messages_decode() {
        let up = decode_mouse(0x020A, 5, 6, 0x0078_0000, 0, 1).map(|e| e.action);
        assert_eq!(
            up,
            Some(MouseAction::Wheel {
                horizontal: false,
                delta: 120
            })
        );
        let down = decode_mouse(0x020A, 0, 0, 0xFF88_0000, 0, 1).map(|e| e.action);
        assert_eq!(
            down,
            Some(MouseAction::Wheel {
                horizontal: false,
                delta: -120
            })
        );
        assert_eq!(
            decode_mouse(0x020B, 0, 0, 0x0002_0000, 0, 0).map(|e| e.action),
            Some(MouseAction::Down(Button::X2))
        );
        // An X message with no known button is dropped, never recorded as left.
        assert_eq!(decode_mouse(0x020B, 0, 0, 0x0003_0000, 0, 0), None);
        let inj = decode_mouse(0x0201, -1500, 20, 0, LLMHF_INJECTED, 0);
        assert_eq!(inj.map(|e| (e.x, e.injected)), Some((-1500, true)));
        assert_eq!(decode_mouse(0x0203, 0, 0, 0, 0, 0), None);
    }
}
