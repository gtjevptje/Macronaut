// SPDX-License-Identifier: GPL-3.0-or-later
//! "What do you use Macronaut for?": one small pop-up on the third launch
//! (maintainer, 8 Dec 2026). It takes the star question's turn on that launch;
//! the star question comes on a later one. Asked once per copy, and only
//! while the anonymous count is on: the answer is one fetch of a counter
//! asset ([`usage::USE_ASSETS`]) and nothing else, so with the count off
//! there is nowhere for it to go and nothing is asked.

use super::{Moment, count_once, save_settings};
use crate::app::App;
use crate::ui::overlay::Overlay;
use macronaut_shell::usage;

/// The launch from which it is asked.
pub const ASK_FROM_LAUNCH: i64 = 3;
/// The panel title.
pub const TITLE: &str = "Quick question";
/// The question.
pub const QUESTION: &str = "What do you use Macronaut for?";
/// The answers, in the order of [`usage::USE_ASSETS`].
pub const LABELS: [&str; 6] = [
    "Idle / clicker games",
    "Roblox",
    "Other games",
    "Work / desktop automation",
    "Testing software",
    "Other",
];
/// The button that closes it without an answer.
pub const SKIP_LABEL: &str = "Not now";
/// The toast once it is answered.
pub const THANKS: &str = "Thanks!";

/// Puts the question up when it is due, the count is on and nothing else
/// is on the screen, marking it asked first. Returns whether it is this
/// launch's moment.
pub fn offer(app: &mut App, ctx: &egui::Context) -> bool {
    let Some(facts) = &app.startup.facts else {
        return false;
    };
    let s = &app.settings;
    if s.use_asked
        || s.launch_count < ASK_FROM_LAUNCH
        || !usage::enabled(s, facts.development, facts.store_managed)
    {
        return false;
    }
    let minimised = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
    let busy = app.ui.overlay != Overlay::None || !app.startup.moments.is_empty();
    if minimised || busy {
        return false;
    }
    app.settings.use_asked = true;
    save_settings(app);
    app.startup.moments.push(Moment::UseQuestion);
    true
}

/// The answer by button: counted once, the question closes, a thank-you.
pub fn answer(app: &mut App, ctx: &egui::Context, i: usize) {
    let Some(&asset) = usage::USE_ASSETS.get(i) else {
        return;
    };
    if usage::USE_ASSETS
        .iter()
        .any(|a| app.startup.once_inflight.contains(a))
    {
        return;
    }
    app.startup.moments.retain(|m| *m != Moment::UseQuestion);
    if count_once(app, asset) {
        let now = ctx.input(|i| i.time);
        app.ui.toasts.push(THANKS, now);
    }
}

/// Not now, the cross or Escape: it closes and nothing is sent.
pub fn skip(app: &mut App) {
    app.startup.moments.retain(|m| *m != Moment::UseQuestion);
}
