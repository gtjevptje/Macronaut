// SPDX-License-Identifier: GPL-3.0-or-later
//! After the showcase: a bubble over the Clear button (maintainer, 8 Dec 2026:
//! "when they finish inspecting the showcase script, they could click
//! 'clear' to start building their own"). The showcase leaves Star
//! Macronaut on the canvas; this says how to get an empty one.
//!
//! It is the second step of the guide after the showcase, the zoom hint
//! (`zoom_hint`) the first: it comes once per showcase run, after the "how
//! it went" dialog has closed and once the canvas was zoomed, and goes for
//! good when the canvas is cleared or another script is opened. It is
//! painted, never interactive, so it takes no clicks.

use crate::app::App;
use crate::ui::kit::Skin;
use crate::ui::overlay::Overlay;
use crate::ui::{coach, icons};
use egui::{Context, Id, Order, Rect, pos2};
use macronaut_core::starters::STAR_MACRONAUT;

/// The words in the bubble.
pub const TEXT: &str = "Done looking? Click Clear to start your own script";

/// Turns the hint on: the showcase run just ended.
pub fn arm(app: &mut App) {
    app.ui.clear_hint = true;
}

/// Whether the showcase is still what the canvas shows: the script by its
/// name, with more than the Start step left.
fn showcase_on_canvas(app: &App) -> bool {
    app.name == STAR_MACRONAUT && app.script.nodes.len() > 1
}

/// After the frame: a cleared canvas or another script ends the hint.
pub fn after_frame(app: &mut App) {
    if app.ui.clear_hint && !showcase_on_canvas(app) {
        app.ui.clear_hint = false;
    }
}

/// Whether the bubble is on screen this frame: armed, the zoom step done,
/// the showcase still on the canvas, and nothing else over the window.
pub fn due(app: &App) -> bool {
    app.ui.clear_hint
        && app.settings.zoom_hint_shown
        && showcase_on_canvas(app)
        && app.ui.overlay == Overlay::None
        && app.startup.moments.is_empty()
        && !app.startup.showcase
        && !app.run.busy()
}

/// The bubble's rectangle: right-aligned with the Clear button `clear` (it
/// reaches past the canvas's right edge), its arrow's height above it,
/// never wider than `canvas`.
pub fn rect(sk: Skin, clear: Rect, canvas: Rect, text_width: f32) -> Rect {
    let h = coach::height(sk);
    let w = coach::width(sk, text_width).min(canvas.width() - 2.0 * sk.n("gap_s"));
    let bottom = clear.min.y - arrow(sk);
    let right = clear.max.x;
    Rect::from_min_max(pos2(right - w, bottom - h), pos2(right, bottom))
}

/// The arrow's height under the bubble.
fn arrow(sk: Skin) -> f32 {
    sk.n("gap_s") + 2.0
}

