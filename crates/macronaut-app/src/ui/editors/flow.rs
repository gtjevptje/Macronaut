// SPDX-License-Identifier: GPL-3.0-or-later
//! The editors of the nodes that steer a run rather than act: Wait (2.8),
//! If / Else (2.15), Loop (2.17), Go to (2.18), End and Start (2.19), Set
//! variable and Label (2.20), and the comment box and old wired notes
//! (2.21, 2.25).

use super::Ed;
use super::condition;
use super::duration::DurationField;
use super::shell::{card, hint, indented, row};
use super::widgets::{int, multiline, name_combo};
use crate::ui::icons;
use crate::ui::kit::{self, Skin};
use egui::{Sense, Ui, vec2};
use macronaut_core::script::{Kind, LoopMode, Node};
use macronaut_core::vars::SetOp;

/// The Loop modes, in the order of the Mode choice.
const LOOP_MODES: [(LoopMode, &str); 4] = [
    (LoopMode::RepeatN, "Repeat N times"),
    (LoopMode::While, "While condition true"),
    (LoopMode::Until, "Until condition true"),
    (LoopMode::Forever, "Forever"),
];

/// The form of every node that is not a pointer, keyboard or detect step.
pub fn form(ui: &mut Ui, ed: &mut Ed, node: &mut Node) {
    let sk = ed.sk;
    let combo = sk.n("editors_combo_w");
    match &mut node.kind {
        Kind::Wait(w) => {
            card(ui, sk, "Wait", None, |ui| {
                row(ui, sk, "Wait duration", |ui| {
                    DurationField::new(&mut w.ms, 0.0, 600_000.0)
                        .width(sk.n("editors_dur_w"))
                        .show(ui, sk);
                });
            });
        }
        Kind::If(i) => {
            card(ui, sk, "Check", None, |ui| {
                condition::editor(ui, ed, &mut i.condition, true);
            });
            legend(ui, sk);
        }
        Kind::Loop(l) => {
            card(ui, sk, "Loop", None, |ui| {
                row(ui, sk, "Mode", |ui| {
                    let names: Vec<String> = LOOP_MODES.iter().map(|m| m.1.to_string()).collect();
                    let mut i = LOOP_MODES.iter().position(|m| m.0 == l.mode).unwrap_or(0);
                    if kit::dropdown(ui, sk, "loop-mode", &mut i, &names, combo).changed() {
                        l.mode = LOOP_MODES[i].0;
                    }
                });
                if l.mode == LoopMode::RepeatN {
                    row(ui, sk, "Repeat count", |ui| {
                        int(
                            ui,
                            sk,
                            &mut l.count,
                            1.0,
                            1_000_000.0,
                            sk.n("editors_num_w"),
                            "",
                        );
                        kit::unit(ui, sk, "times");
                    });
                }
                row(ui, sk, "Safety cap", |ui| {
                    int(
                        ui,
                        sk,
                        &mut l.max_iters,
                        1.0,
                        100_000_000.0,
                        sk.n("editors_dur_w"),
                        "The most passes the loop makes, whatever its mode.",
                    );
                    kit::unit(ui, sk, "max iterations");
                });
            });
            if matches!(l.mode, LoopMode::While | LoopMode::Until) {
                card(
                    ui,
                    sk,
                    "Condition",
                    Some("Checked before every pass, instantly."),
                    |ui| condition::editor(ui, ed, &mut l.condition, false),
                );
            }
        }
        Kind::Goto(g) => {
            card(ui, sk, "Go to node", None, |ui| {
                hint(
                    ui,
                    sk,
                    "Jump to a node by its name. Give the target node a name first (the Name field of its editor).",
                );
                row(ui, sk, "Go to node", |ui| {
                    name_combo(ui, sk, "goto-target", &mut g.target, ed.names, combo);
                });
                if ed.names.is_empty() {
                    warning(
                        ui,
                        sk,
                        "No named nodes yet — name a node first, then pick it here.",
                    );
                }
            });
        }
        Kind::SetVar(s) => {
            card(ui, sk, "Variable", None, |ui| {
                hint(
                    ui,
                    sk,
                    "Keeps a number or text under a name. Use it as {name} in a Type or Wait, or check it with an If or Loop (Condition: Variable).",
                );
                row(ui, sk, "Variable", |ui| {
                    kit::text_field(ui, sk, &mut s.var, combo, "Variable name");
                });
                row(ui, sk, "Operation", |ui| {
                    let ops = [
                        (SetOp::Set, "Set to"),
                        (SetOp::Add, "Add"),
                        (SetOp::Sub, "Subtract"),
                        (SetOp::Mul, "Multiply by"),
                        (SetOp::Div, "Divide by"),
                    ];
                    let names: Vec<String> = ops.iter().map(|o| o.1.to_string()).collect();
                    let mut i = ops.iter().position(|o| o.0 == s.op).unwrap_or(0);
                    if kit::dropdown(ui, sk, "setvar-op", &mut i, &names, combo).changed() {
                        s.op = ops[i].0;
                    }
                });
                row(ui, sk, "Value", |ui| {
                    kit::text_field(ui, sk, &mut s.value, combo, "A value, or {name}");
                });
            });
        }
        Kind::Label => card(ui, sk, "Label", None, |ui| {
            hint(ui, sk, "A place a Go to can jump to by its name.");
        }),
        Kind::End => card(ui, sk, "End", None, |ui| {
            hint(ui, sk, "Ends the run here. Its only setting is its name.");
        }),
        Kind::Start => card(ui, sk, "Start", None, |ui| {
            hint(
                ui,
                sk,
                "Where the run begins. Its only setting is its name.",
            );
        }),
        Kind::Frame(f) => comment_text(ui, ed, &mut f.text),
        Kind::Note(n) => comment_text(ui, ed, &mut n.text),
        _ => {}
    }
}

