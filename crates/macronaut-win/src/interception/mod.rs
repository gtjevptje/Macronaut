// SPDX-License-Identifier: GPL-3.0-or-later
//! The Interception driver backend: input sent as a real keyboard or mouse.
//!
//! Some games reject every user-mode injection (SendInput included); a
//! kernel filter driver's strokes look like hardware. The driver sends as
//! one of twenty device slots (keyboards 0-9, mice 10-19), and the first
//! slot of a class is often a virtual device whose strokes vanish, so the
//! user identifies the real one once (`--identify`): the slot and its
//! hardware ID are saved, and because slots follow attach order and shuffle
//! on reboot, the hardware ID finds the device again at startup.
//!
//! The pure parts (device file, slot resolution, stroke layout) are here;
//! the DLL calls are in [`dll`]. The backend runs against the [`Driver`]
//! trait so its tests never send a stroke.

#[cfg(windows)]
pub mod dll;
#[cfg(test)]
mod tests;

use std::path::Path;

use macronaut_core::script::{Button, KeyPositions, SendAs};
use macronaut_engine::{Clock, Input, InputError, SystemClock, TypeOpts};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::keys::{self, Scan};
use crate::platform::{Event, InputOs, VirtualScreen};
use crate::sendinput::{self, KEY_EXTENDED, KEY_SCANCODE, KEY_UP, Positions};

/// A class of device the driver sends as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceClass {
    /// Slots 0-9.
    Keyboard,
    /// Slots 10-19.
    Mouse,
}

impl DeviceClass {
    /// The slots of this class.
    pub fn slots(self) -> std::ops::Range<u8> {
        match self {
            DeviceClass::Keyboard => 0..10,
            DeviceClass::Mouse => 10..20,
        }
    }

    /// The device-file keys this class is saved under. The keyboard keeps
    /// the unprefixed names, which existing device files use.
    pub fn file_keys(self) -> (&'static str, &'static str) {
        match self {
            DeviceClass::Keyboard => ("keyboard_device", "hwid"),
            DeviceClass::Mouse => ("mouse_device", "mouse_hwid"),
        }
    }

    /// The command-line flag that identifies this class.
    pub fn identify_flag(self) -> &'static str {
        match self {
            DeviceClass::Keyboard => "--identify",
            DeviceClass::Mouse => "--identify-mouse",
        }
    }

    /// The word used in messages.
    pub fn noun(self) -> &'static str {
        match self {
            DeviceClass::Keyboard => "keyboard",
            DeviceClass::Mouse => "mouse",
        }
    }

    /// The class a slot belongs to.
    pub fn of_slot(slot: u8) -> Option<DeviceClass> {
        match slot {
            0..10 => Some(DeviceClass::Keyboard),
            10..20 => Some(DeviceClass::Mouse),
            _ => None,
        }
    }
}

/// What can go wrong with the driver.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum InterceptionError {
    /// The DLL could not be loaded or lacks an export.
    #[error("interception.dll could not be loaded: {0}")]
    Dll(String),
    /// The DLL loaded but the driver did not answer.
    #[error(
        "Interception driver not installed/loaded. Install it (admin: install-interception.exe /install) and REBOOT, then retry."
    )]
    DriverMissing,
    /// The device saved by identify is not attached any more.
    #[error(
        "The {noun} saved by {flag} is not attached (slots shuffle on reboot/replug and the hardware ID matched no device). Re-run {flag}."
    )]
    NotAttached {
        /// `keyboard` or `mouse`.
        noun: &'static str,
        /// The flag that re-identifies it.
        flag: &'static str,
    },
    /// No device of this class is attached at all.
    #[error("no {0} is attached to the Interception driver")]
    NoDevice(&'static str),
    /// The driver refused a stroke.
    #[error("the Interception driver refused the stroke")]
    SendFailed,
}

impl From<InterceptionError> for InputError {
    fn from(e: InterceptionError) -> Self {
        InputError::Failed(e.to_string())
    }
}

/// What the device file holds for one class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The slot it was on when saved.
    pub slot: u8,
    /// Its hardware ID; `None` when the file has only a slot.
    pub hwid: Option<String>,
}

fn read_file(path: &Path) -> Map<String, Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default()
}

