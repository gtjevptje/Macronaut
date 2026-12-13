// SPDX-License-Identifier: GPL-3.0-or-later
//! Keys for the Key / combo editor: how a key name reads on
//! screen, the egui key each name comes from, and the capture gesture. The
//! capture is armed by clicking the field; every key pressed (modifiers
//! included) joins the chord, and letting go of them all ends it, stored
//! modifiers first. Escape cancels and keeps what was there.

use crate::ui::kit::{self, Button, Skin, Tone};
use egui::{Event, EventFilter, Key, Modifiers, Ui};

/// The modifiers in the order a combo stores them.
const MOD_ORDER: [&str; 4] = ["ctrl", "alt", "shift", "win"];

/// How a key name reads on screen, as 2.3.7's `display_key` had it:
/// named keys spelled out, everything else in capitals.
pub fn display_key(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    let named = match n.as_str() {
        "ctrl" => "Ctrl",
        "alt" => "Alt",
        "shift" => "Shift",
        "win" => "Win",
        "enter" => "Enter",
        "tab" => "Tab",
        "space" => "Space",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "esc" => "Esc",
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "home" => "Home",
        "end" => "End",
        "page_up" => "PgUp",
        "page_down" => "PgDn",
        "insert" => "Insert",
        "caps_lock" => "CapsLk",
        "num_lock" => "NumLk",
        "print_screen" => "PrtSc",
        "pause" => "Pause",
        "media_play_pause" => "Play/Pause",
        "media_next" => "Next",
        "media_previous" => "Prev",
        "media_volume_up" => "Volume+",
        "media_volume_down" => "Volume−",
        "media_mute" => "Mute",
        _ => return name.to_uppercase(),
    };
    named.to_string()
}

/// A combo as it reads on screen: "Ctrl+C", "W+A".
pub fn display_combo(keys: &[String]) -> String {
    keys.iter()
        .map(|k| display_key(k))
        .collect::<Vec<_>>()
        .join("+")
}

/// The stored name of an egui key; `None` for one the engine cannot press.
pub fn key_name(key: Key) -> Option<String> {
    let fixed = match key {
        Key::ArrowDown => "down",
        Key::ArrowLeft => "left",
        Key::ArrowRight => "right",
        Key::ArrowUp => "up",
        Key::Escape => "esc",
        Key::Tab => "tab",
        Key::Backspace => "backspace",
        Key::Enter => "enter",
        Key::Space => "space",
        Key::Insert => "insert",
        Key::Delete => "delete",
        Key::Home => "home",
        Key::End => "end",
        Key::PageUp => "page_up",
        Key::PageDown => "page_down",
        Key::Comma => ",",
        Key::Backslash => "\\",
        Key::Slash => "/",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Backtick => "`",
        Key::Minus => "-",
        Key::Period => ".",
        Key::Equals => "=",
        Key::Semicolon => ";",
        Key::Quote => "'",
        _ => {
            let name = key.name();
            // Letters and digits: "A" and "1" (egui names digits "1").
            if name.chars().count() == 1 && name.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Some(name.to_ascii_lowercase());
            }
            // F1 to F20, the function keys the engine knows.
            if let Some(n) = name.strip_prefix('F').and_then(|d| d.parse::<u32>().ok())
                && (1..=20).contains(&n)
            {
                return Some(format!("f{n}"));
            }
            return None;
        }
    };
    Some(fixed.to_string())
}

/// How a capture ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureEnd {
    /// Every key was let go: these keys, modifiers first.
    Done(Vec<String>),
    /// Escape: keep the keys from before.
    Cancelled,
}

/// The key capture of the Key editor.
#[derive(Clone, Debug, Default)]
pub struct Capture {
    armed: bool,
    chord: Vec<String>,
    down: Vec<String>,
    mods: [bool; 3],
    /// The clipboard keys the last poll saw down.
    polled: Vec<&'static str>,
}

/// The keys egui-winit turns into clipboard events (with Ctrl).
pub const CLIP_KEYS: [&str; 3] = ["c", "x", "v"];

/// The clipboard keys the keyboard has physically down right now.
pub fn clip_keys_down() -> Vec<&'static str> {
    CLIP_KEYS
        .into_iter()
        .filter(|k| {
            macronaut_win::win_os::key_down(u16::from(k.as_bytes()[0].to_ascii_uppercase()))
        })
        .collect()
}

impl Capture {
    /// Whether it is waiting for keys.
    pub fn armed(&self) -> bool {
        self.armed
    }

    /// Starts listening for keys.
    pub fn arm(&mut self, now: Modifiers) {
        *self = Capture {
            armed: true,
            mods: [now.ctrl, now.alt, now.shift],
            ..Default::default()
        };
    }

    /// The chord so far, in press order.
    pub fn chord(&self) -> &[String] {
        &self.chord
    }

    fn press(&mut self, name: String) {
        if !self.down.contains(&name) {
            self.down.push(name.clone());
        }
        if !self.chord.contains(&name) {
            self.chord.push(name);
        }
    }

