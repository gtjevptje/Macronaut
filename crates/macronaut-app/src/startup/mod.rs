// SPDX-License-Identifier: GPL-3.0-or-later
//! The exe as a citizen of Windows: what happens before the window (the
//! command line, apply mode, the self-test, one copy at a time, the data
//! folder, crash capture), the moments after it opens (the star question
//! at 1.5 s, the update check at 4 s, the usage counter at 6 s, the crash
//! consent at 8 s), and the one clean way out.
//!
//! [`Startup`] lives on the `App`. Built by `App::new` it is inert: no
//! timer fires and nothing reaches the network, which is what tests and
//! screenshot runs get. `main` makes it live with [`Startup::live`].
//!
//! Another lane can hook into the way out by pushing a closure onto
//! [`Startup::on_quit`] (the tray removes its icon there), and asks for a
//! quit with [`shutdown::request_quit`].

pub mod boot;
pub mod dialogs;
pub mod instance;
pub mod launch;
pub mod selftest;
pub mod shots;
pub mod shutdown;
pub mod updates;
pub mod use_question;
pub mod worker;

use crate::app::App;
use crate::ui::kit::Skin;
use crate::ui::overlay::Overlay;
use macronaut_shell::crash::session::{CrashReporter, REPORTER};
use macronaut_shell::crash::{consent, harvest};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use updates::UpdateFlow;
use worker::{Job, Msg, Spawner};

/// What a live start knows about the running copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// This exe.
    pub exe: Option<PathBuf>,
    /// This process.
    pub pid: u32,
    /// A development (debug) build: nothing is downloaded, replaced or
    /// counted.
    pub development: bool,
    /// The Microsoft Store installs this copy's updates.
    pub store_managed: bool,
    /// The installer put this copy where it runs.
    pub installed_copy: bool,
}

/// A question or notice of the start-up moments, shown one at a time.
#[derive(Clone, Debug, PartialEq)]
pub enum Moment {
    /// The update dialog (it reads [`Startup::flow`]).
    Update,
    /// The hand-over to the new version failed; the text says why.
    UpdateFailed(String),
    /// Ask once whether crash reports may be sent.
    CrashConsent {
        /// Reports waiting.
        waiting: usize,
    },
    /// Exactly what would be sent.
    CrashViewer {
        /// The reports and their events, as shown.
        text: String,
        /// Reports waiting.
        waiting: usize,
    },
    /// The one-time star question.
    Star,
    /// "What do you use Macronaut for?", once, from the third launch.
    UseQuestion,
}

/// When each start-up moment comes due, in seconds after the window opens.
pub const STAR_AT: f64 = 1.5;
/// The automatic update check.
pub const UPDATE_AT: f64 = 4.0;
/// The usage counter.
pub const USAGE_AT: f64 = 6.0;
/// The crash consent (or the upload).
pub const CRASH_AT: f64 = 8.0;

/// Which timed moments have had their turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timers {
    /// The star question was considered.
    pub star: bool,
    /// The automatic update check was considered.
    pub update: bool,
    /// The usage counter was considered.
    pub usage: bool,
    /// The crash consent was considered.
    pub crash: bool,
}

impl Timers {
    /// The moments due at `elapsed` seconds that have not had their turn,
    /// in order, each marked as taken; and how long until the next one
    /// (`None` when all are taken).
    pub fn take_due(&mut self, elapsed: f64) -> (Vec<f64>, Option<f64>) {
        let mut due = Vec::new();
        let mut next = None;
        for (at, flag) in [
            (STAR_AT, &mut self.star),
            (UPDATE_AT, &mut self.update),
            (USAGE_AT, &mut self.usage),
            (CRASH_AT, &mut self.crash),
        ] {
            if *flag {
                continue;
            }
            if elapsed >= at {
                *flag = true;
                due.push(at);
            } else if next.is_none() {
                next = Some(at - elapsed);
            }
        }
        (due, next)
    }
}

/// Something to let go of on the way out; it gets the app, where what it
/// releases lives.
pub type QuitHook = Box<dyn FnOnce(&mut App)>;

