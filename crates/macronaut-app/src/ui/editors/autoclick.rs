// SPDX-License-Identifier: GPL-3.0-or-later
//! The Auto-click editor: the node the auto-clicker builds,
//! edited on the canvas. Every field it does not show (randomise, human
//! mode, jitter, region, the image wait) is carried through untouched,
//! which the working copy does by itself.

use super::Ed;
use super::PointField;
use super::shell::{card, row};
use super::widgets::{dec, int, pick_button};
use crate::ui::kit;
use egui::Ui;
use macronaut_core::script::{AutoClick, Button, ClickType, Kind};

/// The form of an Auto-click.
pub fn form(ui: &mut Ui, ed: &mut Ed, kind: &mut Kind) {
    let Kind::AutoClick(a) = kind else {
        return;
    };
    let sk = ed.sk;
    let combo = sk.n("editors_combo_w");
    let num = sk.n("editors_num_w");
    card(ui, sk, "Click", None, |ui| {
        row(ui, sk, "Button", |ui| {
            let opts = ["Left".to_string(), "Right".into(), "Middle".into()];
            let mut i = match a.button {
                Button::Right => 1,
                Button::Middle => 2,
                _ => 0,
            };
            // Back and Forward are not offered here, as in 2.3.7; a node
            // that has one keeps it until another button is chosen.
            if kit::dropdown(ui, sk, "ac-button", &mut i, &opts, combo).changed() {
                a.button = [Button::Left, Button::Right, Button::Middle][i];
            }
        });
        row(ui, sk, "Type", |ui| {
            let opts = ["Single".to_string(), "Double".into(), "Hold".into()];
            let types = [ClickType::Single, ClickType::Double, ClickType::Hold];
            let mut i = types.iter().position(|t| *t == a.click_type).unwrap_or(0);
            if kit::dropdown(ui, sk, "ac-type", &mut i, &opts, combo).changed() {
                a.click_type = types[i];
            }
        });
        if a.click_type == ClickType::Hold {
            row(ui, sk, "Hold for", |ui| {
                dec(
                    ui,
                    sk,
                    &mut a.hold_duration_ms,
                    (1.0, 60_000.0, 1.0, 0),
                    num,
                    "",
                    None,
                    "",
                );
                kit::unit(ui, sk, "ms");
            });
        }
    });
    card(ui, sk, "Rate", None, |ui| {
        super::shell::indented(ui, sk, |ui| {
            if kit::checkbox(ui, sk, &mut a.max_speed, "As fast as possible", true).changed() {
                rate_changed(a);
            }
        });
        if !a.max_speed {
            row(ui, sk, "Every", |ui| {
                if dec(
                    ui,
                    sk,
                    &mut a.interval_ms,
                    (1.0, 600_000.0, 1.0, 0),
                    num,
                    "",
                    None,
                    "",
                ) {
                    rate_changed(a);
                }
                kit::unit(ui, sk, "ms");
            });
        }
    });
    card(ui, sk, "Where", None, |ui| {
        row(ui, sk, "Click", |ui| {
            let opts = [
                "Wherever the cursor is".to_string(),
                "At a fixed point".into(),
            ];
            let mut i = usize::from(a.use_fixed);
            if kit::dropdown(ui, sk, "ac-where", &mut i, &opts, combo).changed() {
                a.use_fixed = i == 1;
            }
        });
        if a.use_fixed {
            row(ui, sk, "Position", |ui| {
                kit::unit(ui, sk, "X");
                int(ui, sk, &mut a.fixed_x, -32_000.0, 32_000.0, num, "");
                kit::unit(ui, sk, "Y");
                int(ui, sk, &mut a.fixed_y, -32_000.0, 32_000.0, num, "");
                let req = super::ScreenRequest::PickPoint {
                    node: ed.id.to_string(),
                    field: PointField::Fixed,
                };
                pick_button(ui, ed, "Pick position", req, "Pick the point to click at.");
            });
        }
    });
    card(ui, sk, "Stop", None, |ui| {
        row(ui, sk, "Stop", |ui| {
            let opts = [
                "Only when I stop it".to_string(),
                "After a number of clicks".into(),
                "After a length of time".into(),
            ];
            let mut i = if a.click_limit > 0 {
                1
            } else if a.stop_after_secs > 0.0 {
                2
            } else {
                0
            };
            if kit::dropdown(ui, sk, "ac-stop", &mut i, &opts, combo).changed() {
                // The other limit is cleared, as 2.3.7 wrote it.
                match i {
                    1 => (a.click_limit, a.stop_after_secs) = (100, 0.0),
                    2 => (a.click_limit, a.stop_after_secs) = (0, 30.0),
                    _ => (a.click_limit, a.stop_after_secs) = (0, 0.0),
                }
            }
        });
        if a.click_limit > 0 {
            super::shell::indented(ui, sk, |ui| {
                int(
                    ui,
                    sk,
                    &mut a.click_limit,
                    1.0,
                    10_000_000.0,
                    combo / 2.0,
                    "",
                );
                kit::unit(ui, sk, "clicks");
            });
        } else if a.stop_after_secs > 0.0 {
            super::shell::indented(ui, sk, |ui| {
                dec(
                    ui,
                    sk,
                    &mut a.stop_after_secs,
                    (0.5, 86_400.0, 1.0, 1),
                    combo / 2.0,
                    "",
                    None,
                    "",
                );
                kit::unit(ui, sk, "s");
            });
        }
    });
    card(ui, sk, "Only click while…", None, |ui| {
        super::shell::indented(ui, sk, |ui| {
            kit::checkbox(
                ui,
                sk,
                &mut a.pause_on_focus,
                "a window with this in its title is in front",
                true,
            );
        });
        if a.pause_on_focus {
            super::shell::indented(ui, sk, |ui| {
                kit::text_field(
                    ui,
                    sk,
                    &mut a.focus_window,
                    combo,
                    "part of the window title",
                );
            });
        }
    });
}

/// The rate the node shows follows the interval that runs. The interval
/// itself is kept under "As fast as possible", so unticking it brings the
/// old rate back.
fn rate_changed(a: &mut AutoClick) {
    if a.max_speed {
        a.cps = 0.0;
    } else if a.interval_ms > 0.0 {
        a.cps = 1000.0 / a.interval_ms;
    }
}
