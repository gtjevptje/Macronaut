// SPDX-License-Identifier: GPL-3.0-or-later
//! A settings.json as 2.3.7 writes it loads unchanged, survives a save with
//! nothing lost, and reads back the same.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::TempDir;
use macronaut_shell::paths::DataDir;
use macronaut_shell::settings::{KEYS, Settings, StrMap, canonical_hotkey};
use serde_json::{Value, json};

/// `json.dump(asdict(settings), indent=2)` of a long-time user: every key,
/// Qt-spelled launcher keys, a chosen theme, and keys this build dropped
/// (`timeline_open`) or never had (`license_state`).
const SETTINGS_237: &str = r#"{
  "button": "right",
  "click_type": "double",
  "hold_duration_ms": 100,
  "fixed_x": 1913,
  "fixed_y": 1046,
  "interval_ms": 250,
  "randomize_interval": true,
  "random_range_ms": 40,
  "max_speed": false,
  "limit_mode": "count",
  "limit_count": 500,
  "start_delay_seconds": 3,
  "starters_seeded": true,
  "start_stop_hotkey": "f8",
  "trigger_key": "pgup",
  "script_hotkeys": {
    "f13": "Idle Slayer v7",
    "ctrl+del": "Bank run",
    "f14": "Type a block of text"
  },
  "panic_enabled": true,
  "panic_hotkey": "esc",
  "guard_enabled": true,
  "guard_mode": "allow",
  "guard_titles": [
    "Idle Slayer",
    "Notepad"
  ],
  "human_mode": true,
  "cursor_jitter_px": 4,
  "use_region": false,
  "region_x": 0,
  "region_y": 0,
  "region_w": 800,
  "region_h": 600,
  "pause_on_focus_loss": false,
  "focus_window_title": "",
  "image_trigger_confidence": 0.85,
  "typing_speed_cps": 33.0,
  "keystroke_blacklist": [],
  "keystroke_interval_ms": 50,
  "input_backend": "interception",
  "key_hold_ms": 20,
  "type_key_positions": "layout",
  "type_shift_for_capitals": false,
  "smooth_mouse": true,
  "mouse_travel_pps": 3000,
  "auto_check_updates": true,
  "auto_download_updates": true,
  "last_update_check": 1764932154.8731527,
  "skip_version": "",
  "update_manifest_url": "",
  "pending_update": "2.5.0",
  "count_usage": true,
  "usage_day": "2026-12-05",
  "usage_week": "2026-W49",
  "crash_reports": "on",
  "launch_count": 212,
  "star_asked": true,
  "dark_mode": true,
  "theme": "graphite",
  "theme_chosen": true,
  "seq_speed": 1.5,
  "always_on_top": true,
  "last_sequence_path": "C:\\Users\\someone\\.macronaut\\scripts\\Idle Slayer v7.json",
  "window_x": -1,
  "window_y": -1,
  "window_w": 900,
  "window_h": 680,
  "last_face": "advanced",
  "advanced_x": 2240,
  "advanced_y": 120,
  "advanced_w": 1180,
  "advanced_h": 820,
  "basic_x": -1,
  "basic_y": -1,
  "basic_w": -1,
  "basic_h": -1,
  "timeline_open": true,
  "license_state": {"tier": "free"}
}"#;

