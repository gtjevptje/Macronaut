// SPDX-License-Identifier: GPL-3.0-or-later
//! Key names to the codes Windows and the Interception driver understand.
//!
//! Two tables, on purpose. [`scancode`] is the exact set of keys the
//! scancode path presses by physical position (QWERTY Set 1); a key outside
//! it goes through the virtual-key path instead, which is the only path on
//! which media keys and F13+ reach applications. [`vk`] covers every named
//! key, so the virtual-key path never has a gap. Pure: no Windows calls.

/// A Set 1 scancode and whether it carries the 0xE0 prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Scan {
    /// The scancode without the prefix.
    pub code: u16,
    /// Whether the key needs the 0xE0 (extended) prefix.
    pub extended: bool,
}

const fn s(code: u16) -> Scan {
    Scan {
        code,
        extended: false,
    }
}

const fn e(code: u16) -> Scan {
    Scan {
        code,
        extended: true,
    }
}

/// The scancode table, in the order the reverse lookup depends on: the first
/// single-character name of a code wins, then the first name of any kind.
const SCANCODES: &[(&str, Scan)] = &[
    ("a", s(0x1E)),
    ("b", s(0x30)),
    ("c", s(0x2E)),
    ("d", s(0x20)),
    ("e", s(0x12)),
    ("f", s(0x21)),
    ("g", s(0x22)),
    ("h", s(0x23)),
    ("i", s(0x17)),
    ("j", s(0x24)),
    ("k", s(0x25)),
    ("l", s(0x26)),
    ("m", s(0x32)),
    ("n", s(0x31)),
    ("o", s(0x18)),
    ("p", s(0x19)),
    ("q", s(0x10)),
    ("r", s(0x13)),
    ("s", s(0x1F)),
    ("t", s(0x14)),
    ("u", s(0x16)),
    ("v", s(0x2F)),
    ("w", s(0x11)),
    ("x", s(0x2D)),
    ("y", s(0x15)),
    ("z", s(0x2C)),
    ("1", s(0x02)),
    ("2", s(0x03)),
    ("3", s(0x04)),
    ("4", s(0x05)),
    ("5", s(0x06)),
    ("6", s(0x07)),
    ("7", s(0x08)),
    ("8", s(0x09)),
    ("9", s(0x0A)),
    ("0", s(0x0B)),
    ("-", s(0x0C)),
    ("=", s(0x0D)),
    ("[", s(0x1A)),
    ("]", s(0x1B)),
    ("\\", s(0x2B)),
    (";", s(0x27)),
    ("'", s(0x28)),
    ("`", s(0x29)),
    (",", s(0x33)),
    (".", s(0x34)),
    ("/", s(0x35)),
    ("space", s(0x39)),
    ("enter", s(0x1C)),
    ("return", s(0x1C)),
    ("tab", s(0x0F)),
    ("esc", s(0x01)),
    ("escape", s(0x01)),
    ("backspace", s(0x0E)),
    ("shift", s(0x2A)),
    ("shift_l", s(0x2A)),
    ("shift_r", s(0x36)),
    ("ctrl", s(0x1D)),
    ("ctrl_l", s(0x1D)),
    ("ctrl_r", e(0x1D)),
    ("alt", s(0x38)),
    ("alt_l", s(0x38)),
    ("alt_r", e(0x38)),
    ("caps_lock", s(0x3A)),
    ("capslock", s(0x3A)),
    ("f1", s(0x3B)),
    ("f2", s(0x3C)),
    ("f3", s(0x3D)),
    ("f4", s(0x3E)),
    ("f5", s(0x3F)),
    ("f6", s(0x40)),
    ("f7", s(0x41)),
    ("f8", s(0x42)),
    ("f9", s(0x43)),
    ("f10", s(0x44)),
    ("f11", s(0x57)),
    ("f12", s(0x58)),
    ("up", e(0x48)),
    ("down", e(0x50)),
    ("left", e(0x4B)),
    ("right", e(0x4D)),
    ("home", e(0x47)),
    ("end", e(0x4F)),
    ("page_up", e(0x49)),
    ("pageup", e(0x49)),
    ("page_down", e(0x51)),
    ("pagedown", e(0x51)),
    ("insert", e(0x52)),
    ("delete", e(0x53)),
    ("del", e(0x53)),
    ("win", e(0x5B)),
    ("cmd", e(0x5B)),
];