/// What the device file at `path` saves for `class`. An absent or corrupt
/// file, or a slot outside the class's range, saves nothing.
pub fn load_saved(path: &Path, class: DeviceClass) -> Option<Saved> {
    let (slot_key, hwid_key) = class.file_keys();
    let data = read_file(path);
    let slot = match data.get(slot_key)? {
        Value::Number(n) => u8::try_from(n.as_i64()?).ok()?,
        Value::String(s) => s.trim().parse().ok()?,
        _ => return None,
    };
    if !class.slots().contains(&slot) {
        return None;
    }
    let hwid = data
        .get(hwid_key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(Saved { slot, hwid })
}

/// Save one class's slot, merged into the file so identifying the mouse
/// keeps the saved keyboard. Written to a temporary file and renamed, so a
/// crash mid-write never leaves half a file.
pub fn save_slot(
    path: &Path,
    class: DeviceClass,
    slot: u8,
    hwid: Option<&str>,
) -> std::io::Result<()> {
    let (slot_key, hwid_key) = class.file_keys();
    let mut data = read_file(path);
    data.insert(slot_key.into(), Value::from(slot));
    data.insert(
        hwid_key.into(),
        hwid.map_or(Value::Null, |h| Value::from(h.to_string())),
    );
    let text = serde_json::to_string_pretty(&Value::Object(data)).map_err(std::io::Error::other)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// Which slot to send as, and whether the file needs rewriting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The slot.
    pub slot: u8,
    /// The saved device moved to this slot; the file should say so.
    pub moved: bool,
    /// Nothing was saved and the first attached device was taken.
    pub guessed: bool,
}

/// Choose the send slot from what was saved and what is attached now
/// (`attached`: slot and hardware ID of every device of the class).
pub fn resolve(
    class: DeviceClass,
    saved: Option<&Saved>,
    attached: &[(u8, String)],
) -> Result<Resolved, InterceptionError> {
    match saved {
        Some(Saved {
            slot,
            hwid: Some(hwid),
        }) => {
            let found = attached
                .iter()
                .find(|(s, h)| class.slots().contains(s) && h == hwid)
                .map(|(s, _)| *s)
                .ok_or(InterceptionError::NotAttached {
                    noun: class.noun(),
                    flag: class.identify_flag(),
                })?;
            Ok(Resolved {
                slot: found,
                moved: found != *slot,
                guessed: false,
            })
        }
        Some(Saved { slot, hwid: None }) => Ok(Resolved {
            slot: *slot,
            moved: false,
            guessed: false,
        }),
        None => attached
            .iter()
            .map(|(s, _)| *s)
            .filter(|s| class.slots().contains(s))
            .min()
            .map(|slot| Resolved {
                slot,
                moved: false,
                guessed: true,
            })
            .ok_or(InterceptionError::NoDevice(class.noun())),
    }
}

/// `InterceptionKeyStroke`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyStroke {
    /// Scancode.
    pub code: u16,
    /// `INTERCEPTION_KEY_*` bits: 1 up, 2 E0, 4 E1.
    pub state: u16,
    /// Device-specific extra information.
    pub information: u32,
}

/// `InterceptionMouseStroke`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseStroke {
    /// `INTERCEPTION_MOUSE_*` button and wheel bits.
    pub state: u16,
    /// 0 relative, 1 absolute, 2 virtual desktop.
    pub flags: u16,
    /// Wheel delta.
    pub rolling: i16,
    /// x, or the normalised x when absolute.
    pub x: i32,
    /// y, likewise.
    pub y: i32,
    /// Device-specific extra information.
    pub information: u32,
}

/// `INTERCEPTION_MOUSE_MOVE_ABSOLUTE`.
pub const MOUSE_MOVE_ABSOLUTE: u16 = 0x1;
/// `INTERCEPTION_MOUSE_VIRTUAL_DESKTOP`.
pub const MOUSE_VIRTUAL_DESKTOP: u16 = 0x2;
/// `INTERCEPTION_MOUSE_WHEEL`.
pub const MOUSE_WHEEL: u16 = 0x400;
/// `INTERCEPTION_MOUSE_HWHEEL`.
pub const MOUSE_HWHEEL: u16 = 0x800;

/// A key by scancode.
pub fn key_stroke(scan: Scan, up: bool) -> KeyStroke {
    let mut state = 0;
    if up {
        state |= 1;
    }
    if scan.extended {
        state |= 2;
    }
    KeyStroke {
        code: scan.code,
        state,
        information: 0,
    }
}

/// A button press or release. Relative 0, 0 so the pointer stays put.
pub fn button_stroke(button: Button, down: bool) -> MouseStroke {
    let bit = match button {
        Button::Left => 0x001,
        Button::Right => 0x004,
        Button::Middle => 0x010,
        Button::X1 => 0x040,
        Button::X2 => 0x100,
    };
    MouseStroke {
        state: if down { bit } else { bit << 1 },
        ..MouseStroke::default()
    }
}