/// Paints the bubble and its arrow over the Clear button when due.
pub fn show(app: &App, ctx: &Context, sk: Skin, canvas: Rect) {
    let Some(clear) = app.ui.clear_rect else {
        return;
    };
    if !due(app) {
        return;
    }
    let tw = ctx.fonts_mut(|f| {
        f.layout_no_wrap(TEXT.into(), coach::font(sk), sk.c("text"))
            .size()
            .x
    });
    let r = rect(sk, clear, canvas, tw);
    let tip = pos2(clear.center().x, clear.min.y - 1.0);
    egui::Area::new(Id::unique("macronaut-clear-hint"))
        .order(Order::Foreground)
        .fixed_pos(r.min)
        .interactable(false)
        .show(ctx, |ui| {
            coach::bubble(ui.painter(), sk, r, icons::trash, TEXT, Some(tip));
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;
    use macronaut_core::script::Script;

    /// The window right after the showcase: Star Macronaut on the canvas.
    fn after_showcase() -> App {
        let design = crate::theme::Design::load().unwrap();
        let (_, star) = macronaut_core::starters::all()
            .into_iter()
            .find(|(n, _)| *n == STAR_MACRONAUT)
            .unwrap();
        let mut a = App::new(design, star, STAR_MACRONAUT);
        a.name = STAR_MACRONAUT.into();
        a.settings.zoom_hint_shown = true;
        arm(&mut a);
        a
    }

    #[test]
    fn it_waits_for_the_zoom_step() {
        let mut a = after_showcase();
        a.settings.zoom_hint_shown = false;
        assert!(crate::ui::zoom_hint::due(&a), "first: zoom in");
        assert!(!due(&a), "Clear comes second");
        a.canvas.zoom_by_user_for_test();
        crate::ui::zoom_hint::after_canvas(&mut a);
        assert!(!crate::ui::zoom_hint::due(&a));
        assert!(due(&a), "zoomed: now Clear");
    }

    #[test]
    fn it_comes_only_after_a_showcase_run() {
        let mut a = after_showcase();
        assert!(due(&a));
        a.ui.clear_hint = false;
        assert!(!due(&a), "not armed: no bubble");
    }

    #[test]
    fn clearing_the_canvas_ends_it_for_good() {
        let mut a = after_showcase();
        a.clear_script();
        after_frame(&mut a);
        assert!(!a.ui.clear_hint);
        // Even with the showcase back (undo), it stays gone until a run.
        let (_, star) = macronaut_core::starters::all()
            .into_iter()
            .find(|(n, _)| *n == STAR_MACRONAUT)
            .unwrap();
        a.script = star;
        assert!(!due(&a));
    }

    #[test]
    fn another_script_ends_it() {
        let mut a = after_showcase();
        a.script = crate::demo::script();
        a.name = "My script".into();
        after_frame(&mut a);
        assert!(!a.ui.clear_hint);
        assert!(!due(&a));
    }

    #[test]
    fn it_waits_while_something_else_is_over_the_window() {
        let mut a = after_showcase();
        a.startup
            .moments
            .push(crate::startup::Moment::ShowcaseDone("t".into(), "x".into()));
        assert!(!due(&a), "not over the how-it-went dialog");
        a.startup.moments.clear();
        a.ui.overlay = Overlay::Library;
        assert!(!due(&a), "not over a panel");
        a.ui.overlay = Overlay::None;
        a.startup.showcase = true;
        assert!(!due(&a), "not while the showcase runs");
        a.startup.showcase = false;
        after_frame(&mut a);
        assert!(due(&a), "a quiet window keeps it");
        assert!(Script::blank().nodes.len() <= 1, "blank means Start only");
    }

    #[test]
    fn it_sits_over_the_clear_button_inside_the_canvas() {
        let design = crate::theme::Design::load().unwrap();
        let theme = design.theme("cosmic").clone();
        let sk = Skin::new(&design, &theme);
        let canvas = Rect::from_min_size(pos2(230.0, 90.0), vec2(1000.0, 630.0));
        let clear = Rect::from_min_size(pos2(1188.0, 738.0), vec2(76.0, 32.0));
        let r = rect(sk, clear, canvas, 330.0);
        assert!(r.max.y < clear.min.y, "above the button");
        assert!(r.min.x <= clear.center().x && clear.center().x <= r.max.x);
        assert!(r.max.x <= clear.max.x && r.min.x >= canvas.min.x);
        assert!(rect(sk, clear, canvas, 5000.0).width() < canvas.width());
    }

    #[test]
    fn the_whole_window_draws_it_over_the_real_clear_button() {
        let mut a = after_showcase();
        let ctx = egui::Context::default();
        for i in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 780.0))),
                time: Some(i as f64 * 0.05),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| crate::ui::draw(&mut a, ui));
            out.textures_delta.clear();
        }
        let clear = a.ui.clear_rect.expect("the bottom bar records Clear");
        assert!(
            clear.min.x > 640.0 && clear.min.y > 600.0,
            "bottom right: {clear:?}"
        );
        assert!(a.ui.clear_hint, "still armed after drawing");
    }
}
