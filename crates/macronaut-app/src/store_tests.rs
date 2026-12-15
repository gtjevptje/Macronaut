// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the data store, each in its own temporary folder.

use super::*;
use crate::ui::overlay::{ConfirmAction, Leave, Overlay};
use macronaut_core::script::{Kind, Wait};
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

/// A fresh folder under the system temp dir, removed when dropped.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("macronaut-app-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    pub fn data(&self) -> DataDir {
        DataDir::at(self.0.join(".macronaut"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn app() -> App {
    let design = crate::theme::Design::load().unwrap();
    App::new(design, Script::blank(), "test")
}

fn with_wait(s: &mut Script) {
    s.add(
        Kind::Wait(Wait {
            ms: 250.0,
            ..Default::default()
        }),
        260.0,
        0.0,
    );
}

#[test]
fn settings_round_trip_keeps_unknown_keys_and_every_known_one() {
    let t = TempDir::new("roundtrip");
    let data = t.data();
    data.ensure();
    fs::write(
        data.settings_file(),
        r#"{"from_the_future": {"a": [1, 2]}, "interval_ms": 250, "theme": "graphite",
            "theme_chosen": true, "seq_speed": 2.5, "last_face": "advanced",
            "start_stop_hotkey": "f9", "limit_mode": "count", "limit_count": 42,
            "starters_seeded": true}"#,
    )
    .unwrap();
    let mut a = app();
    load(&mut a, &data);
    assert_eq!(a.clicker.interval_ms, 250);
    assert_eq!(a.clicker.limit_count, 42);
    assert_eq!(
        (a.theme.as_str(), a.speed, a.hotkey.as_str()),
        ("graphite", 2.5, "f9")
    );
    assert!(!a.ui.drawer_open);

    a.clicker.human_mode = true;
    a.speed = 3.0;
    a.settings.smooth_mouse = false;
    flush_settings(&mut a, &data);

    let back = Settings::load(&data.settings_file());
    assert!(back.human_mode && !back.smooth_mouse);
    assert_eq!(back.seq_speed, 3.0);
    assert_eq!(back.interval_ms, 250);
    assert_eq!(back.theme, "graphite");
    assert_eq!(
        back.extra.get("from_the_future"),
        Some(&serde_json::json!({"a": [1, 2]}))
    );
    // Every known key is written, so the file reads the same in 2.x.
    let text = fs::read_to_string(data.settings_file()).unwrap();
    for key in macronaut_shell::settings::KEYS {
        assert!(text.contains(&format!("\"{key}\"")), "{key} missing");
    }
    let mut again = app();
    load(&mut again, &data);
    assert_eq!(again.settings, back);
}

#[test]
fn a_moving_setting_is_written_once_it_stands_still() {
    let t = TempDir::new("debounce");
    let data = t.data();
    let mut a = app();
    load(&mut a, &data);
    let base = a.store.writes;
    let mut now = 0.0;
    // A slider dragged for a second, a new value every frame.
    for i in 0..60 {
        a.speed = 1.0 + i as f64 * 0.1;
        assert!(tick_settings(&mut a, Some(&data), now).is_some());
        now += 1.0 / 60.0;
    }
    assert_eq!(a.store.writes, base, "nothing is written while it moves");
    tick_settings(&mut a, Some(&data), now + 0.1);
    assert_eq!(a.store.writes, base);
    assert_eq!(
        tick_settings(&mut a, Some(&data), now + SETTINGS_DEBOUNCE_S),
        None
    );
    assert_eq!(a.store.writes, base + 1);
    assert_eq!(Settings::load(&data.settings_file()).seq_speed, a.speed);
    // At rest nothing more is written.
    assert_eq!(tick_settings(&mut a, Some(&data), now + 5.0), None);
    assert_eq!(a.store.writes, base + 1);
}

#[test]
fn the_first_launch_converts_2_x_scripts_once_and_says_so() {
    let t = TempDir::new("convert");
    let data = t.data();
    fs::create_dir_all(data.scripts_dir()).unwrap();
    let old = r#"{"version": 1, "steps": [{"kind": "wait", "data": {"ms": 5}}]}"#;
    for n in ["one", "two"] {
        fs::write(data.scripts_dir().join(format!("{n}.json")), old).unwrap();
    }
    let mut a = app();
    load(&mut a, &data);
    let backup = backup_dir(&data);
    assert_eq!(macronaut_core::library::list(&backup), vec!["one", "two"]);
    assert_eq!(fs::read_to_string(backup.join("one.json")).unwrap(), old);
    let toast = a.store.pending_toast.clone().unwrap();
    assert_eq!(
        toast,
        format!(
            "2 scripts were updated to the new format; the originals are in {}",
            backup.display()
        )
    );
    // The user's own scripts and the two current starters, added once.
    assert_eq!(
        macronaut_core::library::list(&data.scripts_dir()),
        vec!["Auto-clicker", "Idle movement", "one", "two"]
    );

    let mut second = app();
    load(&mut second, &data);
    assert_eq!(
        second.store.pending_toast, None,
        "nothing to convert, nothing said"
    );
    assert_eq!(macronaut_core::library::list(&backup).len(), 2);
    assert_eq!(
        conversion_toast(1, Path::new("X")),
        "1 script was updated to the new format; the originals are in X"
    );
}

#[test]
fn an_empty_library_gets_the_starters_once() {
    let t = TempDir::new("seed");
    let data = t.data();
    let mut a = app();
    load(&mut a, &data);
    assert_eq!(
        macronaut_core::library::list(&data.scripts_dir()).len(),
        macronaut_core::starters::NAMES.len()
    );
    assert!(a.settings.starters_seeded);
    for n in macronaut_core::library::list(&data.scripts_dir()) {
        fs::remove_file(data.scripts_dir().join(format!("{n}.json"))).unwrap();
    }
    flush_settings(&mut a, &data);
    let mut b = app();
    load(&mut b, &data);
    assert!(macronaut_core::library::list(&data.scripts_dir()).is_empty());
}

#[test]
fn the_script_opened_last_is_the_one_the_next_launch_reopens() {
    let t = TempDir::new("reopen");
    let data = t.data();
    let mut a = app();
    load(&mut a, &data);
    let path = data.scripts_dir().join("Idle movement.json");
    open_script(&mut a, &path).unwrap();
    assert_eq!(a.name, "Idle movement");
    flush_settings(&mut a, &data);

    let mut b = app();
    load(&mut b, &data);
    assert_eq!(b.path.as_deref(), Some(path.as_path()));
    assert_eq!(b.name, "Idle movement");
    assert!(!b.dirty && b.script == b.saved);

    // A vanished file opens an empty, untitled canvas.
    fs::remove_file(&path).unwrap();
    let mut c = app();
    load(&mut c, &data);
    assert_eq!((c.path.clone(), c.name.as_str()), (None, UNTITLED));
}

#[test]
fn a_first_launch_starts_with_the_auto_clicker_closed() {
    let t = TempDir::new("first-launch");
    let data = t.data();
    let mut a = app();
    load(&mut a, &data);
    assert!(
        !a.ui.drawer_open,
        "a fresh profile opens with the panel closed"
    );
    assert!(!a.ui.fold.active(), "and not folded");
    // The user's own choice is kept after that.
    a.ui.drawer_open = true;
    flush_settings(&mut a, &data);
    let mut b = app();
    load(&mut b, &data);
    assert!(b.ui.drawer_open);
}

#[test]
fn a_fresh_profile_starts_the_auto_clicker_on_the_maintainers_defaults() {
    let t = TempDir::new("clicker-defaults");
    let data = t.data();
    let mut a = app();
    load(&mut a, &data);
    let c = &a.clicker;
    assert_eq!(c.interval_ms, 1000, "0 h 0 m 1 s 0 ms");
    assert!(!c.max_speed);
    assert_eq!(c.button, "left");
    assert!(!c.use_fixed, "at the cursor");
    assert_eq!(c.limit_mode, "infinite", "until stopped");
    assert_eq!(c.limit_count, 10, "the times field, for when they switch");
    assert!(c.human_mode);
    assert_eq!(c.stop_after_secs, 0, "stop after: never");
    assert_eq!(
        crate::ui::clicker::pace_text(c),
        "1 click a second, until stopped"
    );
}

#[test]
fn an_old_profile_keeps_its_own_auto_clicker_values() {
    let t = TempDir::new("clicker-old");
    let data = t.data();
    data.ensure();
    fs::write(
        data.settings_file(),
        r#"{"interval_ms": 250, "max_speed": true, "button": "right",
            "human_mode": false, "limit_mode": "count", "limit_count": 40}"#,
    )
    .unwrap();
    let mut a = app();
    load(&mut a, &data);
    let c = &a.clicker;
    assert_eq!(
        (c.interval_ms, c.max_speed, c.button.as_str(), c.human_mode),
        (250, true, "right", false)
    );
    assert_eq!((c.limit_mode.as_str(), c.limit_count), ("count", 40));
    // A saved default can't be told from a choice: it is kept too.
    fs::write(data.settings_file(), r#"{"human_mode": false}"#).unwrap();
    let mut b = app();
    load(&mut b, &data);
    assert!(!b.clicker.human_mode);
}

#[test]
fn the_auto_clicker_shimmers_until_its_first_open_and_never_again() {
    let t = TempDir::new("shimmer");
    let data = t.data();
    let mut a = app();
    load(&mut a, &data);
    assert!(!a.settings.panel_intro_done, "a fresh profile shimmers");
    a.data = Some(data.clone());
    a.ui.drawer_open = true;
    crate::ui::clicker::note_seen(&mut a);
    assert!(a.settings.panel_intro_done);
    // Written at once, not after the debounce.
    let on_disk = fs::read_to_string(data.settings_file()).unwrap();
    assert!(on_disk.contains("\"panel_intro_done\": true"), "{on_disk}");
    a.ui.drawer_open = false;
    flush_settings(&mut a, &data);
    let mut b = app();
    load(&mut b, &data);
    assert!(!b.ui.drawer_open);
    assert!(b.settings.panel_intro_done, "gone after a reload");
}

/// What a start on `file` shows: the panel open, the window folded, the
/// button shimmering.
fn first_start(file: Option<&str>) -> (App, TempDir) {
    let t = TempDir::new("panel-intro");
    let data = t.data();
    if let Some(f) = file {
        data.ensure();
        fs::write(data.settings_file(), f).unwrap();
    }
    let mut a = app();
    load(&mut a, &data);
    a.data = Some(data);
    (a, t)
}

#[test]
fn every_profile_starts_this_version_collapsed_with_the_shimmer() {
    // The maintainer, on 2.5.3 with his own profile: "the autoclicker is not
    // collapsed on startup". A fresh profile and every upgrade alike.
    for file in [
        None,
        Some(r#"{"last_face": "basic"}"#),
        Some(r#"{"last_face": "basic", "autoclicker_seen": true}"#),
        Some(r#"{"last_face": "basic", "compact_clicker": true, "autoclicker_seen": true}"#),
        Some(r#"{"last_face": "advanced"}"#),
    ] {
        let (a, _t) = first_start(file);
        assert!(!a.ui.drawer_open, "collapsed: {file:?}");
        assert!(!a.ui.fold.active(), "not folded: {file:?}");
        assert!(!a.settings.panel_intro_done, "shimmers: {file:?}");
    }
}

#[test]
fn after_one_open_a_restart_remembers_how_the_panel_was_left() {
    let (mut a, t) = first_start(Some(r#"{"last_face": "basic", "autoclicker_seen": true}"#));
    let data = t.data();
    a.ui.drawer_open = true;
    crate::ui::clicker::note_seen(&mut a);
    flush_settings(&mut a, &data);
    // Left open: opens open, no shimmer.
    let mut b = app();
    load(&mut b, &data);
    assert!(b.ui.drawer_open);
    assert!(b.settings.panel_intro_done);
    // Left closed: opens closed, still no shimmer.
    b.ui.drawer_open = false;
    flush_settings(&mut b, &data);
    let mut c = app();
    load(&mut c, &data);
    assert!(!c.ui.drawer_open);
    assert!(c.settings.panel_intro_done);
}

#[test]
fn closing_the_app_before_opening_the_panel_keeps_the_intro_for_next_time() {
    let (mut a, t) = first_start(Some(r#"{"last_face": "basic"}"#));
    let data = t.data();
    flush_settings(&mut a, &data);
    let mut b = app();
    load(&mut b, &data);
    assert!(!b.ui.drawer_open);
    assert!(!b.settings.panel_intro_done, "it still shimmers");
}

#[test]
fn a_basic_user_finds_the_auto_clicker_drawer_open_and_it_is_remembered() {
    let t = TempDir::new("face");
    let data = t.data();
    data.ensure();
    // Past the first-start intro: the remembered face counts.
    fs::write(
        data.settings_file(),
        r#"{"last_face": "basic", "panel_intro_done": true}"#,
    )
    .unwrap();
    let mut a = app();
    load(&mut a, &data);
    assert!(a.ui.drawer_open);
    a.ui.drawer_open = false;
    flush_settings(&mut a, &data);
    let mut b = app();
    load(&mut b, &data);
    assert!(!b.ui.drawer_open);
    // A file from before Basic existed has no last_face: the canvas.
    fs::write(
        data.settings_file(),
        r#"{"interval_ms": 9, "panel_intro_done": true}"#,
    )
    .unwrap();
    let mut c = app();
    load(&mut c, &data);
    assert!(!c.ui.drawer_open);
}

#[test]
fn save_never_replaces_another_script_and_a_new_name_keeps_the_old_file() {
    let t = TempDir::new("save");
    let data = t.data();
    let mut a = app();
    load(&mut a, &data);
    a.name = "Auto-clicker".into();
    with_wait(&mut a.script);
    assert!(save_in(&mut a, &data, 0.0));
    assert_eq!(a.name, "Auto-clicker (2)", "the starter is not replaced");
    let first = a.path.clone().unwrap();

    with_wait(&mut a.script);
    assert!(save_in(&mut a, &data, 0.0));
    assert_eq!(a.path.as_deref(), Some(first.as_path()), "saved in place");

    a.name = "Renamed".into();
    assert!(save_in(&mut a, &data, 0.0));
    assert!(first.is_file(), "the old file stays");
    assert_eq!(a.path, Some(data.scripts_dir().join("Renamed.json")));
    assert_eq!(
        a.settings.last_sequence_path,
        data.scripts_dir()
            .join("Renamed.json")
            .display()
            .to_string()
    );
}

#[test]
fn an_unsaved_canvas_is_offered_back_once() {
    let t = TempDir::new("recover");
    let data = t.data();
    let mut a = app();
    load(&mut a, &data);
    with_wait(&mut a.script);
    a.dirty = a.script != a.saved;
    tick_recovery(&mut a, &data, 100.0);
    assert!(data.recovery_file().is_file());

    let mut b = app();
    load(&mut b, &data);
    let Overlay::Confirm(q) = &b.ui.overlay else {
        panic!("no question: {:?}", b.ui.overlay)
    };
    assert_eq!(q.action, ConfirmAction::RecoverScript);
    assert!(
        q.message
            .starts_with("Macronaut closed with a script on the canvas")
    );
    assert!(
        !data.recovery_file().exists(),
        "asked once, whatever the answer"
    );
    accept_recovery(&mut b);
    assert_eq!(b.script, a.script);

    let mut c = app();
    load(&mut c, &data);
    assert_eq!(c.ui.overlay, Overlay::None);
}

/// Closes the window headlessly with unsaved changes: the close is
/// cancelled and the question asked; Discard then lets it close.
#[test]
fn closing_with_unsaved_changes_asks_first() {
    let mut a = app();
    with_wait(&mut a.script);
    let ctx = egui::Context::default();
    let frame = |a: &mut App, close: bool| {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 780.0),
            )),
            ..Default::default()
        };
        if close {
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .events
                .push(egui::ViewportEvent::Close);
        }
        let mut out = ctx.run_ui(input, |ui| crate::ui::draw(a, ui));
        out.textures_delta.clear();
        out.viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.commands.clone())
            .unwrap_or_default()
    };
    frame(&mut a, false);
    let cmds = frame(&mut a, true);
    assert!(cmds.contains(&egui::ViewportCommand::CancelClose));
    assert_eq!(a.ui.overlay, Overlay::Unsaved(Leave::Quit));
    leave(&mut a, &ctx, &Leave::Quit);
    let cmds = frame(&mut a, true);
    assert!(!cmds.contains(&egui::ViewportCommand::CancelClose));
}

#[test]
fn a_launcher_reads_a_script_exactly_as_the_canvas_opens_it() {
    let t = TempDir::new("launcher");
    let data = t.data();
    fs::create_dir_all(data.scripts_dir()).unwrap();
    let file = data.scripts_dir().join("old.json");
    let old = r#"{"version": 1, "steps": [{"kind": "wait", "data": {"ms": 5}}]}"#;
    fs::write(&file, old).unwrap();
    let read = read_script(&file).unwrap();
    assert!(read.has_work(), "a 2.x file is converted, not refused");
    let mut a = app();
    open_script(&mut a, &file).unwrap();
    assert_eq!(read, a.script);
    assert_eq!(fs::read_to_string(&file).unwrap(), old, "the file stays");
    assert!(read_script(&data.scripts_dir().join("gone.json")).is_err());
}

#[test]
fn the_window_place_is_kept_and_read_back() {
    let mut s = Settings::default();
    assert_eq!(saved_place(&s), None, "never saved: the start size");
    // A left-hand monitor puts the window at negative x.
    note_place(&mut s, [-1724, 83, 1491, 868]);
    assert_eq!(saved_place(&s), Some([-1724, 83, 1491, 868]));
    // 2.3.7's "unset" and nonsense sizes give no place.
    (s.advanced_x, s.advanced_y) = (-1, -1);
    assert_eq!(saved_place(&s), None);
    note_place(&mut s, [10, 10, 0, 500]);
    assert_eq!(saved_place(&s), None);
}

#[test]
fn a_first_launch_opens_in_the_middle_of_the_main_screen() {
    // A 1920 x 1080 main monitor with a 48 px taskbar at the bottom.
    let work = Some([0, 0, 1920, 1032]);
    let anywhere = |_: [i32; 4]| true;
    // No saved place: centred on the work area at the start size.
    assert_eq!(
        start_place(None, anywhere, work, Some([1280, 780])),
        Some([320, 126, 1280, 780])
    );
    // A start size bigger than the work area is cut down to it.
    assert_eq!(
        start_place(None, anywhere, Some([0, 0, 1280, 680]), Some([1491, 868])),
        Some([0, 0, 1280, 680])
    );
    // A taskbar at the top moves the workspace origin down with it: the
    // same workspace place is 48 px lower on the screen.
    assert_eq!(
        start_place(None, anywhere, Some([0, 48, 1920, 1032]), Some([1280, 780])),
        Some([320, 126, 1280, 780])
    );
    // Nothing known about the screen: Windows decides.
    assert_eq!(start_place(None, anywhere, None, Some([1280, 780])), None);
    let s = Settings::default();
    assert_eq!(
        start_place(saved_place(&s), anywhere, work, Some([1280, 780])),
        Some([320, 126, 1280, 780]),
        "a fresh profile has no place"
    );
}

#[test]
fn a_saved_place_stays_unless_no_monitor_shows_it() {
    let work = Some([0, 0, 1920, 1032]);
    let left_monitor = [-1724, 83, 1491, 868];
    let shown = |r: [i32; 4]| r[0] + r[2] > -1920 && r[0] < 1920;
    assert_eq!(
        start_place(Some(left_monitor), shown, work, Some([1280, 780])),
        Some(left_monitor),
        "a place on another monitor stays"
    );
    // The monitor test sees screen coordinates: workspace plus the work
    // area's top-left.
    let seen = std::cell::Cell::new([0; 4]);
    let _ = start_place(
        Some([10, 20, 300, 200]),
        |r| {
            seen.set(r);
            true
        },
        Some([0, 48, 1920, 1032]),
        None,
    );
    assert_eq!(seen.get(), [10, 68, 300, 200]);
    // The left monitor was unplugged: centred on the main one.
    assert_eq!(
        start_place(Some(left_monitor), |_| false, work, Some([1280, 780])),
        Some([320, 126, 1280, 780])
    );
}

/// The Star Macronaut demo exactly as 2.5.2 wrote it into a library.
const STAR_252: &str =
    include_str!("../../macronaut-core/src/starters/retired/star-macronaut-2.5.2.json");

/// A 2.5.2 profile: the demo in the library and opened last, as its first
/// launch left it.
fn profile_252(data: &DataDir, demo: &str) -> PathBuf {
    data.ensure();
    fs::create_dir_all(data.scripts_dir()).unwrap();
    let star = data.scripts_dir().join("Star Macronaut.json");
    fs::write(&star, demo).unwrap();
    let last = serde_json::to_string(&star.to_string_lossy()).unwrap();
    fs::write(
        data.settings_file(),
        format!(r#"{{"starters_seeded": true, "last_sequence_path": {last}}}"#),
    )
    .unwrap();
    star
}

#[test]
fn an_untouched_star_demo_is_put_away_and_the_canvas_opens_empty() {
    let t = TempDir::new("star-put-away");
    let data = t.data();
    let star = profile_252(&data, STAR_252);
    let mut a = app();
    load(&mut a, &data);
    assert!(!star.exists());
    let kept = data
        .scripts_dir()
        .join("_archief")
        .join("Star Macronaut.json");
    assert_eq!(
        fs::read_to_string(&kept).unwrap(),
        STAR_252,
        "moved, not deleted"
    );
    assert!(!macronaut_core::library::list(&data.scripts_dir()).contains(&"Star Macronaut".into()));
    assert_eq!(a.path, None, "opens on the empty canvas");
    assert_eq!(a.name, UNTITLED);
    assert!(a.settings.last_sequence_path.is_empty());
    assert!(a.settings.old_starters_retired);
}

#[test]
fn an_edited_star_demo_is_put_away_too() {
    let t = TempDir::new("star-edited");
    let data = t.data();
    let mut s: Script = serde_json::from_str(STAR_252).unwrap();
    s.nodes.pop();
    let edited = serde_json::to_string_pretty(&s).unwrap();
    let star = profile_252(&data, &edited);
    let mut a = app();
    load(&mut a, &data);
    assert!(!star.exists());
    let kept = data
        .scripts_dir()
        .join("_archief")
        .join("Star Macronaut.json");
    assert_eq!(
        fs::read_to_string(&kept).unwrap(),
        edited,
        "moved, not deleted"
    );
    assert_eq!(a.path, None, "opens on the empty canvas");
    assert!(a.settings.last_sequence_path.is_empty());
}

#[test]
fn the_library_keeps_own_scripts_and_the_two_current_starters() {
    let t = TempDir::new("starters-2x");
    let data = t.data();
    let dir = data.scripts_dir();
    // A 2.5.2 profile that came from 2.x: the demo, the 2.x starters
    // (converted at its first start, one of them edited) and its own script.
    profile_252(&data, STAR_252);
    for name in [
        "Auto-clicker",
        "Click 100 times then stop",
        "Press a key 50 times",
        "Type a block of text",
        "Example - react to the screen",
    ] {
        fs::write(dir.join(format!("{name}.json")), old_starter(name)).unwrap();
    }
    let edited = dir.join("Press a key 50 times.json");
    let mut s = Script::blank();
    s.add(
        macronaut_core::script::Kind::Wait(macronaut_core::script::Wait {
            ms: 300.0,
            ..Default::default()
        }),
        200.0,
        0.0,
    );
    fs::write(&edited, serde_json::to_string_pretty(&s).unwrap()).unwrap();
    fs::write(
        dir.join("Mine.json"),
        serde_json::to_string_pretty(&s).unwrap(),
    )
    .unwrap();
    let mut a = app();
    load(&mut a, &data);
    assert_eq!(
        macronaut_core::library::list(&dir),
        vec![
            "Auto-clicker".to_string(),
            "Idle movement".into(),
            "Mine".into(),
            "Press a key 50 times".into(),
        ]
    );
    // The 2.x Auto-clicker was put away and the current one written.
    let current = macronaut_core::library::load(&dir.join("Auto-clicker.json"))
        .unwrap()
        .0;
    let want = macronaut_core::starters::all()
        .into_iter()
        .find(|(n, _)| *n == "Auto-clicker")
        .unwrap()
        .1;
    assert_eq!(current, want);
    assert_eq!(fs::read_dir(dir.join("_archief")).unwrap().count(), 5);
    assert!(a.settings.old_starters_retired);
}

/// A 2.x starter in the v3 format, as a 2.5 copy's first start left it.
fn old_starter(name: &str) -> String {
    let d = TempDir::new("old-starter");
    let p = d.0.join(format!("{name}.json"));
    let json = match name {
        "Auto-clicker" => {
            include_str!("../../macronaut-core/src/starters/retired/2x/auto-clicker-2.json")
        }
        "Click 100 times then stop" => include_str!(
            "../../macronaut-core/src/starters/retired/2x/click-100-times-then-stop-2.json"
        ),
        "Press a key 50 times" => {
            include_str!("../../macronaut-core/src/starters/retired/2x/press-a-key-50-times-2.json")
        }
        "Type a block of text" => {
            include_str!("../../macronaut-core/src/starters/retired/2x/type-a-block-of-text-1.json")
        }
        _ => include_str!(
            "../../macronaut-core/src/starters/retired/2x/example-react-to-the-screen-1.json"
        ),
    };
    fs::write(&p, json).unwrap();
    macronaut_core::library::convert_folder(&d.0, &d.0.join("originals"), 1.0);
    fs::read_to_string(&p).unwrap()
}

#[test]
fn a_second_start_does_not_look_again() {
    let t = TempDir::new("star-once");
    let data = t.data();
    profile_252(&data, STAR_252);
    let mut a = app();
    load(&mut a, &data);
    flush_settings(&mut a, &data);
    // The user puts the demo back (or a copy turns up): it is theirs now,
    // and the starter they deleted stays deleted.
    let star = data.scripts_dir().join("Star Macronaut.json");
    fs::write(&star, STAR_252).unwrap();
    fs::remove_file(data.scripts_dir().join("Idle movement.json")).unwrap();
    let mut b = app();
    load(&mut b, &data);
    assert!(star.exists());
    assert!(!data.scripts_dir().join("Idle movement.json").exists());
    assert!(b.settings.old_starters_retired);
    let archived = fs::read_dir(data.scripts_dir().join("_archief"))
        .unwrap()
        .count();
    assert_eq!(archived, 1);
}
