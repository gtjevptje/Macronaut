// SPDX-License-Identifier: GPL-3.0-or-later
//! What a global hotkey does, decided without touching
//! anything: which keys are armed in which state, what a fired key means
//! given what runs, and whether the window guard is violated.

use macronaut_shell::settings::Settings;

/// Which binding a global key press matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fired {
    /// The Start / Stop hotkey.
    StartStop,
    /// The extra trigger key.
    Trigger,
    /// A script launcher key: its settings spelling.
    Launcher(String),
    /// The panic (failsafe) key.
    Panic,
    /// Escape while a screen overlay is up.
    Escape,
}

/// The keys the hook listens for, in the order they win a collision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bindings {
    /// Start / Stop, the trigger and the launcher keys, in that order: a
    /// launcher key equal to Start / Stop is dropped, so Start / Stop wins.
    pub main: Vec<(Fired, String)>,
    /// The panic key, when the failsafe is on.
    pub panic: Vec<(Fired, String)>,
}

/// The keys armed now. While recording the main keys are empty (the F8
/// that ends a recording must not also start a run) and re-armed after;
/// the panic key stays armed. While an overlay is up, Escape is armed too,
/// so it cancels even when the overlay did not get the keyboard.
pub fn bindings(s: &Settings, recording: bool, overlay_up: bool) -> Bindings {
    let mut main = Vec::new();
    if !recording {
        main.push((Fired::StartStop, s.start_stop_hotkey.clone()));
        main.push((Fired::Trigger, s.trigger_key.clone()));
        for (key, _) in &s.script_hotkeys.0 {
            main.push((Fired::Launcher(key.clone()), key.clone()));
        }
    }
    let mut panic = Vec::new();
    if s.panic_enabled && !s.panic_hotkey.trim().is_empty() {
        panic.push((Fired::Panic, s.panic_hotkey.clone()));
    }
    if overlay_up {
        panic.push((Fired::Escape, "esc".to_string()));
    }
    Bindings { main, panic }
}

/// Every key the global hook may act on, in settings form
/// ("ctrl+shift+w"), so the window's own shortcuts leave them alone.
pub fn taken_keys(s: &Settings) -> Vec<String> {
    let b = bindings(s, false, false);
    b.main
        .iter()
        .chain(&b.panic)
        .map(|(_, k)| macronaut_shell::settings::canonical_hotkey(k))
        .filter(|k| !k.is_empty())
        .collect()
}

/// What the app is doing, as far as a hotkey cares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Now {
    /// A run is going or counting down.
    pub busy: bool,
    /// Live input is being recorded.
    pub recording: bool,
    /// The launcher key whose script runs, if a launcher started the run.
    pub active_launcher: Option<String>,
    /// The window has the keyboard and handles the Start / Stop key itself.
    pub window_handles_start: bool,
    /// A screen overlay is up.
    pub overlay_up: bool,
}

/// What to do about a fired key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Nothing.
    Nothing,
    /// Stop what runs, or start what the drawer says.
    Toggle,
    /// Stop what runs (and do not start anything).
    Stop,
    /// Stop what runs (if anything) and run the script bound to this key.
    Launch {
        /// The launcher key, settings spelling.
        key: String,
        /// The script's name.
        name: String,
    },
    /// Stop what runs and say "Automation aborted (failsafe).".
    Abort,
    /// Cancel the screen overlay.
    CancelOverlay,
}

/// What `fired` does now. `script_for` finds the script bound to a
/// launcher key.
pub fn route(fired: &Fired, now: &Now, script_for: impl Fn(&str) -> Option<String>) -> Action {
    match fired {
        Fired::Escape if now.overlay_up => Action::CancelOverlay,
        Fired::Escape => Action::Nothing,
        // The panic key only acts on runs, never on a recording.
        Fired::Panic if now.busy => Action::Abort,
        // The default panic key is Escape, which the matcher then arms
        // once, as the panic key.
        Fired::Panic if now.overlay_up => Action::CancelOverlay,
        Fired::Panic => Action::Nothing,
        _ if now.recording || now.overlay_up => Action::Nothing,
        // The window answers its own key while it has the keyboard; acting
        // here too would start and stop in one press.
        Fired::StartStop if now.window_handles_start => Action::Nothing,
        Fired::StartStop | Fired::Trigger => Action::Toggle,
        Fired::Launcher(key) => {
            // One script at a time: the same key again only stops it.
            if now.busy && now.active_launcher.as_deref() == Some(key.as_str()) {
                return Action::Stop;
            }
            match script_for(key) {
                Some(name) => Action::Launch {
                    key: key.clone(),
                    name,
                },
                None => Action::Nothing,
            }
        }
    }
}