/// Keys the driver can press by scancode although the SendInput scancode
/// path leaves them to virtual keys. The driver has no virtual-key path, so
/// without these it could not press them at all.
const DRIVER_EXTRA: &[(&str, Scan)] = &[
    ("meta", e(0x5B)),
    ("num_lock", s(0x45)),
    ("numlock", s(0x45)),
    ("scroll_lock", s(0x46)),
    ("print_screen", e(0x37)),
    ("prtsc", e(0x37)),
    ("f13", s(0x64)),
    ("f14", s(0x65)),
    ("f15", s(0x66)),
    ("f16", s(0x67)),
    ("f17", s(0x68)),
    ("f18", s(0x69)),
    ("f19", s(0x6A)),
    ("f20", s(0x6B)),
    ("media_play_pause", e(0x22)),
    ("media_next", e(0x19)),
    ("media_previous", e(0x10)),
    ("media_prev", e(0x10)),
    ("media_volume_up", e(0x30)),
    ("media_volume_down", e(0x2E)),
    ("media_mute", e(0x20)),
];

/// The scancode the SendInput scancode path presses for `name` (lowercase,
/// QWERTY position). `None` sends the key by virtual key instead.
pub fn scancode(name: &str) -> Option<Scan> {
    SCANCODES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, sc)| *sc)
}

/// The scancode the Interception driver presses for `name`: the SendInput
/// table plus the keys only the driver needs by scancode.
pub fn driver_scancode(name: &str) -> Option<Scan> {
    scancode(name).or_else(|| {
        DRIVER_EXTRA
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, sc)| *sc)
    })
}

/// The QWERTY name of a plain (not extended) scancode. Single-character
/// names win so a layout lookup lands on `z`, never on a named key.
pub fn qwerty_name_for_scan(code: u16) -> Option<&'static str> {
    let plain = |(n, sc): &&(&'static str, Scan)| sc.code == code && !sc.extended && !n.is_empty();
    SCANCODES
        .iter()
        .filter(plain)
        .find(|(n, _)| n.chars().count() == 1)
        .or_else(|| SCANCODES.iter().find(plain))
        .map(|(n, _)| *n)
}

/// A virtual-key code and whether Windows needs the extended flag to tell
/// it from its numeric-keypad twin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Vk {
    /// The virtual-key code.
    pub code: u16,
    /// Whether to send it with `KEYEVENTF_EXTENDEDKEY`.
    pub extended: bool,
}

const fn v(code: u16) -> Vk {
    Vk {
        code,
        extended: false,
    }
}

const fn ve(code: u16) -> Vk {
    Vk {
        code,
        extended: true,
    }
}

