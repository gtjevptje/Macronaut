// SPDX-License-Identifier: GPL-3.0-or-later
//! `settings.json`.
//!
//! The file a 2.x copy wrote loads as it is: same name, same keys, same
//! types. Load is tolerant per key (a value of the wrong type keeps that key's
//! default, a corrupt file gives all defaults and is left on disk), keys this
//! build does not know are kept and written back so a newer build's settings
//! survive a downgrade, and every save is atomic.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value};

use crate::atomic::write_atomic;

/// The themes a file may name: three families, each with a deeper and a
/// softer cut. Anything else, Mission Control and Daylight of 2.x included,
/// becomes [`DEFAULT_THEME`].
pub const VALID_THEMES: [&str; 9] = [
    "graphite",
    "graphite_deep",
    "graphite_soft",
    "ember",
    "ember_deep",
    "ember_soft",
    "cosmic",
    "cosmic_deep",
    "cosmic_soft",
];
/// The theme of a copy whose user never picked one (Graphite since 13 Dec
/// 2026; it was Cosmic before).
pub const DEFAULT_THEME: &str = "graphite";

/// The Graphite theme in the shade of `theme`: `x_deep` to
/// `graphite_deep`, `x_soft` to `graphite_soft`, anything else to
/// `graphite`.
pub fn graphite_shade(theme: &str) -> &'static str {
    if theme.ends_with("_deep") {
        "graphite_deep"
    } else if theme.ends_with("_soft") {
        "graphite_soft"
    } else {
        "graphite"
    }
}

/// Whether `theme` is one of the Legacy (Cosmic) shades, which unlock with
/// the first feedback sent.
pub fn is_legacy_theme(theme: &str) -> bool {
    theme == "cosmic" || theme.starts_with("cosmic_")
}
/// The two faces the window can open on.
pub const VALID_FACES: [&str; 2] = ["basic", "advanced"];

/// A `{string: string}` setting, kept in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StrMap(pub Vec<(String, String)>);

impl StrMap {
    /// The value for `key`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    /// Set `key`, keeping its place if it exists.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.0.push((key, value)),
        }
    }
    /// Remove `key`.
    pub fn remove(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }
    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One setting's type: how a value on disk is accepted and written.
trait Field: Sized {
    /// The value if it has this field's type, else `None` (keep the default).
    fn accept(v: &Value) -> Option<Self>;
    /// The value as written.
    fn emit(&self) -> Value;
}

impl Field for bool {
    fn accept(v: &Value) -> Option<Self> {
        match v {
            Value::Bool(b) => Some(*b),
            // A hand-edited 1 or 0 is plausible; 2 or "yes" is a mistake that
            // taking it as true would hide.
            Value::Number(n) => match n.as_i64() {
                Some(0) if !n.is_f64() => Some(false),
                Some(1) if !n.is_f64() => Some(true),
                _ => None,
            },
            _ => None,
        }
    }
    fn emit(&self) -> Value {
        Value::Bool(*self)
    }
}

impl Field for i64 {
    fn accept(v: &Value) -> Option<Self> {
        match v {
            // Integers only: 900.0 is a float in JSON as in Python.
            Value::Number(n) if !n.is_f64() => n.as_i64(),
            _ => None,
        }
    }
    fn emit(&self) -> Value {
        Value::from(*self)
    }
}

impl Field for f64 {
    fn accept(v: &Value) -> Option<Self> {
        match v {
            Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
            _ => None,
        }
    }
    fn emit(&self) -> Value {
        serde_json::Number::from_f64(*self).map_or(Value::Null, Value::Number)
    }
}

impl Field for String {
    fn accept(v: &Value) -> Option<Self> {
        v.as_str().map(str::to_string)
    }
    fn emit(&self) -> Value {
        Value::String(self.clone())
    }
}

impl Field for Vec<String> {
    fn accept(v: &Value) -> Option<Self> {
        v.as_array()?
            .iter()
            .map(|x| x.as_str().map(str::to_string))
            .collect()
    }
    fn emit(&self) -> Value {
        Value::Array(self.iter().cloned().map(Value::String).collect())
    }
}

impl Field for StrMap {
    fn accept(v: &Value) -> Option<Self> {
        v.as_object()?
            .iter()
            .map(|(k, x)| x.as_str().map(|s| (k.clone(), s.to_string())))
            .collect::<Option<Vec<_>>>()
            .map(StrMap)
    }
    fn emit(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                .collect(),
        )
    }
}