/// One stroke per wheel notch: `dy` > 0 up, `dx` > 0 right.
pub fn wheel_strokes(dx: i32, dy: i32) -> Vec<MouseStroke> {
    let notches = |n: i32, state: u16| {
        let rolling = if n > 0 { 120 } else { -120 };
        (0..n.unsigned_abs()).map(move |_| MouseStroke {
            state,
            rolling,
            ..MouseStroke::default()
        })
    };
    notches(dy, MOUSE_WHEEL)
        .chain(notches(dx, MOUSE_HWHEEL))
        .collect()
}

/// An absolute move anywhere on the virtual desktop, in the same 0..=65535
/// space SendInput uses, so both backends land on the same pixel.
pub fn move_stroke(x: i32, y: i32, vs: VirtualScreen) -> MouseStroke {
    let (nx, ny) = sendinput::normalise(x, y, vs);
    MouseStroke {
        flags: MOUSE_MOVE_ABSOLUTE | MOUSE_VIRTUAL_DESKTOP,
        x: nx,
        y: ny,
        ..MouseStroke::default()
    }
}

/// What the backend needs from the driver.
pub trait Driver {
    /// Slot and hardware ID of every attached device of `class`.
    fn attached(&mut self, class: DeviceClass) -> Vec<(u8, String)>;
    /// Send a key stroke as `slot`.
    fn send_key(&mut self, slot: u8, stroke: KeyStroke) -> Result<(), InterceptionError>;
    /// Send a mouse stroke as `slot`.
    fn send_mouse(&mut self, slot: u8, stroke: MouseStroke) -> Result<(), InterceptionError>;
}

/// The Interception backend: keys and buttons through the driver; the
/// pointer read, the layout and keys the driver has no scancode for through
/// `os`. `C` keeps the typing deadlines.
pub struct InterceptionBackend<D: Driver, O: InputOs, C: Clock = SystemClock> {
    parts: Parts<D, O>,
    clock: C,
}

/// Everything but the clock, so a typing run can lend the clock and the
/// rest separately.
struct Parts<D: Driver, O: InputOs> {
    driver: Option<D>,
    os: O,
    device_file: std::path::PathBuf,
    keyboard: Option<u8>,
    mouse: Option<u8>,
}

impl<D: Driver, O: InputOs, C: Clock> InterceptionBackend<D, O, C> {
    /// A backend over `driver` (`None` when the driver is missing: every
    /// call then fails with that reason). `device_file` is where identify
    /// saved the slots (`interception.json` in the data folder).
    pub fn new(driver: Option<D>, os: O, clock: C, device_file: &Path) -> Self {
        InterceptionBackend {
            parts: Parts {
                driver,
                os,
                device_file: device_file.to_path_buf(),
                keyboard: None,
                mouse: None,
            },
            clock,
        }
    }

    /// The operating-system side, for tests to inspect.
    pub fn os(&self) -> &O {
        &self.parts.os
    }

    /// The driver, for tests to inspect.
    pub fn driver(&self) -> Option<&D> {
        self.parts.driver.as_ref()
    }

    /// The slot this class sends as, resolved on first use and then kept.
    pub fn slot(&mut self, class: DeviceClass) -> Result<u8, InterceptionError> {
        self.parts.slot(class)
    }
}

impl<D: Driver, O: InputOs> Parts<D, O> {
    fn slot(&mut self, class: DeviceClass) -> Result<u8, InterceptionError> {
        let cached = match class {
            DeviceClass::Keyboard => self.keyboard,
            DeviceClass::Mouse => self.mouse,
        };
        if let Some(s) = cached {
            return Ok(s);
        }
        let driver = self
            .driver
            .as_mut()
            .ok_or(InterceptionError::DriverMissing)?;
        let saved = load_saved(&self.device_file, class);
        let attached = driver.attached(class);
        let r = resolve(class, saved.as_ref(), &attached)?;
        if r.moved
            && let Some(s) = &saved
            && let Err(e) = save_slot(&self.device_file, class, r.slot, s.hwid.as_deref())
        {
            // The slot is still right for this run; only the file is stale.
            tracing::warn!("could not update {}: {e}", self.device_file.display());
        }
        if r.guessed {
            tracing::info!(
                "no {} identified; sending as the first attached one, slot {}",
                class.noun(),
                r.slot
            );
        }
        match class {
            DeviceClass::Keyboard => self.keyboard = Some(r.slot),
            DeviceClass::Mouse => self.mouse = Some(r.slot),
        }
        Ok(r.slot)
    }