const NAMED_VKS: &[(&str, Vk)] = &[
    ("ctrl", v(0x11)),
    ("ctrl_l", v(0xA2)),
    ("ctrl_r", ve(0xA3)),
    ("alt", v(0x12)),
    ("alt_l", v(0xA4)),
    ("alt_r", ve(0xA5)),
    ("shift", v(0x10)),
    ("shift_l", v(0xA0)),
    ("shift_r", v(0xA1)),
    ("win", ve(0x5B)),
    ("cmd", ve(0x5B)),
    ("meta", ve(0x5B)),
    ("enter", v(0x0D)),
    ("return", v(0x0D)),
    ("tab", v(0x09)),
    ("space", v(0x20)),
    ("backspace", v(0x08)),
    ("delete", ve(0x2E)),
    ("del", ve(0x2E)),
    ("esc", v(0x1B)),
    ("escape", v(0x1B)),
    ("up", ve(0x26)),
    ("down", ve(0x28)),
    ("left", ve(0x25)),
    ("right", ve(0x27)),
    ("home", ve(0x24)),
    ("end", ve(0x23)),
    ("page_up", ve(0x21)),
    ("pageup", ve(0x21)),
    ("page_down", ve(0x22)),
    ("pagedown", ve(0x22)),
    ("insert", ve(0x2D)),
    ("caps_lock", v(0x14)),
    ("capslock", v(0x14)),
    ("num_lock", ve(0x90)),
    ("numlock", ve(0x90)),
    ("scroll_lock", v(0x91)),
    ("print_screen", ve(0x2C)),
    ("prtsc", ve(0x2C)),
    ("pause", v(0x13)),
    ("media_play_pause", ve(0xB3)),
    ("media_next", ve(0xB0)),
    ("media_previous", ve(0xB1)),
    ("media_prev", ve(0xB1)),
    ("media_volume_up", ve(0xAF)),
    ("media_volume_down", ve(0xAE)),
    ("media_mute", ve(0xAD)),
];

/// The function-key number of `f1`..`f24`, written without a leading zero.
fn function_number(name: &str) -> Option<u16> {
    let num = name.strip_prefix('f')?;
    if num.starts_with('0') || num.starts_with('+') {
        return None;
    }
    let n: u16 = num.parse().ok()?;
    (1..=24).contains(&n).then_some(n)
}

/// The virtual key of a named key (`f1`..`f24` included). Single characters
/// are layout-dependent and resolved by the caller.
pub fn vk(name: &str) -> Option<Vk> {
    if let Some(n) = function_number(name) {
        return Some(v(0x70 + n - 1));
    }
    NAMED_VKS.iter().find(|(n, _)| *n == name).map(|(_, k)| *k)
}

/// Whether a virtual key needs the extended flag (the navigation cluster,
/// right-hand modifiers, Windows keys, media keys).
pub fn vk_is_extended(code: u16) -> bool {
    matches!(
        code,
        0x21..=0x28 | 0x2C | 0x2D | 0x2E | 0x5B | 0x5C | 0x5D | 0x90 | 0xA3 | 0xA5 | 0xAD..=0xB3
    )
}

/// The canonical name of a key a hook saw, for every key that is not a
/// character. Left and right modifiers keep their side; the hotkey matcher
/// and the recorder fold them.
pub fn name_for_vk(code: u16) -> Option<&'static str> {
    const F: [&str; 24] = [
        "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13", "f14",
        "f15", "f16", "f17", "f18", "f19", "f20", "f21", "f22", "f23", "f24",
    ];
    Some(match code {
        0x70..=0x87 => F.get(usize::from(code - 0x70)).copied()?,
        0x10 | 0xA0 => "shift_l",
        0xA1 => "shift_r",
        0x11 | 0xA2 => "ctrl_l",
        0xA3 => "ctrl_r",
        0x12 | 0xA4 => "alt_l",
        0xA5 => "alt_r",
        0x5B | 0x5C => "win",
        0x0D => "enter",
        0x09 => "tab",
        0x20 => "space",
        0x08 => "backspace",
        0x2E => "delete",
        0x1B => "esc",
        0x26 => "up",
        0x28 => "down",
        0x25 => "left",
        0x27 => "right",
        0x24 => "home",
        0x23 => "end",
        0x21 => "page_up",
        0x22 => "page_down",
        0x2D => "insert",
        0x14 => "caps_lock",
        0x90 => "num_lock",
        0x91 => "scroll_lock",
        0x2C => "print_screen",
        0x13 => "pause",
        0xB3 => "media_play_pause",
        0xB0 => "media_next",
        0xB1 => "media_previous",
        0xAF => "media_volume_up",
        0xAE => "media_volume_down",
        0xAD => "media_mute",
        _ => return None,
    })
}