macro_rules! settings {
    ($( $(#[doc = $doc:literal])* $name:ident : $ty:ty = $default:expr ),* $(,)?) => {
        /// Every setting, in the order 2.x wrote them, plus the
        /// keys this build does not know (kept and written back).
        #[derive(Clone, Debug, PartialEq)]
        pub struct Settings {
            $( $(#[doc = $doc])* pub $name: $ty, )*
            /// Keys this build does not know, in file order.
            pub extra: Map<String, Value>,
        }

        impl Default for Settings {
            fn default() -> Self {
                Settings { $( $name: $default, )* extra: Map::new() }
            }
        }

        /// Every known key, in write order.
        pub const KEYS: &[&str] = &[ $( stringify!($name), )* ];

        impl Settings {
            /// Take one key from a file. Unknown keys go to `extra`; a known
            /// key of the wrong type keeps its default.
            fn take(&mut self, key: &str, v: &Value) {
                match key {
                    $( stringify!($name) => {
                        if let Some(x) = <$ty as Field>::accept(v) {
                            self.$name = x;
                        } else {
                            tracing::debug!(key, "setting has the wrong type; default kept");
                        }
                    } )*
                    _ => { self.extra.insert(key.to_string(), v.clone()); }
                }
            }

            /// The file's object: every known key, then the unknown ones.
            pub fn to_json(&self) -> Map<String, Value> {
                let mut m = Map::new();
                $( m.insert(stringify!($name).to_string(), Field::emit(&self.$name)); )*
                for (k, v) in &self.extra {
                    if !m.contains_key(k) {
                        m.insert(k.clone(), v.clone());
                    }
                }
                m
            }
        }
    };
}

settings! {
    /// left/right/middle (Basic clicker).
    button: String = "left".into(),
    /// single/double/hold.
    click_type: String = "single".into(),
    /// Hold length for `click_type = hold`.
    hold_duration_ms: i64 = 100,
    /// Basic "Pick a spot" x.
    fixed_x: i64 = 0,
    /// Basic "Pick a spot" y.
    fixed_y: i64 = 0,
    /// Basic interval.
    interval_ms: i64 = 1000,
    /// Randomise the interval.
    randomize_interval: bool = false,
    /// Randomisation range.
    random_range_ms: i64 = 100,
    /// Basic "Max speed"; `interval_ms` is kept, not overwritten.
    max_speed: bool = false,
    /// infinite/count.
    limit_mode: String = "infinite".into(),
    /// Click count when limited.
    limit_count: i64 = 100,
    /// Countdown before start.
    start_delay_seconds: i64 = 0,
    /// Starters were offered once.
    starters_seeded: bool = false,
    /// 2.5.3 looked for an untouched Star Macronaut once. Kept so the key
    /// round-trips; 2.5.4 reads `old_starters_retired` instead.
    star_demo_archived: bool = false,
    /// Star Macronaut and the unedited 2.x starters were put away once, and
    /// a missing Auto-clicker or Idle movement added back.
    old_starters_retired: bool = false,
    /// Global start/stop toggle.
    start_stop_hotkey: String = "f8".into(),
    /// Second toggle key; empty means off.
    trigger_key: String = String::new(),
    /// Launcher key to script name (file stem).
    script_hotkeys: StrMap = StrMap::default(),
    /// The panic key is active.
    panic_enabled: bool = true,
    /// Always aborts.
    panic_hotkey: String = "esc".into(),
    /// Window guard on.
    guard_enabled: bool = false,
    /// deny/allow.
    guard_mode: String = "deny".into(),
    /// Case-insensitive title substrings.
    guard_titles: Vec<String> = Vec::new(),
    /// Jitter and bowed travel. On for a fresh profile (the maintainer, 13 Dec
    /// 2026: "these should be the standard settings in the autoclicker");
    /// a saved value, also a saved `false`, is kept.
    human_mode: bool = true,
    /// Jitter in pixels.
    cursor_jitter_px: i64 = 5,
    /// Keep clicks inside a region.
    use_region: bool = false,
    /// Region x.
    region_x: i64 = 0,
    /// Region y.
    region_y: i64 = 0,
    /// Region width.
    region_w: i64 = 800,
    /// Region height.
    region_h: i64 = 600,
    /// Pause when the focus window changes.
    pause_on_focus_loss: bool = false,
    /// The window to watch for focus.
    focus_window_title: String = String::new(),
    /// Default image-match confidence.
    image_trigger_confidence: f64 = 0.8,
    /// Typing speed in characters per second.
    typing_speed_cps: f64 = 10.0,
    /// Keys never sent.
    keystroke_blacklist: Vec<String> = Vec::new(),
    /// Gap between keys.
    keystroke_interval_ms: i64 = 50,
    /// pynput/sendinput/interception; `pynput` is the plain SendInput path.
    input_backend: String = "pynput".into(),
    /// Global tap hold (changes every script's tap rate).
    key_hold_ms: i64 = 60,
    /// layout/us (scancode backends only).
    type_key_positions: String = "layout".into(),
    /// Unused since 2.0.17, kept so old files load quietly.
    type_shift_for_capitals: bool = false,
    /// Glide rather than teleport.
    smooth_mouse: bool = true,
    /// Glide speed.
    mouse_travel_pps: i64 = 3000,
    /// Check for updates at startup.
    auto_check_updates: bool = true,
    /// Download updates in the background.
    auto_download_updates: bool = true,
    /// Unix time of the last automatic check (6 h throttle).
    last_update_check: f64 = 0.0,
    /// A version the user chose to skip.
    skip_version: String = String::new(),
    /// Manifest URL override when not blank.
    update_manifest_url: String = String::new(),
    /// A version downloaded and verified, waiting to install.
    pending_update: String = String::new(),
    /// The anonymous usage counter.
    count_usage: bool = true,
    /// Last counted UTC day.
    usage_day: String = String::new(),
    /// Last counted ISO week.
    usage_week: String = String::new(),
    /// The once-per-copy counter assets already fetched, space-separated
    /// (the use answer; 2.5.0-2.5.2 also kept welcome and showcase events).
    usage_once: String = String::new(),
    /// The UTC day of a new copy's first start (`YYYY-MM-DD`; empty for a
    /// copy that was updated, which never sends the return counts).
    usage_first_day: String = String::new(),
    /// Last ISO week a Store copy counted `week-store`.
    usage_store_week: String = String::new(),
    /// The UTC day each once-a-day activity event was last counted,
    /// space-separated `event=YYYY-MM-DD`.
    usage_daily: String = String::new(),
    /// Activity events that happened but are not counted yet,
    /// space-separated (`event` once per copy, `event@YYYY-MM-DD` daily).
    usage_pending: String = String::new(),
    /// ask/on/off.
    crash_reports: String = "ask".into(),
    /// Launches so far (star question).
    launch_count: i64 = 0,
    /// The star question was asked.
    star_asked: bool = false,
    /// The first-launch welcome of 2.5.0-2.5.2 was shown. No longer read
    /// (the welcome is gone); kept so the key round-trips.
    welcome_shown: bool = false,
    /// The "What do you use Macronaut for?" pop-up was shown (third launch).
    use_asked: bool = false,
    /// The Star Macronaut of 2.5.0-2.5.2 saw this user's star on GitHub: no
    /// star pop-up ever again, updates included.
    github_starred: bool = false,
    /// The one-time "scroll to zoom in" hint on the canvas is done with:
    /// the user zoomed the canvas once.
    zoom_hint_shown: bool = false,
    /// The user has noticed the title bar's Feedback button (hovered it a
    /// moment, or clicked it): its one-time dot is gone for good.
    feedback_seen: bool = false,
    /// Legacy flag, read only to migrate to `theme`.
    dark_mode: bool = true,
    /// One of [`VALID_THEMES`].
    theme: String = DEFAULT_THEME.into(),
    /// The user picked a theme.
    theme_chosen: bool = false,
    /// The Legacy (Cosmic) appearance is open to this user: they sent
    /// feedback once, or picked Cosmic themselves before it was locked.
    legacy_unlocked: bool = false,
    /// Every profile was moved to Graphite once (the maintainer, 13 Dec 2026). A
    /// fresh profile starts on Graphite, so it never needs the move; a file
    /// written before this key existed gets it at its next load.
    graphite_migrated: bool = true,
    /// Playback speed multiplier.
    seq_speed: f64 = 1.0,
    /// Keep the window above others (off by default on purpose).
    always_on_top: bool = false,
    /// The window is folded into the auto-clicker panel (compact mode).
    compact_clicker: bool = false,
    /// The user opened the auto-clicker once: its button stops shimmering
    /// (the maintainer, 13 Dec 2026).
    autoclicker_seen: bool = false,
    /// The first start of 2.5.4 or later is over: the auto-clicker was
    /// opened once since. Until then every profile, fresh or upgraded,
    /// starts with the panel collapsed and its button shimmering (the
    /// maintainer, 14 Dec 2026). Not `autoclicker_seen`: a try build set
    /// that on real profiles.
    panel_intro_done: bool = false,
    /// The last saved or picked script, reopened at start.
    last_sequence_path: String = String::new(),
    /// Legacy single-window x.
    window_x: i64 = -1,
    /// Legacy single-window y.
    window_y: i64 = -1,
    /// Legacy single-window width.
    window_w: i64 = 900,
    /// Legacy single-window height.
    window_h: i64 = 680,
    /// basic/advanced.
    /// A first run opens on the canvas with the auto-clicker closed
    /// (the maintainer, 13 Dec 2026; 2.3.7 opened Basic).
    last_face: String = "advanced".into(),
    /// Advanced face x.
    advanced_x: i64 = -1,
    /// Advanced face y.
    advanced_y: i64 = -1,
    /// Advanced face width.
    advanced_w: i64 = 980,
    /// Advanced face height.
    advanced_h: i64 = 700,
    /// Basic face x.
    basic_x: i64 = -1,
    /// Basic face y.
    basic_y: i64 = -1,
    /// Basic face width; -1 means fit to content.
    basic_w: i64 = -1,
    /// Basic face height; -1 means fit to content.
    basic_h: i64 = -1,
}

impl Settings {
    /// Settings from a file's text. Anything that is not a JSON object gives
    /// all defaults (a first run, as far as faces go).
    pub fn from_text(text: &str) -> Settings {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(m)) => Settings::from_map(&m),
            _ => {
                tracing::warn!("settings.json is not a JSON object; using defaults");
                Settings::default()
            }
        }
    }

    /// Settings from a file's object, with the post-load migrations.
    pub fn from_map(data: &Map<String, Value>) -> Settings {
        let mut s = Settings::default();
        for (k, v) in data {
            s.take(k, v);
        }
        // 2.x's light theme is gone, so its legacy `dark_mode: false` no
        // longer names a choice that exists.
        if !data.contains_key("theme") {
            s.theme = DEFAULT_THEME.into();
            s.theme_chosen = s.dark_mode && data.contains_key("dark_mode");
        }
        // A theme this build no longer has was a choice of something that is
        // gone: the user follows the default until they pick again.
        if !VALID_THEMES.contains(&s.theme.as_str()) {
            s.theme = DEFAULT_THEME.into();
            s.theme_chosen = false;
        }
        // A theme nobody chose follows the default wherever it moves.
        if !s.theme_chosen {
            s.theme = DEFAULT_THEME.into();
        }
        // Once, for every profile from before 2.5.3: Graphite, whatever the
        // theme was, in the same Deep/Soft shade. Whoever was on Cosmic (also
        // as the old default, a file with no theme) can go back without
        // sending feedback first. A choice made after this sticks.
        let migrated = data
            .get("graphite_migrated")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !migrated {
            let saved = data
                .get("theme")
                .and_then(Value::as_str)
                .unwrap_or("cosmic");
            if is_legacy_theme(saved) || !VALID_THEMES.contains(&saved) {
                s.legacy_unlocked = true;
            }
            // An unchosen theme is on the default (Graphite) already.
            if s.theme_chosen {
                s.theme = graphite_shade(saved).into();
            }
            s.graphite_migrated = true;
        }
        // Cosmic became the locked Legacy look: someone who picked it keeps
        // it, and that counts as unlocked. A look someone chose is never
        // taken away.
        if s.theme_chosen && is_legacy_theme(&s.theme) {
            s.legacy_unlocked = true;
        }
        // Nobody sits on a locked look (a hand-edited file).
        if is_legacy_theme(&s.theme) && !s.legacy_unlocked {
            s.theme = DEFAULT_THEME.into();
            s.theme_chosen = false;
        }
        // A file from before the shimmer: whoever left the auto-clicker open
        // or folded into it has seen it. Anyone else sees it once.
        if !data.contains_key("autoclicker_seen") {
            let basic = data.get("last_face").and_then(Value::as_str) == Some("basic");
            s.autoclicker_seen = basic || s.compact_clicker;
        }
        // A file without `last_face` was written by a release that only had
        // the canvas; that user lives on Advanced.
        if !data.contains_key("last_face") || !VALID_FACES.contains(&s.last_face.as_str()) {
            s.last_face = "advanced".into();
        }
        s
    }

    /// Load `path`. A missing or unreadable file gives defaults and is never
    /// deleted or rewritten here.
    pub fn load(path: &Path) -> Settings {
        match std::fs::read(path) {
            Ok(bytes) => Settings::from_text(&String::from_utf8_lossy(&bytes)),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(error = %e, "cannot read settings.json; using defaults");
                }
                Settings::default()
            }
        }
    }

    /// The file's text: indented by two spaces, every known key.
    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(&Value::Object(self.to_json())).unwrap_or_default()
    }

    /// Write `path` atomically (temp `.settings-*.tmp` beside it, then a
    /// rename). The previous file survives any failure.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, ".settings-", self.to_text().as_bytes())
    }
}

