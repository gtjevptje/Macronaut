// SPDX-License-Identifier: GPL-3.0-or-later
//! The hotkey capture of 2.3.7 (`Capture Hotkey`): press a key or a
//! combination and it is shown in capitals; Enter keeps it, Escape cancels,
//! so neither of the two can be captured. A lone modifier is ignored and
//! the latest press replaces the one before.

use super::{CaptureTarget, SettingsPage};
use crate::ui::kit::{Skin, Tone};
use crate::ui::question;
use egui::{Align2, Context, Event, Id, Key, Modifiers, Rect, Sense, vec2};
use macronaut_shell::settings::canonical_key;

/// A capture in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    /// Which field gets the key.
    pub target: CaptureTarget,
    /// What was pressed so far, in settings form ("ctrl+shift+a").
    pub keys: String,
}

/// The settings-form name of an egui key ("f8", "page_up", "a", ",").
pub fn key_name(key: Key) -> String {
    let named = match key {
        Key::Comma => ",",
        Key::Minus => "-",
        Key::Period => ".",
        Key::Plus => "+",
        Key::Equals => "=",
        Key::Semicolon => ";",
        Key::Backslash => "\\",
        Key::Slash => "/",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Backtick => "`",
        Key::Quote => "'",
        Key::PageUp => "page_up",
        Key::PageDown => "page_down",
        _ => "",
    };
    if named.is_empty() {
        canonical_key(key.name())
    } else {
        named.to_string()
    }
}

/// A press in settings form: modifiers in the order ctrl, alt, shift, then
/// the key.
pub fn combo(key: Key, m: Modifiers) -> String {
    let mut parts: Vec<String> = Vec::new();
    if m.ctrl || m.command {
        parts.push("ctrl".into());
    }
    if m.alt {
        parts.push("alt".into());
    }
    if m.shift {
        parts.push("shift".into());
    }
    parts.push(key_name(key));
    parts.join("+")
}

/// What one frame's key events do to a capture: `Some(true)` keep it
/// (Enter), `Some(false)` cancel (Escape), `None` keep listening. Other
/// presses replace `keys`.
pub fn feed(events: &[Event], keys: &mut String) -> Option<bool> {
    for e in events {
        if let Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = e
        {
            match key {
                Key::Enter => return Some(true),
                Key::Escape => return Some(false),
                k => *keys = combo(*k, *modifiers),
            }
        }
    }
    None
}

/// Takes this frame's key presses away from everything else while a
/// capture is up, and applies them. Call before the drawer is drawn.
pub fn listen(ctx: &Context, page: &mut SettingsPage) -> Option<bool> {
    let cap = page.capture.as_mut()?;
    let events = ctx.input_mut(|i| {
        let keys: Vec<Event> = i
            .events
            .iter()
            .filter(|e| matches!(e, Event::Key { .. }))
            .cloned()
            .collect();
        i.events
            .retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_)));
        keys
    });
    feed(&events, &mut cap.keys)
}

/// Draws the capture dialog over `bounds`. Returns `Some(true)` for OK,
/// `Some(false)` for Cancel or a click outside.
pub fn dialog(ctx: &Context, sk: Skin, parent: Id, bounds: Rect, keys: &str) -> Option<bool> {
    let id = question::child_id(parent, "capture");
    let size = vec2(sk.n("library_question_w"), sk.n("library_capture_h"));
    let shown = if keys.is_empty() {
        "—".to_string()
    } else {
        keys.to_uppercase()
    };
    let (out, answer) = question::modal(ctx, sk, id, bounds, size, "Capture Hotkey", false, |ui| {
        question::message(ui, sk, "Press the desired key or key combination:");
        let (r, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), sk.n("library_capture_key_h")),
            Sense::hover(),
        );
        ui.painter()
            .rect_filled(r, sk.n("radius_control"), sk.c("input_bg"));
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            shown,
            sk.bold(sk.n("library_capture_font")),
            if keys.is_empty() {
                sk.c("muted")
            } else {
                sk.c("text")
            },
        );
        question::buttons(ui, sk, &[("OK", Tone::Primary), ("Cancel", Tone::Ghost)])
    });
    match answer.flatten() {
        Some(0) => Some(true),
        Some(_) => Some(false),
        None if out.close => Some(false),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn presses_read_like_2_3_7() {
        assert_eq!(combo(Key::F8, Modifiers::NONE), "f8");
        assert_eq!(
            combo(Key::A, Modifiers::CTRL | Modifiers::SHIFT),
            "ctrl+shift+a"
        );
        assert_eq!(combo(Key::PageUp, Modifiers::ALT), "alt+page_up");
        assert_eq!(combo(Key::Delete, Modifiers::NONE), "delete");
        assert_eq!(combo(Key::F13, Modifiers::NONE), "f13");
        assert_eq!(combo(Key::Num1, Modifiers::NONE), "1");
    }

    #[test]
    fn enter_keeps_escape_cancels_and_the_last_press_wins() {
        let mut keys = String::new();
        assert_eq!(feed(&[press(Key::F9, Modifiers::NONE)], &mut keys), None);
        assert_eq!(feed(&[press(Key::F10, Modifiers::CTRL)], &mut keys), None);
        assert_eq!(keys, "ctrl+f10");
        assert_eq!(
            feed(&[press(Key::Enter, Modifiers::NONE)], &mut keys),
            Some(true)
        );
        assert_eq!(keys, "ctrl+f10", "Enter is never captured");
        assert_eq!(
            feed(&[press(Key::Escape, Modifiers::NONE)], &mut keys),
            Some(false)
        );
        assert_eq!(keys, "ctrl+f10");
    }
}
