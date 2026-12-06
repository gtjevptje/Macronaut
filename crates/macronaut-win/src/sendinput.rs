// SPDX-License-Identifier: GPL-3.0-or-later
//! The SendInput backend: input records, typing plans and their pacing.
//!
//! Everything here is pure except the one [`InputOs::send`] call per record,
//! so the tests run the whole backend against a recording fake. Typing goes
//! one record per call, paced per character: a game that polls the keyboard
//! once a frame loses most of a string sent as one array.

use macronaut_core::script::{Button, KeyPositions, SendAs};
use macronaut_engine::{Clock, Input, InputError, SystemClock, TypeOpts};

use crate::keys::{self, Modifier, Scan, Vk};
use crate::platform::{Event, InputOs, LayoutKey, VirtualScreen};

/// `KEYEVENTF_EXTENDEDKEY`.
pub const KEY_EXTENDED: u32 = 0x1;
/// `KEYEVENTF_KEYUP`.
pub const KEY_UP: u32 = 0x2;
/// `KEYEVENTF_UNICODE`.
pub const KEY_UNICODE: u32 = 0x4;
/// `KEYEVENTF_SCANCODE`.
pub const KEY_SCANCODE: u32 = 0x8;

/// `MOUSEEVENTF_MOVE`.
pub const MOUSE_MOVE: u32 = 0x0001;
/// `MOUSEEVENTF_XDOWN`.
pub const MOUSE_XDOWN: u32 = 0x0080;
/// `MOUSEEVENTF_XUP`.
pub const MOUSE_XUP: u32 = 0x0100;
/// `MOUSEEVENTF_WHEEL`.
pub const MOUSE_WHEEL: u32 = 0x0800;
/// `MOUSEEVENTF_HWHEEL`.
pub const MOUSE_HWHEEL: u32 = 0x1000;
/// `MOUSEEVENTF_VIRTUALDESK`.
pub const MOUSE_VIRTUALDESK: u32 = 0x4000;
/// `MOUSEEVENTF_ABSOLUTE`.
pub const MOUSE_ABSOLUTE: u32 = 0x8000;
/// One wheel notch.
pub const WHEEL_DELTA: i32 = 120;

/// Seconds a key is held at the safe pace.
pub const HOLD: f64 = 0.020;
/// Seconds between keys at the safe pace.
pub const GAP: f64 = 0.010;
/// Seconds a modifier change is given to register.
pub const MOD_SETTLE: f64 = 0.020;
/// Fastest typing rate honoured, characters per second.
pub const MAX_TYPE_CPS: f64 = 200.0;
/// Shortest hold at any rate.
pub const MIN_KEY_HOLD: f64 = 0.002;

/// How long a key is held, the pause after it, and the modifier settle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    /// Seconds down.
    pub hold: f64,
    /// Seconds after release.
    pub gap: f64,
    /// Seconds after a modifier change.
    pub settle: f64,
}

impl Timing {
    /// The safe pace (~33 ch/s), every key still held long enough for a
    /// game that polls once a frame.
    pub const SAFE: Timing = Timing {
        hold: HOLD,
        gap: GAP,
        settle: MOD_SETTLE,
    };
}

/// Key timing for a rate: the safe pace at or below ~33 ch/s, compressed
/// proportionally above it, capped at 200 ch/s.
pub fn key_timing(cps: Option<f64>) -> Timing {
    let Some(cps) = cps.filter(|c| c.is_finite() && *c > 0.0) else {
        return Timing::SAFE;
    };
    let period = 1.0 / cps.min(MAX_TYPE_CPS);
    let safe_period = HOLD + GAP;
    if period >= safe_period {
        return Timing::SAFE;
    }
    let scale = period / safe_period;
    Timing {
        hold: (HOLD * scale).max(MIN_KEY_HOLD),
        gap: GAP * scale,
        settle: MOD_SETTLE * scale,
    }
}

/// Typing timing: as [`key_timing`], but a slow rate stretches the gap,
/// never the hold, so a slow typist still taps rather than holds.
pub fn type_timing(cps: Option<f64>) -> Timing {
    let mut t = key_timing(cps);
    if let Some(c) = cps.filter(|c| c.is_finite() && *c > 0.0) {
        t.gap = t.gap.max(1.0 / c - t.hold);
    }
    t
}