/// The start-up and shut-down state of the app.
pub struct Startup {
    /// `None` while inert (tests, screenshots).
    pub facts: Option<Facts>,
    /// The crash reporter this session armed (the process-wide one).
    pub reporter: &'static CrashReporter,
    /// The update in this session.
    pub flow: UpdateFlow,
    /// Questions waiting; the first is on screen.
    pub moments: Vec<Moment>,
    /// The timed moments taken.
    pub timers: Timers,
    /// Window time of the first frame.
    origin: Option<f64>,
    rx: Option<Receiver<Msg>>,
    spawner: Option<Spawner>,
    /// Set by another launch of the exe: show the window.
    pub show_requested: Arc<AtomicBool>,
    /// Why the app is quitting, once it is.
    pub quitting: Option<shutdown::Reason>,
    /// Run on the way out, after the run stopped and before crash capture
    /// is disarmed (the hotkey hook, the recorder and the tray let go
    /// here). Each hook gets the app, since what it releases lives there.
    pub on_quit: Vec<QuitHook>,
    /// The way out has run (it runs once).
    pub finished: bool,
    /// The once-per-copy counter assets on their way (not fetched twice).
    pub once_inflight: Vec<&'static str>,
    /// The activity counts on their way (not sent twice in a session).
    pub events_inflight: Vec<String>,
}

impl Default for Startup {
    fn default() -> Self {
        Startup {
            facts: None,
            reporter: &REPORTER,
            flow: UpdateFlow::default(),
            moments: Vec::new(),
            timers: Timers::default(),
            origin: None,
            rx: None,
            spawner: None,
            show_requested: Arc::new(AtomicBool::new(false)),
            quitting: None,
            on_quit: Vec::new(),
            finished: false,
            once_inflight: Vec::new(),
            events_inflight: Vec::new(),
        }
    }
}

impl std::fmt::Debug for Startup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Startup")
            .field("facts", &self.facts)
            .field("flow", &self.flow)
            .field("moments", &self.moments)
            .field("quitting", &self.quitting)
            .finish_non_exhaustive()
    }
}

impl Startup {
    /// A live start: the timers run and jobs go to the network through
    /// `http`, waking `ctx` when they report.
    pub fn live(
        facts: Facts,
        http: Arc<dyn macronaut_shell::updater::http::Http>,
        ctx: &egui::Context,
    ) -> Startup {
        let (tx, rx) = std::sync::mpsc::channel();
        Startup {
            facts: Some(facts),
            rx: Some(rx),
            spawner: Some(Spawner::new(tx, http, Some(ctx.clone()))),
            ..Startup::default()
        }
    }

    /// Stops a download in progress (on quit).
    pub fn cancel_jobs(&self) {
        if let Some(s) = &self.spawner {
            s.cancel.store(true, Ordering::SeqCst);
        }
    }

    fn spawn(&self, job: Job) {
        if let Some(s) = &self.spawner {
            s.spawn(job);
        }
    }
}

/// Another launch asked this copy to show itself: bring the window back
/// from the tray or the taskbar and to the front. Called from
/// `App::logic` as well as from the frame, because a hidden window draws
/// no frames and would otherwise never hear the request.
pub fn take_show(app: &mut App, ctx: &egui::Context) {
    if app.startup.show_requested.swap(false, Ordering::SeqCst) {
        for c in [
            egui::ViewportCommand::Visible(true),
            egui::ViewportCommand::Minimized(false),
            egui::ViewportCommand::Focus,
        ] {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, c);
        }
    }
}

/// Writes the settings now, when there is a data folder.
fn save_settings(app: &mut App) {
    if let Some(d) = app.data.clone() {
        crate::store::flush_settings(app, &d);
    }
}

/// Once per frame, after the window and its overlays are drawn: the
/// start-up moments, the answers of background jobs, the Updates card's
/// requests, and the question on screen.
pub fn frame(app: &mut App, ctx: &egui::Context, sk: Skin, bounds: egui::Rect) {
    take_show(app, ctx);
    drain(app);
    if let Some(f) = &app.startup.facts {
        app.updates.channel = updates::channel(f);
    }
    if app.updates.check_requested {
        app.updates.check_requested = false;
        manual_check(app);
    }
    if app.updates.install_requested {
        app.updates.install_requested = false;
        install(app, ctx);
    }
    if app.startup.facts.is_some() {
        let now = ctx.input(|i| i.time);
        let origin = *app.startup.origin.get_or_insert(now);
        let (due, next) = app.startup.timers.take_due(now - origin);
        for at in due {
            on_timer(app, ctx, at);
        }
        if let Some(wait) = next {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.05)));
        }
    }
    dialogs::show(app, ctx, sk, bounds);
}

