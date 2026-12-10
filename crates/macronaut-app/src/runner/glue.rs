// SPDX-License-Identifier: GPL-3.0-or-later
//! Between the window and the run thread: every frame [`pump`] launches a
//! start that is due, turns the speed box through to the run, takes what
//! the run reported into the run log, the canvas and the drawer's count,
//! and, when the run is over, records its statistics.

use super::config::{NOTHING_TO_RUN, clicker_script, engine_settings, runnable};
use super::parts::{Backend, FakeParts};
use super::timing::NodeTimer;
use super::{Controls, Job, RunMsg, spawn};
use crate::app::{App, RunState, RunTarget};
use crate::ui::runlog::lines::{self, RunLog};
use macronaut_core::estimate;
use macronaut_core::exec::Status;
use macronaut_core::interp::Event;
use macronaut_shell::clock::{log_stamp, naive_at};
use macronaut_shell::platform::now_epoch;
use macronaut_shell::runstats::RunStats;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The run log and what the last run left behind.
#[derive(Debug, Default)]
pub struct Live {
    /// The run log's lines.
    pub log: RunLog,
    /// This machine's median time per node of the open script, in ms.
    pub medians: BTreeMap<String, i64>,
    /// The script `medians` belong to.
    medians_for: Option<String>,
    start_epoch: f64,
    timer: NodeTimer,
    on_canvas: bool,
    failure: Option<String>,
    /// Clicks and keys of the current run already fed to the live
    /// statistics.
    fed: (u64, u64),
    /// How the last run ended, until the tray has told it.
    pub ended: Option<Status>,
    /// The name of the End node the run last reached, which says how a
    /// script with several endings ended.
    pub end_name: Option<String>,
    /// The run's `ending` variable as last set (the showcase keeps how it
    /// ended there).
    pub ending: Option<String>,
}

/// `hh:mm:ss` local time at `epoch`.
pub fn stamp(epoch: f64) -> String {
    log_stamp(epoch).get(11..).unwrap_or_default().to_string()
}

/// The estimate settings that follow the app's.
pub fn estimate_settings(app: &App) -> estimate::Settings {
    estimate::Settings {
        key_hold_ms: app.settings.key_hold_ms.max(0) as f64,
        ..estimate::Settings::default()
    }
}

impl Live {
    /// Load this machine's timings for `name`, once per script. Nothing is
    /// read without a data folder.
    pub fn load_medians(&mut self, app_data: Option<&macronaut_shell::paths::DataDir>, name: &str) {
        if self.medians_for.as_deref() == Some(name) {
            return;
        }
        self.medians_for = Some(name.to_string());
        self.medians = app_data
            .map(|d| RunStats::new(d.runstats_dir()).medians(name))
            .unwrap_or_default();
    }

    fn stamp_at(&self, at: f64) -> String {
        stamp(self.start_epoch + at)
    }
}

/// Moves the run on by one frame. Called once per frame after the
/// countdown has ticked.
pub fn pump(app: &mut App, ctx: &egui::Context) {
    let now_ui = ctx.input(|i| i.time);
    app.run.start_delay_s = app.settings.start_delay_seconds.clamp(0, 3600) as u32;
    let finished_old = app.run.handle.as_ref().is_none_or(|h| h.done());
    if app.run.launch && finished_old {
        app.run.handle = None;
        launch(app, now_ui);
    }
    let mut end: Option<Status> = None;
    let (msgs, clicks, keys) = match app.run.handle.as_mut() {
        Some(h) => {
            h.controls().speed.set(app.speed);
            (h.drain(), h.clicks(), h.keys())
        }
        None => (Vec::new(), 0, 0),
    };
    for m in msgs {
        if let RunMsg::Finished { status, .. } = m {
            end = Some(status);
        } else {
            take(app, m, now_ui);
        }
    }
    let cover = if app.ui.runlog_open {
        app.design.s("runlog_panel_w")
    } else {
        0.0
    };
    app.canvas.run.set_cover(cover);
    let frame_stamp = stamp(now_epoch());
    app.live.log.end_frame(&frame_stamp);
    if let RunState::Running { started, .. } = app.run.state
        && app.run.handle.is_some()
    {
        app.run.state = RunState::Running { clicks, started };
    }
    feed_stats(app, clicks, keys);
    if let Some(status) = end {
        finish(app, status, clicks, keys, now_ui);
    }
    if app.run.handle.is_some() || app.run.launch {
        ctx.request_repaint_after(Duration::from_secs_f32(app.design.s("runner_frame_s")));
    }
}

