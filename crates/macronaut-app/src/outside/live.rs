// SPDX-License-Identifier: GPL-3.0-or-later
//! The live half of the outside world, made only on a real launch: the
//! global hotkey hook and what its keys do, the tray icon and its
//! balloons, the window guard, the recorder's hooks and the machine facts
//! of the Settings drawer. Everything here runs from `App::logic`, which
//! eframe also calls while the window is hidden or minimised.

use super::hotkeys::Listener;
use super::recording::Session;
use super::routing::{self, Action, Bindings, Fired, Now, say};
use super::tray::{self, Tray, TrayAction};
use crate::app::{App, RunState};
use crate::ui::settings::SystemFacts;
use egui::{Context, ViewportCommand, ViewportId};
use macronaut_core::exec::Status;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// The hooks, tray and threads of a real launch.
pub struct Live {
    ctx: Context,
    listener: Option<Listener>,
    listener_failed: bool,
    armed: Option<Bindings>,
    tray: Option<Tray>,
    tray_failed: bool,
    /// The launcher key whose script runs.
    active_launcher: Option<String>,
    guard_next: Instant,
    session: Option<Session>,
    session_failed: bool,
    facts_rx: Option<Receiver<SystemFacts>>,
    facts: Option<SystemFacts>,
    /// The way out knows to release what this installs.
    release_hooked: bool,
}

impl Live {
    /// Ready to start; nothing is installed until the data folder is known.
    pub fn new(ctx: Context) -> Live {
        Live {
            ctx,
            listener: None,
            listener_failed: false,
            armed: None,
            tray: None,
            tray_failed: false,
            active_launcher: None,
            guard_next: Instant::now(),
            session: None,
            session_failed: false,
            facts_rx: None,
            facts: None,
            release_hooked: false,
        }
    }

    fn waker(&self) -> impl Fn() + Send + Sync + Clone + 'static {
        let ctx = self.ctx.clone();
        move || ctx.request_repaint()
    }

    /// Lets go of the system in a safe order: the recorder's hooks first
    /// (a recording cut short is dropped, not laid on the canvas), then
    /// the hotkey hook, then the tray icon, so no hook outlives the window
    /// and no dead icon stays in the notification area.
    pub fn release(mut self) {
        if let Some(s) = self.session.take() {
            s.stop();
            drop(s);
        }
        drop(self.listener.take());
        drop(self.tray.take());
    }
}

/// Says `text` in a tray balloon, or in the window's toast when there is
/// no tray to say it.
pub fn notify(app: &mut App, ctx: &Context, text: &str) {
    let told = app
        .outside
        .live
        .as_ref()
        .and_then(|l| l.tray.as_ref())
        .is_some_and(|t| t.notify(text));
    if !told {
        let now = ctx.input(|i| i.time);
        app.ui.toasts.push(text, now);
    }
}

/// One step of the live parts; `overlay_up` says a screen overlay shows.
pub fn logic(app: &mut App, ctx: &Context, overlay_up: bool) {
    if app.data.is_none() {
        return;
    }
    install(app);
    facts(app);
    arm(app, overlay_up);
    hotkeys(app, ctx, overlay_up);
    tray_step(app, ctx);
    guard(app, ctx);
    record(app, ctx);
    if let Some(status) = app.live.ended.take()
        && status == Status::Done
    {
        notify(app, ctx, say::FINISHED);
    }
    if !app.run.busy()
        && !app.run.launch
        && let Some(l) = app.outside.live.as_mut()
    {
        l.active_launcher = None;
    }
}

