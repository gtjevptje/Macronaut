// SPDX-License-Identifier: GPL-3.0-or-later
//! The look of the guiding hints (zoom in, then Clear): a filled accent
//! pill with an icon and one line, readable at a glance, painted and never
//! interactive. The maintainer, 8 Dec 2026: "nice and clear".

use crate::ui::kit::Skin;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// An icon painter, as `ui::icons` has them.
pub type Icon = fn(&Painter, Rect, Color32);

/// The font of a hint's words.
pub fn font(sk: Skin) -> FontId {
    sk.font(sk.n("font_control"))
}

/// The pill's height.
pub fn height(sk: Skin) -> f32 {
    sk.n("control_h")
}

/// The pill's width around words `text_width` wide with an icon.
pub fn width(sk: Skin, text_width: f32) -> f32 {
    text_width + sk.n("icon") + sk.n("gap_s") + 2.0 * sk.n("gap_l")
}

/// Paints the pill in `r` with `icon` and `text`; with `tip`, a small arrow
/// from its bottom edge down to that point.
pub fn bubble(p: &Painter, sk: Skin, r: Rect, icon: Icon, text: &str, tip: Option<Pos2>) {
    let fill = sk.c("accent");
    let ink = sk.ink_on(fill);
    p.rect(r, r.height() / 2.0, fill, Stroke::NONE, StrokeKind::Inside);
    if let Some(t) = tip {
        let half = (t.y - r.max.y).max(4.0);
        p.add(Shape::convex_polygon(
            vec![
                pos2(t.x - half, r.max.y - 1.0),
                pos2(t.x + half, r.max.y - 1.0),
                t,
            ],
            fill,
            Stroke::NONE,
        ));
    }
    let s = sk.n("icon");
    let icon_r = Rect::from_center_size(
        pos2(r.min.x + sk.n("gap_l") + s / 2.0, r.center().y),
        vec2(s, s),
    );
    icon(p, icon_r, ink);
    let text_x = icon_r.max.x + sk.n("gap_s");
    p.text(
        pos2(text_x, r.center().y),
        Align2::LEFT_CENTER,
        text,
        font(sk),
        ink,
    );
}
