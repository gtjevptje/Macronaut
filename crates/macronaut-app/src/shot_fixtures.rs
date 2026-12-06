// SPDX-License-Identifier: GPL-3.0-or-later
//! Made-up data for the screenshots of the Library, Settings and Stats, so
//! a screenshot run never reads the user's own folder.

use crate::app::App;
use crate::ui::library::files::Entry;
use crate::ui::settings::updates::UpdateStatus;
use macronaut_shell::clock::parse_naive;
use macronaut_shell::settings::StrMap;
use macronaut_shell::stats::Session;
use std::path::PathBuf;

/// 6 December 2026, noon UTC.
const NOW: f64 = 1_796_558_400.0;
const DAY: f64 = 86_400.0;

/// A library of eight scripts with one selected and one bound to a key.
pub fn library(app: &mut App) {
    let rows: [(&str, Option<usize>, f64); 8] = [
        ("Auto-clicker", Some(2), 9.0),
        ("Bank deposit loop", Some(14), 0.2),
        ("Click 100 times then stop", Some(2), 9.0),
        ("Example - react to the screen", Some(6), 9.0),
        ("Farm wheat (from 2.1)", None, 41.0),
        (
            "Idle Slayer autoplay with the bonus stage swipe and the ascension ladder",
            Some(37),
            2.0,
        ),
        ("Press a key 50 times", Some(1), 9.0),
        ("Type a block of text", Some(2), 9.0),
    ];
    app.ui.library.entries = rows
        .iter()
        .map(|(name, steps, age)| Entry {
            name: (*name).into(),
            path: PathBuf::from(format!("{name}.json")),
            steps: *steps,
            modified: NOW - age * DAY,
        })
        .collect();
    app.ui.library.loaded = true;
    app.ui.library.selected = vec!["Bank deposit loop".into()];
    app.settings.script_hotkeys = StrMap(vec![("f13".into(), "Bank deposit loop".into())]);
}

/// Settings with two launcher keys, a blocked key and an update waiting.
pub fn settings(app: &mut App) {
    library(app);
    app.settings.keystroke_blacklist = vec!["win".into(), "alt+f4".into()];
    app.settings.script_hotkeys = StrMap(vec![
        ("f13".into(), "Bank deposit loop".into()),
        ("f14".into(), "Auto-clicker".into()),
    ]);
    crate::ui::settings::set_click_region(app, [-1600, 120, 1280, 720]);
    app.settings.use_region = false;
    crate::ui::settings::load(app);
    let page = &mut app.ui.settings_page;
    page.scripts = app
        .ui
        .library
        .entries
        .iter()
        .map(|e| e.name.clone())
        .collect();
    page.crash_pending = 1;
    page.facts.layout_family = Some("AZERTY".into());
    app.updates.status = UpdateStatus::Available {
        version: "2.5.1".into(),
    };
}

/// A run in progress and a short history.
pub fn stats(app: &mut App) {
    let runs = [
        ("2026-12-04T09:12:03", "2026-12-04T09:20:41", 5120, 0),
        ("2026-12-05T21:40:10", "2026-12-05T21:41:02", 52, 340),
        ("2026-12-06T10:02:55", "2026-12-06T10:30:12", 16_372, 12),
    ];
    app.stats.sessions = runs
        .iter()
        .filter_map(|(a, b, c, k)| {
            Some(Session {
                start: parse_naive(a)?,
                end: Some(parse_naive(b)?),
                clicks: *c,
                keystrokes: *k,
            })
        })
        .collect();
    app.ui.settings_page.live = crate::ui::settings::stats::Live {
        cps: 9.8,
        kps: 0.0,
        elapsed: 754.0,
        clicks: 7395,
        keys: 0,
    };
    app.ui.settings_page.loaded = true;
}
