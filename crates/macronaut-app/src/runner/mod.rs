// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs a script on a thread of its own and reports what happens.
//!
//! [`spawn`] builds the interpreter over a live engine on a new thread and
//! hands back a [`RunHandle`]: the window drains its channel of
//! [`RunMsg`]s every frame, turns the speed box through it and stops the
//! run with it. Where the input, screen and clock come from is a [`Parts`]
//! factory, so tests run the whole thing on the engine's fakes and never
//! touch the real mouse, keyboard or screen.

pub mod config;
pub mod counting;
pub mod glue;
pub mod parts;
pub mod scripted;
pub mod timing;

use counting::Counted;
use macronaut_core::exec::Status;
use macronaut_core::interp::{Event, Interpreter};
use macronaut_core::script::Script;
use macronaut_engine::{Clock, Engine, Input, LiveSpeed, Screen};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::Instant;

pub use glue::{Live, pump};
pub use parts::Backend;

/// One thing a run reports. `at` is seconds since the run's thread began.
#[derive(Clone, Debug, PartialEq)]
pub enum RunMsg {
    /// Which input backends the run really uses, said once at the start.
    Backend {
        /// The keyboard backend's name.
        keyboard: String,
        /// The mouse backend's name.
        mouse: String,
    },
    /// An event of the interpreter.
    Event {
        /// Seconds since the run began.
        at: f64,
        /// The event.
        event: Event,
    },
    /// A line the engine or the backend choice wants in the log.
    Warning {
        /// Seconds since the run began.
        at: f64,
        /// What happened, in words.
        msg: String,
    },
    /// The keys the run holds changed: (key, id of the node that pressed it).
    Held {
        /// Seconds since the run began.
        at: f64,
        /// Every key still down, in press order.
        keys: Vec<(String, String)>,
    },
    /// The run is over; nothing follows.
    Finished {
        /// Seconds since the run began.
        at: f64,
        /// How it ended.
        status: Status,
    },
}

/// What one run needs: the script and the engine's settings.
#[derive(Clone, Debug)]
pub struct Job {
    /// The script to run (a copy: editing the canvas does not reach it).
    pub script: Script,
    /// The engine's settings, read once when the run starts.
    pub settings: macronaut_engine::Settings,
    /// Asked on the run's own thread before its first step, until it says
    /// yes (or [`READY_GIVE_UP`] passes): the showcase waits there for
    /// Macronaut's window to be out of the way.
    pub ready: Option<Ready>,
    /// Called on the run's own thread once it has ended (its last message
    /// sent): the showcase brings Macronaut's minimised window back there,
    /// since a minimised window runs nothing of its own.
    pub at_end: Option<Hook>,
}

/// Something a run does on its own thread when it ends.
#[derive(Clone)]
pub struct Hook(Arc<dyn Fn() + Send + Sync>);

impl Hook {
    /// Wraps `f`.
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Self {
        Hook(Arc::new(f))
    }
}

impl std::fmt::Debug for Hook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hook")
    }
}

/// How long a run waits for its [`Job::ready`] before it goes anyway.
pub const READY_GIVE_UP: std::time::Duration = std::time::Duration::from_secs(3);

/// A check a run waits on before its first step.
#[derive(Clone)]
pub struct Ready(Arc<dyn Fn() -> bool + Send + Sync>);

impl Ready {
    /// Wraps `check`.
    pub fn new(check: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Ready(Arc::new(check))
    }
}

impl std::fmt::Debug for Ready {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ready")
    }
}

/// Waits on the run's thread for `ready`, a stop or [`READY_GIVE_UP`].
fn wait_ready(ready: &Ready, stop: &AtomicBool) {
    let until = Instant::now() + READY_GIVE_UP;
    while !(ready.0)() && !stop.load(Ordering::SeqCst) && Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The input, screen and clock one run acts through, and what to call them
/// in the log.
pub struct Made<I: Input, S: Screen, C: Clock> {
    /// The input backend.
    pub input: I,
    /// The screen.
    pub screen: S,
    /// The clock.
    pub clock: C,
    /// The keyboard backend's name for the log.
    pub keyboard: String,
    /// The mouse backend's name for the log.
    pub mouse: String,
    /// Lines for the log, such as why the chosen backend was not used.
    pub notes: Vec<String>,
}

/// Makes the input, screen and clock of a run. Called on the run's own
/// thread, so the parts themselves never cross threads.
pub trait Parts: Send + 'static {
    /// The input backend.
    type I: Input;
    /// The screen.
    type S: Screen;
    /// The clock.
    type C: Clock;
    /// Build them.
    fn make(self) -> Made<Self::I, Self::S, Self::C>;
}

/// What the window and the run share: the stop flag, the speed and the
/// live counts. Every field is a shared handle; a clone controls the same run.
#[derive(Clone, Debug)]
pub struct Controls {
    /// Set to stop the run.
    pub stop: Arc<AtomicBool>,
    /// The speed box.
    pub speed: LiveSpeed,
    /// Mouse buttons pressed so far.
    pub clicks: Arc<AtomicU64>,
    /// Keys pressed and characters typed so far.
    pub keys: Arc<AtomicU64>,
}

impl Controls {
    /// Fresh controls at `speed`.
    pub fn new(speed: f64) -> Self {
        Controls {
            stop: Arc::new(AtomicBool::new(false)),
            speed: LiveSpeed::new(speed),
            clicks: Arc::new(AtomicU64::new(0)),
            keys: Arc::new(AtomicU64::new(0)),
        }
    }
}