/// A point on the virtual desktop in `SendInput`'s 0..=65535 space.
pub fn normalise(x: i32, y: i32, vs: VirtualScreen) -> (i32, i32) {
    let axis = |v: i32, origin: i32, size: i32| -> i32 {
        if size <= 1 {
            return 0;
        }
        let n = (f64::from(v) - f64::from(origin)) * 65535.0 / f64::from(size - 1);
        n.round_ties_even().clamp(0.0, 65535.0) as i32
    };
    (axis(x, vs.x, vs.w), axis(y, vs.y, vs.h))
}

/// An absolute move to (x, y) anywhere on the virtual desktop.
pub fn move_event(x: i32, y: i32, vs: VirtualScreen) -> Event {
    let (dx, dy) = normalise(x, y, vs);
    Event::Mouse {
        dx,
        dy,
        data: 0,
        flags: MOUSE_MOVE | MOUSE_ABSOLUTE | MOUSE_VIRTUALDESK,
    }
}

/// A button press or release where the pointer is.
pub fn button_event(button: Button, down: bool) -> Event {
    let (flags, data) = match (button, down) {
        (Button::Left, true) => (0x0002, 0),
        (Button::Left, false) => (0x0004, 0),
        (Button::Right, true) => (0x0008, 0),
        (Button::Right, false) => (0x0010, 0),
        (Button::Middle, true) => (0x0020, 0),
        (Button::Middle, false) => (0x0040, 0),
        (Button::X1, true) => (MOUSE_XDOWN, 1),
        (Button::X1, false) => (MOUSE_XUP, 1),
        (Button::X2, true) => (MOUSE_XDOWN, 2),
        (Button::X2, false) => (MOUSE_XUP, 2),
    };
    Event::Mouse {
        dx: 0,
        dy: 0,
        data,
        flags,
    }
}

/// One record per notch: `dy` > 0 up, `dx` > 0 right.
pub fn wheel_events(dx: i32, dy: i32) -> Vec<Event> {
    let notches = |n: i32, flags: u32| {
        let delta = if n > 0 { WHEEL_DELTA } else { -WHEEL_DELTA };
        (0..n.unsigned_abs()).map(move |_| Event::Mouse {
            dx: 0,
            dy: 0,
            // The field is a DWORD; a downward notch is -120 as two's complement.
            data: delta as u32,
            flags,
        })
    };
    notches(dy, MOUSE_WHEEL)
        .chain(notches(dx, MOUSE_HWHEEL))
        .collect()
}

/// A key by scancode.
pub fn scan_event(scan: Scan, up: bool) -> Event {
    let mut flags = KEY_SCANCODE;
    if up {
        flags |= KEY_UP;
    }
    if scan.extended {
        flags |= KEY_EXTENDED;
    }
    Event::Key {
        vk: 0,
        scan: scan.code,
        flags,
    }
}

/// A key by virtual key, with its scancode as a hint for applications that
/// read it.
pub fn vk_event(vk: Vk, scan: u16, up: bool) -> Event {
    let mut flags = 0;
    if up {
        flags |= KEY_UP;
    }
    if vk.extended {
        flags |= KEY_EXTENDED;
    }
    Event::Key {
        vk: vk.code,
        scan,
        flags,
    }
}

/// One UTF-16 unit as a character record.
pub fn unicode_event(unit: u16, up: bool) -> Event {
    Event::Key {
        vk: 0,
        scan: unit,
        flags: if up {
            KEY_UNICODE | KEY_UP
        } else {
            KEY_UNICODE
        },
    }
}

/// The Enter key a newline is typed as: the character U+000A would arrive
/// as Ctrl+Enter.
fn enter_event(up: bool) -> Event {
    Event::Key {
        vk: 0x0D,
        scan: 0,
        flags: if up { KEY_UP } else { 0 },
    }
}

/// The real Shift the character path presses around capitals.
fn shift_vk_event(up: bool) -> Event {
    Event::Key {
        vk: 0x10,
        scan: 0x2A,
        flags: if up { KEY_UP } else { 0 },
    }
}

/// The scancode of a modifier the key-position path holds.
fn modifier_scan(m: Modifier) -> Scan {
    match m {
        Modifier::Shift => Scan {
            code: 0x2A,
            extended: false,
        },
        Modifier::Ctrl => Scan {
            code: 0x1D,
            extended: false,
        },
        Modifier::Alt => Scan {
            code: 0x38,
            extended: false,
        },
        Modifier::Win => Scan {
            code: 0x5B,
            extended: true,
        },
    }
}

