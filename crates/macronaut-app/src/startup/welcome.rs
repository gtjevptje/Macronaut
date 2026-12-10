// SPDX-License-Identifier: GPL-3.0-or-later
//! The first-launch welcome: once, on the first start of this version,
//! the window offers to run the Star Macronaut showcase, so the first thing
//! a new user sees Macronaut do is read the screen and act on it.

use super::{Moment, Startup, count_once, save_settings};
use crate::app::App;
use crate::ui::overlay::Overlay;
use macronaut_core::exec::Status;
use macronaut_core::starters::{self, SIGN_IN_BACK, SIGN_IN_NOTE, SIGN_IN_WAIT, STAR_MACRONAUT};
use macronaut_shell::usage;

/// The panel title.
pub const TITLE: &str = "Welcome to Macronaut";
/// The panel text: short, since the script explains itself on the canvas.
pub const TEXT: &str = "To get you started, here is an example of a robust script, with a \
description at every step.\n\n\
Star Macronaut opens Macronaut on GitHub and stars it, all by a script built right here.\n\n\
Esc stops it at any time.";

/// The button that runs the showcase.
pub const RUN_LABEL: &str = "Run Star Macronaut";
/// The button that closes the panel.
pub const LATER_LABEL: &str = "Not now";
/// Puts the welcome up when it was never shown and nothing else is on the
/// screen, marking it shown first. Returns whether it is this launch's
/// moment, shown or merely due: the star question waits for a launch
/// without it. A busy or minimised window does not spend the welcome.
pub fn offer(app: &mut App, ctx: &egui::Context) -> bool {
    // A user who starred has seen the showcase do its job: never again.
    // Starring on GitHub is for copies from GitHub; other distributors get
    // their own welcome when they have one.
    if app.settings.welcome_shown
        || app.settings.github_starred
        || !app.distributor.stars_on_github()
    {
        return false;
    }
    let minimised = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
    let busy = app.ui.overlay != Overlay::None || !app.startup.moments.is_empty() || app.dirty;
    if minimised || busy {
        return true;
    }
    app.settings.welcome_shown = true;
    save_settings(app);
    app.startup.moments.push(Moment::Welcome);
    count_once(app, usage::WELCOME_SHOWN);
    true
}

/// Run Star Macronaut, from the welcome: counted, then run.
pub fn run(app: &mut App, ctx: &egui::Context) {
    app.startup.moments.retain(|m| *m != Moment::Welcome);
    count_once(app, usage::WELCOME_RUN);
    run_showcase(app, ctx);
}

/// Not now, or the welcome closed: counted, and the welcome goes.
pub fn later(app: &mut App) {
    app.startup.moments.retain(|m| *m != Moment::Welcome);
    count_once(app, usage::WELCOME_LATER);
}

/// A step of the run began: the showcase's wait on GitHub's sign-in page
/// makes the sign-in note due, once per run.
pub fn on_step(st: &mut Startup, name: &str) {
    if !st.showcase {
        return;
    }
    if name == SIGN_IN_WAIT && !st.sign_in_asked {
        st.sign_in_asked = true;
        st.sign_in_note = true;
    } else if name == SIGN_IN_BACK {
        st.sign_in_note = false;
    }
}

/// The sign-in note, when it is due; taken once.
pub fn take_note(st: &mut Startup) -> Option<&'static str> {
    std::mem::take(&mut st.sign_in_note).then_some(SIGN_IN_NOTE)
}