    /// Feeds one frame of input: its events and the modifiers held at the
    /// end of it. Returns how the capture ended, if it did.
    #[cfg(test)]
    pub fn feed(&mut self, events: &[Event], now: Modifiers) -> Option<CaptureEnd> {
        self.feed_polled(events, now, &[])
    }

    /// [`Self::feed`], plus the clipboard keys ("c", "x", "v") the keyboard
    /// reports as physically down. egui-winit turns Ctrl+C/X/V into
    /// clipboard events and drops the key event; a Ctrl+V with nothing
    /// pasteable on the clipboard then produces no event at all, so the
    /// held state is the only trace of the V.
    pub fn feed_polled(
        &mut self,
        events: &[Event],
        now: Modifiers,
        clip_down: &[&str],
    ) -> Option<CaptureEnd> {
        if !self.armed {
            return None;
        }
        // A modifier counts once it goes down, so Ctrl alone is a key.
        let held = [now.ctrl, now.alt, now.shift];
        for (i, name) in MOD_ORDER.iter().take(3).enumerate() {
            if held[i] && !self.mods[i] {
                self.press((*name).to_string());
            }
            if !held[i] {
                self.down.retain(|d| d != name);
            }
        }
        self.mods = held;
        // Ctrl+C/X/V with nothing to copy or paste leave no event: follow
        // the physical key while Ctrl is down.
        if now.ctrl || now.command {
            for name in CLIP_KEYS {
                let down = clip_down.contains(&name);
                if down && !self.polled.contains(&name) {
                    self.press(name.to_string());
                }
                if !down {
                    self.down.retain(|d| d != name);
                }
            }
        }
        self.polled = CLIP_KEYS
            .into_iter()
            .filter(|n| clip_down.contains(n))
            .collect();
        for e in events {
            match e {
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                } => {
                    self.armed = false;
                    return Some(CaptureEnd::Cancelled);
                }
                Event::Key {
                    key,
                    pressed,
                    repeat,
                    ..
                } => {
                    let Some(name) = key_name(*key) else { continue };
                    if *pressed && !*repeat {
                        self.press(name);
                    } else if !*pressed {
                        self.down.retain(|d| *d != name);
                    }
                }
                // Ctrl+C, X and V arrive as clipboard commands, not keys.
                Event::Copy => self.press("c".into()),
                Event::Cut => self.press("x".into()),
                Event::Paste(_) | Event::PasteImage(_) => self.press("v".into()),
                _ => {}
            }
        }
        if !self.chord.is_empty() && self.down.is_empty() {
            self.armed = false;
            return Some(CaptureEnd::Done(order(&self.chord)));
        }
        None
    }
}

/// A chord as it is stored: modifiers first (ctrl, alt, shift, win), then
/// the other keys in the order they were pressed.
pub fn order(chord: &[String]) -> Vec<String> {
    let mut out: Vec<String> = MOD_ORDER
        .iter()
        .filter(|m| chord.iter().any(|c| c == *m))
        .map(|m| (*m).to_string())
        .collect();
    out.extend(
        chord
            .iter()
            .filter(|c| !MOD_ORDER.contains(&c.as_str()))
            .cloned(),
    );
    out
}

