// SPDX-License-Identifier: GPL-3.0-or-later
//! The screen overlays (picking a region, a capture, a point, and the
//! editors' pickers): a
//! frozen screenshot of the whole desktop, dimmed, with a crosshair and
//! its coordinates, a dragged region, or a colour loupe. Painting and the
//! pointer handling take a rectangle and a picture, so the screenshot
//! states draw the same overlay inside the normal window.

use super::geometry::{self, Desk};
use crate::ui::editors::ScreenRequest;
use crate::ui::kit::Skin;
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Painter, PointerButton, Pos2, Rect,
    Stroke, StrokeKind, TextureId, Ui, pos2, vec2,
};

/// Who asked for the overlay, which decides what it does with the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// A node editor: a point, region, capture or colour.
    Editor(ScreenRequest),
    /// Settings → Click region.
    SettingsRegion,
    /// The auto-clicker's pick-a-spot.
    Spot,
}

/// What the overlay lets the user do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Click a point.
    Point,
    /// Drag out the click region (0.3: blue, more than 10 px).
    Region,
    /// Drag out a capture (0.4: yellow, more than 8 px).
    Capture,
    /// Drag out a search area (0.4's look, its own words).
    SearchArea,
    /// Click a pixel for its colour, with a loupe.
    Colour,
}

impl Purpose {
    /// The overlay this purpose shows; `None` for a request that is not
    /// answered with an overlay.
    pub fn mode(&self) -> Option<Mode> {
        Some(match self {
            Purpose::Editor(ScreenRequest::PickPoint { .. }) | Purpose::Spot => Mode::Point,
            Purpose::Editor(ScreenRequest::PickRegion { .. }) => Mode::SearchArea,
            Purpose::Editor(ScreenRequest::CaptureImage { .. }) => Mode::Capture,
            Purpose::Editor(ScreenRequest::PickColour { .. }) => Mode::Colour,
            Purpose::Editor(_) => return None,
            Purpose::SettingsRegion => Mode::Region,
        })
    }

    /// Whether the main window gets out of the way while the overlay is
    /// up: everywhere but the Settings region, as in 2.3.7.
    pub fn hides_window(&self) -> bool {
        *self != Purpose::SettingsRegion
    }
}

impl Mode {
    /// The centred text before anything is dragged.
    pub fn title(self) -> &'static str {
        match self {
            Mode::Point => "Click to set position  •  Esc to cancel",
            Mode::Colour => "Click to pick the colour  •  Esc to cancel",
            Mode::Region => "Drag to select region\n\nPress Esc to cancel",
            Mode::Capture => "Drag to select the region to capture\n\nPress Esc to cancel",
            Mode::SearchArea => "Drag to select the search area\n\nPress Esc to cancel",
        }
    }

    /// Whether this mode is a drag.
    pub fn drags(self) -> bool {
        matches!(self, Mode::Region | Mode::Capture | Mode::SearchArea)
    }

    /// The smallest width and height kept, exclusive.
    pub fn min_size(self) -> i32 {
        if self == Mode::Region { 10 } else { 8 }
    }

    /// The theme key of the black's alpha over the picture.
    fn dim_key(self) -> &'static str {
        match self {
            Mode::Region => "screen_dim_region",
            Mode::Capture | Mode::SearchArea => "screen_dim_capture",
            Mode::Point | Mode::Colour => "screen_dim_point",
        }
    }

    /// The fixed colour of a dragged region's border.
    fn border_key(self) -> &'static str {
        if self == Mode::Region {
            "screen_region_border"
        } else {
            "screen_capture_border"
        }
    }

    /// The point sizes of the title and of the size label.
    fn fonts(self) -> (&'static str, &'static str) {
        match self {
            Mode::Region => ("screen_region_title_pt", "screen_region_label_pt"),
            Mode::Capture | Mode::SearchArea => {
                ("screen_capture_title_pt", "screen_capture_label_pt")
            }
            Mode::Point | Mode::Colour => ("screen_point_title_pt", "screen_coords_pt"),
        }
    }
}

/// What the user ended the overlay with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// A point, desktop pixels.
    Point(i32, i32),
    /// A region, desktop pixels.
    Region([i32; 4]),
    /// A pixel, desktop pixels, and its colour.
    Pixel(i32, i32, [u8; 3]),
    /// Escape, or a drag too small to keep.
    Cancel,
}

