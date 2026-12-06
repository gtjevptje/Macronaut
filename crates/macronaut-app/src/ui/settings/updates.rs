// SPDX-License-Identifier: GPL-3.0-or-later
//! 5.11 Updates, and the usage counter beside the crash reports. The
//! section shows [`UpdateState`]; the update lane drives it and reads the
//! two request flags. Nothing here touches the network.

use super::{group, hint, row};
use crate::app::App;
use crate::ui::kit::{self, Button, Skin, Tone};
use egui::Ui;
use macronaut_shell::version::APP_VERSION;

/// Where an update check stands.
// The update lane sets the states this card only reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum UpdateStatus {
    /// No check this session.
    #[default]
    Idle,
    /// A check is running.
    Checking,
    /// The newest version is this one.
    UpToDate,
    /// A newer version exists.
    Available {
        /// Its version.
        version: String,
    },
    /// The newer version is downloading.
    Downloading {
        /// Percent done.
        percent: u8,
    },
    /// Downloaded and verified; Install and restart is offered.
    Ready,
    /// The check or download failed, with the updater's message.
    Failed {
        /// The message, shown as it is.
        message: String,
    },
}

/// How this copy is updated.
// The update lane tells a source or Store build apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateChannel {
    /// The installer or the portable exe: the app updates itself.
    #[default]
    Direct,
    /// A build from source: updates are only reported.
    Source,
    /// The Microsoft Store installs updates.
    Store,
}

/// The update state the card shows and the requests it raises.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateState {
    /// Where a check stands.
    pub status: UpdateStatus,
    /// How this copy is updated.
    pub channel: UpdateChannel,
    /// "Check now" was pressed; the update lane clears it when it starts.
    pub check_requested: bool,
    /// "Install and restart" was pressed.
    pub install_requested: bool,
}

/// The status line under the boxes; empty when nothing has happened.
pub fn status_text(status: &UpdateStatus) -> String {
    match status {
        UpdateStatus::Idle => String::new(),
        UpdateStatus::Checking => "Checking…".into(),
        UpdateStatus::UpToDate => format!("You're up to date ({APP_VERSION})."),
        UpdateStatus::Available { version } => format!("Macronaut {version} is available."),
        UpdateStatus::Downloading { percent } => format!("Downloading… {percent}%"),
        UpdateStatus::Ready => "Downloaded and verified — ready to install.".into(),
        UpdateStatus::Failed { message } => message.clone(),
    }
}

/// "Check now": forgets a skipped version and asks for a check, unless one
/// is already running.
pub fn check_now(app: &mut App) {
    if app.updates.status == UpdateStatus::Checking {
        return;
    }
    app.settings.skip_version.clear();
    app.updates.status = UpdateStatus::Checking;
    app.updates.check_requested = true;
}

/// 5.11 Updates.
pub fn card_body(app: &mut App, ui: &mut Ui, sk: Skin) {
    let store = app.updates.channel == UpdateChannel::Store;
    let checking = app.updates.status == UpdateStatus::Checking;
    row(ui, sk, "This version", |ui| {
        ui.label(
            egui::RichText::new(format!("Macronaut {APP_VERSION}"))
                .font(sk.font(sk.n("font_control")))
                .color(sk.c("text")),
        );
        if Button::new("Check now")
            .tooltip("Look for a new version right now")
            .enabled(!store && !checking)
            .show(ui, sk)
            .clicked()
        {
            check_now(app);
        }
    });
    let s = &mut app.settings;
    super::enabled_if(ui, sk, !store, |ui| {
        kit::checkbox(
            ui,
            sk,
            &mut s.auto_check_updates,
            "Check for updates automatically",
            true,
        );
        let r = kit::checkbox(
            ui,
            sk,
            &mut s.auto_download_updates,
            "Download updates in the background",
            true,
        );
        kit::tip(r, "Downloads are verified before anything is replaced.");
    });
    let status = status_text(&app.updates.status);
    if !status.is_empty() {
        let failed = matches!(app.updates.status, UpdateStatus::Failed { .. });
        if failed {
            super::problem(ui, sk, &status);
        } else {
            super::note(ui, sk, crate::ui::icons::refresh, &status);
        }
    }
    if let UpdateStatus::Downloading { percent } = app.updates.status {
        let (r, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), sk.n("gap_xs")),
            egui::Sense::hover(),
        );
        ui.painter().rect_filled(r, 2.0, sk.c("input_bg"));
        let mut done = r;
        done.set_width(r.width() * f32::from(percent.min(100)) / 100.0);
        ui.painter().rect_filled(done, 2.0, sk.c("accent"));
    }
    if app.updates.status == UpdateStatus::Ready
        && app.updates.channel == UpdateChannel::Direct
        && Button::new("Install and restart")
            .tone(Tone::Primary)
            .tooltip("Apply the downloaded update now")
            .show(ui, sk)
            .clicked()
    {
        app.updates.install_requested = true;
    }
    match app.updates.channel {
        UpdateChannel::Source => hint(
            ui,
            sk,
            "You're running from source, so updates only report what's available — use git pull to update.",
        ),
        UpdateChannel::Store => hint(
            ui,
            sk,
            "This copy came from the Microsoft Store, which installs its updates.",
        ),
        UpdateChannel::Direct => {}
    }
}

/// The Updates section.
pub fn card(app: &mut App, ui: &mut Ui, sk: Skin) {
    card_body(app, ui, sk);
}

/// The anonymous usage counter (Privacy).
pub fn usage(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(app, ui, sk, "Usage counter", None, None, |app, ui| {
        let r = kit::checkbox(
            ui,
            sk,
            &mut app.settings.count_usage,
            "Count this copy anonymously (one tiny download a day, no ID)",
            true,
        );
        kit::tip(
            r,
            "Lets the maintainer see how many copies are used each day and week. Nothing about you or your computer is sent.",
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_reads_like_2_3_7() {
        assert_eq!(status_text(&UpdateStatus::Idle), "");
        assert_eq!(status_text(&UpdateStatus::Checking), "Checking…");
        assert_eq!(
            status_text(&UpdateStatus::UpToDate),
            format!("You're up to date ({APP_VERSION}).")
        );
        assert_eq!(
            status_text(&UpdateStatus::Available {
                version: "2.6.0".into()
            }),
            "Macronaut 2.6.0 is available."
        );
        assert_eq!(
            status_text(&UpdateStatus::Downloading { percent: 42 }),
            "Downloading… 42%"
        );
        assert_eq!(
            status_text(&UpdateStatus::Ready),
            "Downloaded and verified — ready to install."
        );
    }
}
