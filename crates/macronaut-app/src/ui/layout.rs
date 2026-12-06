// SPDX-License-Identifier: GPL-3.0-or-later
//! Where every region of the window goes, as plain rectangle maths so it
//! can be tested without a window. From top to bottom:
//! title bar, action row, palette | canvas | run-log tab, bottom
//! bar.

use crate::theme::Design;
use egui::{Rect, pos2};

/// The regions of the main window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Areas {
    /// The custom title bar.
    pub title: Rect,
    /// Hint line, Record and Play.
    pub action: Rect,
    /// The palette column with the auto-clicker chip at its foot.
    pub left: Rect,
    /// The canvas well.
    pub canvas: Rect,
    /// The vertical RUN LOG tab on the right edge.
    pub runlog_tab: Rect,
    /// Speed chips, Fit, Node settings, Library, Save, Clear.
    pub bottom: Rect,
    /// Everything under the title bar: what overlays dim.
    pub below_title: Rect,
}

/// Splits the window into its regions.
pub fn areas(full: Rect, d: &Design) -> Areas {
    let pad = d.s("pad");
    let title = Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + d.s("title_h")));
    let action = Rect::from_min_max(
        pos2(full.min.x + pad, title.max.y),
        pos2(full.max.x - pad, title.max.y + d.s("action_h")),
    );
    let bottom = Rect::from_min_max(
        pos2(full.min.x + pad, full.max.y - d.s("bottom_h")),
        pos2(full.max.x - pad, full.max.y),
    );
    let body = Rect::from_min_max(
        pos2(action.min.x, action.max.y),
        pos2(action.max.x, bottom.min.y - d.s("gap_xs")),
    );
    let left = Rect::from_min_max(body.min, pos2(body.min.x + d.s("palette_w"), body.max.y));
    let runlog_tab =
        Rect::from_min_max(pos2(body.max.x - d.s("runlog_tab_w"), body.min.y), body.max);
    let centre = Rect::from_min_max(
        pos2(left.max.x + d.s("gap_l"), body.min.y),
        pos2(runlog_tab.min.x - d.s("gap_s"), body.max.y),
    );
    Areas {
        title,
        action,
        left,
        canvas: centre,
        runlog_tab,
        bottom,
        below_title: Rect::from_min_max(pos2(full.min.x, title.max.y), full.max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    fn check(w: f32, h: f32) -> Areas {
        let d = Design::load().unwrap();
        let a = areas(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h)), &d);
        let parts = [a.title, a.action, a.left, a.canvas, a.runlog_tab, a.bottom];
        for (i, x) in parts.iter().enumerate() {
            assert!(
                x.width() > 0.0 && x.height() > 0.0,
                "region {i} is empty at {w}x{h}"
            );
            for y in &parts[i + 1..] {
                assert!(
                    x.intersect(*y).area() <= 0.0,
                    "regions overlap at {w}x{h}: {x:?} {y:?}"
                );
            }
        }
        a
    }

    #[test]
    fn regions_tile_the_window_without_overlap() {
        let a = check(1280.0, 780.0);
        // Same bones as 2.3.7: palette left of canvas, tab right of it,
        // bottom bar under everything.
        assert!(a.left.max.x < a.canvas.min.x);
        assert!(a.canvas.max.x < a.runlog_tab.min.x);
        assert!(a.canvas.max.y < a.bottom.min.y);
    }

    #[test]
    fn the_minimum_window_still_has_a_canvas() {
        let d = Design::load().unwrap();
        let a = check(d.s("min_w"), d.s("min_h"));
        assert!(a.canvas.height() > 40.0, "{:?}", a.canvas);
        assert!(a.canvas.width() > 200.0, "{:?}", a.canvas);
    }
}