/// One step of a typing plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    /// Send one record.
    Send(Event),
    /// Hold a modifier; `up` is the record that lets it go again.
    ModDown {
        /// Which modifier.
        modifier: Modifier,
        /// The press.
        down: Event,
        /// The release, sent on a later `ModUp` or when the run ends.
        up: Event,
    },
    /// Let a held modifier go.
    ModUp(Modifier),
    /// Wait until this many seconds after the previous deadline.
    Pace(f64),
}

/// A string's typing, one list of steps per character. Stop is asked
/// before each character, so a character is always finished.
pub type Plan = Vec<Vec<Op>>;

fn normalise_newlines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// The character path: every character as Unicode records, newlines as a
/// real Enter, and a real Shift around runs of capitals when asked.
pub fn plan_chars(text: &str, timing: Timing, shift_for_capitals: bool) -> Plan {
    let mut plan = Vec::new();
    let mut shift_held = false;
    for ch in normalise_newlines(text).chars() {
        let mut ops = Vec::new();
        let capital = shift_for_capitals && ch.is_uppercase();
        if shift_held && !capital {
            ops.push(Op::ModUp(Modifier::Shift));
            ops.push(Op::Pace(timing.settle));
            shift_held = false;
        }
        if capital && !shift_held {
            ops.push(Op::ModDown {
                modifier: Modifier::Shift,
                down: shift_vk_event(false),
                up: shift_vk_event(true),
            });
            ops.push(Op::Pace(timing.settle));
            shift_held = true;
        }
        if ch == '\n' || ch == '\r' {
            tap(&mut ops, enter_event(false), enter_event(true), timing);
        } else {
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf) {
                tap(
                    &mut ops,
                    unicode_event(*unit, false),
                    unicode_event(*unit, true),
                    timing,
                );
            }
        }
        plan.push(ops);
    }
    if shift_held {
        plan.push(vec![Op::ModUp(Modifier::Shift), Op::Pace(timing.settle)]);
    }
    plan
}

fn tap(ops: &mut Vec<Op>, down: Event, up: Event, timing: Timing) {
    ops.push(Op::Send(down));
    ops.push(Op::Pace(timing.hold));
    ops.push(Op::Send(up));
    ops.push(Op::Pace(timing.gap));
}

/// Which keys a character is typed with on the key-position path.
pub enum Positions<'a> {
    /// A US keyboard's, whatever the layout.
    Us,
    /// The active layout's, looked up per character.
    Layout(&'a mut dyn FnMut(char) -> Option<LayoutKey>),
}

/// The QWERTY key and modifiers a character needs, or `None` when no key
/// types it (it then goes as a Unicode character).
fn resolve(ch: char, positions: &mut Positions<'_>) -> Option<(Scan, Vec<Modifier>)> {
    if ch == '\n' || ch == '\r' {
        return keys::scancode("enter").map(|s| (s, Vec::new()));
    }
    match positions {
        Positions::Us => {
            let (name, shift) = keys::us_position(ch)?;
            let scan = keys::scancode(name)?;
            Some((
                scan,
                if shift {
                    vec![Modifier::Shift]
                } else {
                    Vec::new()
                },
            ))
        }
        Positions::Layout(lookup) => {
            let k = lookup(ch)?;
            let name = keys::qwerty_name_for_scan(k.scan)?;
            let scan = keys::scancode(name)?;
            let mut mods = Vec::new();
            if k.shift {
                mods.push(Modifier::Shift);
            }
            if k.ctrl {
                mods.push(Modifier::Ctrl);
            }
            if k.alt {
                mods.push(Modifier::Alt);
            }
            Some((scan, mods))
        }
    }
}

