// SPDX-License-Identifier: GPL-3.0-or-later
//! The few operating-system facts and actions the input backends need, as a
//! trait, so every backend's logic runs in tests against a recording fake
//! and only [`crate::win_os::WinOs`] ever reaches `SendInput`.

use macronaut_engine::InputError;

/// One input record, before it becomes a Windows `INPUT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A keyboard record (`KEYBDINPUT`).
    Key {
        /// Virtual key, 0 when the scancode or the character says it all.
        vk: u16,
        /// Scancode, or the UTF-16 unit with `KEYEVENTF_UNICODE`.
        scan: u16,
        /// `KEYEVENTF_*` bits.
        flags: u32,
    },
    /// A mouse record (`MOUSEINPUT`).
    Mouse {
        /// x, or the normalised x with `MOUSEEVENTF_ABSOLUTE`.
        dx: i32,
        /// y, likewise.
        dy: i32,
        /// Wheel delta (two's complement when negative) or X button number.
        data: u32,
        /// `MOUSEEVENTF_*` bits.
        flags: u32,
    },
}

/// The virtual desktop: every monitor's bounding box. Its x is negative when
/// a monitor sits left of the primary one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualScreen {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

/// Where the active keyboard layout puts a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutKey {
    /// The virtual key.
    pub vk: u16,
    /// Its scancode on this layout; 0 when the layout has none.
    pub scan: u16,
    /// Shift is part of the character.
    pub shift: bool,
    /// Ctrl is part of the character (with `alt`: AltGr).
    pub ctrl: bool,
    /// Alt is part of the character (with `ctrl`: AltGr).
    pub alt: bool,
}

/// What the input backends ask of the operating system.
pub trait InputOs {
    /// Send records in one `SendInput` call. Fewer accepted than given is an
    /// error: something (usually UIPI) blocked the input.
    fn send(&mut self, events: &[Event]) -> Result<(), InputError>;
    /// The virtual desktop, in the process's DPI space.
    fn virtual_screen(&self) -> VirtualScreen;
    /// The pointer position, in the same space.
    fn cursor(&self) -> Option<(i32, i32)>;
    /// The key the active layout (the foreground window's) types `ch` with.
    fn layout_key(&mut self, ch: char) -> Option<LayoutKey>;
}

/// A recording [`InputOs`] for tests: nothing reaches Windows.
#[derive(Clone, Debug)]
pub struct FakeOs {
    /// Every `send` call, in order, one entry per call.
    pub calls: Vec<Vec<Event>>,
    /// What `virtual_screen` answers.
    pub screen: VirtualScreen,
    /// What `cursor` answers.
    pub pointer: Option<(i32, i32)>,
    /// What `layout_key` answers per character; absent means unmappable.
    pub layout: Vec<(char, LayoutKey)>,
    /// Make every `send` fail.
    pub fail: bool,
}

impl Default for FakeOs {
    fn default() -> Self {
        FakeOs {
            calls: Vec::new(),
            screen: VirtualScreen {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
            pointer: Some((0, 0)),
            layout: Vec::new(),
            fail: false,
        }
    }
}

impl FakeOs {
    /// A fake with a US-like layout for ASCII letters, digits and space.
    pub fn us_layout() -> FakeOs {
        let mut os = FakeOs::default();
        for ch in ('a'..='z').chain('0'..='9') {
            let name = ch.to_string();
            let scan = crate::keys::scancode(&name).map_or(0, |s| s.code);
            let vk = ch.to_ascii_uppercase() as u16;
            os.layout.push((
                ch,
                LayoutKey {
                    vk,
                    scan,
                    shift: false,
                    ctrl: false,
                    alt: false,
                },
            ));
            if ch.is_ascii_lowercase() {
                os.layout.push((
                    ch.to_ascii_uppercase(),
                    LayoutKey {
                        vk,
                        scan,
                        shift: true,
                        ctrl: false,
                        alt: false,
                    },
                ));
            }
        }
        os.layout.push((
            ' ',
            LayoutKey {
                vk: 0x20,
                scan: 0x39,
                shift: false,
                ctrl: false,
                alt: false,
            },
        ));
        os
    }

    /// Every record sent, flattened.
    pub fn events(&self) -> Vec<Event> {
        self.calls.iter().flatten().copied().collect()
    }
}

impl InputOs for FakeOs {
    fn send(&mut self, events: &[Event]) -> Result<(), InputError> {
        if self.fail {
            return Err(InputError::Failed("refused".into()));
        }
        self.calls.push(events.to_vec());
        Ok(())
    }
    fn virtual_screen(&self) -> VirtualScreen {
        self.screen
    }
    fn cursor(&self) -> Option<(i32, i32)> {
        self.pointer
    }
    fn layout_key(&mut self, ch: char) -> Option<LayoutKey> {
        self.layout.iter().find(|(c, _)| *c == ch).map(|(_, k)| *k)
    }
}
