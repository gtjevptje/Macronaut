// SPDX-License-Identifier: GPL-3.0-or-later
//! The real [`InputOs`]: `SendInput`, the virtual-desktop metrics, the
//! cursor and the active keyboard layout.

use std::collections::HashMap;

use macronaut_engine::InputError;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBD_EVENT_FLAGS, KEYBDINPUT, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS, MOUSEINPUT,
    MapVirtualKeyExW, SendInput, VIRTUAL_KEY, VkKeyScanExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::platform::{Event, InputOs, LayoutKey, VirtualScreen};

/// The record Windows takes for one [`Event`].
pub(crate) fn to_input(ev: &Event) -> INPUT {
    match *ev {
        Event::Key { vk, scan, flags } => INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: KEYBD_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        Event::Mouse {
            dx,
            dy,
            data,
            flags,
        } => INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data,
                    dwFlags: MOUSE_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    }
}

/// Send records in one call; fewer accepted than given is the OS refusing.
pub fn send_events(events: &[Event]) -> Result<(), InputError> {
    if events.is_empty() {
        return Ok(());
    }
    let inputs: Vec<INPUT> = events.iter().map(to_input).collect();
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(i32::MAX);
    // SAFETY: `inputs` is a live slice of fully initialised INPUT records and
    // `size` is the size of one record, which is what SendInput checks.
    let sent = unsafe { SendInput(&inputs, size) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        let err = windows::core::Error::from_thread();
        Err(InputError::Failed(format!(
            "SendInput accepted {sent} of {} records ({err})",
            inputs.len()
        )))
    }
}

/// The virtual desktop in this process's DPI space.
pub fn virtual_screen() -> VirtualScreen {
    let metric = |m| {
        // SAFETY: GetSystemMetrics only reads a system value.
        unsafe { GetSystemMetrics(m) }
    };
    VirtualScreen {
        x: metric(SM_XVIRTUALSCREEN),
        y: metric(SM_YVIRTUALSCREEN),
        w: metric(SM_CXVIRTUALSCREEN),
        h: metric(SM_CYVIRTUALSCREEN),
    }
}

/// Whether the key with this virtual-key code is physically down now.
pub fn key_down(vk: u16) -> bool {
    // SAFETY: a plain query of the keyboard state; no pointers involved.
    let state = unsafe { GetAsyncKeyState(i32::from(vk)) };
    state < 0
}

/// The pointer position; `None` on a locked or secure desktop.
pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    // SAFETY: `p` is a valid, writable POINT for the duration of the call.
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// The keyboard layout of the foreground window's thread, or this
/// thread's when there is no foreground window: the user types into the
/// foreground window, so that is the layout a character means.
pub fn active_layout() -> HKL {
    // SAFETY: GetForegroundWindow takes no arguments and only reads state.
    let hwnd: HWND = unsafe { GetForegroundWindow() };
    if !hwnd.is_invalid() {
        // SAFETY: a stale or invalid window handle makes this return 0; no
        // process id is asked for.
        let tid = unsafe { GetWindowThreadProcessId(hwnd, None) };
        if tid != 0 {
            // SAFETY: GetKeyboardLayout accepts any thread id.
            let hkl = unsafe { GetKeyboardLayout(tid) };
            if !hkl.is_invalid() {
                return hkl;
            }
        }
    }
    // SAFETY: 0 means the calling thread.
    unsafe { GetKeyboardLayout(0) }
}

/// Where `layout` puts `ch`; `None` when no key types it.
pub fn layout_key(ch: char, layout: HKL) -> Option<LayoutKey> {
    let mut buf = [0u16; 2];
    let [unit] = ch.encode_utf16(&mut buf) else {
        return None;
    };
    // SAFETY: VkKeyScanExW reads only its arguments; any HKL value is accepted.
    let r = unsafe { VkKeyScanExW(*unit, layout) };
    if r == -1 {
        return None;
    }
    let [vk, state] = r.to_le_bytes();
    // SAFETY: MapVirtualKeyExW reads only its arguments.
    let scan = unsafe { MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, Some(layout)) };
    Some(LayoutKey {
        vk: u16::from(vk),
        scan: u16::try_from(scan).unwrap_or(0),
        shift: state & 1 != 0,
        ctrl: state & 2 != 0,
        alt: state & 4 != 0,
    })
}

/// The real operating system. Layout lookups are cached per character and
/// layout: a long string would otherwise ask twice per character.
#[derive(Default)]
pub struct WinOs {
    cache: HashMap<(char, isize), Option<LayoutKey>>,
}

impl WinOs {
    /// The real thing.
    pub fn new() -> Self {
        Self::default()
    }
}

impl InputOs for WinOs {
    fn send(&mut self, events: &[Event]) -> Result<(), InputError> {
        send_events(events)
    }
    fn virtual_screen(&self) -> VirtualScreen {
        virtual_screen()
    }
    fn cursor(&self) -> Option<(i32, i32)> {
        cursor_pos()
    }
    fn layout_key(&mut self, ch: char) -> Option<LayoutKey> {
        let hkl = active_layout();
        *self
            .cache
            .entry((ch, hkl.0 as isize))
            .or_insert_with(|| layout_key(ch, hkl))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_carry_every_field() {
        let ev = Event::Key {
            vk: 0,
            scan: 0x11,
            flags: 0x8,
        };
        let input = to_input(&ev);
        assert_eq!(input.r#type, INPUT_KEYBOARD);
        // SAFETY: the record was built with its `ki` member just above.
        let ki = unsafe { input.Anonymous.ki };
        assert_eq!((ki.wVk.0, ki.wScan, ki.dwFlags.0), (0, 0x11, 0x8));
        // The size SendInput is told must be the union's largest member's.
        assert_eq!(
            size_of::<INPUT>(),
            if cfg!(target_pointer_width = "64") {
                40
            } else {
                28
            }
        );
    }

    #[test]
    fn reading_the_desktop_and_cursor_changes_nothing() {
        let vs = virtual_screen();
        // A headless runner may report an empty desktop; a real one has area.
        assert!(vs.w >= 0 && vs.h >= 0);
        let _ = cursor_pos();
    }

    #[test]
    fn the_active_layout_types_ascii_letters() {
        // Every layout Windows ships types `a` somewhere; on a runner with
        // no input desktop the lookup may fail, which is not this test's
        // concern.
        if let Some(k) = layout_key('a', active_layout()) {
            assert_ne!(k.vk, 0);
        }
        assert_eq!(layout_key('\u{1F600}', active_layout()), None);
    }
}