/// The key-position path: every character as the key that types it, with
/// the modifiers it needs held, kept held across a run that needs them.
pub fn plan_keys(text: &str, timing: Timing, mut positions: Positions<'_>) -> Plan {
    let mut plan = Vec::new();
    let mut held: Vec<Modifier> = Vec::new();
    for ch in normalise_newlines(text).chars() {
        let mut ops = Vec::new();
        match resolve(ch, &mut positions) {
            Some((scan, wanted)) => {
                let mut changed = false;
                for m in held.clone().iter().rev() {
                    if !wanted.contains(m) {
                        ops.push(Op::ModUp(*m));
                        held.retain(|h| h != m);
                        changed = true;
                    }
                }
                for m in &wanted {
                    if !held.contains(m) {
                        let sc = modifier_scan(*m);
                        ops.push(Op::ModDown {
                            modifier: *m,
                            down: scan_event(sc, false),
                            up: scan_event(sc, true),
                        });
                        held.push(*m);
                        changed = true;
                    }
                }
                if changed {
                    ops.push(Op::Pace(timing.settle));
                }
                tap(
                    &mut ops,
                    scan_event(scan, false),
                    scan_event(scan, true),
                    timing,
                );
            }
            None => {
                if !held.is_empty() {
                    for m in held.iter().rev() {
                        ops.push(Op::ModUp(*m));
                    }
                    held.clear();
                    ops.push(Op::Pace(timing.settle));
                }
                let mut buf = [0u16; 2];
                for unit in ch.encode_utf16(&mut buf) {
                    tap(
                        &mut ops,
                        unicode_event(*unit, false),
                        unicode_event(*unit, true),
                        Timing::SAFE,
                    );
                }
            }
        }
        plan.push(ops);
    }
    plan
}

/// Run a plan: one `send` per record, deadlines kept by `clock`, Stop asked
/// before each character. Modifiers still held when it ends (finished,
/// stopped or failed) are released in reverse order.
pub fn run_plan(
    plan: &[Vec<Op>],
    send: &mut dyn FnMut(&Event) -> Result<(), InputError>,
    clock: &mut dyn Clock,
    keep_going: &dyn Fn() -> bool,
) -> Result<(), InputError> {
    let mut held: Vec<(Modifier, Event)> = Vec::new();
    let mut due = clock.now();
    let mut result = Ok(());
    'chars: for ops in plan {
        if !keep_going() {
            break;
        }
        for op in ops {
            let step = match op {
                Op::Send(ev) => send(ev),
                Op::ModDown { modifier, down, up } => {
                    let r = send(down);
                    if r.is_ok() {
                        held.push((*modifier, *up));
                    }
                    r
                }
                Op::ModUp(m) => match held.iter().position(|(h, _)| h == m) {
                    Some(i) => {
                        let (_, up) = held.remove(i);
                        send(&up)
                    }
                    None => Ok(()),
                },
                Op::Pace(secs) => {
                    due += secs;
                    let now = clock.now();
                    if due > now {
                        clock.sleep(due - now);
                    } else {
                        // Overran: carry on from now rather than race to
                        // catch up, which would bunch keys together.
                        due = now;
                    }
                    Ok(())
                }
            };
            if let Err(e) = step {
                result = Err(e);
                break 'chars;
            }
        }
    }
    for (_, up) in held.iter().rev() {
        if let Err(e) = send(up)
            && result.is_ok()
        {
            result = Err(e);
        }
    }
    result
}

/// How single keys are pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRoute {
    /// By scancode where the table has one (setting `sendinput`): games
    /// that read the hardware position see a real key.
    Scancodes,
    /// By virtual key (setting `pynput`): ordinary windows, the message
    /// queue's semantics.
    VirtualKeys,
}

/// The SendInput backend. `O` is the operating system (the real one is
/// [`crate::win_os::WinOs`]); `C` keeps the typing deadlines.
pub struct SendInputBackend<O: InputOs, C: Clock = SystemClock> {
    os: O,
    clock: C,
    route: KeyRoute,
}

/// How a key name is pressed, decided the same way for its press and its
/// release so a key never sticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Scan(Scan),
    Vk(Vk, u16),
    Unicode(u16),
}

impl<O: InputOs, C: Clock> SendInputBackend<O, C> {
    /// A backend over `os`, pressing keys by `route`.
    pub fn new(os: O, clock: C, route: KeyRoute) -> Self {
        SendInputBackend { os, clock, route }
    }

    /// The operating-system side, for tests to inspect.
    pub fn os(&self) -> &O {
        &self.os
    }

    /// How keys are pressed.
    pub fn route(&self) -> KeyRoute {
        self.route
    }

