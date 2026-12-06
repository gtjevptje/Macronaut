// SPDX-License-Identifier: GPL-3.0-or-later
//! The screen lane's screenshot states. An overlay is drawn inside the
//! normal window over a made-up desktop of two monitors, the left one at
//! negative x, so a screenshot run shows it without grabbing the screen
//! or opening a window over the user's desktop.

use super::geometry::Desk;
use super::matchtest;
use super::overlay::{self, Mode, Picture, Pointer};
use crate::app::App;
use crate::ui::editors::MatchResult;
use crate::ui::kit::Skin;
use egui::{Context, Id, LayerId, Order, TextureHandle};
use macronaut_engine::traits::{Desktop, Frame};

/// A screen lane state to photograph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutsideShot {
    /// `overlay-point`: picking a position.
    OverlayPoint,
    /// `overlay-region`: dragging the click region.
    OverlayRegion,
    /// `overlay-colour`: picking a colour with the loupe.
    OverlayColour,
    /// `recording`: the window while live input is recorded.
    Recording,
    /// `match-preview`: the Match test panel over a Detect image editor.
    MatchPreview,
}

impl OutsideShot {
    /// The state named on the command line.
    pub fn from_name(name: &str) -> Option<OutsideShot> {
        Some(match name {
            "overlay-point" => OutsideShot::OverlayPoint,
            "overlay-region" => OutsideShot::OverlayRegion,
            "overlay-colour" => OutsideShot::OverlayColour,
            "recording" => OutsideShot::Recording,
            "match-preview" => OutsideShot::MatchPreview,
            _ => return None,
        })
    }
}

/// An overlay drawn in the window for a screenshot.
pub struct ShotView {
    mode: Mode,
    desk: Desk,
    rgba: Vec<u8>,
    pointer: Pointer,
    texture: Option<TextureHandle>,
}

/// The made-up desktop: two 1280 x 1560 monitors, the left one at
/// x = -1280, so it maps two desktop pixels to one window point.
pub const DESK: Desk = Desk {
    x: -1280,
    y: 0,
    w: 2560,
    h: 1560,
};

/// Boxes painted on the made-up desktop, desktop pixels and colour.
const BOXES: &[([i32; 4], [u8; 3])] = &[
    // A browser window on the left monitor, its title bar and a page.
    ([-1180, 160, 1000, 760], [236, 238, 243]),
    ([-1180, 160, 1000, 56], [52, 58, 74]),
    ([-1120, 280, 420, 36], [120, 132, 160]),
    ([-1120, 350, 880, 22], [200, 204, 214]),
    ([-1120, 390, 760, 22], [200, 204, 214]),
    // A game on the main monitor: sky, ground, a gold button, a red gem.
    ([80, 120, 1120, 1080], [38, 92, 156]),
    ([80, 860, 1120, 340], [54, 120, 66]),
    ([420, 560, 440, 150], [232, 178, 52]),
    ([470, 600, 340, 70], [250, 214, 120]),
    ([980, 300, 120, 120], [214, 46, 72]),
    // The taskbars.
    ([-1280, 1500, 1280, 60], [24, 26, 34]),
    ([0, 1500, 1280, 60], [24, 26, 34]),
];