/// A run going on its own thread.
#[derive(Debug)]
pub struct RunHandle {
    controls: Controls,
    rx: Receiver<RunMsg>,
    thread: Option<JoinHandle<()>>,
    finished: bool,
}

/// The longest a dropped handle waits for its thread to end.
const DROP_WAIT_S: f64 = 2.0;

impl RunHandle {
    /// Ask the run to stop. Every wait in the engine ends within 10 ms; the
    /// run then releases whatever it holds and reports `Stopped`.
    pub fn request_stop(&self) {
        self.controls.stop.store(true, Ordering::SeqCst);
    }

    /// Whether the run's thread is still going.
    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// The shared controls (speed, counts, stop flag).
    pub fn controls(&self) -> &Controls {
        &self.controls
    }

    /// Mouse buttons pressed so far.
    pub fn clicks(&self) -> u64 {
        self.controls.clicks.load(Ordering::Relaxed)
    }

    /// Keys and characters sent so far.
    pub fn keys(&self) -> u64 {
        self.controls.keys.load(Ordering::Relaxed)
    }

    /// Every message waiting, in order. A thread that ended without saying
    /// how (it died) is reported as an error, once.
    pub fn drain(&mut self) -> Vec<RunMsg> {
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(m) => {
                    if matches!(m, RunMsg::Finished { .. }) {
                        self.finished = true;
                    }
                    out.push(m);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if !self.finished {
                        self.finished = true;
                        out.push(RunMsg::Finished {
                            at: 0.0,
                            status: Status::Error,
                        });
                    }
                    break;
                }
            }
        }
        out
    }

    /// Whether the run has reported its end (or died) and been drained.
    pub fn done(&self) -> bool {
        self.finished
    }

    /// Wait for the thread to end, at most `secs`. True when it ended.
    pub fn join_within(&mut self, secs: f64) -> bool {
        let t0 = Instant::now();
        while self.is_running() {
            if t0.elapsed().as_secs_f64() >= secs {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if let Some(t) = self.thread.take() {
            // The thread catches its own panics, so a join error cannot
            // carry anything this side could act on.
            let _ = t.join();
        }
        true
    }
}

impl Drop for RunHandle {
    /// Quitting while a run goes stops it first, so the keys and buttons
    /// it holds are released before the process ends.
    fn drop(&mut self) {
        self.request_stop();
        if !self.join_within(DROP_WAIT_S) {
            tracing::warn!("the run did not stop in time; leaving its thread");
        }
    }
}

fn since(t0: Instant) -> f64 {
    t0.elapsed().as_secs_f64()
}

/// Start `job` on its own thread, acting through what `parts` makes.
pub fn spawn<P: Parts>(job: Job, parts: P, controls: Controls) -> std::io::Result<RunHandle> {
    let (tx, rx) = channel();
    let c = controls.clone();
    let thread = std::thread::Builder::new()
        .name("macronaut-run".into())
        .spawn(move || run_thread(job, parts, c, tx))?;
    Ok(RunHandle {
        controls,
        rx,
        thread: Some(thread),
        finished: false,
    })
}

fn run_thread<P: Parts>(job: Job, parts: P, controls: Controls, tx: Sender<RunMsg>) {
    if let Some(ready) = &job.ready {
        wait_ready(ready, &controls.stop);
    }
    let t0 = Instant::now();
    let at_end = job.at_end.clone();
    let tx_end = tx.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_body(job, parts, controls, tx, t0)
    }));
    let status = match result {
        Ok(s) => s,
        Err(_) => {
            // The engine was dropped while unwinding, which released every
            // key and button it held.
            let _ = tx_end.send(RunMsg::Warning {
                at: since(t0),
                msg: "the run stopped on an internal error".into(),
            });
            Status::Error
        }
    };
    let _ = tx_end.send(RunMsg::Finished {
        at: since(t0),
        status,
    });
    if let Some(h) = at_end {
        (h.0)();
    }
}

fn run_body<P: Parts>(
    job: Job,
    parts: P,
    controls: Controls,
    tx: Sender<RunMsg>,
    t0: Instant,
) -> Status {
    let made = parts.make();
    let _ = tx.send(RunMsg::Backend {
        keyboard: made.keyboard,
        mouse: made.mouse,
    });
    for msg in made.notes {
        let _ = tx.send(RunMsg::Warning { at: since(t0), msg });
    }
    let input = Counted::new(made.input, controls.clicks.clone(), controls.keys.clone());
    let mut engine = Engine::new(input, made.screen, made.clock, job.settings);
    engine.share_stop(controls.stop.clone());
    engine.share_speed(controls.speed.clone());
    let warn_tx = tx.clone();
    engine.on_warn(move |m| {
        let _ = warn_tx.send(RunMsg::Warning {
            at: since(t0),
            msg: m.to_string(),
        });
    });
    let held_tx = tx.clone();
    engine.on_held_changed(move |keys| {
        let _ = held_tx.send(RunMsg::Held {
            at: since(t0),
            keys: keys.to_vec(),
        });
    });
    let mut interp = Interpreter::new(&job.script, &mut engine).with_log(move |e| {
        let _ = tx.send(RunMsg::Event {
            at: since(t0),
            event: e.clone(),
        });
    });
    interp.run()
}

#[cfg(test)]
mod tests;