    /// A captured character as the QWERTY key the active layout puts it on
    /// (on AZERTY the `z` the user typed is the key at QWERTY `w`). Named
    /// keys and characters with no key are returned unchanged.
    pub fn translate_name(&mut self, name: &str) -> String {
        let mut chars = name.chars();
        if let (Some(ch), None) = (chars.next(), chars.next())
            && let Some(k) = self.os.layout_key(ch)
            && let Some(q) = keys::qwerty_name_for_scan(k.scan)
        {
            return q.to_string();
        }
        name.to_string()
    }

    fn press_for(&mut self, name: &str) -> Result<Press, InputError> {
        let canonical = macronaut_engine::keys::parse_key(name)
            .ok_or_else(|| InputError::UnknownKey(name.to_string()))?;
        if self.route == KeyRoute::Scancodes {
            let translated = self.translate_name(&canonical);
            if let Some(scan) = keys::scancode(&translated) {
                return Ok(Press::Scan(scan));
            }
        }
        if let Some(vk) = keys::vk(&canonical) {
            let hint = keys::scancode(&canonical).map_or(0, |s| s.code);
            return Ok(Press::Vk(vk, hint));
        }
        let mut chars = canonical.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) => {
                if let Some(k) = self.os.layout_key(ch) {
                    let vk = Vk {
                        code: k.vk,
                        extended: keys::vk_is_extended(k.vk),
                    };
                    return Ok(Press::Vk(vk, k.scan));
                }
                let mut buf = [0u16; 2];
                match ch.encode_utf16(&mut buf) {
                    [unit] => Ok(Press::Unicode(*unit)),
                    _ => Err(InputError::UnknownKey(name.to_string())),
                }
            }
            _ => Err(InputError::UnknownKey(name.to_string())),
        }
    }

    fn key(&mut self, name: &str, up: bool) -> Result<(), InputError> {
        let ev = match self.press_for(name)? {
            Press::Scan(s) => scan_event(s, up),
            Press::Vk(vk, hint) => vk_event(vk, hint, up),
            Press::Unicode(unit) => unicode_event(unit, up),
        };
        self.os.send(&[ev])
    }
}

impl<O: InputOs, C: Clock> Input for SendInputBackend<O, C> {
    fn move_to(&mut self, x: i32, y: i32) -> Result<(), InputError> {
        let vs = self.os.virtual_screen();
        self.os.send(&[move_event(x, y, vs)])
    }

    fn position(&mut self) -> Option<(i32, i32)> {
        self.os.cursor()
    }

    fn button_down(&mut self, button: Button) -> Result<(), InputError> {
        self.os.send(&[button_event(button, true)])
    }

    fn button_up(&mut self, button: Button) -> Result<(), InputError> {
        self.os.send(&[button_event(button, false)])
    }

    fn wheel(&mut self, dx: i32, dy: i32) -> Result<(), InputError> {
        for ev in wheel_events(dx, dy) {
            self.os.send(&[ev])?;
        }
        Ok(())
    }

    fn key_down(&mut self, name: &str) -> Result<(), InputError> {
        self.key(name, false)
    }

    fn key_up(&mut self, name: &str) -> Result<(), InputError> {
        self.key(name, true)
    }

    fn type_text(
        &mut self,
        text: &str,
        opts: &TypeOpts,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<(), InputError> {
        let timing = type_timing(opts.cps);
        let send_as = match opts.send_as {
            SendAs::Auto => self.default_send_as(),
            other => other,
        };
        let plan = match send_as {
            SendAs::Keys => {
                let os = &mut self.os;
                let mut lookup = |ch: char| os.layout_key(ch);
                let positions = match opts.key_positions {
                    KeyPositions::Us => Positions::Us,
                    KeyPositions::Layout | KeyPositions::Default => Positions::Layout(&mut lookup),
                };
                plan_keys(text, timing, positions)
            }
            SendAs::Chars | SendAs::Auto => plan_chars(text, timing, opts.shift_for_capitals),
        };
        let os = &mut self.os;
        run_plan(
            &plan,
            &mut |ev| os.send(&[*ev]),
            &mut self.clock,
            keep_going,
        )
    }

    fn default_send_as(&self) -> SendAs {
        match self.route {
            KeyRoute::Scancodes => SendAs::Keys,
            KeyRoute::VirtualKeys => SendAs::Chars,
        }
    }
}

#[cfg(test)]
mod tests;
