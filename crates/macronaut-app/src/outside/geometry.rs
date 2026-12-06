// SPDX-License-Identifier: GPL-3.0-or-later
//! The arithmetic of a screen overlay, without a window: where the
//! overlay window goes, how a pointer position maps to a desktop pixel,
//! how a drag becomes a region, and what the colour loupe shows.
//!
//! Everything is in physical pixels of the virtual desktop, whose origin
//! is the top-left of the main monitor: a monitor left of it has negative
//! x. The overlay shows a frozen screenshot of the whole desktop stretched
//! over the overlay window, so a pointer position is mapped through the
//! picture rather than through the window's own position, which Windows
//! may have nudged.

/// The virtual desktop in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Desk {
    /// Left edge (negative with a monitor left of the main one).
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
}

/// Where to put the overlay window, in egui points, for a window whose
/// scale is `ppp` (physical pixels per point).
pub fn placement(desk: Desk, ppp: f32) -> ([f32; 2], [f32; 2]) {
    let ppp = if ppp > 0.0 { ppp } else { 1.0 };
    (
        [desk.x as f32 / ppp, desk.y as f32 / ppp],
        [desk.w as f32 / ppp, desk.h as f32 / ppp],
    )
}

/// The desktop pixel under a pointer at `pos` inside an overlay whose
/// picture fills `size` (both in points, relative to the window).
pub fn to_desk(desk: Desk, pos: [f32; 2], size: [f32; 2]) -> (i32, i32) {
    let fx = if size[0] > 0.0 { pos[0] / size[0] } else { 0.0 };
    let fy = if size[1] > 0.0 { pos[1] / size[1] } else { 0.0 };
    let ix = (fx * desk.w as f32)
        .floor()
        .clamp(0.0, desk.w.saturating_sub(1) as f32);
    let iy = (fy * desk.h as f32)
        .floor()
        .clamp(0.0, desk.h.saturating_sub(1) as f32);
    (desk.x + ix as i32, desk.y + iy as i32)
}

/// Where a desktop pixel's top-left corner shows in an overlay of `size`
/// points: the inverse of [`to_desk`].
pub fn to_view(desk: Desk, x: i32, y: i32, size: [f32; 2]) -> [f32; 2] {
    let sx = if desk.w > 0 {
        size[0] / desk.w as f32
    } else {
        1.0
    };
    let sy = if desk.h > 0 {
        size[1] / desk.h as f32
    } else {
        1.0
    };
    [(x - desk.x) as f32 * sx, (y - desk.y) as f32 * sy]
}

/// The region between two corners of a drag, `[x, y, w, h]`, whichever
/// way it was dragged; its size is the distance dragged, as in 2.3.7.
pub fn region(a: (i32, i32), b: (i32, i32)) -> [i32; 4] {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    [x0, y0, x1 - x0, y1 - y0]
}

/// Whether a dragged region is big enough to keep: wider and taller than
/// `min` pixels (2.3.7: 10 for the click region, 8 for a capture).
pub fn big_enough(r: [i32; 4], min: i32) -> bool {
    r[2] > min && r[3] > min
}

/// The size label of a region, `<w> × <h>`.
pub fn size_label(r: [i32; 4]) -> String {
    format!("{} × {}", r[2], r[3])
}

/// The region in the frozen picture's own pixels, clipped to it; `None`
/// when nothing of it is on the picture.
pub fn in_picture(desk: Desk, r: [i32; 4]) -> Option<[u32; 4]> {
    let x0 = (r[0] - desk.x).max(0);
    let y0 = (r[1] - desk.y).max(0);
    let x1 = (r[0] - desk.x + r[2]).min(desk.w as i32);
    let y1 = (r[1] - desk.y + r[3]).min(desk.h as i32);
    (x1 > x0 && y1 > y0).then(|| [x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32])
}

/// The square of picture pixels the loupe magnifies around desktop pixel
/// `(x, y)`: `2 * radius + 1` wide, kept on the picture. Returns its
/// top-left in picture pixels and its side.
pub fn loupe_source(desk: Desk, x: i32, y: i32, radius: u32) -> (u32, u32, u32) {
    let side = (2 * radius + 1).min(desk.w).min(desk.h);
    let max_x = desk.w.saturating_sub(side) as i32;
    let max_y = desk.h.saturating_sub(side) as i32;
    let left = (x - desk.x - radius as i32).clamp(0, max_x);
    let top = (y - desk.y - radius as i32).clamp(0, max_y);
    (left as u32, top as u32, side)
}

