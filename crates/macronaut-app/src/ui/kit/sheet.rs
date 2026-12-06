// SPDX-License-Identifier: GPL-3.0-or-later
//! The banded drawer: a [`drawer`](super::drawer) whose title row sits on
//! its own `panel2` band and whose body is handed over edge to edge, so a
//! category rail can run flush down its left side.

use super::Skin;
use super::panels::{header, shadow, slide};
use egui::{
    Color32, Context, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

/// A drawer that slides in from the right over `bounds`, with Back, the
/// title and a close cross on a `panel2` band, and the body below it on
/// `panel`. It is `width` wide, or the whole of `bounds` when that is
/// narrower. `add` gets the body with no inner margin. Escape and a click
/// outside close it.
///
/// ```ignore
/// let out = kit::banded_drawer(ctx, sk, id, open, bounds, 660.0, "Settings & Stats", |ui| {
///     /* rail and section */
/// });
/// ```
#[allow(clippy::too_many_arguments)]
pub fn banded_drawer(
    ctx: &Context,
    sk: Skin,
    id: Id,
    open: bool,
    bounds: Rect,
    width: f32,
    title: &str,
    add: impl FnOnce(&mut Ui),
) -> super::Outcome {
    let t = slide(ctx, sk, id, open);
    if t <= 0.0 && !open {
        return super::Outcome::default();
    }
    let mut close = open && ctx.input(|i| i.key_pressed(Key::Escape));
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(bounds.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_min_size(bounds.size());
            let bg = ui.interact(bounds, id.with("backdrop"), Sense::click());
            ui.painter().rect_filled(
                bounds,
                0.0,
                Color32::from_black_alpha((255.0 * sk.n("backdrop_alpha") * 0.6 * t) as u8),
            );
            close |= open && bg.clicked();
            let w = width.min(bounds.width());
            let x = bounds.max.x - w * t;
            let sheet = Rect::from_min_size(pos2(x, bounds.min.y), vec2(w, bounds.height()));
            ui.interact(sheet, id.with("sheet"), Sense::click());
            let mut child = ui.new_child(UiBuilder::new().max_rect(sheet));
            child.set_clip_rect(bounds);
            ui.painter().add(shadow(sk).as_shape(sheet, 0.0));
            let band_h = sk.n("control_h") + 2.0 * sk.n("gap_m");
            let band = Rect::from_min_size(sheet.min, vec2(w, band_h));
            let p = child.painter();
            p.rect_filled(sheet, 0.0, sk.c("panel"));
            p.rect_filled(band, 0.0, sk.c("panel2"));
            p.hline(
                band.x_range(),
                band.max.y - 0.5,
                Stroke::new(1.0, sk.c("border")),
            );
            p.rect_stroke(
                sheet,
                0.0,
                Stroke::new(1.0, sk.c("border")),
                StrokeKind::Inside,
            );
            let title_rect = band.shrink2(vec2(sk.n("gap_l"), sk.n("gap_m")));
            let mut head = child.new_child(UiBuilder::new().max_rect(title_rect));
            close |= header(&mut head, sk, title, true);
            let body_rect = Rect::from_min_max(pos2(sheet.min.x + 1.0, band.max.y), sheet.max);
            let mut body = child.new_child(UiBuilder::new().max_rect(body_rect));
            body.set_clip_rect(body_rect.intersect(bounds));
            add(&mut body);
        });
    super::Outcome {
        visible: true,
        close,
    }
}
