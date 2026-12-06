// SPDX-License-Identifier: GPL-3.0-or-later
//! Global hotkeys: the string grammar, the matcher fed by keyboard-hook
//! events, and the display form.
//!
//! A hotkey is lowercase parts joined by `+`, modifiers first, then the
//! final key: `ctrl+shift+a`, `f8`. Two spellings of key names exist in
//! saved settings (the hook library's `page_up`, the capture dialog's
//! `pgup`), and both parse to the same key. Pure: the hook thread feeds the
//! matcher, nothing here touches Windows.

use std::collections::BTreeSet;
use std::fmt;

use thiserror::Error;

use crate::keys::{self, Modifier};

/// Why a hotkey string does not parse.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum HotkeyError {
    /// Nothing but whitespace.
    #[error("the hotkey is empty")]
    Empty,
    /// A part names no key.
    #[error("unknown key in hotkey: {0}")]
    UnknownKey(String),
    /// A part before the final key is not a modifier.
    #[error("{0} is not a modifier; only the last key may be an ordinary key")]
    NotAModifier(String),
}

/// Spellings the capture dialog and older settings use for keys the hook
/// names differently.
const ALIASES: &[(&str, &str)] = &[
    ("pgup", "page_up"),
    ("pgdown", "page_down"),
    ("pgdn", "page_down"),
    ("ins", "insert"),
    ("print", "print_screen"),
    ("scrolllock", "scroll_lock"),
];

/// The one spelling of a key name: modifiers folded to `ctrl`, `alt`,
/// `shift`, `win`; other names as the keyboard hook reports them; single
/// characters lowercase. `None` when it names no key.
pub fn canonical_key(name: &str) -> Option<String> {
    let n = name.trim().to_lowercase();
    if n.is_empty() {
        return None;
    }
    if let Some(m) = Modifier::from_name(&n) {
        return Some(m.name().to_string());
    }
    if n.chars().count() == 1 {
        return Some(n);
    }
    let n = ALIASES
        .iter()
        .find(|(a, _)| *a == n)
        .map_or(n.as_str(), |(_, c)| c);
    let vk = keys::vk(n)?;
    keys::name_for_vk(vk.code).map(str::to_string)
}

/// A parsed hotkey: the modifiers it needs held and the key that fires it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Hotkey {
    /// Modifiers that must be held (others may be held too).
    pub mods: BTreeSet<Modifier>,
    /// The canonical name of the key whose press fires it.
    pub key: String,
}

impl Hotkey {
    /// Parse `ctrl+shift+a`, `F8`, `ctrl++`. Case and spaces around parts
    /// do not matter.
    pub fn parse(text: &str) -> Result<Hotkey, HotkeyError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(HotkeyError::Empty);
        }
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        // `ctrl++`: the plus key itself, which splitting turned into two
        // empty parts at the end.
        if text.len() > 1 && text.ends_with("++") {
            parts.truncate(parts.len().saturating_sub(2));
            parts.push("+");
        } else if text == "+" {
            parts = vec!["+"];
        }
        let Some((last, first)) = parts.split_last() else {
            return Err(HotkeyError::Empty);
        };
        let mut mods = BTreeSet::new();
        for part in first {
            if part.is_empty() {
                return Err(HotkeyError::UnknownKey(text.to_string()));
            }
            let m = Modifier::from_name(&part.to_lowercase())
                .ok_or_else(|| HotkeyError::NotAModifier((*part).to_string()))?;
            mods.insert(m);
        }
        let key =
            canonical_key(last).ok_or_else(|| HotkeyError::UnknownKey((*last).to_string()))?;
        Ok(Hotkey { mods, key })
    }

    /// The canonical string: `ctrl+shift+a`.
    pub fn canonical(&self) -> String {
        let mut parts: Vec<&str> = Modifier::ALL
            .iter()
            .filter(|m| self.mods.contains(m) && m.name() != self.key)
            .map(|m| m.name())
            .collect();
        parts.push(&self.key);
        parts.join("+")
    }
}