/// The one live settings object: engines read this, never the file.
#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
    inner: Mutex<Settings>,
}

impl SettingsStore {
    /// Load `path` into a store.
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let s = Settings::load(&path);
        SettingsStore {
            path,
            inner: Mutex::new(s),
        }
    }

    /// A store holding `settings`, saving to `path`.
    pub fn with(path: impl Into<PathBuf>, settings: Settings) -> Self {
        SettingsStore {
            path: path.into(),
            inner: Mutex::new(settings),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Settings> {
        // Settings are plain data; a panic elsewhere cannot leave them torn.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A copy of the current settings.
    pub fn get(&self) -> Settings {
        self.lock().clone()
    }

    /// Read one value without copying everything.
    pub fn read<R>(&self, f: impl FnOnce(&Settings) -> R) -> R {
        f(&self.lock())
    }

    /// Change the settings and save at once. A failed save is logged, never
    /// raised: a modal on a settings write is noise.
    pub fn update(&self, f: impl FnOnce(&mut Settings)) {
        let snapshot = {
            let mut g = self.lock();
            f(&mut g);
            g.clone()
        };
        if let Err(e) = snapshot.save(&self.path) {
            tracing::warn!(error = %e, "could not save settings.json");
        }
    }

    /// Save the current settings.
    pub fn save(&self) -> std::io::Result<()> {
        let s = self.get();
        s.save(&self.path)
    }

    /// The file this store saves to.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Spellings of one key that mean the same; the first is the canonical
/// (pynput) name the hotkey listener matches on. The capture dialog of 2.x
/// wrote Qt's names (`pgup`, `del`), the listener spoke pynput's
/// (`page_up`, `delete`): both must keep working from old files.
const KEY_ALIASES: &[&[&str]] = &[
    &["page_up", "pgup", "pageup", "prior"],
    &["page_down", "pgdown", "pgdn", "pagedown", "next"],
    &["delete", "del"],
    &["insert", "ins"],
    &["backspace", "back"],
    &["enter", "return"],
    &["esc", "escape"],
    &["print_screen", "print", "prtsc", "sysreq"],
    &["scroll_lock", "scrolllock"],
    &["caps_lock", "capslock"],
    &["num_lock", "numlock"],
    &["pause", "break"],
    &["menu", "apps"],
    &["space", " "],
    &["ctrl", "control", "ctrl_l", "ctrl_r"],
    &["alt", "alt_l", "alt_r", "alt_gr", "altgr"],
    &["shift", "shift_l", "shift_r"],
    &["win", "meta", "cmd", "cmd_l", "cmd_r", "super"],
];

/// The canonical spelling of one key name (lowercase, pynput's word).
pub fn canonical_key(name: &str) -> String {
    let n = name.trim().to_lowercase();
    for group in KEY_ALIASES {
        if group.contains(&n.as_str()) {
            return group.first().map_or(n.clone(), |c| (*c).to_string());
        }
    }
    n
}

/// The canonical form of a hotkey string such as `Ctrl+PgUp`: lowercase,
/// `+`-joined, each part in its canonical spelling, modifiers first in the
/// order ctrl, alt, shift, win. A bare `+` key is kept.
pub fn canonical_hotkey(hotkey: &str) -> String {
    let t = hotkey.trim();
    if t.is_empty() {
        return String::new();
    }
    // A trailing "+" after a "+" separator is the plus key itself ("ctrl++").
    let (body, plus_key) = match t.strip_suffix("++") {
        Some(b) => (b, true),
        None if t == "+" => ("", true),
        None => (t, false),
    };
    let mut parts: Vec<String> = body
        .split('+')
        .filter(|p| !p.trim().is_empty())
        .map(canonical_key)
        .collect();
    if plus_key {
        parts.push("+".into());
    }
    const MODS: [&str; 4] = ["ctrl", "alt", "shift", "win"];
    let Some(last) = parts.pop() else {
        return String::new();
    };
    let mut out: Vec<String> = MODS
        .iter()
        .filter(|m| parts.iter().any(|p| p == *m))
        .map(|m| (*m).to_string())
        .collect();
    out.extend(parts.into_iter().filter(|p| !MODS.contains(&p.as_str())));
    out.push(last);
    out.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use serde_json::json;

    #[test]
    fn defaults_match_the_spec_table() {
        let s = Settings::default();
        assert_eq!(s.start_stop_hotkey, "f8");
        assert_eq!(s.panic_hotkey, "esc");
        assert_eq!(s.key_hold_ms, 60);
        assert_eq!(s.crash_reports, "ask");
        assert_eq!(s.last_face, "advanced");
        assert!(!s.always_on_top);
        assert_eq!((s.advanced_w, s.advanced_h), (980, 700));
        // Every field of the 2.3.7 dataclass, the remaster's welcome and its
        // once-per-copy counts, the Legacy unlock, the Feedback button's dot,
        // compact mode, the Auto-clicker shimmer, the put-away demo and the
        // one-time move to Graphite.
        assert_eq!(KEYS.len(), 88);
        assert!(KEYS.contains(&"old_starters_retired"));
        assert!(KEYS.contains(&"graphite_migrated"));
        assert!(KEYS.contains(&"legacy_unlocked"));
        assert!(KEYS.contains(&"feedback_seen"));
        assert!(KEYS.contains(&"compact_clicker"));
        assert!(KEYS.contains(&"autoclicker_seen"));
        assert!(KEYS.contains(&"panel_intro_done"));
        assert!(KEYS.contains(&"star_demo_archived"));
        assert!(KEYS.contains(&"welcome_shown"));
        assert!(KEYS.contains(&"usage_once"));
        assert!(KEYS.contains(&"use_asked"));
        assert!(KEYS.contains(&"github_starred"));
        assert!(KEYS.contains(&"zoom_hint_shown"));
        assert_eq!(KEYS.first(), Some(&"button"));
        assert_eq!(KEYS.last(), Some(&"basic_h"));
    }

    #[test]
    fn a_wrong_type_keeps_that_keys_default_only() {
        let s = Settings::from_text(
            r#"{"seq_speed":"fast","script_hotkeys":"f13","always_on_top":1,
                "key_hold_ms":true,"interval_ms":900.0,"typing_speed_cps":12,
                "guard_titles":["a",1],"panic_enabled":2,"fixed_x":40}"#,
        );
        assert_eq!(s.seq_speed, 1.0);
        assert!(s.script_hotkeys.is_empty());
        assert!(s.always_on_top, "1 is accepted as true");
        assert_eq!(s.key_hold_ms, 60, "a bool is not an int");
        assert_eq!(s.interval_ms, 1000, "a float is not an int");
        assert_eq!(s.typing_speed_cps, 12.0, "an int is a fine float");
        assert!(s.guard_titles.is_empty());
        assert!(s.panic_enabled, "2 is not a flag");
        assert_eq!(s.fixed_x, 40);
    }

    #[test]
    fn a_corrupt_file_gives_defaults_and_stays_on_disk() {
        let d = TempDir::new("settings-corrupt");
        let p = d.path().join("settings.json");
        std::fs::write(&p, "{ not json").unwrap();
        let s = Settings::load(&p);
        assert_eq!(s, Settings::default());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{ not json");
        assert_eq!(Settings::from_text("[1,2]"), Settings::default());
    }

    #[test]
    fn unknown_keys_survive_a_save() {
        let d = TempDir::new("settings-extra");
        let p = d.path().join("settings.json");
        std::fs::write(
            &p,
            r#"{"future_key":{"a":1},"timeline_open":true,"theme":"ember","theme_chosen":true,"graphite_migrated":true}"#,
        )
        .unwrap();
        let s = Settings::load(&p);
        s.save(&p).unwrap();
        let back: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(back["future_key"], json!({"a":1}));
        assert_eq!(back["timeline_open"], json!(true));
        assert_eq!(back["theme"], json!("ember"));
        let keys: Vec<&String> = back.as_object().unwrap().keys().collect();
        assert_eq!(
            keys.first().map(|k| k.as_str()),
            Some("button"),
            "known keys first, in order"
        );
    }

    #[test]
    fn the_theme_and_face_migrations() {
        let s = Settings::from_text(r#"{"dark_mode":false}"#);
        assert_eq!(
            (s.theme.as_str(), s.theme_chosen),
            ("graphite", false),
            "there is no light theme any more"
        );
        for gone in ["mission", "daylight"] {
            let s = Settings::from_text(&format!(r#"{{"theme":"{gone}","theme_chosen":true}}"#));
            assert_eq!(
                (s.theme.as_str(), s.theme_chosen),
                ("graphite", false),
                "{gone}"
            );
        }
        let s = Settings::from_text(r#"{"theme":"graphite_deep","theme_chosen":true}"#);
        assert_eq!((s.theme.as_str(), s.theme_chosen), ("graphite_deep", true));
        let s = Settings::from_text(r#"{}"#);
        assert_eq!((s.theme.as_str(), s.theme_chosen), ("graphite", false));
        assert_eq!(
            s.last_face, "advanced",
            "a file without last_face is an old user"
        );
        let s = Settings::from_text(r#"{"theme":"neon","theme_chosen":true,"last_face":"weird"}"#);
        assert_eq!(s.theme, "graphite");
        assert_eq!(s.last_face, "advanced");
        let s =
            Settings::from_text(r#"{"theme":"mission","theme_chosen":false,"last_face":"basic"}"#);
        assert_eq!(s.theme, "graphite", "an unchosen theme follows the default");
        assert_eq!(s.last_face, "basic");
        assert_eq!(
            Settings::default().last_face,
            "advanced",
            "a first run opens with the auto-clicker closed"
        );
    }

    #[test]
    fn graphite_is_the_default_and_cosmic_is_locked_legacy() {
        let fresh = Settings::default();
        assert_eq!(fresh.theme, "graphite");
        assert!(!fresh.legacy_unlocked);
        assert_eq!(DEFAULT_THEME, "graphite");
        assert!(
            ["cosmic", "cosmic_deep", "cosmic_soft"]
                .iter()
                .all(|t| is_legacy_theme(t))
        );
        assert!(!is_legacy_theme("graphite") && !is_legacy_theme("cosmicx"));
    }

    #[test]
    fn a_user_who_picked_cosmic_keeps_it_and_a_default_user_moves_to_graphite() {
        for shade in ["cosmic", "cosmic_deep", "cosmic_soft"] {
            let s = Settings::from_text(&format!(
                r#"{{"theme":"{shade}","theme_chosen":true,"graphite_migrated":true}}"#
            ));
            assert_eq!(s.theme, shade, "a chosen look is never taken away");
            assert!(
                s.theme_chosen && s.legacy_unlocked,
                "{shade} counts as unlocked"
            );
        }
        // On Cosmic only because it was the default: moves on.
        let s = Settings::from_text(
            r#"{"theme":"cosmic","theme_chosen":false,"graphite_migrated":true}"#,
        );
        assert_eq!((s.theme.as_str(), s.legacy_unlocked), ("graphite", false));
        // A hand-edited file cannot skip the lock.
        let s = Settings::from_text(
            r#"{"theme":"cosmic_soft","theme_chosen":false,"legacy_unlocked":false,"graphite_migrated":true}"#,
        );
        assert_eq!(s.theme, "graphite");
        // An unlock is kept, and its theme with it.
        let s = Settings::from_text(
            r#"{"theme":"graphite","theme_chosen":true,"legacy_unlocked":true}"#,
        );
        assert!(s.legacy_unlocked);
        let back = Settings::from_text(&s.to_text());
        assert!(back.legacy_unlocked, "written and read back");
    }

    fn migrate(text: &str) -> Settings {
        Settings::from_text(text)
    }

    #[test]
    fn every_old_profile_moves_to_graphite_once_keeping_its_shade() {
        // Cosmic, picked: Graphite in the same shade, Legacy open.
        for (from, to) in [
            ("cosmic", "graphite"),
            ("cosmic_deep", "graphite_deep"),
            ("cosmic_soft", "graphite_soft"),
        ] {
            let s = migrate(&format!(r#"{{"theme":"{from}","theme_chosen":true}}"#));
            assert_eq!(s.theme, to, "{from}");
            assert!(s.theme_chosen, "the shade stays the user's own");
            assert!(s.legacy_unlocked, "{from}: can go back without feedback");
            assert!(s.graphite_migrated);
        }
        // On Cosmic as the old default, or a file with no theme at all.
        for text in [
            r#"{"theme":"cosmic","theme_chosen":false}"#,
            r#"{"launch_count":4}"#,
        ] {
            let s = migrate(text);
            assert_eq!(s.theme, "graphite");
            assert!(s.legacy_unlocked, "{text}");
        }
        // Ember moves too and stays free; nothing is unlocked for it.
        let s = migrate(r#"{"theme":"ember_soft","theme_chosen":true}"#);
        assert_eq!(
            (s.theme.as_str(), s.legacy_unlocked),
            ("graphite_soft", false)
        );
        let s = migrate(r#"{"theme":"ember","theme_chosen":true}"#);
        assert_eq!(s.theme, "graphite");
        // Graphite stays Graphite.
        let s = migrate(r#"{"theme":"graphite_deep","theme_chosen":true}"#);
        assert_eq!(
            (s.theme.as_str(), s.legacy_unlocked),
            ("graphite_deep", false)
        );
    }

    #[test]
    fn a_fresh_profile_is_graphite_and_never_needs_the_move() {
        let s = Settings::default();
        assert_eq!(s.theme, "graphite");
        assert!(s.graphite_migrated, "nothing to move");
        // Its first saved file, with a theme picked in that first session,
        // keeps that theme on the next start.
        let s = Settings {
            theme: "ember_deep".into(),
            theme_chosen: true,
            ..Default::default()
        };
        let back = Settings::from_text(&s.to_text());
        assert_eq!(back.theme, "ember_deep");
    }

    #[test]
    fn the_move_runs_once_and_a_later_choice_sticks() {
        let mut s = migrate(r#"{"theme":"cosmic","theme_chosen":true}"#);
        assert_eq!(s.theme, "graphite");
        // The user picks again after the move; the next start keeps it.
        for pick in ["ember", "cosmic_deep"] {
            s.theme = pick.into();
            s.theme_chosen = true;
            let back = Settings::from_text(&s.to_text());
            assert_eq!(back.theme, pick, "a choice after the move sticks");
            assert!(back.graphite_migrated);
        }
    }

    #[test]
    fn floats_are_written_as_floats() {
        let text = Settings::default().to_text();
        assert!(text.contains("\"seq_speed\": 1.0"), "{text}");
        assert!(text.contains("\"last_update_check\": 0.0"));
        assert!(text.starts_with("{\n  \"button\""));
    }

    #[test]
    fn the_store_saves_on_every_change() {
        let d = TempDir::new("settings-store");
        let p = d.path().join("settings.json");
        let store = SettingsStore::open(&p);
        store.update(|s| s.skip_version = "9.9.9".into());
        assert_eq!(Settings::load(&p).skip_version, "9.9.9");
        assert_eq!(store.read(|s| s.skip_version.clone()), "9.9.9");
    }

    #[test]
    fn both_hotkey_spellings_mean_the_same_key() {
        assert_eq!(canonical_hotkey("pgup"), "page_up");
        assert_eq!(canonical_hotkey("page_up"), "page_up");
        assert_eq!(canonical_hotkey("Ctrl+Del"), "ctrl+delete");
        assert_eq!(canonical_hotkey("shift+ctrl+ins"), "ctrl+shift+insert");
        assert_eq!(canonical_hotkey("meta+return"), "win+enter");
        assert_eq!(canonical_hotkey("ctrl_l+alt_gr+f13"), "ctrl+alt+f13");
        assert_eq!(canonical_hotkey("ctrl++"), "ctrl++");
        assert_eq!(canonical_hotkey("F8"), "f8");
        assert_eq!(canonical_hotkey(""), "");
        assert_eq!(canonical_hotkey("pgup"), canonical_hotkey("PageUp"));
    }
}