/// The hotkey hook, the tray and the facts thread, the first time. The
/// way out learns to take them down again on the first call.
fn install(app: &mut App) {
    let menu = tray::menu_state(app.run.busy(), &app.hotkey_label());
    let d = app.design.clone();
    let Some(l) = app.outside.live.as_mut() else {
        return;
    };
    if !l.release_hooked {
        l.release_hooked = true;
        app.startup.on_quit.push(Box::new(super::release));
    }
    if l.listener.is_none() && !l.listener_failed {
        match Listener::start(l.waker()) {
            Ok(listener) => l.listener = Some(listener),
            Err(e) => {
                tracing::error!("the global hotkeys could not start: {e}");
                l.listener_failed = true;
            }
        }
    }
    if l.tray.is_none() && !l.tray_failed {
        let rgb = |k: &str| {
            let c = d.fixed(k);
            [c.r(), c.g(), c.b()]
        };
        let ink = rgb("screen_tray_ink");
        let idle = tray::icon_rgba(rgb("screen_tray_idle"), ink, tray::ICON_PX);
        let run = tray::icon_rgba(rgb("screen_tray_running"), ink, tray::ICON_PX);
        match Tray::new(idle, run, &menu, l.waker()) {
            Ok(t) => l.tray = Some(t),
            Err(e) => {
                tracing::error!("the tray icon could not be added: {e}");
                l.tray_failed = true;
            }
        }
    }
    if l.facts_rx.is_none() && l.facts.is_none() {
        let (tx, rx) = std::sync::mpsc::channel();
        let wake = l.waker();
        let spawned = std::thread::Builder::new()
            .name("macronaut-facts".into())
            .spawn(move || {
                let _ = tx.send(SystemFacts {
                    interception_installed: macronaut_win::desktop::interception_installed(),
                    layout_family: macronaut_win::desktop::layout_family().map(str::to_string),
                });
                wake();
            });
        match spawned {
            Ok(_) => l.facts_rx = Some(rx),
            Err(e) => {
                tracing::warn!("the machine facts could not be read: {e}");
                l.facts = Some(SystemFacts::default());
            }
        }
    }
}

/// Keeps the Settings drawer's facts about this machine filled in.
fn facts(app: &mut App) {
    let Some(l) = app.outside.live.as_mut() else {
        return;
    };
    if let Some(f) = l.facts_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
        l.facts = Some(f);
        l.facts_rx = None;
    }
    if let Some(f) = &l.facts
        && app.ui.settings_page.facts != *f
    {
        app.ui.settings_page.facts = f.clone();
    }
}

/// Arms the keys for the state the app is in.
fn arm(app: &mut App, overlay_up: bool) {
    let recording = app.run.state == RunState::Recording;
    let b = routing::bindings(&app.settings, recording, overlay_up);
    app.ui.hotkeys_changed = false;
    let Some(l) = app.outside.live.as_mut() else {
        return;
    };
    if l.armed.as_ref() != Some(&b)
        && let Some(listener) = &l.listener
    {
        listener.shared.set(b.clone());
        l.armed = Some(b);
    }
}

/// Acts on the keys the hook heard.
fn hotkeys(app: &mut App, ctx: &Context, overlay_up: bool) {
    let fired: Vec<Fired> = match app.outside.live.as_ref().and_then(|l| l.listener.as_ref()) {
        Some(listener) => listener.rx.try_iter().collect(),
        None => return,
    };
    for f in fired {
        let now = Now {
            busy: app.run.busy(),
            recording: app.run.state == RunState::Recording,
            active_launcher: app
                .outside
                .live
                .as_ref()
                .and_then(|l| l.active_launcher.clone()),
            window_handles_start: ctx.input(|i| i.viewport().focused.unwrap_or(false))
                && crate::ui::hotkey_key(&app.hotkey).is_some()
                && !ctx.egui_wants_keyboard_input(),
            overlay_up,
        };
        let bound = app.settings.script_hotkeys.0.clone();
        let script_for = |key: &str| {
            bound
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, name)| name.clone())
        };
        match routing::route(&f, &now, script_for) {
            Action::Nothing => {}
            Action::Toggle => app.run.toggle(app.ui.drawer_open),
            Action::Stop => app.run.stop(),
            Action::Abort => {
                app.run.stop();
                notify(app, ctx, say::ABORTED);
            }
            Action::CancelOverlay => super::screen::cancel(app, ctx),
            Action::Launch { key, name } => launch(app, ctx, &key, &name),
        }
    }
}