impl fmt::Display for Hotkey {
    /// The form shown to the user: `Ctrl+Shift+A`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&display(&self.canonical()))
    }
}

/// A hotkey string as shown to the user: each part capitalised, joined
/// with `+` (`ctrl+shift+a` is `Ctrl+Shift+A`, `page_up` is `Page_up`).
pub fn display(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .split('+')
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(first) => first.to_uppercase().chain(c).collect(),
                None => String::from("+"),
            }
        })
        .collect::<Vec<String>>()
        .join("+")
        .replace("+++", "++")
}

/// Fires hotkeys from a stream of key presses and releases.
///
/// A hotkey fires when its final key goes down while every listed modifier
/// is held; extra modifiers do not stop it. A key already down (the OS
/// auto-repeat) fires nothing, so holding a hotkey fires it once and it
/// re-arms when the key is released.
#[derive(Clone, Debug)]
pub struct Matcher<Id> {
    hotkeys: Vec<(Id, Hotkey)>,
    /// Keys down now, by the name the hook gave (left and right apart, so
    /// releasing one Ctrl while the other is held keeps Ctrl held).
    down: BTreeSet<String>,
}

impl<Id: Clone> Matcher<Id> {
    /// A matcher for `hotkeys`. Blank and unparseable strings are dropped,
    /// and so is a second binding of the same keys.
    pub fn new<S: AsRef<str>>(hotkeys: impl IntoIterator<Item = (Id, S)>) -> Self {
        let mut list: Vec<(Id, Hotkey)> = Vec::new();
        for (id, text) in hotkeys {
            let Ok(hk) = Hotkey::parse(text.as_ref()) else {
                continue;
            };
            if !list.iter().any(|(_, h)| *h == hk) {
                list.push((id, hk));
            }
        }
        Matcher {
            hotkeys: list,
            down: BTreeSet::new(),
        }
    }

    /// The hotkeys it listens for.
    pub fn hotkeys(&self) -> &[(Id, Hotkey)] {
        &self.hotkeys
    }

    /// Replace the hotkeys, keeping what is held (so a key held while the
    /// set changes does not fire on its auto-repeat).
    pub fn set_hotkeys(&mut self, other: Matcher<Id>) {
        self.hotkeys = other.hotkeys;
    }

    fn held_mods(&self) -> BTreeSet<Modifier> {
        self.down
            .iter()
            .filter_map(|k| Modifier::from_name(k))
            .collect()
    }

