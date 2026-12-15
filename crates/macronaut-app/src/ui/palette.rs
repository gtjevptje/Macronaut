// SPDX-License-Identifier: GPL-3.0-or-later
//! The Add-node palette: "ADD NODE", the nine buttons of 2.3.7 and Set Var
//! (under Loop, which it counts for), each with
//! its family's coloured left stripe and a drawn icon in the same colour.
//! A click adds the step after the selected step (or the one added last);
//! a drag drops it where it is released, and while it is dragged the step
//! it will be wired from wears an accent outline.

use crate::app::App;
use crate::ui::icons::{self, Icon, square_in};
use crate::ui::kit::{self, Skin};
use egui::{Align2, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use macronaut_core::script::{Frame, Goto, If, Kind, Loop, SetVar, Unset};
use macronaut_core::vars::SetOp;

/// One palette button.
pub struct Item {
    /// The label, as 2.3.7 wrote it.
    pub label: &'static str,
    /// The drawn icon.
    pub icon: Icon,
    /// The key in `[family_colors]`: stripe and icon colour.
    pub family: &'static str,
    /// What 2.3.7 called the node it adds (`action:click`, `if`, ...).
    pub emits: &'static str,
    /// The accelerator letter (issue #7): underlined in the add-step menus,
    /// where typing it picks the step, and Ctrl+Shift+letter on the canvas.
    /// `None` for Comment, which is not a step.
    pub letter: Option<char>,
}

/// The buttons: 2.3.7's nine in its order, with Set
/// Var under Loop.
pub const ITEMS: [Item; 10] = [
    Item {
        label: "Click",
        icon: icons::mouse,
        family: "click",
        emits: "action:click",
        letter: Some('C'),
    },
    Item {
        label: "Type",
        icon: icons::keyboard,
        family: "type",
        emits: "action:key",
        letter: Some('T'),
    },
    Item {
        label: "Wait",
        icon: icons::clock,
        family: "wait",
        emits: "action:wait",
        letter: Some('W'),
    },
    Item {
        label: "Detect",
        icon: icons::lens,
        family: "detect",
        emits: "action:wait_image",
        letter: Some('D'),
    },
    Item {
        label: "If / Else",
        icon: icons::branch,
        family: "if",
        emits: "if",
        letter: Some('I'),
    },
    Item {
        label: "Loop",
        icon: icons::loop_arrow,
        family: "loop",
        emits: "loop",
        letter: Some('L'),
    },
    Item {
        label: "Set Var",
        icon: icons::variable,
        family: "set_var",
        emits: "set_var",
        letter: Some('S'),
    },
    Item {
        label: "Go to",
        icon: icons::goto_arrow,
        family: "goto",
        emits: "goto",
        letter: Some('G'),
    },
    Item {
        label: "End",
        icon: icons::stop,
        family: "end",
        emits: "end",
        letter: Some('E'),
    },
    Item {
        label: "Comment",
        icon: icons::speech,
        family: "comment",
        emits: "frame",
        letter: None,
    },
];

/// "Ctrl+Shift+C": the canvas shortcut that adds button `index`'s step.
pub fn shortcut_text(index: usize) -> Option<String> {
    ITEMS.get(index)?.letter.map(|l| format!("Ctrl+Shift+{l}"))
}

/// The button whose accelerator letter is `letter` (any case).
pub fn index_for_letter(letter: char) -> Option<usize> {
    ITEMS
        .iter()
        .position(|i| i.letter.is_some_and(|l| l.eq_ignore_ascii_case(&letter)))
}

/// The drag-and-drop payload of a palette button: its index in [`ITEMS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drag(pub usize);

/// The node a palette button adds. Action steps start unset, as in 2.3.7,
/// and say "not set yet" until their editor fills them in.
pub fn kind_for(index: usize) -> Kind {
    let unset = |family: &str| {
        Kind::Unset(Unset {
            family: family.into(),
        })
    };
    match ITEMS.get(index).map(|i| i.emits) {
        Some("action:key") => unset("key"),
        Some("action:wait") => unset("wait"),
        Some("action:wait_image") => unset("wait_image"),
        Some("if") => Kind::If(If::default()),
        Some("loop") => Kind::Loop(Loop::default()),
        // Ready to use as it comes: a counter set to 0.
        Some("set_var") => Kind::SetVar(SetVar {
            var: "count".into(),
            op: SetOp::Set,
            value: "0".into(),
        }),
        Some("goto") => Kind::Goto(Goto::default()),
        Some("end") => Kind::End,
        Some("frame") => Kind::Frame(Frame::default()),
        _ => unset("click"),
    }
}

/// Draws "ADD NODE" and the buttons from the top of `rect`; returns the
/// bottom of the last button.
pub fn show(app: &mut App, ui: &mut Ui, sk: Skin, rect: Rect) -> f32 {
    let header = kit::panels::spaced_caps(sk, "Add node", sk.c("muted"));
    let g = ui.painter().layout_job(header);
    ui.painter().galley(
        pos2(rect.min.x + 2.0, rect.min.y + 2.0),
        g.clone(),
        sk.c("muted"),
    );
    let mut y = rect.min.y + g.size().y + sk.n("gap_m");
    let h = sk.n("palette_btn_h");
    for (i, item) in ITEMS.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), h));
        y += h + sk.n("palette_gap");
        if r.max.y > rect.max.y {
            break;
        }
        let resp = ui.interact(
            r,
            ui.scope_id().with(("palette", i)),
            Sense::click_and_drag(),
        );
        paint_button(ui, sk, r, item, &resp);
        resp.dnd_set_drag_payload(Drag(i));
        let resp = kit::tip(resp.on_hover_cursor(egui::CursorIcon::Grab), &tip_for(item));
        if resp.clicked() {
            app.canvas
                .add(&mut app.script, kind_for(i), None, &app.design);
        }
    }
    y - sk.n("palette_gap")
}

