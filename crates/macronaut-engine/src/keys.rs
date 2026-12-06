// SPDX-License-Identifier: GPL-3.0-or-later
//! Key names: which names a Key step may use.

/// Every named (multi-character) key. Any single character is a key too.
pub const NAMED_KEYS: &[&str] = &[
    "ctrl",
    "ctrl_l",
    "ctrl_r",
    "alt",
    "alt_l",
    "alt_r",
    "shift",
    "shift_l",
    "shift_r",
    "win",
    "cmd",
    "meta",
    "enter",
    "return",
    "tab",
    "space",
    "backspace",
    "delete",
    "del",
    "esc",
    "escape",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "page_up",
    "pageup",
    "page_down",
    "pagedown",
    "insert",
    "caps_lock",
    "capslock",
    "num_lock",
    "numlock",
    "scroll_lock",
    "print_screen",
    "prtsc",
    "pause",
    "media_play_pause",
    "media_next",
    "media_previous",
    "media_prev",
    "media_volume_up",
    "media_volume_down",
    "media_mute",
];

/// The canonical form of a key name: trimmed and lowercase. `None` when it
/// names no key (an unknown word, an empty string), which a step skips.
pub fn parse_key(name: &str) -> Option<String> {
    let n = name.trim().to_lowercase();
    if n.chars().count() == 1 {
        return Some(n);
    }
    if NAMED_KEYS.contains(&n.as_str()) {
        return Some(n);
    }
    // f1..f20, written the one way: no leading zero or plus sign.
    if let Some(num) = n.strip_prefix('f')
        && let Ok(i) = num.parse::<u32>()
        && (1..=20).contains(&i)
        && !num.starts_with('0')
        && !num.starts_with('+')
    {
        return Some(n);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_lowercased_and_checked() {
        assert_eq!(parse_key(" Ctrl ").as_deref(), Some("ctrl"));
        assert_eq!(parse_key("W").as_deref(), Some("w"));
        assert_eq!(parse_key("f20").as_deref(), Some("f20"));
        assert_eq!(parse_key("f21"), None);
        assert_eq!(parse_key("f01"), None);
        assert_eq!(parse_key("nonsense"), None);
        assert_eq!(parse_key(""), None);
        assert_eq!(parse_key("é").as_deref(), Some("é"));
    }
}
