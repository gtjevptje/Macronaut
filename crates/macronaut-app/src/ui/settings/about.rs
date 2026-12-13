// SPDX-License-Identifier: GPL-3.0-or-later
//! 5.12 Crash reports and 5.13 About & legal, and the text window both of
//! them open over the drawer (the licence, the notices, the reports that
//! wait to be sent).

use super::{group, hint, note, row};
use crate::app::App;
use crate::ui::icons;
use crate::ui::kit::{Button, Skin, Tone};
use crate::ui::question;
use egui::{Context, Id, Rect, RichText, Ui, vec2};
use macronaut_shell::crash::{consent, harvest, send};
use macronaut_shell::version::{APP_VERSION, CONTACT_EMAIL, CONTACT_MAILTO, REPO_URL, SOURCE_URL};
use std::path::PathBuf;

/// The licence text, compiled in from the repository.
const LICENSE: &str = include_str!("../../../../../LICENSE");
/// The third-party notices, compiled in from the repository (generated
/// from the dependency tree, see `packaging/notices/about.toml`). Kept an
/// `Option` so the window still has its words for a build without them.
pub const NOTICES: Option<&str> = Some(include_str!("../../../../../docs/THIRD-PARTY-NOTICES.md"));

/// A text window over the drawer.
#[derive(Clone, Debug, PartialEq)]
pub enum Viewer {
    /// A legal text: its title and its text.
    Legal {
        /// The window title.
        title: String,
        /// The text.
        text: String,
    },
    /// The crash reports that wait to be sent.
    Crashes {
        /// The reports' files, to delete on request.
        files: Vec<PathBuf>,
        /// Their text, exactly as it would be uploaded.
        text: String,
    },
}

/// What the legal window shows for a file the build does not carry.
pub fn missing_text(name: &str) -> String {
    format!(
        "{name} could not be read from this build.\n\nThe current terms are always available from the project page."
    )
}

/// The "Waiting to send" text.
pub fn waiting(n: usize) -> String {
    match n {
        0 => "none".into(),
        1 => "1 report".into(),
        n => format!("{n} reports"),
    }
}

/// Opens a web page or a folder with the program Windows has for it.
pub fn open_external(target: &str) {
    if let Err(e) = std::process::Command::new("explorer").arg(target).spawn() {
        tracing::warn!(error = %e, "could not open {target}");
    }
}

/// 5.12 Crash reports.
pub fn crash(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(
        app,
        ui,
        sk,
        "Crash reports",
        None,
        Some(
            "If Macronaut closes unexpectedly it can tell me what went wrong, so it gets fixed instead of staying broken.",
        ),
        |app, ui| {
            let mut on = app.settings.crash_reports == "on";
            let r = crate::ui::kit::checkbox(
                ui,
                sk,
                &mut on,
                "Send a report when Macronaut crashes",
                true,
            );
            let r = crate::ui::kit::tip(
                r,
                "Sent: the error, this version, your Windows version, and which step was running. Never sent: your scripts, your keystrokes, anything on screen, or your name — Windows account names are stripped from file paths before anything is written to disk.",
            );
            if r.changed() {
                let c = if on {
                    consent::Consent::On
                } else {
                    consent::Consent::Off
                };
                app.settings.crash_reports = c.as_setting().into();
            }
            let n = app.ui.settings_page.crash_pending;
            row(ui, sk, "Waiting to send", |ui| {
                ui.label(
                    RichText::new(waiting(n))
                        .font(sk.font(sk.n("font_control")))
                        .color(sk.c("muted")),
                );
                if Button::new("View pending reports")
                    .tooltip("Read the exact data that would be sent")
                    .enabled(n > 0)
                    .show(ui, sk)
                    .clicked()
                {
                    open_crashes(app);
                }
            });
            if !send::enabled() {
                hint(
                    ui,
                    sk,
                    "This build has no reporting endpoint configured, so reports are kept on this machine only.",
                );
            }
        },
    );
}

/// Fills the crash viewer from the reports on disk.
fn open_crashes(app: &mut App) {
    let Some(data) = &app.data else { return };
    let files = harvest::pending(&data.crashes_dir());
    let mut text = String::new();
    for f in &files {
        if let Some(report) = harvest::load(f) {
            text.push_str(&format!("── {} ──\n", harvest::summarize(&report)));
            text.push_str(
                &serde_json::to_string_pretty(&serde_json::Value::Object(report))
                    .unwrap_or_default(),
            );
            text.push_str("\n\n");
        }
    }
    if text.is_empty() {
        text = "(unreadable)".into();
    }
    app.ui.settings_page.viewer = Some(Viewer::Crashes { files, text });
}

