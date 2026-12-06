// SPDX-License-Identifier: GPL-3.0-or-later
//! The one-time zoom hint: a small "zoom in to inspect the nodes" note that
//! disappears again after the first zoom. A
//! fitted script can be too small to read, and nothing else says the canvas
//! zooms. Once a script with steps is on the canvas and nothing else is on
//! the screen, a small pill at the top of the canvas says so. The first zoom
//! (wheel, trackpad or pinch) ends it for good (`zoom_hint_shown`); until
//! then it waits for the next quiet moment, across launches.
//!
//! It is painted, never interactive, so it takes no clicks, and it sits in
//! the canvas's fit padding (`fit_padding`, 40 px) above the nodes.

use crate::app::App;
use crate::canvas::Canvas;
use crate::ui::kit::{self, Skin};
use crate::ui::overlay::Overlay;
use egui::{Align2, Context, Id, Order, Rect, Stroke, StrokeKind, pos2, vec2};

/// The words on the pill.
pub const TEXT: &str = "Scroll to zoom in and inspect the nodes";

/// Steps beyond Start and End that make a script worth zooming into.
const MIN_NODES: usize = 3;

/// Whether the hint is on screen this frame.
pub fn due(app: &App) -> bool {
    !app.settings.zoom_hint_shown
        && Canvas::node_count(&app.script) >= MIN_NODES
        && app.ui.overlay == Overlay::None
        && app.startup.moments.is_empty()
        && !app.startup.showcase
        && !app.run.busy()
}

/// After the canvas took this frame's input: a zoom ends the hint for good.
/// Any zoom counts, also one made before the hint was ever shown: whoever
/// zoomed knows.
pub fn after_canvas(app: &mut App) {
    if app.canvas.take_user_zoomed() && !app.settings.zoom_hint_shown {
        app.settings.zoom_hint_shown = true;
        if let Some(d) = app.data.clone() {
            crate::store::flush_settings(app, &d);
        }
    }
}

/// The pill's rectangle: centred at the top of the canvas, inside the fit
/// padding.
pub fn rect(sk: Skin, canvas: Rect, text_width: f32) -> Rect {
    let h = sk.n("toast_h") * 0.75;
    let w = text_width + 2.0 * sk.n("gap_l");
    Rect::from_center_size(
        pos2(canvas.center().x, canvas.min.y + sk.n("gap_s") + h / 2.0),
        vec2(w.min(canvas.width() - 2.0 * sk.n("gap_s")), h),
    )
}

/// Paints the hint over the top of `canvas` when it is due.
pub fn show(app: &App, ctx: &Context, sk: Skin, canvas: Rect) {
    if !due(app) {
        return;
    }
    let font = sk.font(sk.n("font_body"));
    let g = ctx.fonts_mut(|f| f.layout_no_wrap(TEXT.into(), font.clone(), sk.c("text")));
    let r = rect(sk, canvas, g.size().x);
    egui::Area::new(Id::unique("macronaut-zoom-hint"))
        .order(Order::Foreground)
        .fixed_pos(r.min)
        .interactable(false)
        .show(ctx, |ui| {
            let p = ui.painter();
            p.rect(
                r,
                r.height() / 2.0,
                kit::fade(sk.c("panel2"), 0.92),
                Stroke::new(1.0, sk.c("border")),
                StrokeKind::Inside,
            );
            p.text(r.center(), Align2::CENTER_CENTER, TEXT, font, sk.c("muted"));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let design = crate::theme::Design::load().unwrap();
        App::new(design, crate::demo::script(), "test")
    }

    #[test]
    fn shows_on_a_script_with_steps_until_the_first_zoom_then_never_again() {
        let mut a = app();
        assert!(Canvas::node_count(&a.script) >= MIN_NODES);
        assert!(due(&a), "a fresh copy with a script on the canvas shows it");
        after_canvas(&mut a);
        assert!(due(&a), "no zoom, it stays");
        a.canvas.zoom_by_user_for_test();
        after_canvas(&mut a);
        assert!(a.settings.zoom_hint_shown);
        assert!(!due(&a), "gone after the first zoom");
        assert!(!a.canvas.take_user_zoomed(), "the zoom was taken once");
    }

    #[test]
    fn waits_for_a_quiet_moment() {
        let mut a = app();
        a.ui.overlay = Overlay::Library;
        assert!(!due(&a), "not over a panel");
        a.ui.overlay = Overlay::None;
        a.startup.showcase = true;
        assert!(!due(&a), "not while the showcase runs");
        a.startup.showcase = false;
        a.script = macronaut_core::script::Script::blank();
        assert!(!due(&a), "not on an empty canvas");
    }

    #[test]
    fn sits_in_the_fit_padding_and_never_wider_than_the_canvas() {
        let design = crate::theme::Design::load().unwrap();
        let theme = design.theme("cosmic").clone();
        let sk = Skin::new(&design, &theme);
        let canvas = Rect::from_min_size(pos2(100.0, 50.0), vec2(600.0, 400.0));
        let r = rect(sk, canvas, 250.0);
        assert!(r.min.y > canvas.min.y);
        assert!(
            r.max.y <= canvas.min.y + design.n("fit_padding"),
            "a fitted script starts below it"
        );
        assert!((r.center().x - canvas.center().x).abs() < 0.01);
        assert!(rect(sk, canvas, 5000.0).width() < canvas.width());
    }
}
