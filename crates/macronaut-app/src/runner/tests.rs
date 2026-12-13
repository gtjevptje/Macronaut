// SPDX-License-Identifier: GPL-3.0-or-later
//! Whole runs on the engine's fakes: no real input, no real screen.

use super::parts::FakeParts;
use super::*;
use crate::ui::runlog::lines::{self, body_of};
use macronaut_core::script::{Click, Key, KeyMode, Kind, Port, TextTarget, Wait};
use macronaut_engine::fakes::{Call, FakeClock, FakeInput, FakeScreen};
use macronaut_engine::{FoundText, InputError, TypeOpts};
use std::time::Duration;

/// Every message of a run, up to and including its end.
fn collect(mut h: RunHandle) -> Vec<RunMsg> {
    let t0 = Instant::now();
    let mut out = Vec::new();
    while !h.done() {
        out.extend(h.drain());
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "the run never ended"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    out
}

fn status_of(msgs: &[RunMsg]) -> Status {
    match msgs.last() {
        Some(RunMsg::Finished { status, .. }) => *status,
        other => panic!("no end: {other:?}"),
    }
}

fn job(script: Script) -> Job {
    Job {
        script,
        settings: macronaut_engine::Settings {
            smooth_mouse: false,
            ..macronaut_engine::Settings::default()
        },
    }
}

fn chain(kinds: Vec<Kind>) -> Script {
    let mut s = Script::blank();
    let mut prev = s.nodes[0].id.clone();
    for k in kinds {
        let id = s.add(k, 0.0, 0.0);
        s.connect(&prev, Port::Out, &id);
        prev = id;
    }
    s
}

fn wait(ms: f64) -> Kind {
    Kind::Wait(Wait {
        ms,
        ..Default::default()
    })
}

#[test]
fn the_demo_script_runs_to_its_end_and_logs_in_order() {
    let parts = FakeParts::virtual_time();
    // The first look for "Play" finds it; everything after runs blind.
    parts.screen.push_text(Ok(Some(FoundText {
        cx: 10,
        cy: 10,
        text: "Play".into(),
    })));
    let input = parts.input.clone();
    let h = spawn(job(crate::demo::script()), parts, Controls::new(1.0)).unwrap();
    let msgs = collect(h);
    assert_eq!(status_of(&msgs), Status::Done);
    let log: Vec<String> = msgs
        .iter()
        .filter_map(|m| match m {
            RunMsg::Backend { keyboard, mouse } => Some(lines::backend_line(keyboard, mouse).body),
            RunMsg::Event { event, .. } => body_of(event).map(|l| l.body),
            RunMsg::Warning { msg, .. } => Some(lines::warning_line(msg).body),
            _ => None,
        })
        .collect();
    let expect = [
        "⌨ input: keyboard=fake, mouse=fake",
        "▶ Run started",
        "▸ find play — ",
        "✓ find play: ",
        "▸ Left click (640,360)",
        "▸ Type: \"gg wp\"",
        "↻ iteration 1",
        "laps = ",
        "↻ iteration 5",
        "laps = ",
        "↺ loop done (5 iters)",
        "→ true (true)",
        "⏹ Run ended — done  (",
    ];
    let mut at = 0;
    for want in expect {
        let found = log[at..].iter().position(|l| l.starts_with(want));
        let Some(i) = found else {
            panic!("'{want}' missing after line {at}:\n{}", log.join("\n"));
        };
        at += i + 1;
    }
    assert_eq!(at, log.len(), "the run's end is the last line");
    // The detect clicked, the Click clicked, the drag pressed once.
    let downs = input
        .just_calls()
        .iter()
        .filter(|c| matches!(c, Call::Down(_)))
        .count();
    assert_eq!(downs, 3);
}

#[test]
fn stopping_mid_run_releases_every_held_key() {
    let parts = FakeParts::virtual_time();
    let input = parts.input.clone();
    let controls = Controls::new(1.0);
    parts.clock.stop_at(1.0, controls.stop.clone());
    let script = chain(vec![
        Kind::Key(Key {
            keys: vec!["w".into(), "shift".into()],
            mode: KeyMode::Down,
            ..Default::default()
        }),
        wait(5000.0),
    ]);
    let msgs = collect(spawn(job(script), parts, controls).unwrap());
    assert_eq!(status_of(&msgs), Status::Stopped);
    let calls = input.just_calls();
    for k in ["w", "shift"] {
        assert!(calls.contains(&Call::KeyDown(k.into())));
        assert!(
            calls.contains(&Call::KeyUp(k.into())),
            "{k} stuck: {calls:?}"
        );
    }
    let held: Vec<usize> = msgs
        .iter()
        .filter_map(|m| match m {
            RunMsg::Held { keys, .. } => Some(keys.len()),
            _ => None,
        })
        .collect();
    assert_eq!(held.last(), Some(&0), "the window hears the keys go up");
    assert!(msgs.iter().any(|m| matches!(
        m,
        RunMsg::Warning { msg, .. } if msg.contains("released: shift, w")
    )));
}

#[test]
fn speed_scales_recorded_gaps_and_not_waits() {
    let gapped = || {
        let mut c = Click {
            x: 1,
            y: 1,
            ..Default::default()
        };
        c.common.gap_ms = 1000.0;
        Kind::Click(c)
    };
    let script = chain(vec![gapped(), gapped(), wait(500.0)]);
    for (speed, expect) in [(1.0, 2.5), (2.0, 1.5), (4.0, 1.0)] {
        let parts = FakeParts::virtual_time();
        let clock = parts.clock.clone();
        let msgs = collect(spawn(job(script.clone()), parts, Controls::new(speed)).unwrap());
        assert_eq!(status_of(&msgs), Status::Done);
        assert!(
            (clock.t() - expect).abs() < 1e-9,
            "speed {speed}: {} s",
            clock.t()
        );
    }
}

#[test]
fn the_clicker_counts_its_clicks() {
    let clicker = crate::app::ClickerSettings {
        interval_ms: 100,
        limit_mode: "count".into(),
        limit_count: 7,
        ..Default::default()
    };
    let script = config::clicker_script(&clicker, &macronaut_shell::settings::Settings::default());
    let controls = Controls::new(1.0);
    let h = spawn(job(script), FakeParts::virtual_time(), controls.clone()).unwrap();
    let msgs = collect(h);
    assert_eq!(status_of(&msgs), Status::Done);
    assert_eq!(controls.clicks.load(Ordering::Relaxed), 7);
}

/// Panics on the first pointer move, after a key went down.
struct Exploding(FakeInput);

impl Input for Exploding {
    fn move_to(&mut self, _: i32, _: i32) -> Result<(), InputError> {
        panic!("the backend blew up");
    }
    fn position(&mut self) -> Option<(i32, i32)> {
        self.0.position()
    }
    fn button_down(&mut self, b: macronaut_core::script::Button) -> Result<(), InputError> {
        self.0.button_down(b)
    }
    fn button_up(&mut self, b: macronaut_core::script::Button) -> Result<(), InputError> {
        self.0.button_up(b)
    }
    fn wheel(&mut self, dx: i32, dy: i32) -> Result<(), InputError> {
        self.0.wheel(dx, dy)
    }
    fn key_down(&mut self, n: &str) -> Result<(), InputError> {
        self.0.key_down(n)
    }
    fn key_up(&mut self, n: &str) -> Result<(), InputError> {
        self.0.key_up(n)
    }
    fn type_text(&mut self, t: &str, o: &TypeOpts, k: &dyn Fn() -> bool) -> Result<(), InputError> {
        self.0.type_text(t, o, k)
    }
    fn default_send_as(&self) -> macronaut_core::script::SendAs {
        self.0.default_send_as()
    }
}

struct ExplodingParts(FakeInput, FakeClock);

impl Parts for ExplodingParts {
    type I = Exploding;
    type S = FakeScreen;
    type C = FakeClock;
    fn make(self) -> Made<Exploding, FakeScreen, FakeClock> {
        Made {
            input: Exploding(self.0),
            screen: FakeScreen::new(),
            clock: self.1,
            keyboard: "fake".into(),
            mouse: "fake".into(),
            notes: vec!["a note from the backend choice".into()],
        }
    }
}

#[test]
fn a_panic_mid_run_still_lets_go_of_the_keys() {
    let clock = FakeClock::new();
    let input = FakeInput::new(&clock);
    let script = chain(vec![
        Kind::Key(Key {
            keys: vec!["w".into()],
            mode: KeyMode::Down,
            ..Default::default()
        }),
        Kind::Click(Click {
            x: 5,
            y: 5,
            ..Default::default()
        }),
    ]);
    let msgs = collect(
        spawn(
            job(script),
            ExplodingParts(input.clone(), clock),
            Controls::new(1.0),
        )
        .unwrap(),
    );
    assert_eq!(status_of(&msgs), Status::Error);
    assert!(input.just_calls().contains(&Call::KeyUp("w".into())));
    assert!(msgs.iter().any(|m| matches!(
        m,
        RunMsg::Warning { msg, .. } if msg == "a note from the backend choice"
    )));
    assert!(msgs.iter().any(|m| matches!(
        m,
        RunMsg::Warning { msg, .. } if msg.contains("internal error")
    )));
}

#[test]
fn a_dropped_handle_stops_its_run() {
    let parts = FakeParts::real_time();
    let input = parts.input.clone();
    let script = chain(vec![
        Kind::Key(Key {
            keys: vec!["a".into()],
            mode: KeyMode::Down,
            ..Default::default()
        }),
        wait(60_000.0),
    ]);
    let h = spawn(job(script), parts, Controls::new(1.0)).unwrap();
    let t0 = Instant::now();
    while !input.just_calls().contains(&Call::KeyDown("a".into())) {
        assert!(t0.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(h);
    assert!(
        t0.elapsed() < Duration::from_secs(5),
        "quitting waited out the run"
    );
    assert!(input.just_calls().contains(&Call::KeyUp("a".into())));
}

#[test]
fn a_detect_that_never_finds_fails_its_run() {
    // Start -> Detect text (1 s timeout) with nothing wired to its error port.
    let mut d = macronaut_core::script::DetectText {
        target: TextTarget {
            text: "Never".into(),
            timeout_s: 1.0,
            ..Default::default()
        },
        ..Default::default()
    };
    d.then.click = false;
    let script = chain(vec![Kind::DetectText(d)]);
    let msgs = collect(spawn(job(script), FakeParts::virtual_time(), Controls::new(1.0)).unwrap());
    assert_eq!(status_of(&msgs), Status::Error);
    assert!(msgs.iter().any(|m| matches!(
        m,
        RunMsg::Event {
            event: Event::Abort { .. },
            ..
        }
    )));
}