/// The capture field: shows the keys, arms on a click, and while armed
/// takes the keyboard (Tab, arrows and Escape included) until the keys are
/// let go. Returns true when `keys` changed.
pub fn capture_field(
    ui: &mut Ui,
    sk: Skin,
    keys: &mut Vec<String>,
    cap: &mut Capture,
    width: f32,
) -> bool {
    let text = if cap.armed() {
        if cap.chord().is_empty() {
            "Press keys…".to_string()
        } else {
            format!("{} …", display_combo(cap.chord()))
        }
    } else if keys.is_empty() {
        "Click here, then press a key…".to_string()
    } else {
        display_combo(keys)
    };
    let resp = Button::new(&text)
        .tone(Tone::Accent)
        .width(width)
        .pulse(cap.armed())
        .tooltip("Press one or more keys together. Capture ends when you let go; Esc cancels.")
        .show(ui, sk);
    let mut changed = false;
    if resp.clicked() && !cap.armed() {
        cap.arm(ui.input(|i| i.modifiers));
        resp.request_focus();
        return false;
    }
    if cap.armed() {
        resp.request_focus();
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                resp.id,
                EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
        let (events, mods) = ui.input(|i| (i.events.clone(), i.modifiers));
        match cap.feed_polled(&events, mods, &clip_keys_down()) {
            Some(CaptureEnd::Done(new)) => {
                changed = *keys != new;
                *keys = new;
                resp.surrender_focus();
            }
            Some(CaptureEnd::Cancelled) => resp.surrender_focus(),
            None => {}
        }
    }
    kit::focus_ring(ui, sk, &resp, sk.n("radius_control"));
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(k: Key, pressed: bool) -> Event {
        Event::Key {
            key: k,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn combos_read_like_2_3_7() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(display_combo(&v(&["ctrl", "c"])), "Ctrl+C");
        assert_eq!(display_combo(&v(&["w", "a"])), "W+A");
        assert_eq!(display_combo(&v(&["shift", "page_up"])), "Shift+PgUp");
        assert_eq!(display_combo(&v(&["f8"])), "F8");
        assert_eq!(display_combo(&v(&["up"])), "↑");
        assert_eq!(display_combo(&[]), "");
    }

    #[test]
    fn egui_keys_map_to_engine_names() {
        assert_eq!(key_name(Key::A).as_deref(), Some("a"));
        assert_eq!(key_name(Key::Num7).as_deref(), Some("7"));
        assert_eq!(key_name(Key::F12).as_deref(), Some("f12"));
        assert_eq!(key_name(Key::F24), None);
        assert_eq!(key_name(Key::PageDown).as_deref(), Some("page_down"));
        assert_eq!(key_name(Key::Escape).as_deref(), Some("esc"));
    }

    #[test]
    fn a_chord_ends_when_every_key_is_let_go() {
        let mut c = Capture::default();
        c.arm(Modifiers::NONE);
        assert_eq!(c.feed(&[key(Key::W, true)], Modifiers::NONE), None);
        assert_eq!(c.feed(&[key(Key::A, true)], Modifiers::NONE), None);
        assert_eq!(c.feed(&[key(Key::W, false)], Modifiers::NONE), None);
        assert_eq!(
            c.feed(&[key(Key::A, false)], Modifiers::NONE),
            Some(CaptureEnd::Done(vec!["w".into(), "a".into()]))
        );
        assert!(!c.armed());
    }

    #[test]
    fn modifiers_are_keys_and_go_first() {
        let mut c = Capture::default();
        c.arm(Modifiers::NONE);
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        assert_eq!(c.feed(&[], ctrl), None);
        assert_eq!(c.feed(&[Event::Copy], ctrl), None);
        assert_eq!(c.feed(&[key(Key::C, false)], ctrl), None);
        assert_eq!(
            c.feed(&[], Modifiers::NONE),
            Some(CaptureEnd::Done(vec!["ctrl".into(), "c".into()]))
        );
        // A lone modifier is a key too.
        c.arm(Modifiers::NONE);
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(c.feed(&[], shift), None);
        assert_eq!(
            c.feed(&[], Modifiers::NONE),
            Some(CaptureEnd::Done(vec!["shift".into()]))
        );
    }

    #[test]
    fn ctrl_v_with_an_image_on_the_clipboard_is_still_ctrl_v() {
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let image = Event::PasteImage(std::sync::Arc::new(egui::ColorImage::example()));
        let mut c = Capture::default();
        c.arm(Modifiers::NONE);
        assert_eq!(c.feed(&[], ctrl), None);
        assert_eq!(c.feed(&[image], ctrl), None);
        assert_eq!(c.feed(&[key(Key::V, false)], ctrl), None);
        assert_eq!(
            c.feed(&[], Modifiers::NONE),
            Some(CaptureEnd::Done(vec!["ctrl".into(), "v".into()]))
        );
    }

    #[test]
    fn ctrl_v_with_an_empty_clipboard_is_seen_by_its_held_state() {
        // egui-winit pushes nothing at all for Ctrl+V when the clipboard has
        // no text: only the held-key poll shows the V.
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let mut c = Capture::default();
        c.arm(Modifiers::NONE);
        assert_eq!(c.feed_polled(&[], ctrl, &[]), None);
        assert_eq!(c.feed_polled(&[], ctrl, &["v"]), None);
        assert_eq!(
            c.feed_polled(&[], ctrl, &["v"]),
            None,
            "held, not re-pressed"
        );
        assert_eq!(c.feed_polled(&[], ctrl, &[]), None, "V up, Ctrl still down");
        assert_eq!(
            c.feed_polled(&[], Modifiers::NONE, &[]),
            Some(CaptureEnd::Done(vec!["ctrl".into(), "v".into()]))
        );
        // The same key seen by event and by poll counts once.
        c.arm(Modifiers::NONE);
        c.feed_polled(&[], ctrl, &[]);
        c.feed_polled(&[Event::Paste("x".into())], ctrl, &["v"]);
        c.feed_polled(&[key(Key::V, false)], ctrl, &[]);
        assert_eq!(
            c.feed_polled(&[], Modifiers::NONE, &[]),
            Some(CaptureEnd::Done(vec!["ctrl".into(), "v".into()]))
        );
    }

    #[test]
    fn escape_cancels_and_repeats_are_ignored() {
        let mut c = Capture::default();
        c.arm(Modifiers::NONE);
        c.feed(&[key(Key::Q, true)], Modifiers::NONE);
        let repeat = Event::Key {
            key: Key::E,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: Modifiers::NONE,
        };
        c.feed(&[repeat], Modifiers::NONE);
        assert_eq!(c.chord(), ["q".to_string()]);
        assert_eq!(
            c.feed(&[key(Key::Escape, true)], Modifiers::NONE),
            Some(CaptureEnd::Cancelled)
        );
        assert!(!c.armed());
    }

    #[test]
    fn stored_order_puts_modifiers_first() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            order(&v(&["a", "shift", "ctrl", "b"])),
            v(&["ctrl", "shift", "a", "b"])
        );
    }
}
