// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything that opens over the window: the Settings & Stats drawer, the
//! Library, Node settings, a node's editor, Help and questions. Each
//! renders through the kit's panel or drawer, so it dims the window, slides,
//! and closes on Escape or a click outside.

use crate::app::App;
use crate::ui::kit::{self, Button, Skin, Tone};
use egui::{Context, Id, Rect, vec2};

/// What is open over the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Overlay {
    /// Nothing; the window itself has the pointer.
    #[default]
    None,
    /// The Settings & Stats drawer (the gear).
    Settings,
    /// The script library.
    Library,
    /// Delays, time-outs and error handling across the whole script.
    NodeSettings,
    /// The editor of the node with this id.
    NodeEditor(String),
    /// The "Name node" prompt of the node with this id.
    NodeName(String),
    /// The "Delay before" prompt of the node with this id.
    NodeDelay(String),
    /// The canvas gestures and keys.
    Help,
    /// A yes-or-no question.
    Confirm(Confirm),
    /// Save, Discard or Cancel before leaving a script with unsaved changes.
    Unsaved(Leave),
}

/// What waits on the unsaved-changes question.
#[derive(Clone, Debug, PartialEq)]
pub enum Leave {
    /// Closing the window.
    Quit,
    /// Opening another script.
    Open(std::path::PathBuf),
    /// Putting scripts merged in the Library on the canvas.
    Merged(Box<macronaut_core::script::Script>),
}

/// A question with one confirming answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirm {
    /// The panel title.
    pub title: String,
    /// The question.
    pub message: String,
    /// The label of the confirming button.
    pub yes: String,
    /// The label of the button that answers no.
    pub no: String,
    /// What happens on yes.
    pub action: ConfirmAction,
}

/// What a confirmed question does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    /// Clear the canvas.
    ClearScript,
    /// Put the unsaved script of the last session back on the canvas.
    RecoverScript,
}

impl Confirm {
    /// The Clear button's question, in 2.3.7's words.
    pub fn clear_script() -> Confirm {
        Confirm {
            title: "Clear Script".into(),
            message: "Delete all nodes?".into(),
            yes: "Yes".into(),
            no: "No".into(),
            action: ConfirmAction::ClearScript,
        }
    }
}

/// Draws the open overlay (or the one sliding out) over `bounds`, the
/// window below the title bar, and applies what the user chose in it.
pub fn show(app: &mut App, ctx: &Context, sk: Skin, bounds: Rect) {
    let open = app.ui.overlay != Overlay::None;
    let shown = if open {
        app.ui.overlay.clone()
    } else {
        app.ui.overlay_last.clone()
    };
    let id = Id::unique("macronaut-overlay");
    let mut confirmed = None;
    let mut cancelled = false;
    let out = match &shown {
        Overlay::None => return,
        Overlay::Settings => {
            crate::ui::settings::show(app, ctx, sk, id.with("settings"), open, bounds)
        }
        Overlay::Library => {
            crate::ui::library::show(app, ctx, sk, id.with("library"), open, bounds)
        }
        Overlay::NodeSettings => {
            crate::ui::editors::node_settings::show(
                app,
                ctx,
                sk,
                id.with("node-settings"),
                open,
                bounds,
            );
            kit::Outcome::default()
        }
        Overlay::NodeEditor(node) => {
            crate::ui::editors::node_editor(app, ctx, sk, id.with("node"), open, bounds, node);
            kit::Outcome::default()
        }
        Overlay::NodeName(node) => {
            let ask = crate::ui::editors::prompts::Ask::Name;
            crate::ui::editors::prompts::show(
                app,
                ctx,
                sk,
                id.with("name"),
                open,
                bounds,
                node,
                ask,
            );
            kit::Outcome::default()
        }
        Overlay::NodeDelay(node) => {
            let ask = crate::ui::editors::prompts::Ask::Delay;
            crate::ui::editors::prompts::show(
                app,
                ctx,
                sk,
                id.with("delay"),
                open,
                bounds,
                node,
                ask,
            );
            kit::Outcome::default()
        }
        Overlay::Help => {
            let hotkey = app.hotkey_label();
            crate::ui::help::show(ctx, sk, id.with("help"), open, bounds, &hotkey)
        }
        Overlay::Unsaved(leave) => {
            crate::ui::unsaved::show(app, ctx, sk, id.with("unsaved"), open, bounds, leave)
        }
        Overlay::Confirm(q) => {
            // The recovery question runs to three paragraphs.
            let small = match q.action {
                ConfirmAction::RecoverScript => crate::ui::question::fit(ctx, sk, &q.message),
                ConfirmAction::ClearScript => vec2(sk.n("confirm_w"), sk.n("confirm_h")),
            };
            kit::panel(
                ctx,
                sk,
                id.with("confirm"),
                open,
                bounds,
                small,
                &q.title,
                |ui| {
                    ui.label(
                        egui::RichText::new(&q.message)
                            .font(sk.font(sk.n("font_control")))
                            .color(sk.c("text")),
                    );
                    ui.add_space(sk.n("gap_l"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
                        // Recovery is a plain Yes / No;
                        // clearing is destructive.
                        let tone = match q.action {
                            ConfirmAction::RecoverScript => Tone::Primary,
                            ConfirmAction::ClearScript => Tone::Danger,
                        };
                        if Button::new(&q.yes).tone(tone).show(ui, sk).clicked() {
                            confirmed = Some(q.action);
                        }
                        if Button::new(&q.no).show(ui, sk).clicked() {
                            cancelled = true;
                        }
                    });
                },
            )
        }
    };
    if let Some(action) = confirmed {
        match action {
            ConfirmAction::ClearScript => app.clear_script(),
            ConfirmAction::RecoverScript => crate::store::accept_recovery(app),
        }
        app.ui.overlay = Overlay::None;
    } else if (out.close || cancelled) && open {
        app.ui.overlay = Overlay::None;
    }
}
