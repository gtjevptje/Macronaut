// SPDX-License-Identifier: GPL-3.0-or-later
//! Error handling, as a block at the foot of every step that
//! acts: retries, the pause between them, and what to do if it still
//! fails. Folded to one summary line until it is opened, so a Click editor
//! stays short. An untouched block leaves the node without an error plan.

use super::Ed;
use super::shell::{hint, indented, row};
use super::widgets::{dec, int, name_combo};
use crate::ui::icons;
use crate::ui::kit::{self, Skin};
use egui::{Sense, Ui, vec2};
use macronaut_core::script::{ErrorMode, Node, OnError};

/// The "If it still fails" choices, in order.
const MODES: [(ErrorMode, &str); 3] = [
    (ErrorMode::Stop, "Stop the whole run"),
    (ErrorMode::Skip, "Skip & continue"),
    (ErrorMode::Goto, "Jump to a named node"),
];

/// The one line the folded block shows: "Stop the whole run",
/// "2 retries, 0.5 s apart, then skip & continue".
pub fn summary(e: &OnError) -> String {
    let then = MODES
        .iter()
        .find(|m| m.0 == e.mode)
        .map_or("Stop the whole run", |m| m.1);
    let then = match e.mode {
        ErrorMode::Goto if !e.goto.is_empty() => format!("Jump to “{}”", e.goto),
        _ => then.to_string(),
    };
    if e.retries == 0 {
        return then;
    }
    let tries = if e.retries == 1 { "retry" } else { "retries" };
    format!(
        "{} {tries}, {} s apart, then {}",
        e.retries,
        macronaut_core::summary::short_num(e.retry_delay_s),
        lower_first(&then)
    )
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The error-handling block of a step's editor.
pub fn block(ui: &mut Ui, ed: &mut Ed, node: &mut Node) {
    let sk = ed.sk;
    let shown = node.on_error.clone().unwrap_or_default();
    let detect = node
        .kind
        .ports()
        .contains(&macronaut_core::script::Port::Error);
    kit::card(ui, sk, |ui| {
        let head = ui.horizontal(|ui| {
            ui.set_height(sk.n("control_h"));
            ui.spacing_mut().item_spacing.x = sk.n("gap_s");
            let (r, _) =
                ui.allocate_exact_size(vec2(sk.n("icon"), sk.n("control_h")), Sense::hover());
            icons::warning(
                ui.painter(),
                icons::square_in(r, sk.n("icon")),
                sk.d.fixed("retry_badge"),
            );
            kit::section_header(ui, sk, "Error handling");
            ui.label(
                egui::RichText::new(summary(&shown))
                    .font(sk.font(sk.n("font_body")))
                    .color(sk.c("muted")),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (r, _) =
                    ui.allocate_exact_size(vec2(sk.n("icon"), sk.n("control_h")), Sense::hover());
                let chevron = if ed.st.errors_open {
                    icons::chevron_up
                } else {
                    icons::chevron_down
                };
                chevron(
                    ui.painter(),
                    icons::square_in(r, sk.n("icon_small")),
                    sk.c("muted"),
                );
            });
        });
        let toggle = ui
            .interact(
                head.response.rect,
                ui.scope_id().with("on-error-head"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if toggle.clicked() {
            ed.st.errors_open = !ed.st.errors_open;
        }
        if !ed.st.errors_open {
            return;
        }
        let mut e = shown.clone();
        fields(ui, sk, ed.names, &mut e);
        if detect {
            hint(
                ui,
                sk,
                "Tip: connecting this step's red error port to another node overrides this and routes failures there visually.",
            );
        }
        if e != shown {
            node.on_error = Some(e);
        }
    });
}

/// The rows of the open block.
fn fields(ui: &mut Ui, sk: Skin, names: &[String], e: &mut OnError) {
    row(ui, sk, "Retry attempts", |ui| {
        int(
            ui,
            sk,
            &mut e.retries,
            0.0,
            100.0,
            sk.n("editors_small_w"),
            "",
        );
    });
    row(ui, sk, "Delay between", |ui| {
        dec(
            ui,
            sk,
            &mut e.retry_delay_s,
            (0.0, 60.0, 0.1, 2),
            sk.n("editors_small_w"),
            " s",
            None,
            "",
        );
    });
    row(ui, sk, "If it still fails", |ui| {
        let names_m: Vec<String> = MODES.iter().map(|m| m.1.to_string()).collect();
        let mut i = MODES.iter().position(|m| m.0 == e.mode).unwrap_or(0);
        if kit::dropdown(
            ui,
            sk,
            "on-error-mode",
            &mut i,
            &names_m,
            sk.n("editors_combo_w"),
        )
        .changed()
        {
            e.mode = MODES[i].0;
        }
    });
    if e.mode == ErrorMode::Goto {
        row(ui, sk, "Recovery node", |ui| {
            name_combo(
                ui,
                sk,
                "on-error-goto",
                &mut e.goto,
                names,
                sk.n("editors_combo_w"),
            );
        });
        if names.is_empty() {
            indented(ui, sk, |ui| {
                super::flow::warning(ui, sk, "No named nodes yet — name a node first.");
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folded_line_says_what_happens() {
        assert_eq!(summary(&OnError::default()), "Stop the whole run");
        let e = OnError {
            retries: 2,
            retry_delay_s: 0.5,
            mode: ErrorMode::Skip,
            goto: String::new(),
        };
        assert_eq!(summary(&e), "2 retries, 0.5 s apart, then skip & continue");
        let e = OnError {
            retries: 1,
            mode: ErrorMode::Goto,
            goto: "retry".into(),
            ..Default::default()
        };
        assert_eq!(summary(&e), "1 retry, 0.5 s apart, then jump to “retry”");
    }
}