/// The pointer's part of an overlay between frames.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pointer {
    /// The desktop pixel under the pointer, once it is over the overlay.
    pub at: Option<(i32, i32)>,
    /// Where a drag began.
    pub from: Option<(i32, i32)>,
}

/// The frozen screen as the painter needs it.
#[derive(Clone, Copy, Debug)]
pub struct Picture<'a> {
    /// The desktop it shows.
    pub desk: Desk,
    /// Its texture.
    pub texture: TextureId,
    /// Its RGBA bytes, `desk.w * desk.h * 4`, for the colour under the
    /// pointer.
    pub rgba: &'a [u8],
}

impl Picture<'_> {
    /// The colour of a desktop pixel.
    pub fn colour(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        let (fx, fy) = (x - self.desk.x, y - self.desk.y);
        if fx < 0 || fy < 0 || fx >= self.desk.w as i32 || fy >= self.desk.h as i32 {
            return None;
        }
        let i = (fy as usize * self.desk.w as usize + fx as usize) * 4;
        match self.rgba.get(i..i + 3)? {
            [r, g, b] => Some([*r, *g, *b]),
            _ => None,
        }
    }
}

/// Reads the pointer and keys over `rect` for one frame; returns how the
/// overlay ended, if it did.
pub fn interact(
    ui: &Ui,
    rect: Rect,
    mode: Mode,
    pic: &Picture<'_>,
    p: &mut Pointer,
) -> Option<Done> {
    ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return Some(Done::Cancel);
    }
    let size = [rect.width(), rect.height()];
    let to_desk =
        |pos: Pos2| geometry::to_desk(pic.desk, [pos.x - rect.min.x, pos.y - rect.min.y], size);
    let (hover, pressed, released) = ui.input(|i| {
        (
            i.pointer.hover_pos(),
            i.pointer.button_pressed(PointerButton::Primary),
            i.pointer.button_released(PointerButton::Primary),
        )
    });
    if let Some(pos) = hover {
        p.at = Some(to_desk(pos));
    }
    let at = p.at?;
    if mode.drags() {
        if pressed {
            p.from = Some(at);
        }
        if released && let Some(from) = p.from.take() {
            let r = geometry::region(from, at);
            return Some(if geometry::big_enough(r, mode.min_size()) {
                Done::Region(r)
            } else {
                Done::Cancel
            });
        }
        return None;
    }
    if !pressed {
        return None;
    }
    Some(match mode {
        Mode::Colour => match pic.colour(at.0, at.1) {
            Some(c) => Done::Pixel(at.0, at.1, c),
            None => Done::Cancel,
        },
        _ => Done::Point(at.0, at.1),
    })
}

/// Text in point sizes, as 2.3.7's fonts were given.
fn pt(sk: Skin, key: &str, bold: bool) -> FontId {
    let px = sk.d.s(key) * 96.0 / 72.0;
    if bold { sk.bold(px) } else { sk.font(px) }
}

/// Paints the overlay into `rect`.
pub fn paint(painter: &Painter, rect: Rect, sk: Skin, mode: Mode, pic: &Picture<'_>, p: &Pointer) {
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(pic.texture, rect, full, Color32::WHITE);
    let ink = sk.d.fixed("screen_overlay_text");
    let dim = Color32::from_black_alpha(sk.d.s(mode.dim_key()) as u8);
    let size = [rect.width(), rect.height()];
    let view = |x: i32, y: i32| {
        let v = geometry::to_view(pic.desk, x, y, size);
        pos2(rect.min.x + v[0], rect.min.y + v[1])
    };
    let (title_key, label_key) = mode.fonts();
    let dragged = match (p.from, p.at) {
        (Some(a), Some(b)) if mode.drags() => Some(geometry::region(a, b)),
        _ => None,
    };
    let Some(r) = dragged else {
        painter.rect_filled(rect, CornerRadius::ZERO, dim);
        let title_ink = if mode.drags() {
            ink
        } else {
            ink.gamma_multiply(sk.d.s("screen_point_text_alpha") / 255.0)
        };
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            mode.title(),
            pt(sk, title_key, mode.drags()),
            title_ink,
        );
        if !mode.drags()
            && let Some(at) = p.at
        {
            crosshair(
                painter,
                rect,
                sk,
                view(at.0, at.1),
                at,
                pt(sk, label_key, false),
            );
            if mode == Mode::Colour {
                loupe(painter, rect, sk, pic, at, view(at.0, at.1));
            }
        }
        return;
    };
    // The dragged region is punched clear; the rest stays dim.
    let hole = Rect::from_min_max(view(r[0], r[1]), view(r[0] + r[2], r[1] + r[3]));
    for part in [
        Rect::from_min_max(rect.min, pos2(rect.max.x, hole.min.y)),
        Rect::from_min_max(pos2(rect.min.x, hole.max.y), rect.max),
        Rect::from_min_max(pos2(rect.min.x, hole.min.y), pos2(hole.min.x, hole.max.y)),
        Rect::from_min_max(pos2(hole.max.x, hole.min.y), pos2(rect.max.x, hole.max.y)),
    ] {
        if part.is_positive() {
            painter.rect_filled(part, CornerRadius::ZERO, dim);
        }
    }
    let border = Stroke::new(sk.d.s("screen_border"), sk.d.fixed(mode.border_key()));
    painter.rect_stroke(hole, CornerRadius::ZERO, border, StrokeKind::Middle);
    let label_at = pos2(
        hole.min.x + sk.d.s("screen_label_dx"),
        (hole.min.y - sk.d.s("screen_label_dy")).max(rect.min.y + sk.d.s("screen_label_min_y")),
    );
    painter.text(
        label_at,
        Align2::LEFT_BOTTOM,
        geometry::size_label(r),
        pt(sk, label_key, true),
        ink,
    );
}