/// 5.13 About & legal.
pub fn about(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(
        app,
        ui,
        sk,
        "About & legal",
        None,
        Some(
            "Macronaut is free software. You can read it, change it and pass it on — the licence is the GNU GPL.",
        ),
        |app, ui| {
            hint(
                ui,
                sk,
                &format!("Macronaut {APP_VERSION} · © 2026 gtjevptje · GPL-3.0-or-later"),
            );
            let page = &mut app.ui.settings_page;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(sk.n("gap_s"), sk.n("gap_s"));
                if Button::new("Licence")
                    .tooltip("Read the GNU General Public License")
                    .show(ui, sk)
                    .clicked()
                {
                    page.viewer = Some(Viewer::Legal {
                        title: "Macronaut — Licence".into(),
                        text: LICENSE.to_string(),
                    });
                }
                if Button::new("Third-party notices")
                    .tooltip("The open-source components Macronaut is built on")
                    .show(ui, sk)
                    .clicked()
                {
                    page.viewer = Some(Viewer::Legal {
                        title: "Third-party notices".into(),
                        text: NOTICES
                            .map_or_else(|| missing_text("THIRD-PARTY-NOTICES.md"), str::to_string),
                    });
                }
                if Button::new("Source code")
                    .tooltip("Read the source on GitHub")
                    .show(ui, sk)
                    .clicked()
                {
                    open_external(SOURCE_URL);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(sk.n("gap_s"), sk.n("gap_s"));
                if Button::new("Star on GitHub")
                    .icon(icons::star)
                    .tooltip("Free to give, and it is how other people find Macronaut")
                    .show(ui, sk)
                    .clicked()
                {
                    open_external(REPO_URL);
                }
                if Button::new("Report a problem")
                    .tooltip("Tell the developer privately what broke or what is missing")
                    .show(ui, sk)
                    .clicked()
                {
                    crate::ui::feedback::open(app);
                }
                if Button::new("E-mail")
                    .tooltip(CONTACT_EMAIL)
                    .show(ui, sk)
                    .clicked()
                {
                    open_external(CONTACT_MAILTO);
                }
                // The help dialog lives here until a real tutorial replaces
                // it (the maintainer, 13 Dec 2026); the title bar no longer has it.
                if Button::new("Help")
                    .tooltip("Steps, loops and detection in short")
                    .show(ui, sk)
                    .clicked()
                {
                    app.open(crate::ui::overlay::Overlay::Help);
                }
            });
            note(
                ui,
                sk,
                icons::warning,
                "Reminder: many online games and services forbid automated input. Automating against them can cost you your account — check their rules first.",
            );
        },
    );
}

/// Draws the open text window, if any, over `bounds`.
pub fn viewer(app: &mut App, ctx: &Context, sk: Skin, parent: Id, bounds: Rect, escape: bool) {
    let Some(v) = app.ui.settings_page.viewer.clone() else {
        return;
    };
    let size = vec2(sk.n("library_viewer_w"), sk.n("library_viewer_h"));
    let id = question::child_id(parent, "viewer");
    let (title, heading, text, delete) = match &v {
        Viewer::Legal { title, text } => (title.clone(), None, text.clone(), false),
        Viewer::Crashes { files, text } => (
            "Crash reports".to_string(),
            Some(consent::viewer_heading(files.len())),
            text.clone(),
            true,
        ),
    };
    let (out, answer) = question::modal(ctx, sk, id, bounds, size, &title, escape, |ui| {
        if let Some(h) = &heading {
            hint(ui, sk, h);
        }
        let foot = sk.n("control_h") + sk.n("gap_l") + sk.n("gap_s");
        egui::ScrollArea::vertical()
            .id_salt("viewer-text")
            .max_height(ui.available_height() - foot)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(
                    RichText::new(&text)
                        .font(egui::FontId::monospace(sk.n("font_body")))
                        .color(sk.c("text")),
                );
            });
        let choices: &[question::Choice<'_>] = if delete {
            &[("Close", Tone::Ghost), ("Delete these", Tone::Danger)]
        } else {
            &[("Close", Tone::Ghost)]
        };
        question::buttons(ui, sk, choices)
    });
    match answer.flatten() {
        Some(1) => {
            if let Viewer::Crashes { files, .. } = v {
                for f in &files {
                    harvest::discard(f);
                }
            }
            app.ui.settings_page.crash_pending = 0;
            app.ui.settings_page.viewer = None;
        }
        Some(_) => app.ui.settings_page.viewer = None,
        None if out.close => app.ui.settings_page.viewer = None,
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_legal_texts_and_counts_read_like_2_3_7() {
        assert!(LICENSE.contains("GNU GENERAL PUBLIC LICENSE"));
        assert_eq!(
            missing_text("THIRD-PARTY-NOTICES.md"),
            "THIRD-PARTY-NOTICES.md could not be read from this build.\n\nThe current terms are always available from the project page."
        );
        let notices = NOTICES.unwrap_or_default();
        assert!(notices.starts_with("# Third-party notices"));
        for shipped in ["| egui |", "| eframe |", "| windows |", "| image |"] {
            assert!(notices.contains(shipped), "{shipped} is not listed");
        }
        assert_eq!(waiting(0), "none");
        assert_eq!(waiting(1), "1 report");
        assert_eq!(waiting(3), "3 reports");
    }

    #[test]
    fn the_contact_is_the_project_mailbox() {
        assert_eq!(CONTACT_EMAIL, "macronaut.app@gmail.com");
        assert_eq!(CONTACT_MAILTO, "mailto:macronaut.app@gmail.com");
    }
}