/// A launcher key: stop what runs, load its script, run it.
fn launch(app: &mut App, ctx: &Context, key: &str, name: &str) {
    if app.run.busy() {
        app.run.stop();
    }
    let Some(dir) = app.data.as_ref().map(|d| d.scripts_dir()) else {
        return;
    };
    let path = dir.join(format!("{name}.json"));
    if !path.is_file() {
        notify(app, ctx, &say::not_found(key, name));
        return;
    }
    let script = match crate::store::read_script(&path) {
        Ok(s) => s,
        Err(e) => {
            notify(app, ctx, &say::failed(key, &e));
            return;
        }
    };
    if !crate::runner::config::runnable(&script) {
        notify(app, ctx, &say::empty(name));
        return;
    }
    notify(app, ctx, &say::running(name));
    if let Some(l) = app.outside.live.as_mut() {
        l.active_launcher = Some(key.to_string());
    }
    app.run.start_script();
    app.run.launch_script = Some(script);
}

/// Keeps the tray in step and acts on what was chosen in it.
fn tray_step(app: &mut App, ctx: &Context) {
    let st = tray::menu_state(app.run.busy(), &app.hotkey_label());
    let chosen = match app.outside.live.as_mut().and_then(|l| l.tray.as_mut()) {
        Some(t) => {
            t.update(&st);
            t.take()
        }
        None => return,
    };
    for a in chosen {
        match a {
            TrayAction::Start if !app.run.busy() && app.run.state != RunState::Recording => {
                app.run.toggle(app.ui.drawer_open);
            }
            TrayAction::Stop if app.run.busy() => app.run.stop(),
            TrayAction::Start | TrayAction::Stop => {}
            TrayAction::Show => {
                for c in [
                    ViewportCommand::Visible(true),
                    ViewportCommand::Minimized(false),
                    ViewportCommand::Focus,
                ] {
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, c);
                }
            }
            TrayAction::Quit => {
                crate::startup::shutdown::request_quit(
                    app,
                    ctx,
                    crate::startup::shutdown::Reason::TrayQuit,
                );
            }
        }
    }
}

/// The window guard: four times a second while a run goes.
fn guard(app: &mut App, ctx: &Context) {
    let every = Duration::from_secs_f32(app.design.s("screen_guard_s"));
    let running = matches!(app.run.state, RunState::Running { .. });
    if !running || !app.settings.guard_enabled {
        return;
    }
    ctx.request_repaint_after(every);
    let Some(l) = app.outside.live.as_mut() else {
        return;
    };
    let now = Instant::now();
    if now < l.guard_next {
        return;
    }
    l.guard_next = now + every;
    let fg = macronaut_win::capture::foreground_window_title().unwrap_or_default();
    if routing::guard_violated(&app.settings, &fg) {
        app.run.stop();
        notify(app, ctx, say::ABORTED);
    }
}

/// Starts and ends the recorder's hooks with the Record button, and lays
/// what was recorded on the canvas.
fn record(app: &mut App, ctx: &Context) {
    let recording = app.run.state == RunState::Recording;
    let Some(l) = app.outside.live.as_mut() else {
        return;
    };
    if recording && l.session.is_none() && !l.session_failed {
        match Session::start(l.waker()) {
            Ok(s) => l.session = Some(s),
            Err(e) => {
                tracing::error!("the recorder could not start: {e}");
                l.session_failed = true;
                app.run.stop();
                let now = ctx.input(|i| i.time);
                app.ui
                    .toasts
                    .push(&format!("Recording could not start: {e}"), now);
                return;
            }
        }
    }
    if !recording {
        l.session_failed = false;
    }
    let Some(session) = &l.session else {
        return;
    };
    if !recording {
        session.stop();
    }
    let steps = match session.done.try_recv() {
        Ok(steps) => steps,
        Err(std::sync::mpsc::TryRecvError::Empty) => return,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Vec::new(),
    };
    l.session = None;
    if app.run.state == RunState::Recording {
        app.run.stop();
    }
    super::recording::take_into(app, steps);
}
