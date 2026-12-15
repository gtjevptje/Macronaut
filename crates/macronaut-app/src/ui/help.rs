// SPDX-License-Identifier: GPL-3.0-or-later
//! Help: how scripts work, in the words of 2.3.7's help box, plus the
//! auto-clicker drawer of the one window and the canvas gestures.

use crate::ui::kit::{self, Outcome, Skin};
use egui::{Color32, Context, Id, Rect, Sense, TextFormat, Ui, pos2, text::LayoutJob, vec2};

/// One block of the help text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// A section heading.
    Heading(&'static str),
    /// A paragraph; `**` toggles bold.
    Para(&'static str),
    /// A bulleted line; `**` toggles bold.
    Bullet(&'static str),
}

/// The text, top to bottom. `{hotkey}` is replaced by the Start / Stop key.
pub const TEXT: &[Block] = &[
    Block::Heading("What a step is"),
    Block::Para(
        "A **step** is one thing Macronaut does: click, press a key, type text, scroll, drag, or wait. \
         Each step is a box on the canvas. Double-click a box to change it.",
    ),
    Block::Heading("How wires set the order"),
    Block::Para(
        "Scripts run from the **Start** box along the wires. Drag from the dot on the right of a box to \
         the left edge of the next one. The step you wire next runs next, so changing the order means \
         moving a wire. A box with no wire leaving it ends the script.",
    ),
    Block::Heading("How a Loop works"),
    Block::Para(
        "A **Loop** box repeats whatever hangs off its **body** port. Wire the last step of the body back \
         into the Loop box to close the circle. When the Loop has repeated enough it leaves through its \
         **done** port.",
    ),
    Block::Bullet("**Repeat N times**: a fixed count."),
    Block::Bullet("**While / Until**: keeps going as long as (or until) a condition holds."),
    Block::Bullet("**Forever**: until you press the stop key."),
    Block::Para("Every Loop has a safety cap on iterations, so a mistake cannot run for ever."),
    Block::Heading("Detect steps: found and not found"),
    Block::Para(
        "A **detect** step reacts to the screen. It looks for an **image** (a picture you captured), some \
         **text** (read from a region), or a **pixel** of a given colour at a given spot.",
    ),
    Block::Bullet("If it is found, the script carries on through the normal **out** port."),
    Block::Bullet(
        "If it is not found within the time limit, the script leaves through the **error** port (the one \
         marked with a warning sign). Wire that port to whatever should happen instead, for example a \
         Wait and then back to the detect step to try again.",
    ),
    Block::Bullet("If nothing is wired to the error port, the script stops there."),
    Block::Para(
        "Put a detect step at the top of a Loop and the Loop reacts to what is on the screen instead of \
         running blind.",
    ),
    Block::Heading("Starter scripts"),
    Block::Para(
        "Open the script library to find the two starter scripts that come with Macronaut: \
         **Auto-clicker** and **Idle movement**, which keeps a game from kicking you for being away. \
         Open one to see how its boxes and wires are laid out, then copy it and change it to suit you.",
    ),
    Block::Heading("The auto-clicker"),
    Block::Para(
        "The **Auto-clicker** at the foot of the left column clicks for you without a script. Click it to \
         open its drawer, set the interval and where to click, and press **Start**. While the drawer is \
         open, {hotkey} starts and stops the auto-clicker; while it is closed, {hotkey} plays the script on \
         the canvas.",
    ),
    Block::Heading("On the canvas"),
    Block::Bullet("**Drag empty canvas** to pan; the **mouse wheel** zooms under the pointer."),
    Block::Bullet("**Drag a box** to move it; it snaps to the grid."),
    Block::Bullet(
        "**Right-drag a box** onto another to wire its first output; again to remove the wire.",
    ),
    Block::Bullet(
        "**Ctrl + drag** selects an area; **C** puts a comment box around the selection.",
    ),
    Block::Bullet("**Double-click a wire** to add a bend."),
    Block::Bullet(
        "**Drop a wire on empty canvas** to pick the step it leads to; type the underlined letter to pick from the keyboard.",
    ),
    Block::Bullet(
        "**Ctrl+Shift+letter** adds a step after the selected one, or at the pointer: **C** Click, **T** Type, **W** Wait, **D** Detect, **I** If / Else, **L** Loop, **S** Set Var, **G** Go to, **E** End.",
    ),
    Block::Bullet(
        "**Ctrl+C**, **Ctrl+V**, **Ctrl+D** copy, paste and duplicate; **Delete** removes.",
    ),
    Block::Bullet(
        "**Ctrl+Z** undoes, **Ctrl+Y** (or **Ctrl+Shift+Z**) redoes; **Ctrl+S** saves the script.",
    ),
];

/// The help panel, titled as 2.3.7's help box.
pub fn show(ctx: &Context, sk: Skin, id: Id, open: bool, bounds: Rect, hotkey: &str) -> Outcome {
    let size = vec2(sk.n("library_help_w"), sk.n("library_help_h"));
    kit::panel(
        ctx,
        sk,
        id,
        open,
        bounds,
        size,
        "Help: steps, loops and detection",
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("help-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| body(ui, sk, hotkey));
        },
    )
}

/// The text, drawn into `ui`.
pub fn body(ui: &mut Ui, sk: Skin, hotkey: &str) {
    ui.spacing_mut().item_spacing.y = sk.n("gap_xs");
    let mut first = true;
    for block in TEXT {
        match block {
            Block::Heading(t) => {
                if !first {
                    ui.add_space(sk.n("gap_m"));
                }
                ui.label(
                    egui::RichText::new(*t)
                        .font(sk.bold(sk.n("font_primary")))
                        .color(sk.c("text")),
                );
            }
            Block::Para(t) => paragraph(ui, sk, &t.replace("{hotkey}", hotkey), false),
            Block::Bullet(t) => paragraph(ui, sk, &t.replace("{hotkey}", hotkey), true),
        }
        first = false;
    }
    ui.add_space(sk.n("gap_m"));
}

/// `text` as a layout job: `**` toggles bold, wrapped at `width`.
pub fn markup(sk: Skin, text: &str, width: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (i, part) in text.split("**").enumerate() {
        if part.is_empty() {
            continue;
        }
        let size = sk.n("font_control");
        let font = if i % 2 == 1 {
            sk.bold(size)
        } else {
            sk.font(size)
        };
        job.append(
            part,
            0.0,
            TextFormat {
                font_id: font,
                color,
                line_height: Some(size * 1.45),
                ..Default::default()
            },
        );
    }
    job.wrap.max_width = width;
    job
}

/// One paragraph, or one bulleted line indented under a small dot.
fn paragraph(ui: &mut Ui, sk: Skin, text: &str, bullet: bool) {
    let indent = if bullet { sk.n("gap_l") } else { 0.0 };
    let width = ui.available_width() - indent - sk.n("gap_s");
    let galley = ui
        .painter()
        .layout_job(markup(sk, text, width, sk.c("text")));
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
    if bullet {
        let line = galley.rows.first().map_or(galley.size().y, |r| r.height());
        ui.painter().circle_filled(
            pos2(rect.min.x + indent / 2.0 - 2.0, rect.min.y + line / 2.0),
            2.0,
            sk.c("accent"),
        );
    }
    ui.painter()
        .galley(rect.min + vec2(indent, 0.0), galley, sk.c("text"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_help_keeps_the_words_of_2_3_7() {
        let all: String = TEXT
            .iter()
            .map(|b| match b {
                Block::Heading(t) | Block::Para(t) | Block::Bullet(t) => *t,
            })
            .collect::<Vec<_>>()
            .join(" ");
        for phrase in [
            "A **step** is one thing Macronaut does",
            "A box with no wire leaving it ends the script.",
            "a mistake cannot run for ever",
            "A **detect** step reacts to the screen.",
            "the Loop reacts to what is on the screen instead of running blind",
            "**Auto-clicker** and **Idle movement**",
        ] {
            assert!(all.contains(phrase), "{phrase}");
        }
        assert!(!all.contains("Click 100 times"));
        assert!(!all.contains("Example - "));
        assert!(!all.contains("watches the screen"));
        assert!(!all.contains("waits for the screen"));
        assert!(!all.contains("Pro"));
    }

    #[test]
    fn bold_marks_alternate() {
        let d = crate::theme::Design::load().unwrap();
        let sk = Skin::new(&d, d.theme("cosmic"));
        let job = markup(sk, "a **b** c", 200.0, Color32::WHITE);
        assert_eq!(job.text, "a b c");
        assert_eq!(job.sections.len(), 3);
        assert_eq!(
            job.sections[1].format.font_id,
            sk.bold(sk.n("font_control"))
        );
    }
}