/// The character a letter or digit virtual key stands for, independent of
/// the layout (VK codes for these are the ASCII codes on every layout).
pub fn char_for_vk(code: u16) -> Option<char> {
    match code {
        0x30..=0x39 => char::from_u32(u32::from(code)),
        0x41..=0x5A => char::from_u32(u32::from(code) + 0x20),
        _ => None,
    }
}

/// A modifier, folded over its left and right keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Modifier {
    /// Either Ctrl key.
    Ctrl,
    /// Either Alt key, AltGr included.
    Alt,
    /// Either Shift key.
    Shift,
    /// Either Windows key.
    Win,
}

impl Modifier {
    /// Every modifier, in the order combos and hotkeys list them.
    pub const ALL: [Modifier; 4] = [
        Modifier::Ctrl,
        Modifier::Alt,
        Modifier::Shift,
        Modifier::Win,
    ];

    /// Which modifier a key name is, any spelling (`ctrl_l`, `alt_gr`,
    /// `cmd_r`, `meta`, `control`, `super`).
    pub fn from_name(name: &str) -> Option<Modifier> {
        Some(match name {
            "ctrl" | "ctrl_l" | "ctrl_r" | "control" => Modifier::Ctrl,
            "alt" | "alt_l" | "alt_r" | "alt_gr" | "altgr" => Modifier::Alt,
            "shift" | "shift_l" | "shift_r" => Modifier::Shift,
            "win" | "cmd" | "cmd_l" | "cmd_r" | "meta" | "super" => Modifier::Win,
            _ => return None,
        })
    }

    /// The canonical lowercase name.
    pub fn name(self) -> &'static str {
        match self {
            Modifier::Ctrl => "ctrl",
            Modifier::Alt => "alt",
            Modifier::Shift => "shift",
            Modifier::Win => "win",
        }
    }
}