#[test]
fn a_237_settings_file_loads_as_it_is_and_round_trips() {
    let dir = TempDir::new("settings237");
    let data = DataDir::at(dir.path());
    std::fs::write(data.settings_file(), SETTINGS_237).unwrap();

    let s = Settings::load(&data.settings_file());
    assert_eq!(s.button, "right");
    assert_eq!(s.interval_ms, 250);
    assert_eq!(s.key_hold_ms, 20);
    assert_eq!(s.input_backend, "interception");
    assert_eq!(s.theme, "graphite");
    assert_eq!(s.last_face, "advanced");
    assert_eq!(s.typing_speed_cps, 33.0);
    assert_eq!(s.last_update_check, 1764932154.8731527);
    assert_eq!(s.guard_titles, vec!["Idle Slayer", "Notepad"]);
    assert_eq!(s.script_hotkeys.get("ctrl+del"), Some("Bank run"));
    assert_eq!(s.launch_count, 212);
    assert!(s.star_asked && s.always_on_top);

    // Every 2.3.7 key is a known key; the two extras are kept as extras.
    let original: serde_json::Map<String, Value> = serde_json::from_str(SETTINGS_237).unwrap();
    let unknown: Vec<&String> = original
        .keys()
        .filter(|k| !KEYS.contains(&k.as_str()))
        .collect();
    assert_eq!(unknown, vec!["timeline_open", "license_state"]);
    assert_eq!(s.extra.len(), 2);

    // Save, and every value the file had is still there, unchanged.
    s.save(&data.settings_file()).unwrap();
    let back: serde_json::Map<String, Value> =
        serde_json::from_str(&std::fs::read_to_string(data.settings_file()).unwrap()).unwrap();
    for (k, v) in &original {
        assert_eq!(back.get(k), Some(v), "{k}");
    }
    // The keys 2.3.7 never wrote are the remaster's welcome, star, zoom
    // hint, once-per-copy counts, the use question, the Legacy unlock, the
    // Feedback button's dot, compact mode, the Auto-clicker shimmer and its
    // first-start intro, the put-away demo, the one-time move to Graphite
    // and the retired starters; and the 2.5.5 counter's first day, Store
    // week, counted days and waiting events (all empty: an updated copy has
    // no first day, so it never sends the return counts).
    assert_eq!(back.len(), original.len() + 17);
    for k in [
        "usage_first_day",
        "usage_store_week",
        "usage_daily",
        "usage_pending",
    ] {
        assert_eq!(back.get(k), Some(&Value::String(String::new())), "{k}");
    }
    assert_eq!(back.get("panel_intro_done"), Some(&Value::Bool(false)));
    assert_eq!(back.get("old_starters_retired"), Some(&Value::Bool(false)));
    assert_eq!(back.get("graphite_migrated"), Some(&Value::Bool(true)));
    assert_eq!(back.get("feedback_seen"), Some(&Value::Bool(false)));
    assert_eq!(back.get("legacy_unlocked"), Some(&Value::Bool(false)));
    assert!(back.contains_key("autoclicker_seen"));
    assert_eq!(back.get("compact_clicker"), Some(&Value::Bool(false)));
    assert_eq!(back.get("star_demo_archived"), Some(&Value::Bool(false)));
    assert_eq!(back.get("use_asked"), Some(&Value::Bool(false)));
    assert_eq!(back.get("usage_once"), Some(&Value::String(String::new())));
    assert_eq!(back.get("welcome_shown"), Some(&Value::Bool(false)));
    assert_eq!(back.get("github_starred"), Some(&Value::Bool(false)));
    assert_eq!(back.get("zoom_hint_shown"), Some(&Value::Bool(false)));
    assert_eq!(
        Settings::load(&data.settings_file()),
        s,
        "loads back the same"
    );
    let leftovers = std::fs::read_dir(dir.path())
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp")
        })
        .count();
    assert_eq!(leftovers, 0);
}

#[test]
fn qt_and_pynput_spellings_from_237_files_mean_the_same_keys() {
    let s = Settings::from_text(SETTINGS_237);
    assert_eq!(
        canonical_hotkey(&s.trigger_key),
        canonical_hotkey("page_up")
    );
    let keys: Vec<String> = s
        .script_hotkeys
        .0
        .iter()
        .map(|(k, _)| canonical_hotkey(k))
        .collect();
    assert_eq!(keys, vec!["f13", "ctrl+delete", "f14"]);
}

#[test]
fn a_hand_edited_file_keeps_every_good_value() {
    let mut v: Value = serde_json::from_str(SETTINGS_237).unwrap();
    v["seq_speed"] = json!("fast");
    v["script_hotkeys"] = json!("f13");
    v["interval_ms"] = json!(250);
    let s = Settings::from_text(&v.to_string());
    assert_eq!(s.seq_speed, 1.0, "bad value: default");
    assert_eq!(s.script_hotkeys, StrMap::default());
    assert_eq!(s.interval_ms, 250, "neighbours unaffected");
    assert_eq!(s.theme, "graphite");
}