fn on_timer(app: &mut App, ctx: &egui::Context, at: f64) {
    if at == STAR_AT {
        // One question per launch: the use question first, then the star.
        if !use_question::offer(app, ctx) {
            ask_star(app, ctx);
        }
    } else if at == UPDATE_AT {
        auto_check(app);
    } else if at == USAGE_AT {
        count_usage(app);
    } else if at == CRASH_AT {
        crash_moment(app);
    }
}

/// The star question at 1.5 s: asked only when due, with the window up and
/// nothing else on screen; `star_asked` is saved before it shows. A
/// window that is hidden or busy does not spend the one ask.
pub fn ask_star(app: &mut App, ctx: &egui::Context) {
    let runs = app.stats.sessions.len();
    if !app.distributor.stars_on_github() || !macronaut_shell::star::due(&app.settings, runs) {
        return;
    }
    // Frames are drawn, so the window is up; minimised is the one way it
    // can be up and still out of sight.
    let minimised = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
    let busy = app.ui.overlay != Overlay::None || !app.startup.moments.is_empty();
    if minimised || busy {
        return;
    }
    app.settings.star_asked = true;
    save_settings(app);
    app.startup.moments.push(Moment::Star);
}

fn updates_dir(app: &App) -> Option<PathBuf> {
    app.data.as_ref().map(|d| d.updates_dir())
}

fn auto_check(app: &mut App) {
    let (Some(facts), Some(dir)) = (app.startup.facts.clone(), updates_dir(app)) else {
        return;
    };
    let now = macronaut_shell::platform::now_epoch();
    let job = updates::start_auto(&mut app.startup.flow, &mut app.settings, &facts, &dir, now);
    if let Some(job) = job {
        save_settings(app);
        app.startup.spawn(job);
    }
}

fn manual_check(app: &mut App) {
    let (Some(facts), Some(dir)) = (app.startup.facts.clone(), updates_dir(app)) else {
        return;
    };
    match updates::start_manual(&mut app.startup.flow, &app.settings, &facts, &dir) {
        Some(job) => app.startup.spawn(job),
        // A Store copy cannot check, and a running check already answers.
        None if facts.store_managed => {
            app.updates.status = crate::ui::settings::updates::UpdateStatus::Idle;
        }
        None => {}
    }
}

fn count_usage(app: &mut App) {
    use macronaut_shell::usage;
    let Some(facts) = app.startup.facts.clone() else {
        return;
    };
    let now = macronaut_shell::platform::now_epoch();
    if usage::note_first_day(
        &mut app.settings,
        now,
        facts.development,
        facts.store_managed,
    ) {
        save_settings(app);
    }
    let assets = usage::due(&app.settings, now, facts.development, facts.store_managed);
    if !assets.is_empty() {
        app.startup.spawn(Job::Usage { assets });
    }
    // Activity counts a past session could not send.
    let waiting = usage::pending(&app.settings, facts.development, facts.store_managed);
    send_events(app, waiting);
}

/// Something worth a count happened (a run started, the feedback box
/// opened, a send went): each of its events still to count waits in the
/// settings (saved at once) and goes out now, from a background job.
pub fn count_activity(app: &mut App, activity: macronaut_shell::usage::Activity) {
    let Some(facts) = app.startup.facts.clone() else {
        return;
    };
    let now = macronaut_shell::platform::now_epoch();
    let added = macronaut_shell::usage::happened(
        &mut app.settings,
        activity,
        now,
        facts.development,
        facts.store_managed,
    );
    if added.is_empty() {
        return;
    }
    save_settings(app);
    send_events(app, added);
}

/// Sends the activity `tokens` not already on their way.
fn send_events(app: &mut App, tokens: Vec<String>) {
    let tokens: Vec<String> = tokens
        .into_iter()
        .filter(|t| !app.startup.events_inflight.contains(t))
        .collect();
    if tokens.is_empty() {
        return;
    }
    app.startup.events_inflight.extend(tokens.iter().cloned());
    app.startup.spawn(Job::Events { tokens });
}

/// Fetch the once-per-copy counter asset `name` (the use answer) when it
/// is due: counting on, never fetched,
/// not on its way. Returns whether it went out.
pub fn count_once(app: &mut App, name: &'static str) -> bool {
    let Some(facts) = &app.startup.facts else {
        return false;
    };
    let due = macronaut_shell::usage::once_due(
        &app.settings,
        name,
        facts.development,
        facts.store_managed,
    );
    if !due || app.startup.once_inflight.contains(&name) {
        return false;
    }
    app.startup.once_inflight.push(name);
    app.startup.spawn(Job::Usage { assets: vec![name] });
    true
}

