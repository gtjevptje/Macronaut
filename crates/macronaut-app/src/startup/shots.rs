// SPDX-License-Identifier: GPL-3.0-or-later
//! The start-up moments as screenshot states, so their look is checked
//! without a release on GitHub, a crash or a third launch. Nothing here
//! touches the network or a data folder.

use super::Moment;
use crate::app::App;
use crate::ui::intro::{self, Intro};
use crate::ui::overlay::{Confirm, ConfirmAction, Overlay};
use crate::ui::settings::updates::{UpdateChannel, UpdateStatus};
use macronaut_shell::updater::manifest::{AssetKind, UpdateInfo};
use std::path::PathBuf;

/// A start-up moment `--state` can photograph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupShot {
    /// `update-available`: a newer version found and on its way down.
    UpdateAvailable,
    /// `update-ready`: downloaded and verified.
    UpdateReady,
    /// `crash-consent`: the one-time question about crash reports.
    CrashConsent,
    /// `star`: the one-time star question.
    Star,
    /// `welcome`: the first-launch welcome.
    Welcome,
    /// `use-question`: "What do you use Macronaut for?" (third launch).
    UseQuestion,
    /// `recovery`: the unsaved canvas of the last session offered back.
    Recovery,
    /// `intro-early`: the opening as the helmet eases in.
    IntroEarly,
    /// `intro-mid`: the opening with everything in place.
    IntroMid,
    /// `intro-late`: the opening half way through its exit.
    IntroLate,
}

impl StartupShot {
    /// Every state with its command-line name.
    pub const ALL: [(&'static str, StartupShot); 10] = [
        ("update-available", StartupShot::UpdateAvailable),
        ("update-ready", StartupShot::UpdateReady),
        ("crash-consent", StartupShot::CrashConsent),
        ("star", StartupShot::Star),
        ("welcome", StartupShot::Welcome),
        ("use-question", StartupShot::UseQuestion),
        ("recovery", StartupShot::Recovery),
        ("intro-early", StartupShot::IntroEarly),
        ("intro-mid", StartupShot::IntroMid),
        ("intro-late", StartupShot::IntroLate),
    ];

    /// The state named on the command line.
    pub fn from_name(name: &str) -> Option<StartupShot> {
        Self::ALL.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
    }
}

/// A release as the manifest would describe it.
fn sample_release() -> UpdateInfo {
    UpdateInfo {
        version: "2.5.1".into(),
        url: "https://github.com/gtjevptje/Macronaut/releases/download/v2.5.1/Macronaut.exe".into(),
        sha256: "0".repeat(64),
        size: 9_800_000,
        notes: "Fixes the image match on a second monitor left of the main one.\n\
                Typing into games keeps its pace after a long pause.\n\
                The run log keeps the last 500 lines."
            .into(),
        published: "2026-12-20".into(),
        installer: None,
        kind: AssetKind::Portable,
    }
}

/// Puts the window in `shot`.
pub fn apply(app: &mut App, shot: StartupShot) {
    match shot {
        StartupShot::UpdateAvailable => {
            let flow = &mut app.startup.flow;
            flow.info = Some(sample_release());
            flow.busy = true;
            flow.downloading = true;
            flow.progress = Some((3_100_000, 9_800_000));
            app.updates.channel = UpdateChannel::Direct;
            app.updates.status = UpdateStatus::Downloading { percent: 31 };
            app.startup.moments.push(Moment::Update);
        }
        StartupShot::UpdateReady => {
            let flow = &mut app.startup.flow;
            flow.info = Some(sample_release());
            flow.staged = Some(PathBuf::from("Macronaut-2.5.1.exe"));
            app.updates.channel = UpdateChannel::Direct;
            app.updates.status = UpdateStatus::Ready;
            app.startup.moments.push(Moment::Update);
        }
        StartupShot::CrashConsent => {
            app.startup
                .moments
                .push(Moment::CrashConsent { waiting: 2 });
        }
        StartupShot::Star => app.startup.moments.push(Moment::Star),
        StartupShot::Welcome => app.startup.moments.push(Moment::Welcome),
        StartupShot::UseQuestion => app.startup.moments.push(Moment::UseQuestion),
        StartupShot::Recovery => {
            let flow = match serde_json::to_value(&app.script) {
                Ok(serde_json::Value::Object(m)) => m,
                _ => serde_json::Map::new(),
            };
            let payload = macronaut_shell::recovery::Payload {
                saved_at: 0.0,
                path: String::new(),
                flow,
            };
            // Saved ten minutes before the window opened.
            let message = macronaut_shell::recovery::question(&payload, 600.0);
            app.store.recovered = Some(app.script.clone());
            app.open(Overlay::Confirm(Confirm {
                title: macronaut_shell::recovery::QUESTION_TITLE.into(),
                message,
                yes: "Yes".into(),
                no: "No".into(),
                action: ConfirmAction::RecoverScript,
            }));
        }
        StartupShot::IntroEarly => app.ui.intro = Intro::Frozen(intro::SHOT_EARLY),
        StartupShot::IntroMid => app.ui.intro = Intro::Frozen(intro::SHOT_MID),
        StartupShot::IntroLate => app.ui.intro = Intro::Frozen(intro::SHOT_LATE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_has_a_name_and_puts_something_on_screen() {
        for (name, shot) in StartupShot::ALL {
            assert_eq!(StartupShot::from_name(name), Some(shot));
            let design = crate::theme::Design::load().unwrap();
            let mut app = App::new(design, crate::demo::script(), "test");
            apply(&mut app, shot);
            let shown = !app.startup.moments.is_empty()
                || app.ui.overlay != Overlay::None
                || matches!(app.ui.intro, Intro::Frozen(_));
            assert!(shown, "{name}");
            assert!(app.data.is_none(), "a shot never has a data folder");
        }
        assert_eq!(StartupShot::from_name("Star"), None);
    }
}