/// Where the loupe box goes: right-below the pointer, flipped to the
/// other side where it would leave the overlay.
pub fn loupe_box(pointer: [f32; 2], box_size: [f32; 2], view: [f32; 2], gap: f32) -> [f32; 2] {
    let mut x = pointer[0] + gap;
    let mut y = pointer[1] + gap;
    if x + box_size[0] > view[0] {
        x = pointer[0] - gap - box_size[0];
    }
    if y + box_size[1] > view[1] {
        y = pointer[1] - gap - box_size[1];
    }
    [x.max(0.0), y.max(0.0)]
}

/// A colour as `#rrggbb`.
pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// A picture scaled to fit `max_w` wide, never enlarged: its new size.
pub fn fit_width(w: u32, h: u32, max_w: u32) -> (u32, u32) {
    if w <= max_w || w == 0 {
        return (w, h);
    }
    let nh = ((h as u64 * max_w as u64) / w as u64).max(1) as u32;
    (max_w, nh)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A main 1920 x 1080 monitor with a 1280-wide one left of it.
    const DESK: Desk = Desk {
        x: -1280,
        y: 0,
        w: 3200,
        h: 1080,
    };

    #[test]
    fn the_window_covers_the_desktop_at_any_scale() {
        assert_eq!(placement(DESK, 1.0), ([-1280.0, 0.0], [3200.0, 1080.0]));
        assert_eq!(placement(DESK, 1.25), ([-1024.0, 0.0], [2560.0, 864.0]));
        assert_eq!(placement(DESK, 0.0).0, [-1280.0, 0.0]);
    }

    #[test]
    fn a_pointer_maps_through_the_picture() {
        // The picture fills 2560 x 864 points at 125 %.
        let view = [2560.0, 864.0];
        assert_eq!(to_desk(DESK, [0.0, 0.0], view), (-1280, 0));
        assert_eq!(to_desk(DESK, [1024.0, 0.0], view), (0, 0));
        assert_eq!(to_desk(DESK, [1025.0, 400.4], view), (1, 500));
        // Off the edge stays on the last pixel.
        assert_eq!(to_desk(DESK, [9999.0, 9999.0], view), (1919, 1079));
        assert_eq!(to_view(DESK, 0, 500, view), [1024.0, 400.0]);
    }

    #[test]
    fn a_drag_becomes_a_region_either_way() {
        assert_eq!(region((-10, 5), (20, 40)), [-10, 5, 30, 35]);
        assert_eq!(region((20, 40), (-10, 5)), [-10, 5, 30, 35]);
        assert!(big_enough([0, 0, 11, 11], 10));
        assert!(!big_enough([0, 0, 10, 50], 10));
        assert_eq!(size_label([0, 0, 640, 480]), "640 × 480");
    }

    #[test]
    fn a_region_crops_the_picture_and_is_clipped() {
        assert_eq!(in_picture(DESK, [-1280, 0, 10, 10]), Some([0, 0, 10, 10]));
        assert_eq!(in_picture(DESK, [0, 0, 10, 10]), Some([1280, 0, 10, 10]));
        assert_eq!(
            in_picture(DESK, [1910, 1070, 50, 50]),
            Some([3190, 1070, 10, 10])
        );
        assert_eq!(in_picture(DESK, [5000, 0, 10, 10]), None);
    }

    #[test]
    fn the_loupe_stays_on_the_picture() {
        assert_eq!(loupe_source(DESK, 0, 500, 7), (1273, 493, 15));
        assert_eq!(loupe_source(DESK, -1280, 0, 7), (0, 0, 15));
        assert_eq!(loupe_source(DESK, 1919, 1079, 7), (3185, 1065, 15));
        let view = [1000.0, 800.0];
        assert_eq!(
            loupe_box([100.0, 100.0], [120.0, 140.0], view, 16.0),
            [116.0, 116.0]
        );
        assert_eq!(
            loupe_box([990.0, 790.0], [120.0, 140.0], view, 16.0),
            [854.0, 634.0]
        );
        assert_eq!(hex([255, 0, 16]), "#ff0010");
    }

    #[test]
    fn a_wide_picture_shrinks_to_fit() {
        assert_eq!(fit_width(3200, 1080, 760), (760, 256));
        assert_eq!(fit_width(400, 300, 760), (400, 300));
    }
}