/// The crash moment at 8 s: ask once when reports wait and the answer is
/// still "ask"; upload in the background when it is "on".
fn crash_moment(app: &mut App) {
    let Some(data) = app.data.clone() else {
        return;
    };
    let waiting = harvest::pending(&data.crashes_dir()).len();
    if consent::should_ask(&app.settings.crash_reports, waiting) {
        if !app
            .startup
            .moments
            .contains(&Moment::CrashConsent { waiting })
        {
            app.startup.moments.push(Moment::CrashConsent { waiting });
        }
    } else if consent::should_send(&app.settings.crash_reports) && waiting > 0 {
        upload_crashes(app);
    }
}

/// Starts the upload of waiting reports.
pub fn upload_crashes(app: &mut App) {
    if let Some(d) = &app.data {
        let job = Job::CrashUpload {
            dir: d.crashes_dir(),
            now: macronaut_shell::platform::now_epoch(),
        };
        app.startup.spawn(job);
    }
}

/// Sends a background job, when this start is live.
pub fn spawn_job(app: &App, job: Job) {
    app.startup.spawn(job);
}

fn drain(app: &mut App) {
    let msgs: Vec<Msg> = match &app.startup.rx {
        Some(rx) => rx.try_iter().collect(),
        None => return,
    };
    for m in msgs {
        handle(app, m);
    }
}

/// Applies one message of a background job.
pub fn handle(app: &mut App, msg: Msg) {
    match msg {
        Msg::Counted(assets) => {
            let now = macronaut_shell::platform::now_epoch();
            let mut once = false;
            for a in assets {
                macronaut_shell::usage::mark_asset(&mut app.settings, a, now);
                if macronaut_shell::usage::ONCE_ASSETS.contains(&a) {
                    app.startup.once_inflight.retain(|n| *n != a);
                    once = true;
                }
            }
            if once {
                save_settings(app);
            }
        }
        Msg::EventsCounted(tokens) => {
            for t in &tokens {
                macronaut_shell::usage::mark_token(&mut app.settings, t);
            }
            app.startup.events_inflight.retain(|t| !tokens.contains(t));
            if !tokens.is_empty() {
                save_settings(app);
            }
        }
        Msg::FeedbackSent(result) => crate::ui::feedback::on_sent(app, result),
        Msg::CrashesSent { sent, remaining } => {
            app.startup.reporter.breadcrumb(
                "crash_reports_sent",
                &[
                    ("sent", serde_json::json!(sent)),
                    ("remaining", serde_json::json!(remaining)),
                ],
            );
            app.ui.settings_page.crash_pending = remaining;
        }
        m => {
            let effect = updates::on_msg(
                &mut app.startup.flow,
                &mut app.updates,
                &mut app.settings,
                m,
            );
            match effect {
                updates::Effect::OpenDialog => {
                    if !app.startup.moments.contains(&Moment::Update) {
                        app.startup.moments.push(Moment::Update);
                    }
                }
                updates::Effect::SaveSettings => save_settings(app),
                updates::Effect::None => {}
            }
        }
    }
}

/// "Install and restart" (the card or the dialog): hand over to the
/// downloaded version and quit, or say why not.
pub fn install(app: &mut App, ctx: &egui::Context) {
    let Some(facts) = app.startup.facts.clone() else {
        return;
    };
    let log_path = app
        .data
        .as_ref()
        .map(|d| d.update_log())
        .unwrap_or_else(|| PathBuf::from("update.log"));
    let log = macronaut_shell::updater::log::UpdateLog::new(log_path);
    let env = updates::InstallEnv {
        launcher: &macronaut_shell::platform::CommandLauncher,
        signature: &macronaut_win::process::WinPlatform,
        log: &log,
        clock: &macronaut_shell::platform::SystemClock,
    };
    match updates::install(&app.startup.flow, &facts, &env) {
        Ok(()) => shutdown::request_quit(app, ctx, shutdown::Reason::Update),
        Err(e) => {
            app.startup.moments.retain(|m| *m != Moment::Update);
            app.startup.moments.push(Moment::UpdateFailed(
                macronaut_shell::updater::failure_text(&e),
            ));
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
