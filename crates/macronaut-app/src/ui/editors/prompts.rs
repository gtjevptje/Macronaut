// SPDX-License-Identifier: GPL-3.0-or-later
//! The two quick prompts of the canvas menu: a node's name,
//! and its Delay before. Small panels in the editors' frame; OK or Enter
//! writes, Cancel, Escape or a click outside leaves the node alone.

use super::duration::DurationField;
use super::shell::{self, Choice, row};
use crate::app::App;
use crate::ui::kit::{self, Skin};
use crate::ui::overlay::Overlay;
use egui::{Context, Id, Key, Rect};

/// Which prompt is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// "Name node".
    Name,
    /// "Delay before".
    Delay,
}

/// The value being typed into a prompt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prompt {
    /// The node it was opened on; another node starts afresh.
    pub node: String,
    /// The name being typed.
    pub name: String,
    /// The delay being set, in ms.
    pub delay_ms: f64,
    /// The prompt was open last frame.
    pub live: bool,
}

/// The prompt `ask` for node `node_id` over `bounds`.
#[allow(clippy::too_many_arguments)]
pub fn show(
    app: &mut App,
    ctx: &Context,
    sk: Skin,
    id: Id,
    open: bool,
    bounds: Rect,
    node_id: &str,
    ask: Ask,
) {
    let Some(node) = app.script.node(node_id) else {
        if open {
            app.ui.overlay = Overlay::None;
        }
        return;
    };
    let p = &mut app.ui.editor.prompt;
    let fresh = open && (!p.live || p.node != node_id);
    if fresh {
        *p = Prompt {
            node: node_id.to_string(),
            name: node.name.clone(),
            delay_ms: node.delay_ms,
            live: true,
        };
    }
    let (title, label) = match ask {
        Ask::Name => (
            "Name node",
            "Node name (lets a Go to / error-recovery jump here):",
        ),
        Ask::Delay => (
            "Delay before",
            "Pause before this node runs (milliseconds):",
        ),
    };
    let mut choice = None;
    let out = shell::frame(
        ctx,
        sk,
        id,
        open,
        bounds,
        sk.n("editors_prompt_w"),
        title,
        None,
        |ui| {
            shell::hint(ui, sk, label);
            match ask {
                Ask::Name => {
                    let w = ui.available_width();
                    let r = kit::text_field(ui, sk, &mut p.name, w, "Node name");
                    if fresh {
                        r.request_focus();
                    }
                }
                Ask::Delay => row(ui, sk, "Delay before", |ui| {
                    DurationField::new(&mut p.delay_ms, 0.0, 600_000.0)
                        .width(sk.n("editors_dur_w"))
                        .show(ui, sk);
                }),
            }
        },
        |ui| choice = shell::footer(ui, sk, None, "OK"),
    );
    if !open {
        return;
    }
    if ctx.input(|i| i.key_pressed(Key::Enter)) && choice.is_none() {
        choice = Some(Choice::Ok);
    }
    if out.close && choice.is_none() {
        choice = Some(Choice::Cancel);
    }
    let Some(choice) = choice else { return };
    let value = app.ui.editor.prompt.clone();
    if choice == Choice::Ok
        && let Some(n) = app.script.node_mut(node_id)
    {
        match ask {
            Ask::Name => n.name = value.name.trim().to_string(),
            Ask::Delay => n.delay_ms = value.delay_ms.round().max(0.0),
        }
        app.dirty = true;
    }
    app.ui.editor.prompt.live = false;
    app.ui.overlay = Overlay::None;
}
