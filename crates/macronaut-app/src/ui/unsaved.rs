// SPDX-License-Identifier: GPL-3.0-or-later
//! Save, Discard or Cancel: asked before a script with unsaved changes is
//! left, by closing the window or by opening another script.

use crate::app::App;
use crate::ui::kit::{self, Outcome, Skin, Tone};
use crate::ui::overlay::{Leave, Overlay};
use crate::ui::question;
use egui::{Context, Id, Rect};

/// The question's text for this way of leaving.
pub fn message(name: &str, leave: &Leave) -> String {
    let what = match leave {
        Leave::Quit => "closing Macronaut",
        Leave::Open(_) | Leave::Merged(_) => "opening another script",
    };
    format!("“{name}” has changes that are not saved. Save them before {what}?")
}

/// Draws the question and carries out the answer: Save saves and then
/// leaves (and stays when the save failed), Discard leaves, Cancel stays.
pub fn show(
    app: &mut App,
    ctx: &Context,
    sk: Skin,
    id: Id,
    open: bool,
    bounds: Rect,
    leave: &Leave,
) -> Outcome {
    let text = message(&app.name, leave);
    let mut answer = None;
    let size = question::fit(ctx, sk, &text);
    let out = kit::panel(ctx, sk, id, open, bounds, size, "Unsaved changes", |ui| {
        question::message(ui, sk, &text);
        answer = question::buttons(
            ui,
            sk,
            &[
                ("Save", Tone::Primary),
                ("Discard", Tone::Danger),
                ("Cancel", Tone::Ghost),
            ],
        );
    });
    if !open {
        return out;
    }
    let now = ctx.input(|i| i.time);
    match answer {
        Some(0) => {
            if crate::store::save(app, now) {
                app.ui.overlay = Overlay::None;
                crate::store::leave(app, ctx, leave);
            }
        }
        Some(1) => {
            app.ui.overlay = Overlay::None;
            crate::store::leave(app, ctx, leave);
        }
        Some(_) => app.ui.overlay = Overlay::None,
        None => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_names_the_script_and_the_way_out() {
        assert_eq!(
            message("Farm", &Leave::Quit),
            "“Farm” has changes that are not saved. Save them before closing Macronaut?"
        );
        assert!(
            message("Farm", &Leave::Open("x.json".into())).ends_with("opening another script?")
        );
    }
}