/// Opens the showcase and runs it with the window out of the way, so the
/// browser has the screen to itself. It is always this version's showcase:
/// the library copy is opened only when it is the same script (an older or
/// edited copy is left alone, and the built one runs unsaved); a library
/// without one gets it, so the user finds it again.
pub fn run_showcase(app: &mut App, ctx: &egui::Context) {
    let Some((_, built)) = starters::all()
        .into_iter()
        .find(|(n, _)| *n == STAR_MACRONAUT)
    else {
        return;
    };
    let path = app
        .data
        .as_ref()
        .map(|d| d.scripts_dir().join(format!("{STAR_MACRONAUT}.json")));
    let opened = match &path {
        Some(p) => {
            if !p.is_file()
                && let Err(e) = macronaut_core::library::save_atomic(p, &built)
            {
                tracing::warn!(error = %e, "the showcase could not be saved to the library");
            }
            let same = macronaut_core::library::load(p).is_ok_and(|(s, _)| s == built);
            same && crate::store::open_script(app, p).is_ok()
        }
        None => false,
    };
    if !opened {
        app.script = built;
        app.saved = app.script.clone();
        app.name = STAR_MACRONAUT.into();
        app.path = None;
        app.dirty = false;
    }
    app.startup.hide_next = true;
    ctx.request_repaint();
    app.startup.showcase = true;
    app.startup.showcase_result = None;
    app.startup.sign_in_asked = false;
    app.startup.sign_in_note = false;
    // The run starts here, in the click's own pass, while the window still
    // runs: a minimised window runs nothing, so a start left for later
    // waited until someone brought Macronaut back (maintainer, 9-10 Dec). Its
    // thread waits for the minimise to land before the first key: Windows
    // minimises with SW_MINIMIZE, which hands the front to the next
    // window, so a minimise landing after Win+R took the front from the
    // Run box (Sentry 166509693).
    let hwnd = app.hwnd;
    app.run.launch_ready = Some(crate::runner::Ready::new(move || {
        hwnd.is_none_or(macronaut_win::desktop::window_minimised)
    }));
    // And it brings the window back from the run's thread when it ends,
    // for the same reason: left to the window, it stayed minimised (maintainer,
    // 10 Dec). Once restored, the window runs again and says how it went.
    app.run.launch_at_end =
        hwnd.map(|h| crate::runner::Hook::new(move || macronaut_win::process::raise_window(h)));
    app.run.start_script();
    crate::runner::pump(app, ctx);
}

/// Minimises the window for the showcase, a frame after the click: that
/// frame still drew the welcome, and Windows shows a window's last frame
/// when it comes back until it draws a new one, so the welcome flashed
/// on the way back (maintainer, 10 Dec). Run at the start of a frame: the
/// minimise lands after this frame, drawn without the welcome.
pub fn hide_for_showcase(app: &mut App, ctx: &egui::Context) {
    if std::mem::take(&mut app.startup.hide_next) {
        ctx.send_viewport_cmd_to(
            egui::ViewportId::ROOT,
            egui::ViewportCommand::Minimized(true),
        );
    }
}

/// The title of the panel when the showcase went as it should.
pub const DONE_TITLE: &str = "Star Macronaut";
/// The title of the panel when it did not.
pub const OOPS_TITLE: &str = "Oops, something went wrong";

/// What the Oops panel says about the log.
const SENT: &str = "The run log has been sent to the Macronaut team so we can fix it.";
/// The same, for someone who turned crash reports off.
const NOT_SENT: &str = "Crash reports are off, so nothing was sent.";
/// How to try again.
const AGAIN: &str = "You can run it again from the library any time.";

/// The endings that are the showcase working as meant: starred (now or
/// before, the same thanks), or signed out of GitHub, which only the user
/// can fix. The first is the starred one.
pub const GOOD_ENDINGS: [&str; 2] = [
    "thanks for becoming a stargazer",
    "you are not signed in to GitHub: sign in, then run me again",
];

/// The showcase's other endings, by End node, with their counter asset.
/// Every End of Star Macronaut is here or in [`GOOD_ENDINGS`] (a test
/// reads the script).
pub const ENDINGS: [(&str, &str); 8] = [
    ("no Star button in sight", usage::SHOWCASE_NO_BUTTON),
    ("the star did not show", usage::SHOWCASE_NO_STAR),
    ("the Run box did not open", usage::SHOWCASE_NO_RUN_BOX),
    ("the Run box lost the front", usage::SHOWCASE_RUN_BOX_LOST),
    ("GitHub did not open", usage::SHOWCASE_NO_GITHUB),
    (
        "GitHub opened behind another window",
        usage::SHOWCASE_BEHIND,
    ),
    ("the GitHub page did not load", usage::SHOWCASE_NO_PAGE),
    ("the GitHub page lost the front", usage::SHOWCASE_LOST_FRONT),
];

