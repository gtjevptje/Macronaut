// SPDX-License-Identifier: GPL-3.0-or-later
//! The first-launch welcome: once, on the first start of this version,
//! the window offers to run the Star Macronaut showcase, so the first thing
//! a new user sees Macronaut do is read the screen and act on it.

use super::{Moment, save_settings};
use crate::app::App;
use crate::ui::overlay::Overlay;
use macronaut_core::exec::Status;
use macronaut_core::starters::{self, STAR_MACRONAUT};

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
    true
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
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    app.startup.showcase = true;
    app.startup.showcase_result = None;
    app.run.start_script();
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
/// before, the same thanks), or signed out of GitHub (which only the user
/// can fix). The first is the starred one.
pub const GOOD_ENDINGS: [&str; 2] = [
    "thanks for becoming a stargazer",
    "you are not signed in to GitHub: sign in, then run me again",
];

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
    let done = |text: String| Outcome {
        title: DONE_TITLE.into(),
        text,
        report: None,
        starred: false,
    };
    let reason = match (status, end) {
        (Status::Stopped, _) => {
            return done("Stopped. Run Star Macronaut again from the library any time.".into());
        }
        (Status::Done, Some(name)) if GOOD_ENDINGS.contains(&name.trim()) => {
            return Outcome {
                starred: name.trim() == GOOD_ENDINGS[0],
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
    }
}

/// When the showcase has ended: the window comes back to the front and
/// says how it went; a run that went wrong sends its log along.
pub fn after_showcase(app: &mut App, ctx: &egui::Context) {
    let Some(out) = app.startup.showcase_result.take() else {
        return;
    };
    app.startup.showcase = false;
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
