// SPDX-License-Identifier: GPL-3.0-or-later
//! The window's side of a run, on a headless context and the engine's
//! fakes: what Play sets going reaches the log and the canvas, and the
//! window goes quiet once the run is over.

use super::*;
use crate::theme::Design;
use egui::{RawInput, ViewportId};
use macronaut_core::script::{Key, Kind, Port, Script, Wait};

fn app_with(kinds: Vec<Kind>) -> App {
    let mut s = Script::blank();
    let mut prev = s.nodes[0].id.clone();
    for k in kinds {
        let id = s.add(k, 0.0, 0.0);
        s.connect(&prev, Port::Out, &id);
        prev = id;
    }
    let Ok(design) = Design::load() else {
        panic!("the design loads");
    };
    App::new(design, s, "glue test")
}

/// One frame of the window's run plumbing; returns how soon it asked to
/// be drawn again (`Duration::MAX` for not at all).
fn frame(ctx: &egui::Context, app: &mut App) -> Duration {
    let mut out = ctx.run_ui(RawInput::default(), |ui| pump(app, ui.ctx()));
    // No renderer takes the font atlas here.
    out.textures_delta.clear();
    out.viewport_output
        .get(&ViewportId::ROOT)
        .map_or(Duration::MAX, |v| v.repaint_delay)
}

#[test]
fn play_runs_the_script_into_the_log_and_then_goes_quiet() {
    let mut app = app_with(vec![
        Kind::Key(Key {
            keys: vec!["a".into()],
            ..Default::default()
        }),
        Kind::Wait(Wait {
            ms: 20.0,
            ..Default::default()
        }),
    ]);
    assert!(app.data.is_none(), "a test never touches the data folder");
    assert_eq!(app.backend, Backend::Fakes, "a test never injects input");
    let ctx = egui::Context::default();
    // egui draws its first frames twice for layout; idle is what follows.
    frame(&ctx, &mut app);
    frame(&ctx, &mut app);
    assert_eq!(frame(&ctx, &mut app), Duration::MAX, "idle draws nothing");

    app.run.start_script();
    let t0 = Instant::now();
    let mut frames = 0;
    while app.run.busy() {
        let again = frame(&ctx, &mut app);
        frames += 1;
        if app.run.busy() {
            assert!(
                again < Duration::from_secs(1),
                "a run keeps the window drawing"
            );
        }
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "the run never ended"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(frames > 1);
    assert_eq!(app.run.state, RunState::Idle);
    assert!(app.ui.runlog_open, "a script run opens the run log");
    let text = app.live.log.text();
    let started = text.find("Run started");
    let ended = text.find("Run ended — done");
    assert!(
        matches!((started, ended), (Some(a), Some(b)) if a < b),
        "{text}"
    );
    assert_eq!(app.canvas.run.status(), Some(Status::Done));
    assert!(app.run.handle.is_none(), "the finished run is let go");
    assert_eq!(
        frame(&ctx, &mut app),
        Duration::MAX,
        "after the run: no repaint"
    );
}

#[test]
fn an_empty_script_says_there_is_nothing_to_run() {
    let mut app = app_with(Vec::new());
    let ctx = egui::Context::default();
    app.run.start_script();
    frame(&ctx, &mut app);
    assert_eq!(app.run.state, RunState::Idle);
    assert!(app.run.handle.is_none());
}

#[test]
fn a_countdown_launches_nothing_until_it_reaches_zero() {
    let mut app = app_with(vec![Kind::Wait(Wait {
        ms: 1.0,
        ..Default::default()
    })]);
    app.settings.start_delay_seconds = 3;
    let ctx = egui::Context::default();
    frame(&ctx, &mut app);
    app.run.start_script();
    assert!(matches!(app.run.state, RunState::Countdown { left_s: 3 }));
    frame(&ctx, &mut app);
    assert!(app.run.handle.is_none(), "no run during the countdown");
    assert!(app.run.busy(), "the hotkey sees the countdown");
    app.run.stop();
    frame(&ctx, &mut app);
    assert!(app.run.handle.is_none(), "a stopped countdown never runs");
    assert!(!app.run.busy());
}

#[test]
fn a_finished_run_joins_the_stats_tab_and_its_keys_are_counted() {
    let mut app = app_with(vec![Kind::Key(Key {
        keys: vec!["a".into()],
        ..Default::default()
    })]);
    let before = app.stats.sessions.len();
    let ctx = egui::Context::default();
    app.run.start_script();
    frame(&ctx, &mut app);
    assert!(app.stats.current().is_some(), "the Stats tab sees the run");
    let t0 = Instant::now();
    while app.run.busy() {
        frame(&ctx, &mut app);
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "the run never ended"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(app.stats.current().is_none());
    assert_eq!(app.stats.sessions.len(), before + 1);
    let last = app
        .stats
        .sessions
        .last()
        .map(|s| (s.keystrokes, s.end.is_some()));
    assert_eq!(last, Some((1, true)), "one key press, and an end");
}

#[test]
fn a_run_that_starts_counts_its_first_use() {
    use macronaut_shell::fakes::{FakeHttp, FakeReply};
    use macronaut_shell::usage;
    let http = std::sync::Arc::new(FakeHttp::new());
    for e in usage::EVENTS {
        http.on(&usage::count_url(e), FakeReply::ok("ok"));
    }
    let ctx = egui::Context::default();
    let mut app = app_with(vec![Kind::Wait(Wait {
        ms: 5.0,
        ..Default::default()
    })]);
    let facts = crate::startup::Facts {
        exe: None,
        pid: 1,
        development: false,
        store_managed: false,
        installed_copy: false,
    };
    app.startup = crate::startup::Startup::live(facts, http.clone(), &ctx);
    app.run.start_script();
    frame(&ctx, &mut app);
    assert!(app.settings.usage_pending.contains("first-script"));
    let t0 = Instant::now();
    while app.run.busy() {
        frame(&ctx, &mut app);
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "the script never ended"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    app.run.start_clicker();
    while !app.settings.usage_pending.contains("first-clicker") {
        frame(&ctx, &mut app);
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "the clicker never ran"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    app.run.stop();
    for e in [
        "first-script",
        "ran-script",
        "first-clicker",
        "ran-clicker",
        "ran",
    ] {
        let url = usage::count_url(e);
        while http.count(&url) == 0 {
            assert!(t0.elapsed() < Duration::from_secs(5), "{e} never went out");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    assert_eq!(http.count(&usage::count_url("ran")), 1, "once a day");
    while app.run.busy() || app.run.handle.is_some() {
        frame(&ctx, &mut app);
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "the run never ended"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}