/// The counter asset of a showcase run that ended with `status` at the
/// End named `end`, its `ending` variable holding `ending`. Every way it
/// can end has its own: Esc, a failed step, each End; `ending` tells a
/// star given now from one given before.
pub fn ending_event(
    status: Status,
    end: Option<&str>,
    ending: Option<&str>,
) -> Option<&'static str> {
    let end = end.map(str::trim).unwrap_or("");
    Some(match status {
        Status::Stopped => usage::SHOWCASE_STOPPED,
        Status::Error => usage::SHOWCASE_ERROR,
        _ if end == GOOD_ENDINGS[0] && ending == Some("already") => usage::SHOWCASE_ALREADY,
        _ if end == GOOD_ENDINGS[0] => usage::SHOWCASE_STARRED,
        _ if end == GOOD_ENDINGS[1] => usage::SHOWCASE_SIGNED_OUT,
        _ => ENDINGS
            .iter()
            .find(|(e, _)| *e == end)
            .map_or(usage::SHOWCASE_OOPS, |(_, a)| *a),
    })
}

/// How a showcase run ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// The panel's title.
    pub title: String,
    /// The panel's words.
    pub text: String,
    /// When it went wrong: what went wrong and the run log, to send.
    pub report: Option<(String, String)>,
    /// GitHub showed the star: starred now, or starred already.
    pub starred: bool,
    /// The counter asset of this ending; none for Esc.
    pub event: Option<&'static str>,
}

/// `s` with a capital first letter, as written otherwise.
fn capital(s: &str) -> String {
    let s = s.trim();
    let mut c = s.chars();
    match c.next() {
        Some(f) => format!("{}{}", f.to_uppercase(), c.as_str()),
        None => String::new(),
    }
}

fn sentence(s: &str) -> String {
    let s = s.trim().trim_end_matches('.');
    let mut c = s.chars();
    match c.next() {
        Some(f) => format!("{}{}.", f.to_uppercase(), c.as_str()),
        None => String::new(),
    }
}

/// How the showcase ended: one of its good endings in a sentence; Esc
/// plainly; anything else is "Oops", with the log to send.
pub fn outcome(status: Status, end: Option<&str>, failure: Option<&str>, log: &str) -> Outcome {
    let event = ending_event(status, end, None);
    let done = |text: String| Outcome {
        title: DONE_TITLE.into(),
        text,
        report: None,
        starred: false,
        event,
    };
    let reason = match (status, end) {
        (Status::Stopped, _) => {
            return done("Stopped. Run Star Macronaut again from the library any time.".into());
        }
        (Status::Done, Some(name)) if GOOD_ENDINGS.contains(&name.trim()) => {
            let starred = name.trim() == GOOD_ENDINGS[0];
            return Outcome {
                starred,
                ..done(capital(name))
            };
        }
        (Status::Done, Some(name)) if !name.trim().is_empty() => name.trim().to_string(),
        (Status::Error, _) => failure.unwrap_or("a step failed").trim().to_string(),
        _ => "it ended without saying why".into(),
    };
    Outcome {
        title: OOPS_TITLE.into(),
        text: format!(
            "Star Macronaut could not finish: {}

{SENT} {AGAIN}",
            sentence(&reason)
        ),
        report: Some((reason, log.to_string())),
        starred: false,
        event,
    }
}

/// When the showcase has ended: the window comes back to the front and
/// says how it went; a run that went wrong sends its log along.
pub fn after_showcase(app: &mut App, ctx: &egui::Context) {
    let Some(out) = app.startup.showcase_result.take() else {
        return;
    };
    app.startup.showcase = false;
    app.startup.sign_in_note = false;
    // The guide after it: zoom in, then Clear to start your own.
    crate::ui::clear_hint::arm(app);
    if let Some(e) = out.event {
        count_once(app, e);
    }
    if out.starred && !app.settings.github_starred {
        app.settings.github_starred = true;
        save_settings(app);
    }
    for c in [
        egui::ViewportCommand::Visible(true),
        egui::ViewportCommand::Minimized(false),
        egui::ViewportCommand::Focus,
    ] {
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, c);
    }
    let mut text = out.text;
    if let Some((reason, log)) = out.report {
        // Someone who said no to crash reports said no to this too.
        if macronaut_shell::crash::consent::Consent::from_setting(&app.settings.crash_reports)
            == macronaut_shell::crash::consent::Consent::Off
        {
            text = text.replace(SENT, NOT_SENT);
        } else {
            super::spawn_job(
                app,
                super::worker::Job::ShowcaseReport {
                    reason,
                    log,
                    now: macronaut_shell::platform::now_epoch(),
                },
            );
        }
    }
    app.startup
        .moments
        .push(Moment::ShowcaseDone(out.title, text));
}
