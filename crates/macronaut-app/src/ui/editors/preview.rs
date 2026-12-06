// SPDX-License-Identifier: GPL-3.0-or-later
//! The image preview and click-point picker of Detect image:
//! the image scaled to fit a 240 × 150 well, and a marker where the click
//! will land. Clicking the image moves the marker; the stored offset is
//! from the image's centre, in image pixels.

use crate::ui::kit::{self, Skin};
use egui::{Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};

/// A loaded image, kept while its path stays the same.
pub struct Preview {
    path: String,
    texture: Option<TextureHandle>,
}

impl Preview {
    /// The image at `path` as a texture; `None` when it cannot be read.
    fn load(ui: &Ui, path: &str) -> Preview {
        let texture = image::open(path).ok().map(|img| {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            ui.ctx()
                .load_texture(format!("editor-preview:{path}"), pixels, Default::default())
        });
        Preview {
            path: path.to_string(),
            texture,
        }
    }
}

/// Where the image sits in the well: scaled to fit, aspect kept, centred.
pub fn fit(well: Rect, image: [f32; 2]) -> Rect {
    let scale = (well.width() / image[0]).min(well.height() / image[1]);
    Rect::from_center_size(well.center(), vec2(image[0], image[1]) * scale)
}

/// Draws the picker for the image at `path`. Returns true when a click
/// moved the point (`offset` is then the new offset in image pixels).
pub fn click_point(
    ui: &mut Ui,
    sk: Skin,
    cache: &mut Option<Preview>,
    path: &str,
    offset: (&mut i32, &mut i32),
) -> bool {
    if cache.as_ref().is_none_or(|p| p.path != path) {
        *cache = Some(Preview::load(ui, path));
    }
    let size = vec2(sk.n("editors_preview_w"), sk.n("editors_preview_h"));
    let (well, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    p.rect(
        well,
        sk.n("radius_control"),
        sk.c("input_bg"),
        Stroke::new(1.0, sk.c("border")),
        StrokeKind::Inside,
    );
    let Some(tex) = cache.as_ref().and_then(|c| c.texture.as_ref()) else {
        p.text(
            well.center(),
            egui::Align2::CENTER_CENTER,
            "Load an image first",
            sk.font(sk.n("font_body")),
            sk.c("muted"),
        );
        return false;
    };
    let img = tex.resolution_vec2();
    let shown = fit(well.shrink(2.0), [img.x, img.y]);
    p.image(
        tex.id(),
        shown,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    let scale = shown.width() / img.x;
    let mut moved = false;
    if resp.clicked()
        && let Some(at) = resp.interact_pointer_pos()
        && shown.contains(at)
    {
        let d = (at - shown.center()) / scale;
        *offset.0 = d.x.round() as i32;
        *offset.1 = d.y.round() as i32;
        moved = true;
    }
    let mark = shown.center() + vec2(*offset.0 as f32, *offset.1 as f32) * scale;
    let c = sk.d.family("detect");
    let arm = 10.0;
    let stroke = Stroke::new(1.5, c);
    p.line_segment([mark - vec2(arm, 0.0), mark + vec2(arm, 0.0)], stroke);
    p.line_segment([mark - vec2(0.0, arm), mark + vec2(0.0, arm)], stroke);
    p.circle_stroke(mark, 4.0, stroke);
    kit::tip(
        resp.on_hover_cursor(egui::CursorIcon::Crosshair),
        "Click to set the target point",
    );
    moved
}

/// The image at `path` as a small thumbnail, at most 240 × 120 (the
/// condition editor's preview). Draws nothing when it cannot
/// be read.
pub fn thumbnail(ui: &mut Ui, sk: Skin, cache: &mut Option<Preview>, path: &str) {
    if cache.as_ref().is_none_or(|p| p.path != path) {
        *cache = Some(Preview::load(ui, path));
    }
    let Some(tex) = cache.as_ref().and_then(|c| c.texture.as_ref()) else {
        return;
    };
    let img = tex.resolution_vec2();
    let room = Rect::from_min_size(
        pos2(0.0, 0.0),
        vec2(sk.n("editors_preview_w"), sk.n("editors_preview_h") * 0.8),
    );
    // Never blown up past its own size: a small crop stays crisp.
    let fitted = fit(room, [img.x, img.y]).size();
    let size = if fitted.x > img.x { img } else { fitted };
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().image(
        tex.id(),
        r,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    ui.painter().rect_stroke(
        r,
        2.0,
        Stroke::new(1.0, sk.c("border")),
        StrokeKind::Outside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_fits_its_well_keeping_its_shape() {
        let well = Rect::from_min_size(pos2(0.0, 0.0), vec2(240.0, 150.0));
        let wide = fit(well, [480.0, 100.0]);
        assert_eq!(wide.width(), 240.0);
        assert_eq!(wide.height(), 50.0);
        assert_eq!(wide.center(), well.center());
        let tall = fit(well, [30.0, 300.0]);
        assert_eq!(tall.height(), 150.0);
        assert_eq!(tall.width(), 15.0);
    }
}
