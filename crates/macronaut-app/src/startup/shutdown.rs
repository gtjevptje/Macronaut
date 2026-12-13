// SPDX-License-Identifier: GPL-3.0-or-later
//! The one way out, used by closing the window, the tray's Quit, the
//! restart into an update and a fatal error: stop the run (its engine lets
//! go of every held key and button), stop downloads, save the settings and,
//! where work would otherwise be lost, the recovery copy, run the other
//! lanes' hooks (the tray icon), and disarm crash capture last. A session
//! left armed is reported as a crash at the next start, so a quit that
//! skips the disarm is a phantom crash.
//!
//! Every path ends in [`finish`], called from `eframe::App::on_exit`.

use crate::app::App;
use crate::ui::overlay::Overlay;
use std::time::Duration;

/// How long the run gets to stop and release what it holds.
pub const RUN_STOP_WAIT: Duration = Duration::from_secs(2);

/// Why the app quits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The window's close button (or Alt+F4).
    Close,
    /// The tray menu's Quit.
    TrayQuit,
    /// "Install and restart": the new exe waits for this process to end.
    Update,
}

/// Ask the window to close for `reason`. A restart into an update does not
/// stop to ask about unsaved changes (the new exe waits only 30 s for this
/// process); the canvas goes to the recovery copy instead and is offered
/// back at the next start.
pub fn request_quit(app: &mut App, ctx: &egui::Context, reason: Reason) {
    match reason {
        Reason::Update => app.store.quit_confirmed = true,
        Reason::TrayQuit if app.script != app.saved => {
            // The unsaved-changes question needs a window to be seen in.
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        Reason::Close | Reason::TrayQuit => {}
    }
    if app.startup.quitting.is_none() || reason == Reason::Update {
        app.startup.quitting = Some(reason);
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

/// The way out. Runs once; a second call does nothing.
pub fn finish(app: &mut App) {
    if app.startup.finished {
        return;
    }
    app.startup.finished = true;
    let reason = app.startup.quitting.clone().unwrap_or(Reason::Close);

    app.run.stop();
    if let Some(mut h) = app.run.handle.take()
        && !h.join_within(RUN_STOP_WAIT.as_secs_f64())
    {
        tracing::warn!("the run did not stop in time on quit");
    }
    app.startup.cancel_jobs();
    app.ui.overlay = Overlay::None;

    if let Some(d) = app.data.clone() {
        crate::store::flush_settings(app, &d);
        let unsaved = app.script != app.saved;
        if unsaved && reason == Reason::Update {
            write_recovery(app, &d.recovery_file());
        }
    }

    for hook in std::mem::take(&mut app.startup.on_quit) {
        hook(app);
    }

    app.startup.reporter.disarm();
    macronaut_win::seh::disarm();
}

/// Windows is ending the session (shut down, restart, sign out) and will end
/// this process as soon as the main window answers `WM_ENDSESSION`, so
/// [`finish`] never runs. Disarm crash capture here, or the next start
/// reports the shutdown as a silent crash (Sentry PYTHON-5).
pub fn session_ended(reporter: &macronaut_shell::crash::session::CrashReporter) {
    reporter.disarm();
    macronaut_win::seh::disarm();
}

/// The canvas into the recovery copy, so the next start offers it back.
fn write_recovery(app: &App, file: &std::path::Path) {
    let Ok(flow) = serde_json::to_value(&app.script) else {
        return;
    };
    let source = app
        .path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let now = macronaut_shell::platform::now_epoch();
    if !macronaut_shell::recovery::write(file, &flow, &source, now) {
        tracing::warn!("the unsaved canvas could not be kept for the next start");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_shell::crash::scrub::Scrubber;
    use macronaut_shell::crash::session::{CrashReporter, SessionEnv};
    use macronaut_shell::fakes::FakeClock;
    use macronaut_shell::paths::DataDir;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// An app on a temporary data folder with an armed private reporter
    /// and an unsaved script on the canvas.
    fn armed_app(tag: &str) -> (Temp, App, DataDir) {
        let root = std::env::temp_dir().join(format!("mn-quit-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = DataDir::at(&root);
        data.ensure();
        let design = crate::theme::Design::load().unwrap();
        let mut app = App::new(design, crate::demo::script(), "test");
        app.data = Some(data.clone());
        app.saved = macronaut_core::script::Script::blank();
        let reporter: &'static CrashReporter = Box::leak(Box::new(CrashReporter::new()));
        assert!(reporter.install(
            &data.crashes_dir(),
            &["Macronaut.exe".into()],
            &SessionEnv::current("11"),
            999,
            Arc::new(FakeClock::at(1e9)),
            Scrubber::default(),
        ));
        app.startup.reporter = reporter;
        (Temp(root), app, data)
    }

    fn session_files(data: &DataDir) -> usize {
        std::fs::read_dir(data.crashes_dir())
            .map(|r| r.count())
            .unwrap_or(0)
    }

    #[test]
    fn closing_stops_the_run_saves_runs_the_hooks_and_disarms_last() {
        let (_t, mut app, data) = armed_app("close");
        app.run.start_script();
        app.settings.interval_ms = 1;
        app.clicker.interval_ms = 777;
        let hooked = Arc::new(AtomicBool::new(false));
        let h = hooked.clone();
        let reporter = app.startup.reporter;
        app.startup.on_quit.push(Box::new(move |_| {
            // The hook runs while crash capture still records.
            h.store(reporter.is_armed(), Ordering::SeqCst);
        }));
        assert!(session_files(&data) > 0);
        finish(&mut app);
        assert_eq!(app.run.state, crate::app::RunState::Idle);
        assert!(hooked.load(Ordering::SeqCst), "hook ran before the disarm");
        assert!(!reporter.is_armed());
        assert_eq!(session_files(&data), 0, "a clean exit leaves no marker");
        let saved = macronaut_shell::settings::Settings::load(&data.settings_file());
        assert_eq!(saved.interval_ms, 777);
        assert!(
            !data.recovery_file().exists(),
            "a plain close asked about unsaved work already"
        );
        finish(&mut app);
    }

    #[test]
    fn a_windows_shutdown_leaves_no_phantom_crash_for_the_next_start() {
        let (_t, app, data) = armed_app("endsession");
        assert!(session_files(&data) > 0, "armed: a marker is on disk");
        // Windows ends the process right after WM_ENDSESSION: no finish().
        session_ended(app.startup.reporter);
        assert!(!app.startup.reporter.is_armed());
        assert_eq!(
            session_files(&data),
            0,
            "nothing left to harvest as a crash"
        );
        session_ended(app.startup.reporter);
    }

    #[test]
    fn quitting_for_an_update_keeps_unsaved_work_and_still_disarms() {
        let (_t, mut app, data) = armed_app("update");
        let ctx = egui::Context::default();
        request_quit(&mut app, &ctx, Reason::Update);
        assert!(app.store.quit_confirmed, "no question holds the update up");
        finish(&mut app);
        assert!(data.recovery_file().is_file());
        assert!(!app.startup.reporter.is_armed());
        assert_eq!(session_files(&data), 0);
    }

    /// The commands one pass of `f` sends to the main window, besides
    /// egui's own.
    fn commands(f: impl FnMut(&egui::Context)) -> Vec<egui::ViewportCommand> {
        let ctx = egui::Context::default();
        let mut f = f;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| f(ui.ctx()));
        out.textures_delta.clear();
        out.viewport_output
            .remove(&egui::ViewportId::ROOT)
            .map(|v| v.commands)
            .unwrap_or_default()
            .into_iter()
            // egui's own first pass says which theme to follow.
            .filter(|c| !matches!(c, egui::ViewportCommand::SetTheme(_)))
            .collect()
    }

    #[test]
    fn the_trays_quit_shows_unsaved_work_before_it_closes() {
        use egui::ViewportCommand as C;
        let (_t, mut app, _data) = armed_app("tray");
        let sent = commands(|ctx| request_quit(&mut app, ctx, Reason::TrayQuit));
        assert_eq!(sent, vec![C::Visible(true), C::Focus, C::Close]);
        assert_eq!(app.startup.quitting, Some(Reason::TrayQuit));
        assert!(!app.store.quit_confirmed, "the question is still asked");
        app.saved = app.script.clone();
        app.startup.quitting = None;
        let sent = commands(|ctx| request_quit(&mut app, ctx, Reason::TrayQuit));
        assert_eq!(sent, vec![C::Close], "nothing unsaved: straight out");
        app.startup.reporter.disarm();
    }

    #[test]
    fn the_quit_hooks_get_the_app_after_the_run_stopped() {
        let (_t, mut app, _data) = armed_app("hooks");
        app.run.start_script();
        let seen = std::rc::Rc::new(std::cell::Cell::new(None));
        let s = seen.clone();
        app.startup.on_quit.push(Box::new(move |a: &mut App| {
            s.set(Some(a.run.state));
            a.name = "released".into();
        }));
        finish(&mut app);
        assert_eq!(seen.get(), Some(crate::app::RunState::Idle));
        assert_eq!(app.name, "released");
        assert!(app.startup.on_quit.is_empty(), "each hook runs once");
    }

    #[test]
    fn another_launch_brings_the_window_back_even_minimised() {
        use egui::ViewportCommand as C;
        let (_t, mut app, _data) = armed_app("show");
        assert!(commands(|ctx| crate::startup::take_show(&mut app, ctx)).is_empty());
        app.startup.show_requested.store(true, Ordering::SeqCst);
        let sent = commands(|ctx| crate::startup::take_show(&mut app, ctx));
        assert_eq!(sent, vec![C::Visible(true), C::Minimized(false), C::Focus]);
        assert!(commands(|ctx| crate::startup::take_show(&mut app, ctx)).is_empty());
        app.startup.reporter.disarm();
    }
}
