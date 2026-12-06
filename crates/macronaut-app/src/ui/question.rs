// SPDX-License-Identifier: GPL-3.0-or-later
//! Small questions drawn over the window or over another overlay: the
//! unsaved-changes prompt, the delete confirmation of the Library, the
//! hotkey capture of Settings. A question over another overlay keeps that
//! overlay open behind it; the caller takes Escape away from the overlay
//! first (see [`take_escape`]) so one press closes only the question.

use crate::ui::kit::{self, Button, Outcome, Skin, Tone};
use egui::{Align, Context, Id, Key, LayerId, Layout, Modifiers, Order, Rect, RichText, Ui, Vec2};

/// One button of a question: its label and its tone.
pub type Choice<'a> = (&'a str, Tone);

/// Removes this frame's Escape press so the overlay under a question does
/// not see it; returns whether there was one. Call it before drawing the
/// overlay, only while the question is up.
pub fn take_escape(ctx: &Context) -> bool {
    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
}

/// A question panel of `size` over `bounds`, kept above every other
/// overlay. `escape` is an Escape press taken from the overlay underneath;
/// it closes the question like the cross does. Returns the panel's outcome
/// and what `add` returned.
#[allow(clippy::too_many_arguments)]
pub fn modal<R>(
    ctx: &Context,
    sk: Skin,
    id: Id,
    bounds: Rect,
    size: Vec2,
    title: &str,
    escape: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> (Outcome, Option<R>) {
    ctx.move_to_top(LayerId::new(Order::Foreground, id));
    let mut result = None;
    let mut out = kit::panel(ctx, sk, id, true, bounds, size, title, |ui| {
        result = Some(add(ui));
    });
    out.close |= escape;
    (out, result)
}

/// The question's text, in the control font.
pub fn message(ui: &mut Ui, sk: Skin, text: &str) {
    ui.label(
        RichText::new(text)
            .font(sk.font(sk.n("font_control")))
            .color(sk.c("text")),
    );
}

/// A right-aligned row of buttons, the first one right-most (the default
/// answer sits where the eye ends). Returns the index of the one clicked.
pub fn buttons(ui: &mut Ui, sk: Skin, choices: &[Choice<'_>]) -> Option<usize> {
    let mut hit = None;
    ui.add_space(sk.n("gap_l"));
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        for (i, (label, tone)) in choices.iter().enumerate() {
            if Button::new(label).tone(*tone).show(ui, sk).clicked() {
                hit = Some(i);
            }
        }
    });
    hit
}

/// The size of a small question: the confirmation size of the theme.
pub fn small(sk: Skin) -> Vec2 {
    egui::vec2(sk.n("confirm_w"), sk.n("confirm_h"))
}

/// The size of a question of the usual width that says `text`: the
/// confirmation height grown by every line the text wraps or breaks onto,
/// so the buttons are never cut off.
pub fn fit(ctx: &Context, sk: Skin, text: &str) -> Vec2 {
    let width = sk.n("library_question_w");
    let wrap = width - 2.0 * sk.n("gap_l");
    let font = sk.font(sk.n("font_control"));
    let colour = sk.c("text");
    let (all, one) = ctx.fonts_mut(|f| {
        let all = f
            .layout(text.to_owned(), font.clone(), colour, wrap)
            .size()
            .y;
        let one = f.layout_no_wrap("X".to_owned(), font, colour).size().y;
        (all, one)
    });
    egui::vec2(width, sk.n("confirm_h") + (all - one).max(0.0))
}

/// The id of a question drawn over the overlay `parent`.
pub fn child_id(parent: Id, name: &str) -> Id {
    parent.with("question").with(name)
}