/// The comment box's text: the first line is the title, the rest a note
/// inside the box.
fn comment_text(ui: &mut Ui, ed: &mut Ed, text: &mut String) {
    let sk = ed.sk;
    hint(
        ui,
        sk,
        "First line is the title; the rest is a note inside the box:",
    );
    let w = ui.available_width();
    let r = multiline(
        ui,
        sk,
        text,
        w,
        sk.n("editors_comment_rows") as usize,
        sk.n("editors_comment_rows") as usize,
    );
    ed.st.multiline_focus = r.has_focus();
}

/// The branch legend under If / Else: a tick for true, a cross for false.
fn legend(ui: &mut Ui, sk: Skin) {
    for (icon, colour, word, rest) in [
        (
            icons::check as icons::Icon,
            sk.d.fixed("port_true"),
            "true",
            " — taken when the check holds",
        ),
        (
            icons::cross,
            sk.d.fixed("port_false"),
            "false",
            " — taken when it doesn't, or times out",
        ),
    ] {
        indented(ui, sk, |ui| {
            ui.spacing_mut().item_spacing.x = sk.n("gap_xs");
            let (r, _) = ui.allocate_exact_size(vec2(sk.n("icon"), sk.n("icon")), Sense::hover());
            icon(ui.painter(), r, colour);
            ui.label(
                egui::RichText::new(word)
                    .font(sk.bold(sk.n("font_control")))
                    .color(colour),
            );
            ui.label(
                egui::RichText::new(rest)
                    .font(sk.font(sk.n("font_control")))
                    .color(sk.c("muted")),
            );
        });
    }
}

/// An amber line with a warning mark.
pub fn warning(ui: &mut Ui, sk: Skin, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        let (r, _) = ui.allocate_exact_size(vec2(sk.n("icon"), sk.n("icon")), Sense::hover());
        icons::warning(ui.painter(), r, sk.c("amber"));
        ui.label(
            egui::RichText::new(text)
                .font(sk.font(sk.n("font_body")))
                .color(sk.c("amber")),
        );
    });
}