    /// Feed one key event (`name` as the hook reports it). Returns the
    /// hotkeys it fires, in the order they were given.
    pub fn on_key(&mut self, name: &str, down: bool) -> Vec<Id> {
        let raw = name.trim().to_lowercase();
        if raw.is_empty() {
            return Vec::new();
        }
        if !down {
            self.down.remove(&raw);
            return Vec::new();
        }
        if !self.down.insert(raw.clone()) {
            return Vec::new();
        }
        let Some(key) = canonical_key(&raw) else {
            return Vec::new();
        };
        let held = self.held_mods();
        self.hotkeys
            .iter()
            .filter(|(_, hk)| hk.key == key && hk.mods.is_subset(&held))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Forget every held key, for when the hook was off for a while and
    /// may have missed releases.
    pub fn reset(&mut self) {
        self.down.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hk(s: &str) -> Hotkey {
        Hotkey::parse(s).unwrap_or_else(|e| unreachable!("{s}: {e}"))
    }

    #[test]
    fn grammar() {
        let h = hk("ctrl+shift+a");
        assert_eq!(h.key, "a");
        assert_eq!(
            h.mods,
            [Modifier::Ctrl, Modifier::Shift].into_iter().collect()
        );
        assert_eq!(
            hk("F8"),
            Hotkey {
                mods: BTreeSet::new(),
                key: "f8".into()
            }
        );
        assert_eq!(hk(" Ctrl + Alt + Del ").canonical(), "ctrl+alt+delete");
        assert_eq!(hk("ctrl++").key, "+");
        assert_eq!(hk("+").key, "+");
        assert_eq!(hk("f24").key, "f24");
        assert_eq!(Hotkey::parse(""), Err(HotkeyError::Empty));
        assert_eq!(
            Hotkey::parse("a+b"),
            Err(HotkeyError::NotAModifier("a".into()))
        );
        assert_eq!(
            Hotkey::parse("ctrl+bogus"),
            Err(HotkeyError::UnknownKey("bogus".into()))
        );
        assert!(Hotkey::parse("ctrl+").is_err());
    }

    #[test]
    fn both_spellings_parse_to_one_key() {
        for (a, b) in [
            ("pgup", "page_up"),
            ("pageup", "page_up"),
            ("pgdown", "page_down"),
            ("del", "delete"),
            ("ins", "insert"),
            ("escape", "esc"),
            ("return", "enter"),
            ("capslock", "caps_lock"),
            ("print", "print_screen"),
            ("scrolllock", "scroll_lock"),
            ("ctrl_l", "ctrl"),
            ("alt_gr", "alt"),
            ("cmd", "win"),
            ("meta", "win"),
        ] {
            assert_eq!(canonical_key(a), canonical_key(b), "{a} vs {b}");
            assert!(canonical_key(a).is_some(), "{a}");
        }
        assert_eq!(hk("ctrl_r+cmd+pgup"), hk("ctrl+win+page_up"));
    }

    #[test]
    fn display_capitalises_each_part() {
        assert_eq!(display("ctrl+shift+a"), "Ctrl+Shift+A");
        assert_eq!(display("f8"), "F8");
        assert_eq!(display("page_up"), "Page_up");
        assert_eq!(hk("shift+CTRL+a").to_string(), "Ctrl+Shift+A");
    }

    #[test]
    fn fires_on_the_final_key_down_with_modifiers_held() {
        let mut m = Matcher::new([(1, "ctrl+shift+a"), (2, "f8")]);
        assert!(m.on_key("a", true).is_empty());
        m.on_key("a", false);
        m.on_key("ctrl_l", true);
        m.on_key("shift_r", true);
        assert_eq!(m.on_key("a", true), vec![1]);
        // Extra modifiers are allowed.
        m.on_key("alt_l", true);
        assert_eq!(m.on_key("f8", true), vec![2]);
    }

    #[test]
    fn auto_repeat_is_ignored_until_release() {
        let mut m = Matcher::new([(1, "f8")]);
        assert_eq!(m.on_key("f8", true), vec![1]);
        assert!(m.on_key("f8", true).is_empty());
        assert!(m.on_key("f8", true).is_empty());
        m.on_key("f8", false);
        assert_eq!(m.on_key("f8", true), vec![1]);
    }

    #[test]
    fn left_and_right_modifiers_fold_but_are_tracked_apart() {
        let mut m = Matcher::new([(1, "ctrl+a")]);
        m.on_key("ctrl_l", true);
        m.on_key("ctrl_r", true);
        m.on_key("ctrl_l", false);
        assert_eq!(m.on_key("a", true), vec![1], "right Ctrl still held");
        m.on_key("a", false);
        m.on_key("ctrl_r", false);
        assert!(m.on_key("a", true).is_empty());
    }

    #[test]
    fn modifiers_pressed_after_the_key_do_not_fire() {
        let mut m = Matcher::new([(1, "ctrl+a")]);
        m.on_key("a", true);
        assert!(m.on_key("ctrl_l", true).is_empty());
        assert!(m.on_key("a", true).is_empty());
    }

    #[test]
    fn blanks_bad_strings_and_duplicates_are_dropped() {
        let m = Matcher::new([
            (1, ""),
            (2, "f8"),
            (3, "F8"),
            (4, "nonsense"),
            (5, "ctrl+a"),
        ]);
        let ids: Vec<i32> = m.hotkeys().iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, vec![2, 5]);
    }

    #[test]
    fn a_modifier_can_be_the_final_key() {
        let mut m = Matcher::new([(1, "ctrl+shift")]);
        m.on_key("ctrl_l", true);
        assert_eq!(m.on_key("shift_l", true), vec![1]);
    }
}
