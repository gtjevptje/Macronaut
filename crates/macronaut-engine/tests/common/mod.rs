// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(
    dead_code,
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic
)]

use macronaut_core::exec::Executor;
use macronaut_core::script::{Kind, Node};
use macronaut_core::vars::Vars;
use macronaut_engine::fakes::{Call, FakeClock, FakeInput, FakeScreen};
use macronaut_engine::{Engine, Settings};
use std::sync::{Arc, Mutex};

/// Every held set the engine announced, in order.
pub type HeldLog = Arc<Mutex<Vec<Vec<(String, String)>>>>;

pub struct Rig {
    pub e: Engine<FakeInput, FakeScreen, FakeClock>,
    pub inp: FakeInput,
    pub scr: FakeScreen,
    pub clk: FakeClock,
    pub warnings: Arc<Mutex<Vec<String>>>,
    pub held_log: HeldLog,
    pub vars: Vars,
}

pub fn rig_with(s: Settings) -> Rig {
    let clk = FakeClock::new();
    let inp = FakeInput::new(&clk);
    let scr = FakeScreen::new();
    let mut e = Engine::new(inp.clone(), scr.clone(), clk.clone(), s);
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let w = warnings.clone();
    e.on_warn(move |m| w.lock().unwrap().push(m.to_string()));
    let held_log = Arc::new(Mutex::new(Vec::new()));
    let h = held_log.clone();
    e.on_held_changed(move |held| h.lock().unwrap().push(held.to_vec()));
    Rig {
        e,
        inp,
        scr,
        clk,
        warnings,
        held_log,
        vars: Vars::new(),
    }
}

pub fn rig() -> Rig {
    rig_with(Settings::default())
}

/// Settings with the glide wobble switched off where a test needs the
/// pointer to sit still (smooth movement on, but the run starts on target).
pub fn no_smooth() -> Settings {
    Settings {
        smooth_mouse: false,
        ..Settings::default()
    }
}

impl Rig {
    pub fn run(&mut self, kind: Kind) -> Result<bool, String> {
        self.run_id("n2", kind)
    }
    pub fn run_id(&mut self, id: &str, kind: Kind) -> Result<bool, String> {
        let node = Node::new(id, kind, 0.0, 0.0);
        let mut vars = std::mem::take(&mut self.vars);
        let r = self.e.act(&node, &mut vars);
        self.vars = vars;
        r
    }
    pub fn stop_at(&self, t: f64) {
        self.clk.stop_at(t, self.e.stop_handle());
    }
    pub fn calls(&self) -> Vec<Call> {
        self.inp.just_calls()
    }
    pub fn timed(&self) -> Vec<(f64, Call)> {
        self.inp.calls()
    }
    /// Time of the first call matching `pred`.
    pub fn t_of(&self, pred: impl Fn(&Call) -> bool) -> f64 {
        self.timed()
            .into_iter()
            .find(|(_, c)| pred(c))
            .map(|(t, _)| t)
            .expect("no such call")
    }
    pub fn keys(&self) -> Vec<Call> {
        self.calls()
            .into_iter()
            .filter(|c| matches!(c, Call::KeyDown(_) | Call::KeyUp(_)))
            .collect()
    }
    pub fn warnings(&self) -> Vec<String> {
        self.warnings.lock().unwrap().clone()
    }
}

pub fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}
pub fn near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} not within {tol} of {b}");
}

pub fn kd(k: &str) -> Call {
    Call::KeyDown(k.to_string())
}
pub fn ku(k: &str) -> Call {
    Call::KeyUp(k.to_string())
}