fn launch(app: &mut App, now_ui: f64) {
    app.run.launch = false;
    let target = app.run.target;
    let launched = app.run.launch_script.take();
    let on_canvas = target == RunTarget::Script && launched.is_none();
    let script = match target {
        RunTarget::Script => launched.unwrap_or_else(|| app.script.clone()),
        RunTarget::Clicker => clicker_script(&app.clicker, &app.settings),
    };
    if !runnable(&script) {
        app.run.state = RunState::Idle;
        app.ui.toasts.push(NOTHING_TO_RUN, now_ui);
        return;
    }
    let controls = Controls::new(app.speed);
    let job = Job {
        settings: engine_settings(&app.settings, app.speed),
        script,
        ready: app.run.launch_ready.take(),
        at_end: app.run.launch_at_end.take(),
    };
    begin(app, on_canvas, &job.script, now_ui);
    let spawned = match (super::parts::given(), app.backend) {
        (Some(parts), _) => spawn(job, parts, controls.clone()),
        (None, Backend::Fakes) => spawn(job, FakeParts::real_time(), controls.clone()),
        #[cfg(windows)]
        (None, Backend::Windows) => spawn(
            job,
            super::parts::WinParts {
                input_backend: app.settings.input_backend.clone(),
                device_file: app.data.as_ref().map(|d| d.interception_file()),
            },
            controls.clone(),
        ),
        #[cfg(not(windows))]
        (None, Backend::Windows) => spawn(job, FakeParts::real_time(), controls.clone()),
    };
    match spawned {
        Ok(h) => {
            app.run.handle = Some(h);
            app.run.state = RunState::Running {
                clicks: 0,
                started: Instant::now(),
            };
        }
        Err(e) => {
            tracing::error!(error = %e, "the run thread could not start");
            app.run.state = RunState::Idle;
            app.canvas.run.end(Status::Error);
            app.ui
                .toasts
                .push(&format!("The run could not start: {e}"), now_ui);
        }
    }
}

/// A run starts: a fresh log, and for a script the run log opens and the
/// canvas starts showing it.
fn begin(app: &mut App, on_canvas: bool, script: &macronaut_core::script::Script, now_ui: f64) {
    let live = &mut app.live;
    live.log.clear();
    live.start_epoch = now_epoch();
    live.timer = NodeTimer::default();
    live.failure = None;
    live.end_name = None;
    live.ending = None;
    live.fed = (0, 0);
    live.on_canvas = on_canvas;
    app.stats
        .start(naive_at(now_epoch()), crate::store::mono_now());
    if live.on_canvas {
        app.ui.runlog_open = true;
        let name = app.name.clone();
        app.live.load_medians(app.data.as_ref(), &name);
        let est = estimate_settings(app);
        app.canvas
            .run
            .begin(script, &est, &app.live.medians, now_ui);
    }
}

/// Show a run told as a list of reports, without a thread: the screenshot
/// states use it to put the window in the middle of a run.
pub fn replay(app: &mut App, msgs: Vec<RunMsg>, now_ui: f64) {
    app.run.target = RunTarget::Script;
    let script = app.script.clone();
    begin(app, true, &script, now_ui);
    app.run.state = RunState::Running {
        clicks: 0,
        started: Instant::now(),
    };
    for m in msgs {
        match m {
            RunMsg::Finished { status, .. } => finish(app, status, 0, 0, now_ui),
            m => take(app, m, now_ui),
        }
    }
    app.live.log.end_frame(&stamp(now_epoch()));
}