/// Where a US keyboard puts a character: the QWERTY key name and whether
/// Shift is needed. `None` for anything a US keyboard cannot type.
pub fn us_position(ch: char) -> Option<(&'static str, bool)> {
    // The two rows are aligned: the n-th shifted character sits on the key
    // of the n-th plain one.
    const PLAIN: &str = "abcdefghijklmnopqrstuvwxyz1234567890-=[]\\;',./`";
    const SHIFTED: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ!@#$%^&*()_+{}|:\"<>?~";
    if ch == ' ' {
        return Some(("space", false));
    }
    let (base, shift) = match PLAIN.chars().position(|c| c == ch) {
        Some(_) => (ch, false),
        None => {
            let i = SHIFTED.chars().position(|c| c == ch)?;
            (PLAIN.chars().nth(i)?, true)
        }
    };
    SCANCODES
        .iter()
        .find(|(n, _)| n.chars().eq(std::iter::once(base)))
        .map(|(n, _)| (*n, shift))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scancode_table_matches_the_spec() {
        assert_eq!(scancode("a"), Some(s(0x1E)));
        assert_eq!(scancode("z"), Some(s(0x2C)));
        assert_eq!(scancode("0"), Some(s(0x0B)));
        assert_eq!(scancode("`"), Some(s(0x29)));
        assert_eq!(scancode("ctrl_r"), Some(e(0x1D)));
        assert_eq!(scancode("alt_r"), Some(e(0x38)));
        assert_eq!(scancode("up"), Some(e(0x48)));
        assert_eq!(scancode("del"), Some(e(0x53)));
        assert_eq!(scancode("win"), Some(e(0x5B)));
        assert_eq!(scancode("f11"), Some(s(0x57)));
        assert_eq!(scancode("f12"), Some(s(0x58)));
        // Outside the table: these go by virtual key on SendInput.
        assert_eq!(scancode("f13"), None);
        assert_eq!(scancode("media_mute"), None);
        assert_eq!(scancode("meta"), None);
        assert_eq!(scancode("num_lock"), None);
    }

    #[test]
    fn driver_reaches_keys_sendinput_leaves_to_virtual_keys() {
        assert_eq!(driver_scancode("f13"), Some(s(0x64)));
        assert_eq!(driver_scancode("media_mute"), Some(e(0x20)));
        assert_eq!(driver_scancode("a"), scancode("a"));
        assert_eq!(driver_scancode("pause"), None);
    }

    #[test]
    fn reverse_lookup_prefers_single_characters() {
        assert_eq!(qwerty_name_for_scan(0x2C), Some("z"));
        assert_eq!(qwerty_name_for_scan(0x11), Some("w"));
        // Shared by enter and return: the first named entry wins.
        assert_eq!(qwerty_name_for_scan(0x1C), Some("enter"));
        assert_eq!(qwerty_name_for_scan(0x39), Some("space"));
        // Extended entries are never a reverse answer.
        assert_eq!(qwerty_name_for_scan(0x48), None);
        assert_eq!(qwerty_name_for_scan(0x1D), Some("ctrl"));
    }

    #[test]
    fn every_engine_key_name_has_a_virtual_key() {
        for name in macronaut_engine::keys::NAMED_KEYS {
            assert!(vk(name).is_some(), "{name} has no virtual key");
        }
        for i in 1..=24 {
            assert_eq!(vk(&format!("f{i}")).map(|k| k.code), Some(0x6F + i));
        }
        assert_eq!(vk("f25"), None);
        assert_eq!(vk("f01"), None);
        assert_eq!(vk("a"), None);
    }

    #[test]
    fn extended_flags_agree_between_tables() {
        for (name, k) in NAMED_VKS {
            assert_eq!(k.extended, vk_is_extended(k.code), "{name}");
        }
    }

    #[test]
    fn hook_names_round_trip_through_the_vk_table() {
        for code in 0u16..=0xFF {
            if let Some(name) = name_for_vk(code)
                && !matches!(code, 0x10 | 0x11 | 0x12 | 0x5C)
            {
                assert_eq!(vk(name).map(|k| k.code), Some(code), "{name}");
            }
        }
        assert_eq!(char_for_vk(0x41), Some('a'));
        assert_eq!(char_for_vk(0x39), Some('9'));
        assert_eq!(char_for_vk(0xBA), None);
    }

    #[test]
    fn modifiers_fold_every_spelling() {
        assert_eq!(Modifier::from_name("ctrl_r"), Some(Modifier::Ctrl));
        assert_eq!(Modifier::from_name("alt_gr"), Some(Modifier::Alt));
        assert_eq!(Modifier::from_name("cmd_r"), Some(Modifier::Win));
        assert_eq!(Modifier::from_name("meta"), Some(Modifier::Win));
        assert_eq!(Modifier::from_name("a"), None);
    }

    #[test]
    fn us_positions() {
        assert_eq!(us_position('a'), Some(("a", false)));
        assert_eq!(us_position('A'), Some(("a", true)));
        assert_eq!(us_position('!'), Some(("1", true)));
        assert_eq!(us_position('"'), Some(("'", true)));
        assert_eq!(us_position('~'), Some(("`", true)));
        assert_eq!(us_position('|'), Some(("\\", true)));
        assert_eq!(us_position('?'), Some(("/", true)));
        assert_eq!(us_position(' '), Some(("space", false)));
        assert_eq!(us_position('é'), None);
        assert_eq!(us_position('\n'), None);
        for ch in "abcdefghijklmnopqrstuvwxyz1234567890-=[]\\;',./`".chars() {
            let (name, shift) = us_position(ch).unwrap_or(("?", true));
            assert_eq!(name, ch.to_string(), "{ch}");
            assert!(!shift);
        }
    }
}