/// Thin lines through the pointer, with a gap around it, and its desktop
/// coordinates beside it.
fn crosshair(painter: &Painter, rect: Rect, sk: Skin, at: Pos2, desk: (i32, i32), font: FontId) {
    let gap = sk.d.s("screen_crosshair_gap");
    let line = Stroke::new(1.0, sk.d.fixed("screen_crosshair"));
    let shade = Stroke::new(
        3.0,
        sk.d.fixed("screen_crosshair_shadow").gamma_multiply(0.5),
    );
    let x = at.x.round() + 0.5;
    let y = at.y.round() + 0.5;
    let segments = [
        [pos2(rect.min.x, y), pos2(x - gap, y)],
        [pos2(x + gap, y), pos2(rect.max.x, y)],
        [pos2(x, rect.min.y), pos2(x, y - gap)],
        [pos2(x, y + gap), pos2(x, rect.max.y)],
    ];
    for s in segments {
        painter.line_segment(s, shade);
    }
    for s in segments {
        painter.line_segment(s, line);
    }
    let text = format!("{}, {}", desk.0, desk.1);
    let off = sk.d.s("screen_loupe_gap");
    let galley = painter.layout_no_wrap(text, font, sk.d.fixed("screen_overlay_text"));
    let pad = vec2(sk.d.s("screen_chip_pad_x"), sk.d.s("screen_chip_pad_y"));
    let mut min = pos2(at.x + off, at.y - off - galley.size().y - 2.0 * pad.y);
    if min.x + galley.size().x + 2.0 * pad.x > rect.max.x {
        min.x = at.x - off - galley.size().x - 2.0 * pad.x;
    }
    if min.y < rect.min.y {
        min.y = at.y + off;
    }
    let bg = Rect::from_min_size(min, galley.size() + 2.0 * pad);
    painter.rect_filled(bg, CornerRadius::same(4), sk.d.fixed("screen_chip_bg"));
    painter.galley(min + pad, galley, sk.d.fixed("screen_overlay_text"));
}