/// One report of the run into the log and the canvas.
fn take(app: &mut App, msg: RunMsg, now_ui: f64) {
    let live = &mut app.live;
    match msg {
        RunMsg::Backend { keyboard, mouse } => {
            let s = live.stamp_at(0.0);
            live.log
                .push(&s, lines::backend_line(&keyboard, &mouse), true);
        }
        RunMsg::Event { at, event } => {
            live.timer.take(at, &event);
            match &event {
                Event::NodeEnter { desc, name, .. } if desc == "End" => {
                    live.end_name = Some(name.clone());
                }
                Event::NodeEnter { name, .. } => {
                    crate::startup::welcome::on_step(&mut app.startup, name);
                }
                Event::SetVar { name, value } if name == "ending" => {
                    live.ending = Some(value.to_string());
                }
                Event::Abort { reason, .. } => live.failure = Some(reason.clone()),
                Event::Error { msg, .. } if live.failure.is_none() => {
                    live.failure = Some(msg.clone());
                }
                _ => {}
            }
            if let Some(l) = lines::body_of(&event) {
                let s = live.stamp_at(at);
                live.log.push(&s, l, lines::always_kept(&event));
            }
            if live.on_canvas {
                app.canvas.run.apply(&event, &app.script, now_ui);
            }
        }
        RunMsg::Warning { at, msg } => {
            let s = live.stamp_at(at);
            live.log.push(&s, lines::warning_line(&msg), true);
        }
        RunMsg::Held { keys, .. } => {
            if live.on_canvas {
                app.canvas.run.set_held(&keys, now_ui);
            }
        }
        RunMsg::Finished { .. } => {}
    }
}

/// The run is over: back to idle, say why if it failed, keep the numbers.
fn finish(app: &mut App, status: Status, clicks: u64, keys: u64, now_ui: f64) {
    if app.live.on_canvas {
        app.canvas.run.end(status);
    }
    if matches!(app.run.state, RunState::Running { .. }) {
        app.run.state = RunState::Idle;
    }
    app.run.handle = None;
    app.live.ended = Some(status);
    if status == Status::Error {
        let why = app
            .live
            .failure
            .clone()
            .unwrap_or_else(|| "the run stopped on an error".into());
        app.ui
            .toasts
            .push(&format!("The run stopped: {why}"), now_ui);
    }
    save_log(app, status);
    if app.startup.showcase {
        let end = app.live.end_name.as_deref();
        let mut out = crate::startup::welcome::outcome(
            status,
            end,
            app.live.failure.as_deref(),
            &app.live.log.text(),
        );
        out.event = crate::startup::welcome::ending_event(status, end, app.live.ending.as_deref());
        app.startup.showcase_result = Some(out);
    }
    record(app, clicks, keys);
}

/// The finished run's log into `last-run.log`, headed by the script and
/// how it ended. A failure to write is logged, never shown: the run itself
/// went fine.
fn save_log(app: &App, status: Status) {
    let Some(data) = app.data.as_ref() else {
        return;
    };
    let text = format!(
        "{} - {}
{}",
        if app.name.is_empty() {
            "(untitled)"
        } else {
            &app.name
        },
        status.as_str(),
        app.live.log.text()
    );
    if let Err(e) = std::fs::write(data.last_run_log(), text) {
        tracing::warn!(error = %e, "the run log could not be saved");
    }
}

/// The clicks and keys the run sent since the last frame, into the live
/// counters of the Stats tab.
fn feed_stats(app: &mut App, clicks: u64, keys: u64) {
    if app.stats.current().is_none() {
        return;
    }
    let mono = crate::store::mono_now();
    let (fed_clicks, fed_keys) = app.live.fed;
    for _ in fed_clicks..clicks {
        app.stats.click(mono);
    }
    for _ in fed_keys..keys {
        app.stats.keystroke(mono);
    }
    app.live.fed = (app.live.fed.0.max(clicks), app.live.fed.1.max(keys));
}

/// The session joins the Stats tab's history (saved with the data
/// folder, kept in memory without one) and, for a script, its per-node
/// timings.
fn record(app: &mut App, clicks: u64, keys: u64) {
    feed_stats(app, clicks, keys);
    app.stats.end(naive_at(now_epoch()));
    let Some(data) = app.data.as_ref() else {
        return;
    };
    if app.live.on_canvas {
        let means = app.live.timer.means();
        app.live.medians = RunStats::new(data.runstats_dir()).record(&app.name, &means);
        app.live.medians_for = Some(app.name.clone());
    }
}

#[cfg(test)]
mod tests;