/// 2.3.7's tooltip of a palette button.
fn tip_for(item: &Item) -> String {
    if item.emits == "frame" {
        // The maintainer, 15 Dec: the wrap only happens with steps selected, which
        // read as inconsistent while nothing said so.
        return "Add a comment box  \u{b7}  select steps first to put it around them".into();
    }
    format!(
        "Add a {} node  \u{b7}  drag onto the canvas to place it",
        item.label
    )
}

/// One palette button: card fill, border, the 4 px family stripe on the
/// left, the icon in the family colour and the label.
fn paint_button(ui: &Ui, sk: Skin, r: Rect, item: &Item, resp: &egui::Response) {
    let (hov, press) = kit::hover_press(ui, sk, resp);
    let family = sk.d.family(item.family);
    let radius = sk.n("radius_control");
    let p = ui.painter();
    let fill = kit::shade(sk, kit::mix(sk.c("panel2"), sk.c("hover"), hov), 0.0, press);
    let border = kit::mix(sk.c("border"), family, hov * sk.n("hover_border"));
    p.rect(
        r,
        radius,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    // The stripe follows the button's rounded left edge.
    let stripe = Rect::from_min_size(r.min, vec2(sk.n("palette_stripe_w") + radius, r.height()));
    p.with_clip_rect(Rect::from_min_size(
        r.min,
        vec2(sk.n("palette_stripe_w"), r.height()),
    ))
    .rect_filled(stripe, radius, family);
    let icon_px = sk.n("icon");
    let ix = r.min.x + sk.n("palette_stripe_w") + sk.n("gap_m");
    let icon_rect = square_in(
        Rect::from_min_size(pos2(ix, r.min.y), vec2(icon_px, r.height())),
        icon_px,
    );
    (item.icon)(p, icon_rect, family);
    p.text(
        Pos2::new(icon_rect.max.x + sk.n("gap_m"), r.center().y),
        Align2::LEFT_CENTER,
        item.label,
        sk.font(sk.n("font_control")),
        sk.c("text"),
    );
}

/// While a palette button is dragged: a ghost of it under the pointer, and
/// the drop when it is released over the canvas.
pub fn drag_and_drop(app: &mut App, ui: &Ui, sk: Skin) {
    let ctx = ui.ctx();
    let Some(drag) = egui::DragAndDrop::payload::<Drag>(ctx) else {
        return;
    };
    let Some(item) = ITEMS.get(drag.0) else {
        return;
    };
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let released = ctx.input(|i| i.pointer.any_released());
    let view = app.canvas.view_rect();
    if let Some(p) = pointer {
        let over = view.contains(p);
        if over {
            // Tell the user the canvas will take it.
            ui.painter().rect_stroke(
                view.expand(1.0),
                sk.d.n("well_radius"),
                Stroke::new(2.0, kit::fade(sk.c("accent"), 0.7)),
                StrokeKind::Outside,
            );
            // The step the new node will be wired from, if any.
            if let Some(r) = app
                .canvas
                .drop_target(&app.script, &kind_for(drag.0), p, &app.design)
            {
                let clip = ui.painter().with_clip_rect(view);
                clip.rect_stroke(
                    r.expand(3.0),
                    sk.d.n("node_radius") + 3.0,
                    Stroke::new(2.5, sk.c("accent")),
                    StrokeKind::Outside,
                );
            }
        }
        let w = sk.n("palette_w");
        let h = sk.n("palette_btn_h");
        let r = Rect::from_min_size(p + vec2(-w * 0.3, -h / 2.0), vec2(w, h));
        let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("palette-ghost"));
        let ghost = ctx.layer_painter(layer);
        ghost.add(kit::shadow(sk).as_shape(r, sk.n("radius_control")));
        let ghost_ui = Ui::new(
            ctx.clone(),
            egui::Id::unique("palette-ghost-ui"),
            egui::UiBuilder::new().layer_id(layer).max_rect(r),
        );
        let resp = ghost_ui.interact(r, egui::Id::unique("palette-ghost-resp"), Sense::hover());
        paint_button(&ghost_ui, sk, r, item, &resp);
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if released {
            egui::DragAndDrop::clear_payload(ctx);
            if over {
                app.canvas
                    .drop_at(&mut app.script, kind_for(drag.0), p, &app.design);
            }
        }
    } else if released {
        egui::DragAndDrop::clear_payload(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_core::script::Family;

    #[test]
    fn each_button_adds_its_own_family() {
        let want = [
            Family::Click,
            Family::Type,
            Family::Wait,
            Family::Detect,
            Family::If,
            Family::Loop,
            Family::SetVar,
            Family::Goto,
            Family::End,
        ];
        for (i, f) in want.iter().enumerate() {
            assert_eq!(kind_for(i).family(), *f, "{}", ITEMS[i].label);
        }
        assert!(matches!(kind_for(9), Kind::Frame(_)));
        // Set Var comes ready to use, not "not set yet".
        assert_eq!(
            macronaut_core::summary::node(&macronaut_core::script::Node::new(
                "n",
                kind_for(6),
                0.0,
                0.0
            )),
            "count = 0"
        );
    }

    #[test]
    fn every_step_has_its_own_accelerator_letter_from_its_label() {
        let mut seen = std::collections::BTreeSet::new();
        for (i, item) in ITEMS.iter().enumerate() {
            if matches!(kind_for(i), Kind::Frame(_)) {
                assert_eq!(item.letter, None, "Comment is not a step");
                continue;
            }
            let l = item
                .letter
                .unwrap_or_else(|| panic!("{} has no letter", item.label));
            assert!(l.is_ascii_uppercase(), "{l}");
            assert!(seen.insert(l), "{l} is used twice");
            assert!(
                item.label.to_ascii_uppercase().contains(l),
                "{l} is not in {}",
                item.label
            );
            // Ctrl+Shift+Z is redo.
            assert_ne!(l, 'Z');
            assert_eq!(index_for_letter(l.to_ascii_lowercase()), Some(i));
            assert_eq!(shortcut_text(i), Some(format!("Ctrl+Shift+{l}")));
        }
        assert_eq!(seen.len(), 9);
    }

    #[test]
    fn the_labels_are_2_3_7_s_with_set_var_under_loop() {
        let labels: Vec<&str> = ITEMS.iter().map(|i| i.label).collect();
        assert_eq!(
            labels,
            [
                "Click",
                "Type",
                "Wait",
                "Detect",
                "If / Else",
                "Loop",
                "Set Var",
                "Go to",
                "End",
                "Comment"
            ]
        );
    }

    #[test]
    fn the_comment_tip_says_how_to_put_a_box_around_steps() {
        let comment = ITEMS.iter().find(|i| i.emits == "frame").unwrap();
        assert!(tip_for(comment).contains("select steps first"));
        let click = ITEMS.iter().find(|i| i.label == "Click").unwrap();
        assert!(tip_for(click).starts_with("Add a Click node"));
    }
}