/// The colour loupe: the pixels around the pointer, enlarged, the one
/// under it outlined, its colour as a swatch and `#rrggbb`.
fn loupe(painter: &Painter, rect: Rect, sk: Skin, pic: &Picture<'_>, at: (i32, i32), pos: Pos2) {
    let radius = sk.d.s("screen_loupe_radius") as u32;
    let zoom = sk.d.s("screen_loupe_zoom");
    let (left, top, side) = geometry::loupe_source(pic.desk, at.0, at.1, radius);
    let text_h = sk.d.s("screen_loupe_text_h");
    let px = side as f32 * zoom;
    let size = [px, px + text_h];
    let corner = geometry::loupe_box(
        [pos.x - rect.min.x, pos.y - rect.min.y],
        size,
        [rect.width(), rect.height()],
        sk.d.s("screen_loupe_gap") * 2.0,
    );
    let outer = Rect::from_min_size(
        rect.min + vec2(corner[0], corner[1]),
        vec2(size[0], size[1]),
    );
    painter.rect_filled(
        outer.expand(sk.d.s("screen_chip_pad_y")),
        CornerRadius::same(8),
        sk.d.fixed("screen_chip_bg"),
    );
    let pic_rect = Rect::from_min_size(outer.min, vec2(px, px));
    let (w, h) = (pic.desk.w.max(1) as f32, pic.desk.h.max(1) as f32);
    let uv = Rect::from_min_max(
        pos2(left as f32 / w, top as f32 / h),
        pos2((left + side) as f32 / w, (top + side) as f32 / h),
    );
    painter.image(pic.texture, pic_rect, uv, Color32::WHITE);
    let cx = (at.0 - pic.desk.x) as f32 - left as f32;
    let cy = (at.1 - pic.desk.y) as f32 - top as f32;
    let cell = Rect::from_min_size(pic_rect.min + vec2(cx * zoom, cy * zoom), vec2(zoom, zoom));
    // Light inside dark, so the cell shows on any colour.
    let ink = sk.d.fixed("screen_overlay_text");
    let shade = Stroke::new(1.0, sk.d.fixed("screen_crosshair_shadow"));
    painter.rect_stroke(
        cell.expand(1.0),
        CornerRadius::ZERO,
        shade,
        StrokeKind::Outside,
    );
    painter.rect_stroke(
        cell,
        CornerRadius::ZERO,
        Stroke::new(1.0, ink),
        StrokeKind::Outside,
    );
    if let Some(c) = pic.colour(at.0, at.1) {
        let row = Rect::from_min_max(pos2(outer.min.x, pic_rect.max.y), outer.max);
        let swatch = Rect::from_center_size(
            pos2(row.min.x + row.height() / 2.0 + 2.0, row.center().y),
            vec2(row.height() - 8.0, row.height() - 8.0),
        );
        painter.rect_filled(
            swatch,
            CornerRadius::same(3),
            Color32::from_rgb(c[0], c[1], c[2]),
        );
        painter.text(
            pos2(swatch.max.x + 8.0, row.center().y),
            Align2::LEFT_CENTER,
            geometry::hex(c),
            pt(sk, "screen_coords_pt", true),
            ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::editors::PointField;

    fn editor(r: ScreenRequest) -> Purpose {
        Purpose::Editor(r)
    }

    #[test]
    fn each_request_gets_its_overlay() {
        let node = || "n".to_string();
        let point = ScreenRequest::PickPoint {
            node: node(),
            field: PointField::Position,
        };
        assert_eq!(editor(point).mode(), Some(Mode::Point));
        assert_eq!(
            editor(ScreenRequest::PickRegion { node: node() }).mode(),
            Some(Mode::SearchArea)
        );
        assert_eq!(
            editor(ScreenRequest::CaptureImage { node: node() }).mode(),
            Some(Mode::Capture)
        );
        assert_eq!(
            editor(ScreenRequest::PickColour { node: node() }).mode(),
            Some(Mode::Colour)
        );
        assert_eq!(
            editor(ScreenRequest::TestMatch { node: node() }).mode(),
            None
        );
        assert_eq!(Purpose::SettingsRegion.mode(), Some(Mode::Region));
        assert_eq!(Purpose::Spot.mode(), Some(Mode::Point));
        assert!(!Purpose::SettingsRegion.hides_window());
        assert!(Purpose::Spot.hides_window());
    }

    #[test]
    fn the_overlays_say_what_2_3_7_said() {
        assert_eq!(
            Mode::Point.title(),
            "Click to set position  •  Esc to cancel"
        );
        assert_eq!(
            Mode::Region.title(),
            "Drag to select region\n\nPress Esc to cancel"
        );
        assert_eq!(
            Mode::Capture.title(),
            "Drag to select the region to capture\n\nPress Esc to cancel"
        );
        assert_eq!((Mode::Region.min_size(), Mode::Capture.min_size()), (10, 8));
    }

    #[test]
    fn the_colour_under_the_pointer_is_read_left_of_the_main_monitor() {
        let rgba: Vec<u8> = (0..4u8).flat_map(|i| [i, 10 * i, 100, 255]).collect();
        let pic = Picture {
            desk: Desk {
                x: -2,
                y: 0,
                w: 2,
                h: 2,
            },
            texture: TextureId::default(),
            rgba: &rgba,
        };
        assert_eq!(pic.colour(-2, 0), Some([0, 0, 100]));
        assert_eq!(pic.colour(-1, 1), Some([3, 30, 100]));
        assert_eq!(pic.colour(0, 0), None);
    }
}