/// The made-up desktop's pixels: a soft wallpaper per monitor and the
/// boxes above.
pub fn desktop_rgba() -> Vec<u8> {
    let (w, h) = (DESK.w as usize, DESK.h as usize);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let left = (x as i32 + DESK.x) < 0;
            let t = y as f32 / h as f32;
            let base = if left {
                [30.0 + 40.0 * t, 34.0 + 30.0 * t, 60.0 + 50.0 * t]
            } else {
                [70.0 + 60.0 * t, 46.0 + 30.0 * t, 98.0 + 40.0 * t]
            };
            let i = (y * w + x) * 4;
            px[i..i + 4].copy_from_slice(&[base[0] as u8, base[1] as u8, base[2] as u8, 255]);
        }
    }
    for ([bx, by, bw, bh], c) in BOXES {
        for y in *by..by + bh {
            for x in *bx..bx + bw {
                let (fx, fy) = ((x - DESK.x) as usize, (y - DESK.y) as usize);
                if fx < w && fy < h {
                    let i = (fy * w + fx) * 4;
                    px[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        }
    }
    px
}

/// Uploads a screenshot as a texture, shrunk when it is larger than the
/// graphics card takes; the loupe magnifies with sharp pixels.
pub fn upload(ctx: &Context, name: &str, desk: Desk, rgba: &[u8]) -> TextureHandle {
    let max = ctx.input(|i| i.max_texture_side).max(1) as u32;
    let size = [desk.w as usize, desk.h as usize];
    let image = if desk.w <= max && desk.h <= max {
        egui::ColorImage::from_rgba_unmultiplied(size, rgba)
    } else {
        let k = (max as f32 / desk.w.max(desk.h) as f32).min(1.0);
        let (nw, nh) = (
            ((desk.w as f32 * k) as u32).max(1),
            ((desk.h as f32 * k) as u32).max(1),
        );
        match image::RgbaImage::from_raw(desk.w, desk.h, rgba.to_vec()) {
            Some(full) => {
                let small =
                    image::imageops::resize(&full, nw, nh, image::imageops::FilterType::Triangle);
                egui::ColorImage::from_rgba_unmultiplied([nw as usize, nh as usize], small.as_raw())
            }
            None => egui::ColorImage::filled([1, 1], egui::Color32::BLACK),
        }
    };
    ctx.load_texture(name, image, egui::TextureOptions::NEAREST)
}

fn view(mode: Mode, at: (i32, i32), from: Option<(i32, i32)>) -> ShotView {
    ShotView {
        mode,
        desk: DESK,
        rgba: desktop_rgba(),
        pointer: Pointer { at: Some(at), from },
        texture: None,
    }
}

/// The made-up desktop as a frame, for the match preview.
fn frame() -> Frame {
    Frame {
        width: DESK.w,
        height: DESK.h,
        rgba: desktop_rgba(),
        desktop: Desktop {
            x: DESK.x,
            y: DESK.y,
            w: DESK.w as i32,
            h: DESK.h as i32,
        },
    }
}

/// Puts the window in `s`.
pub fn apply(app: &mut App, s: OutsideShot) {
    match s {
        OutsideShot::OverlayPoint => {
            app.outside.shot = Some(view(Mode::Point, (-420, 610), None));
        }
        OutsideShot::OverlayRegion => {
            app.outside.shot = Some(view(Mode::Region, (980, 1010), Some((140, 420))));
        }
        OutsideShot::OverlayColour => {
            app.outside.shot = Some(view(Mode::Colour, (472, 603), None));
        }
        OutsideShot::Recording => app.run.toggle_recording(),
        OutsideShot::MatchPreview => {
            crate::shot::apply(
                app,
                crate::shot::ShotState::Edit(crate::shot::EditShot::DetectImage),
            );
            let node = app.ui.editor.session.as_ref().map(|s| s.id.clone());
            if let Some(node) = node {
                let result = MatchResult::Image { pct: 96, need: 90 };
                crate::ui::editors::show_match_result(app, &node, result);
            }
            // The gold button on the main monitor, in frame pixels.
            let found = [420 - DESK.x, 560, 440, 150];
            let label = matchtest::image_label(96, 90);
            if let Some(p) = matchtest::preview(&frame(), found, true, label) {
                app.outside.preview = Some(super::preview::Shown::new(p));
            }
        }
    }
}

/// Draws a screenshot overlay over the whole window.
pub fn show(app: &mut App, ctx: &Context, sk: Skin) {
    let Some(v) = app.outside.shot.as_mut() else {
        return;
    };
    let texture = v
        .texture
        .get_or_insert_with(|| upload(ctx, "macronaut-shot-overlay", v.desk, &v.rgba))
        .id();
    let painter = ctx.layer_painter(LayerId::new(
        Order::Foreground,
        Id::unique("screen-shot-overlay"),
    ));
    let rect = ctx.content_rect();
    let pic = Picture {
        desk: v.desk,
        texture,
        rgba: &v.rgba,
    };
    overlay::paint(&painter, rect, sk, v.mode, &pic, &v.pointer);
}

/// A preview, as the screenshot of the panel shows it.
#[cfg(test)]
pub fn sample_preview() -> Option<matchtest::Preview> {
    matchtest::preview(&frame(), [1700, 560, 440, 150], false, String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_made_up_desktop_has_its_boxes_left_of_the_main_monitor() {
        let px = desktop_rgba();
        assert_eq!(px.len(), 2560 * 1560 * 4);
        let pic = Picture {
            desk: DESK,
            texture: egui::TextureId::default(),
            rgba: &px,
        };
        assert_eq!(pic.colour(-1000, 600), Some([236, 238, 243]));
        assert_eq!(pic.colour(500, 620), Some([250, 214, 120]));
        let p = sample_preview().map(|p| (p.width, p.height));
        assert_eq!(p, Some((760, 463)));
    }
}