    fn mouse_stroke(&mut self, stroke: MouseStroke) -> Result<(), InputError> {
        let slot = self.slot(DeviceClass::Mouse)?;
        let driver = self
            .driver
            .as_mut()
            .ok_or(InterceptionError::DriverMissing)?;
        Ok(driver.send_mouse(slot, stroke)?)
    }

    /// Send one record of a typing plan: scancode records through the
    /// driver, character records through the OS (the driver has no way to
    /// send a character no key types).
    fn send_record(&mut self, ev: &Event) -> Result<(), InputError> {
        match *ev {
            Event::Key { vk: 0, scan, flags } if flags & KEY_SCANCODE != 0 => {
                let slot = self.slot(DeviceClass::Keyboard)?;
                let stroke = key_stroke(
                    Scan {
                        code: scan,
                        extended: flags & KEY_EXTENDED != 0,
                    },
                    flags & KEY_UP != 0,
                );
                let driver = self
                    .driver
                    .as_mut()
                    .ok_or(InterceptionError::DriverMissing)?;
                Ok(driver.send_key(slot, stroke)?)
            }
            _ => self.os.send(&[*ev]),
        }
    }

    fn key(&mut self, name: &str, up: bool) -> Result<(), InputError> {
        let canonical = macronaut_engine::keys::parse_key(name)
            .ok_or_else(|| InputError::UnknownKey(name.to_string()))?;
        let translated = {
            let mut chars = canonical.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None) => self
                    .os
                    .layout_key(ch)
                    .and_then(|k| keys::qwerty_name_for_scan(k.scan))
                    .map_or_else(|| canonical.clone(), str::to_string),
                _ => canonical.clone(),
            }
        };
        if let Some(scan) = keys::driver_scancode(&translated) {
            return self.send_record(&sendinput::scan_event(scan, up));
        }
        // No scancode (Pause, a character no key types): the OS path, as
        // the virtual-key backend would press it.
        if let Some(vk) = keys::vk(&canonical) {
            return self.os.send(&[sendinput::vk_event(vk, 0, up)]);
        }
        let mut buf = [0u16; 2];
        let mut chars = canonical.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) => match ch.encode_utf16(&mut buf) {
                [unit] => self.os.send(&[sendinput::unicode_event(*unit, up)]),
                _ => Err(InputError::UnknownKey(name.to_string())),
            },
            _ => Err(InputError::UnknownKey(name.to_string())),
        }
    }
}

impl<D: Driver, O: InputOs, C: Clock> Input for InterceptionBackend<D, O, C> {
    fn move_to(&mut self, x: i32, y: i32) -> Result<(), InputError> {
        let vs = self.parts.os.virtual_screen();
        self.parts.mouse_stroke(move_stroke(x, y, vs))
    }

    fn position(&mut self) -> Option<(i32, i32)> {
        // The driver only writes; the OS cursor is what the game reads too.
        self.parts.os.cursor()
    }

    fn button_down(&mut self, button: Button) -> Result<(), InputError> {
        self.parts.mouse_stroke(button_stroke(button, true))
    }

    fn button_up(&mut self, button: Button) -> Result<(), InputError> {
        self.parts.mouse_stroke(button_stroke(button, false))
    }

    fn wheel(&mut self, dx: i32, dy: i32) -> Result<(), InputError> {
        for s in wheel_strokes(dx, dy) {
            self.parts.mouse_stroke(s)?;
        }
        Ok(())
    }

    fn key_down(&mut self, name: &str) -> Result<(), InputError> {
        self.parts.key(name, false)
    }

    fn key_up(&mut self, name: &str) -> Result<(), InputError> {
        self.parts.key(name, true)
    }

    fn type_text(
        &mut self,
        text: &str,
        opts: &TypeOpts,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<(), InputError> {
        let timing = sendinput::type_timing(opts.cps);
        let plan = match opts.send_as {
            SendAs::Chars => sendinput::plan_chars(text, timing, opts.shift_for_capitals),
            SendAs::Keys | SendAs::Auto => {
                let os = &mut self.parts.os;
                let mut lookup = |ch: char| os.layout_key(ch);
                let positions = match opts.key_positions {
                    KeyPositions::Us => Positions::Us,
                    KeyPositions::Layout | KeyPositions::Default => Positions::Layout(&mut lookup),
                };
                sendinput::plan_keys(text, timing, positions)
            }
        };
        let InterceptionBackend { parts, clock } = self;
        sendinput::run_plan(&plan, &mut |ev| parts.send_record(ev), clock, keep_going)
    }

    fn default_send_as(&self) -> SendAs {
        SendAs::Keys
    }
}