/// Whether the foreground window breaks the window guard: on, with titles,
/// and (deny) a title is in the foreground's, or (allow) none is. Titles
/// match case-insensitively as substrings.
pub fn guard_violated(s: &Settings, foreground: &str) -> bool {
    if !s.guard_enabled {
        return false;
    }
    let titles: Vec<String> = s
        .guard_titles
        .iter()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if titles.is_empty() {
        return false;
    }
    let fg = foreground.to_lowercase();
    let matched = titles.iter().any(|t| fg.contains(t.as_str()));
    if s.guard_mode == "allow" {
        !matched
    } else {
        matched
    }
}

/// The notifications of 7.7, in 2.3.7's words.
pub mod say {
    use crate::app::fmt_hotkey;

    /// Panic or the window guard stopped a run.
    pub const ABORTED: &str = "Automation aborted (failsafe).";
    /// A run ended by itself.
    pub const FINISHED: &str = "Automation finished.";

    /// A launcher started its script.
    pub fn running(name: &str) -> String {
        format!("Running “{name}”")
    }
    /// A launcher's script file is gone.
    pub fn not_found(key: &str, name: &str) -> String {
        format!("{}: script “{name}” not found", fmt_hotkey(key))
    }
    /// A launcher's script would not load.
    pub fn failed(key: &str, error: &str) -> String {
        format!("{}: {error}", fmt_hotkey(key))
    }
    /// A launcher's script has no step that does anything.
    pub fn empty(name: &str) -> String {
        format!("“{name}” has nothing to run")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_shell::settings::StrMap;

    fn settings() -> Settings {
        let mut s = Settings {
            trigger_key: "f9".into(),
            ..Settings::default()
        };
        s.script_hotkeys = StrMap(vec![
            ("ctrl+f1".into(), "farm".into()),
            ("f8".into(), "shadowed".into()),
        ]);
        s
    }

    fn names(b: &[(Fired, String)]) -> Vec<&str> {
        b.iter().map(|(_, k)| k.as_str()).collect()
    }

    #[test]
    fn taken_keys_hold_every_global_hotkey_in_settings_form() {
        let mut s = settings();
        s.script_hotkeys
            .0
            .push(("Shift+Ctrl+W".into(), "bank".into()));
        let taken = taken_keys(&s);
        for k in ["f8", "f9", "ctrl+f1", "ctrl+shift+w"] {
            assert!(taken.contains(&k.to_string()), "{k} in {taken:?}");
        }
    }

    #[test]
    fn the_armed_keys_follow_the_state() {
        let s = settings();
        let b = bindings(&s, false, false);
        assert_eq!(names(&b.main), ["f8", "f9", "ctrl+f1", "f8"]);
        assert_eq!(b.main[0].0, Fired::StartStop);
        assert_eq!(names(&b.panic), ["esc"]);
        // Recording empties the main keys; the panic key stays.
        let b = bindings(&s, true, false);
        assert!(b.main.is_empty());
        assert_eq!(names(&b.panic), ["esc"]);
        // An overlay arms Escape; the failsafe switched off drops panic.
        let mut off = s.clone();
        off.panic_enabled = false;
        let b = bindings(&off, false, true);
        assert_eq!(b.panic, vec![(Fired::Escape, "esc".to_string())]);
        // The matcher drops the launcher that repeats Start / Stop.
        let m = macronaut_win::hotkeys::Matcher::new(bindings(&s, false, false).main);
        let ids: Vec<Fired> = m.hotkeys().iter().map(|(id, _)| id.clone()).collect();
        assert_eq!(
            ids,
            [
                Fired::StartStop,
                Fired::Trigger,
                Fired::Launcher("ctrl+f1".into())
            ]
        );
    }

    fn farm(k: &str) -> Option<String> {
        (k == "ctrl+f1").then(|| "farm".to_string())
    }

    #[test]
    fn start_stop_and_trigger_toggle_unless_the_window_answers() {
        let idle = Now::default();
        assert_eq!(route(&Fired::StartStop, &idle, farm), Action::Toggle);
        assert_eq!(route(&Fired::Trigger, &idle, farm), Action::Toggle);
        let focused = Now {
            window_handles_start: true,
            ..Now::default()
        };
        assert_eq!(route(&Fired::StartStop, &focused, farm), Action::Nothing);
        assert_eq!(route(&Fired::Trigger, &focused, farm), Action::Toggle);
    }

    #[test]
    fn a_launcher_runs_its_script_and_the_same_key_only_stops_it() {
        let key = Fired::Launcher("ctrl+f1".into());
        let launch = Action::Launch {
            key: "ctrl+f1".into(),
            name: "farm".into(),
        };
        assert_eq!(route(&key, &Now::default(), farm), launch);
        let mine = Now {
            busy: true,
            active_launcher: Some("ctrl+f1".into()),
            ..Now::default()
        };
        assert_eq!(route(&key, &mine, farm), Action::Stop);
        // Another run going: stop it and start this one.
        let other = Now {
            busy: true,
            ..Now::default()
        };
        assert_eq!(route(&key, &other, farm), launch);
        assert_eq!(
            route(&Fired::Launcher("f12".into()), &Now::default(), farm),
            Action::Nothing
        );
    }

    #[test]
    fn panic_acts_only_on_runs_and_escape_only_on_overlays() {
        let busy = Now {
            busy: true,
            ..Now::default()
        };
        assert_eq!(route(&Fired::Panic, &busy, farm), Action::Abort);
        assert_eq!(route(&Fired::Panic, &Now::default(), farm), Action::Nothing);
        let rec = Now {
            recording: true,
            ..Now::default()
        };
        assert_eq!(route(&Fired::Panic, &rec, farm), Action::Nothing);
        assert_eq!(route(&Fired::StartStop, &rec, farm), Action::Nothing);
        let up = Now {
            overlay_up: true,
            ..Now::default()
        };
        assert_eq!(route(&Fired::Escape, &up, farm), Action::CancelOverlay);
        assert_eq!(route(&Fired::Panic, &up, farm), Action::CancelOverlay);
        assert_eq!(route(&Fired::StartStop, &up, farm), Action::Nothing);
        assert_eq!(route(&Fired::Escape, &busy, farm), Action::Nothing);
    }

    #[test]
    fn the_window_guard_denies_or_allows_by_title() {
        let mut s = Settings {
            guard_enabled: true,
            guard_titles: vec!["Notepad".into(), "  ".into()],
            ..Settings::default()
        };
        assert!(guard_violated(&s, "Untitled - NOTEPAD"));
        assert!(!guard_violated(&s, "Chrome"));
        s.guard_mode = "allow".into();
        assert!(!guard_violated(&s, "notes - notepad"));
        assert!(guard_violated(&s, "Chrome"));
        s.guard_titles.clear();
        assert!(!guard_violated(&s, "Chrome"));
        s.guard_titles.push("x".into());
        s.guard_enabled = false;
        assert!(!guard_violated(&s, "Chrome"));
    }

    #[test]
    fn notifications_read_like_2_3_7() {
        assert_eq!(say::running("farm"), "Running “farm”");
        assert_eq!(
            say::not_found("ctrl+f1", "farm"),
            "Ctrl+F1: script “farm” not found"
        );
        assert_eq!(say::empty("farm"), "“farm” has nothing to run");
        assert_eq!(say::failed("f9", "bad file"), "F9: bad file");
    }
}
