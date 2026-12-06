// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Match test" panel: the screenshot of the test with
//! a box where the image or text was found, green when it passes the
//! node's threshold and amber when it falls short, and OK.

use super::matchtest::Preview;
use crate::ui::kit::{Skin, Tone};
use crate::ui::question;
use egui::{
    Color32, Context, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, TextureHandle, vec2,
};

/// A preview on screen, with its picture once uploaded.
pub struct Shown {
    /// What the test found.
    pub preview: Preview,
    texture: Option<TextureHandle>,
}

impl Shown {
    /// A preview to show.
    pub fn new(preview: Preview) -> Shown {
        Shown {
            preview,
            texture: None,
        }
    }
}

/// The picture's size inside `bounds`: its own, shrunk to fit.
fn picture_size(sk: Skin, p: &Preview, bounds: Rect) -> egui::Vec2 {
    let room = (bounds.width() - 4.0 * sk.n("gap_l")).max(1.0);
    let (w, h) = (p.width.max(1) as f32, p.height.max(1) as f32);
    let k = (room / w).min(1.0);
    vec2(w * k, h * k)
}

/// Draws the panel over `bounds`. Returns true when it was closed (OK,
/// Escape, a click outside).
pub fn show(ctx: &Context, sk: Skin, bounds: Rect, shown: &mut Shown, escape: bool) -> bool {
    let p = &shown.preview;
    let texture = shown.texture.get_or_insert_with(|| {
        let img = egui::ColorImage::from_rgba_unmultiplied(
            [p.width as usize, p.height as usize],
            &p.rgba,
        );
        ctx.load_texture("macronaut-match-preview", img, egui::TextureOptions::LINEAR)
    });
    let pic = picture_size(sk, p, bounds);
    let size = vec2(
        pic.x + 2.0 * sk.n("gap_l"),
        pic.y + sk.n("confirm_h") + sk.n("gap_s"),
    );
    let id = Id::unique("macronaut-match-preview");
    let colour = sk.d.fixed(if p.pass {
        "screen_match_pass"
    } else {
        "screen_match_fail"
    });
    let (out, answer) = question::modal(ctx, sk, id, bounds, size, "Match test", escape, |ui| {
        question::message(ui, sk, &p.label);
        ui.add_space(sk.n("gap_s"));
        let (r, _) = ui.allocate_exact_size(pic, Sense::hover());
        let full = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(texture.id(), r, full, Color32::WHITE);
        let k = pic.x / p.width.max(1) as f32;
        let [x, y, w, h] = p.found.map(|v| v * k);
        let found = Rect::from_min_size(r.min + vec2(x, y), vec2(w, h));
        let stroke = Stroke::new(sk.d.s("screen_match_box"), colour);
        ui.painter()
            .rect_stroke(found, CornerRadius::ZERO, stroke, StrokeKind::Outside);
        question::buttons(ui, sk, &[("OK", Tone::Primary)])
    });
    out.close || answer.flatten().is_some()
}
