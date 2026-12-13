// SPDX-License-Identifier: GPL-3.0-or-later
//! Compact mode: one button folds the whole window into the auto-clicker
//! panel, and the same button grows it back.
//!
//! The animation is "Vacuum" (the maintainer's pick, 13 Dec; the "D · Vacuum" card
//! of `private/visuals/2026-12-13/fold-vacuum.html`). Two parts move, each
//! on its own timing (`CANVAS_IN`, `WINDOW_IN`, `WINDOW_OUT`, `CANVAS_OUT`):
//!
//! - the canvas: the editor shrinks into the fold button and fades out over
//!   the last 40 %, with accent sparks flying into the button; on the way
//!   out it grows back out of the button;
//! - the window: the frame Macronaut draws (its background and border)
//!   closes in on the panel, which grows from the drawer's height to the
//!   folded size without its top-left ever moving. Folding in, it waits
//!   for the canvas to be a quarter gone; folding out, it goes first.
//!
//! The real window never changes size for this. It is frameless and
//! see-through, so the drawn frame can shrink inside it; resizing the real
//! window every frame showed a stretched or clipped frame each time,
//! because Windows resizes before egui has painted at the new size (the
//! twitch the maintainer saw, 13 Dec). Once folded, a window region cuts the
//! window down to the panel, so clicks around it reach what is behind;
//! unfolding takes the region away first. Nothing is resized, so nothing
//! can twitch. Only an unfold that would leave the monitor moves the real
//! window, a plain move that carries what is drawn with it.
//!
//! Each part is one number from 0 (the editor) to 1 (only the panel) with
//! its own move, so a click mid-fold turns both round from where they are,
//! without a jump. One accent glow on the panel's border marks the end.
//!
//! The maths (`Curve`, `Timing`, `Move`, `Fold`, `sparks`, `view`,
//! `pull_back`) is plain and tested headless; `step`, `toggle`,
//! `fold_editor` and `panel` are the egui side.

use crate::app::App;
use crate::ui::kit::{self, Skin};
use egui::emath::TSTransform;
use egui::{
    Context, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2,
    vec2,
};

/// An easing curve over 0..1 (input clamped).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    /// Fast, then settling: CSS `cubic-bezier(.33,1,.68,1)`.
    OutCubic,
    /// Slow, fast, slow: CSS `cubic-bezier(.65,0,.35,1)`.
    InOutCubic,
}

impl Curve {
    /// The curve at `t`.
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::OutCubic => 1.0 - (1.0 - t).powi(3),
            Curve::InOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

/// When one part moves, for the whole way: it waits `delay` seconds, then
/// moves for `dur` seconds on `curve`. Part of the way takes its share of
/// both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub delay: f64,
    pub dur: f64,
    pub curve: Curve,
}

// The mock-up's keyframes run in a 2.6 s loop: `cD` (the canvas) and `wD`
// (the window). Their percentages, in seconds:

/// Folding in, the canvas: `cD` 0 % to 10 %, in-out.
pub const CANVAS_IN: Timing = Timing {
    delay: 0.0,
    dur: 0.26,
    curve: Curve::InOutCubic,
};
/// Folding in, the window: `wD` 4 % to 12 %, ease-out; a quarter of the
/// way into the canvas.
pub const WINDOW_IN: Timing = Timing {
    delay: 0.104,
    dur: 0.208,
    curve: Curve::OutCubic,
};
/// Folding out, the window first: `wD` 50 % to 58 %, ease-out.
pub const WINDOW_OUT: Timing = Timing {
    delay: 0.0,
    dur: 0.208,
    curve: Curve::OutCubic,
};
/// Folding out, the canvas grows back: `cD` 52 % to 62 %, ease-out.
pub const CANVAS_OUT: Timing = Timing {
    delay: 0.052,
    dur: 0.26,
    curve: Curve::OutCubic,
};

/// The canvas at its smallest, inside the button.
pub const CANVAS_MIN_SCALE: f32 = 0.05;

/// One part's move from `from` to `to`, begun at `start` (seconds of egui
/// time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub from: f32,
    pub to: f32,
    pub start: f64,
    pub timing: Timing,
}

impl Move {
    /// The share of the whole way this move covers.
    fn share(&self) -> f64 {
        f64::from((self.to - self.from).abs())
    }

    /// Where the part is at `now`.
    pub fn at(&self, now: f64) -> f32 {
        let share = self.share();
        let (delay, dur) = (self.timing.delay * share, self.timing.dur * share);
        let t = now - self.start - delay;
        if dur <= 0.0 {
            return if t >= 0.0 { self.to } else { self.from };
        }
        let t = (t / dur) as f32;
        self.from + (self.to - self.from) * self.timing.curve.at(t)
    }

    /// Whether the move is over at `now`.
    pub fn done(&self, now: f64) -> bool {
        let share = self.share();
        // A hair of slack: the end time read back from f64 time.
        now - self.start >= (self.timing.delay + self.timing.dur) * share - 1e-9
    }
}

/// A window rectangle on the screen: `[x, y, w, h]` in physical pixels of
/// the virtual desktop (negative left of or above the main monitor).
pub type ScreenRect = [i32; 4];

/// The fold's state, kept in `UiState`.
///
/// The real window keeps its size the whole time (see the module notes):
/// the fold is only what is drawn in it, and, at rest, a region that cuts
/// the window down to the panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fold {
    /// Where the fold is going (and stays): true is only the panel.
    pub folded: bool,
    /// The window's part this frame: 0 the whole window, 1 the panel.
    pub window: f32,
    /// The canvas's part this frame: 0 all there, 1 gone into the button.
    pub canvas: f32,
    /// The moves under way (window, canvas), if any.
    pub moves: Option<(Move, Move)>,
    /// When the last fold in began: the sparks fly from then.
    pub sparks_from: Option<f64>,
    /// An unfold that would leave the monitor glides the window back onto
    /// it: its top-left when unfolded (window part 0) and when folded
    /// (part 1), in screen pixels.
    pub slide: Option<([i32; 2], [i32; 2])>,
    /// Where the glide last put the window.
    pub slid_to: Option<[i32; 2]>,
    /// The window is cut down to the panel.
    pub region: bool,
    /// When the glow at the end of a move began.
    pub glow: Option<f64>,
    /// Whether the drawer was open before the fold, to leave it so after.
    pub drawer_before: bool,
}

/// `a` to `b` at `t`.
fn mix(a: i32, b: i32, t: f32) -> f32 {
    a as f32 + (b - a) as f32 * t
}

/// Where a window at `window` must go to be all inside `work` (a monitor's
/// work area), or `None` when it already is (or is bigger, and its
/// top-left is inside).
pub fn pull_back(window: ScreenRect, work: ScreenRect) -> Option<[i32; 2]> {
    let [x, y, w, h] = window;
    let [wx, wy, ww, wh] = work;
    let nx = x.min(wx + ww - w).max(wx);
    let ny = y.min(wy + wh - h).max(wy);
    (nx != x || ny != y).then_some([nx, ny])
}

impl Fold {
    /// The fold as the app starts: folded when it was closed folded.
    pub fn at_start(folded: bool) -> Fold {
        let v = if folded { 1.0 } else { 0.0 };
        Fold {
            folded,
            window: v,
            canvas: v,
            ..Default::default()
        }
    }

    /// Anything but the plain editor: folded, folding or unfolding.
    pub fn active(&self) -> bool {
        self.folded || self.moves.is_some() || self.window > 0.0 || self.canvas > 0.0
    }

    /// A move is under way.
    pub fn animating(&self) -> bool {
        self.moves.is_some()
    }

    /// Folded and still: only the panel.
    pub fn at_rest_folded(&self) -> bool {
        self.folded && !self.animating()
    }

    /// The two parts at `now`: (window, canvas).
    pub fn parts_at(&self, now: f64) -> (f32, f32) {
        self.moves
            .map_or((self.window, self.canvas), |(w, c)| (w.at(now), c.at(now)))
    }

    /// Turns the fold round at `now`, each part from where it is.
    pub fn toggle(&mut self, now: f64) {
        let (w0, c0) = self.parts_at(now);
        self.folded = !self.folded;
        let (to, tw, tc) = if self.folded {
            (1.0, WINDOW_IN, CANVAS_IN)
        } else {
            (0.0, WINDOW_OUT, CANVAS_OUT)
        };
        let mv = |from, timing| Move {
            from,
            to,
            start: now,
            timing,
        };
        self.moves = Some((mv(w0, tw), mv(c0, tc)));
        (self.window, self.canvas) = (w0, c0);
        self.sparks_from = self.folded.then_some(now);
        self.glow = None;
    }

    /// Moves to `now`. Returns true on the frame the moves end.
    pub fn advance(&mut self, now: f64) -> bool {
        let Some((w, c)) = self.moves else {
            return false;
        };
        if w.done(now) && c.done(now) {
            (self.window, self.canvas) = (w.to, c.to);
            self.moves = None;
            self.glow = Some(now);
            true
        } else {
            (self.window, self.canvas) = (w.at(now), c.at(now));
            false
        }
    }

    /// Where the glide puts the window at window part `w`, if one runs.
    pub fn slide_at(&self, w: f32) -> Option<[i32; 2]> {
        let (open, folded) = self.slide?;
        let w = w.clamp(0.0, 1.0);
        Some([
            mix(open[0], folded[0], w).round() as i32,
            mix(open[1], folded[1], w).round() as i32,
        ])
    }

    /// The window's place for this frame from the glide, when it moved.
    pub fn frame_slide(&mut self) -> Option<[i32; 2]> {
        let at = self.slide_at(self.window)?;
        (self.slid_to != Some(at)).then(|| {
            self.slid_to = Some(at);
            at
        })
    }

    /// The glow's strength at `now`, 0..1: a quick rise, a slower fade,
    /// gone after `glow_s`.
    pub fn glow_at(&self, now: f64, glow_s: f64) -> f32 {
        let Some(g) = self.glow else {
            return 0.0;
        };
        if glow_s <= 0.0 {
            return 0.0;
        }
        let t = ((now - g) / glow_s) as f32;
        if !(0.0..1.0).contains(&t) {
            0.0
        } else if t < 0.2 {
            t / 0.2
        } else {
            ((1.0 - t) / 0.8).powi(2)
        }
    }

    /// The sparks at `now` (see [`sparks`]); none unless folding in.
    pub fn sparks_at(&self, now: f64, from: Rect, to: Pos2) -> Vec<Spark> {
        match self.sparks_from {
            Some(t0) if self.folded => sparks(now - t0, from, to),
            _ => Vec::new(),
        }
    }
}

/// How the editor looks at canvas part `c`: its scale toward the fold
/// button and its opacity (gone over the last 40 %).
pub fn canvas_look(c: f32) -> (f32, f32) {
    let c = c.clamp(0.0, 1.0);
    let scale = 1.0 - (1.0 - CANVAS_MIN_SCALE) * c;
    let opacity = 1.0 - ((c - 0.6) / 0.4).clamp(0.0, 1.0);
    (scale, opacity)
}

/// One spark: where it is, its radius and its strength (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spark {
    pub at: Pos2,
    pub radius: f32,
    pub alpha: f32,
}

/// How many sparks fly.
pub const SPARKS: u32 = 10;

/// The sparks `t` seconds into a fold: each starts at its own point on the
/// canvas (`from`) after a small delay (up to 80 ms) and flies into the
/// button (`to`) over 260 to 380 ms, faster and faster, shrinking and
/// fading as it goes (the mock-up's `sp`). The scatter is fixed, so every
/// fold looks alike.
pub fn sparks(t: f64, from: Rect, to: Pos2) -> Vec<Spark> {
    (0..SPARKS)
        .filter_map(|i| {
            let h = |k: u32| f64::from((i * 7 + k * 11 + 3) % 19) / 18.0;
            // Spread over 0 to 80 ms, in a shuffled order.
            let delay = 0.08 * f64::from((i * 3) % SPARKS) / f64::from(SPARKS - 1);
            let len = 0.26 + 0.12 * h(2);
            let u = (t - delay) / len;
            if !(0.0..1.0).contains(&u) {
                return None;
            }
            let start = pos2(
                from.min.x + from.width() * (0.1 + 0.8 * h(3) as f32),
                from.min.y + from.height() * (0.1 + 0.8 * h(4) as f32),
            );
            // CSS `cubic-bezier(.5,0,.9,.4)`: slow off the mark, then fast.
            let k = (u as f32).powi(3);
            Some(Spark {
                at: start.lerp(to, k),
                radius: 2.5 * (1.0 - 0.8 * k),
                alpha: 1.0 - k,
            })
        })
        .collect()
}

/// The longest a spark flies: the last delay plus the longest flight.
pub const SPARKS_S: f64 = 0.08 + 0.38;

/// The folded panel's size, in points.
pub fn compact_size(sk: Skin) -> Vec2 {
    vec2(sk.n("clicker_drawer_w"), sk.n("compact_h"))
}

/// Where the fold puts things in the window this frame, in points. The
/// window itself never moves for the fold, so these are screen places too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The plain editor: nothing folds.
    pub plain: bool,
    /// Folded and still: only the panel.
    pub rest: bool,
    /// The window as drawn: its background and border, closing in on the
    /// panel. The real window around it is see-through.
    pub window: Rect,
    /// The panel. Its top-left never moves; its height eases from the
    /// drawer's to the folded size.
    pub panel: Rect,
    /// The fold button's centre.
    pub button: Pos2,
}

/// The fold's layout this frame in the window `full`, where the open
/// drawer is `drawer`.
pub fn view(fold: &Fold, sk: Skin, full: Rect, drawer: Rect) -> View {
    let plain = !fold.active();
    let rest = fold.at_rest_folded();
    let w = if rest {
        1.0
    } else {
        fold.window.clamp(0.0, 1.0)
    };
    let folded = Rect::from_min_size(drawer.min, compact_size(sk));
    let (window, panel) = if plain {
        (full, drawer)
    } else {
        let lerp =
            |a: Rect, b: Rect| Rect::from_min_max(a.min.lerp(b.min, w), a.max.lerp(b.max, w));
        let size = drawer.size() + (folded.size() - drawer.size()) * w;
        (lerp(full, folded), Rect::from_min_size(drawer.min, size))
    };
    View {
        plain,
        rest,
        window,
        panel,
        button: button_in(sk, panel),
    }
}

/// The panel's rect in window pixels at `ppp`, for the region.
pub fn region_px(panel: Rect, origin: Pos2, ppp: f32) -> [i32; 4] {
    let min = (panel.min - origin) * ppp;
    let size = panel.size() * ppp;
    [
        min.x.round() as i32,
        min.y.round() as i32,
        size.x.round() as i32,
        size.y.round() as i32,
    ]
}

/// The button's click: folds or unfolds, from wherever the fold is.
pub fn toggle(app: &mut App, ctx: &Context) {
    let now = ctx.input(|i| i.time);
    if !app.ui.fold.active() {
        app.ui.fold.drawer_before = app.ui.drawer_open;
    }
    if app.ui.fold.at_rest_folded() {
        // Unfolding: the whole window back, still see-through around the
        // panel; and if the whole window would leave the monitor (the
        // compact one was dragged near an edge), a glide back onto it.
        if let Some(h) = app.hwnd {
            macronaut_win::desktop::set_window_region(h, None);
            app.ui.fold.slide = macronaut_win::desktop::window_rect(h).and_then(|r| {
                let work = macronaut_win::desktop::work_area_at(r[0] + r[2] / 2, r[1] + r[3] / 2)?;
                pull_back(r, work).map(|to| (to, [r[0], r[1]]))
            });
        }
        app.ui.fold.region = false;
        app.ui.fold.slid_to = None;
    }
    app.ui.fold.toggle(now);
    // The hotkey starts what the drawer shows: the auto-clicker, while
    // the window is only the panel.
    app.ui.drawer_open = true;
    ctx.request_repaint();
}

/// One frame of the fold: moves it on, glides the window when an unfold
/// pulls it back onto the monitor, and cuts the window down to the panel
/// once it rests folded (`panel`, last frame's or this one's).
pub fn step(app: &mut App, ctx: &Context, sk: Skin, panel_px: [i32; 4]) {
    let now = ctx.input(|i| i.time);
    let fold = &mut app.ui.fold;
    let ended = fold.advance(now);
    if ended && !fold.folded {
        app.ui.drawer_open = fold.drawer_before;
    }
    let glide = fold.frame_slide();
    if ended {
        fold.slide = None;
        fold.slid_to = None;
    }
    let cut = fold.at_rest_folded() && !fold.region;
    if cut {
        fold.region = true;
    }
    let fold = &app.ui.fold;
    let sparking = fold.folded && fold.sparks_from.is_some_and(|t0| now - t0 < SPARKS_S);
    let glowing = fold.glow_at(now, f64::from(sk.n("fold_glow_s"))) > 0.0;
    if fold.animating() || sparking || glowing {
        ctx.request_repaint();
    }
    if let Some(h) = app.hwnd {
        if let Some([x, y]) = glide {
            // A plain move: what is drawn moves with the window.
            macronaut_win::desktop::move_window(h, x, y);
        }
        if cut {
            macronaut_win::desktop::set_window_region(h, Some(panel_px));
        }
    }
}

/// The editor while it folds, at canvas part `c`: shrunk into `button`
/// (the fold button's centre) and faded.
pub fn fold_editor(ui: &mut Ui, c: f32, button: Pos2, draw: impl FnOnce(&mut Ui)) {
    let (k, opacity) = canvas_look(c);
    ui.multiply_opacity(opacity);
    let t = TSTransform::new(button.to_vec2() * (1.0 - k), k);
    ui.with_visual_transform(t, draw);
}

/// The sparks of a fold in, over everything, in the theme's accent.
pub fn draw_sparks(app: &App, ctx: &Context, sk: Skin, from: Rect, to: Pos2) {
    let now = ctx.input(|i| i.time);
    let sparks = app.ui.fold.sparks_at(now, from, to);
    if sparks.is_empty() {
        return;
    }
    let painter = ctx.layer_painter(LayerId::new(
        Order::Foreground,
        Id::unique("macronaut-compact-sparks"),
    ));
    let accent = sk.c("accent");
    for s in sparks {
        painter.circle_filled(s.at, s.radius, kit::fade(accent, s.alpha));
    }
}

/// Where the fold button sits in a panel at `rect` (left of the close
/// chevron).
pub fn button_in(sk: Skin, rect: Rect) -> Pos2 {
    let h = sk.n("control_h");
    pos2(
        rect.max.x - sk.n("gap_m") - h * 1.5 - sk.n("gap_s"),
        rect.min.y + sk.n("gap_m") + h / 2.0,
    )
}

/// The open drawer's rect in a window laid out as `left`.
pub fn drawer_rect(sk: Skin, left: Rect) -> Rect {
    Rect::from_min_max(
        left.min,
        pos2(left.min.x + sk.n("clicker_drawer_w"), left.max.y),
    )
}

/// The panel while the window is folded or folding. `rect` is the panel's
/// place this frame ([`panel_rect`]) and `w` the window part.
pub fn panel(app: &mut App, ctx: &Context, sk: Skin, rect: Rect, w: f32) {
    let w = w.clamp(0.0, 1.0);
    let radius = sk.n("radius_card") + (sk.n("window_radius") - sk.n("radius_card")) * w;
    let id = Id::unique("macronaut-compact");
    egui::Area::new(id)
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(rect.expand(32.0));
            ui.interact(rect, id.with("sheet"), Sense::click());
            let p = ui.painter();
            if w < 1.0 {
                p.add(kit::panels::shadow(sk).as_shape(rect, radius));
            }
            p.rect(
                rect,
                radius,
                sk.c("panel"),
                Stroke::new(1.0, sk.c("border")),
                StrokeKind::Inside,
            );
            let inner = rect.shrink(sk.n("gap_m"));
            let mut body = ui.new_child(UiBuilder::new().max_rect(inner));
            body.set_clip_rect(rect.shrink(1.0));
            body.spacing_mut().item_spacing = vec2(sk.n("gap_s"), sk.n("gap_s"));
            crate::ui::clicker::contents(app, &mut body, sk);
        });
    glow(app, ctx, sk, rect, radius);
}

/// The accent glow along `rect`'s border at the end of a move.
pub fn glow(app: &App, ctx: &Context, sk: Skin, rect: Rect, radius: f32) {
    let now = ctx.input(|i| i.time);
    let a = app.ui.fold.glow_at(now, f64::from(sk.n("fold_glow_s")));
    if a <= 0.0 {
        return;
    }
    let p = ctx.layer_painter(LayerId::new(
        Order::Foreground,
        Id::unique("macronaut-compact-glow"),
    ));
    let accent = sk.c("accent");
    let peak = sk.n("fold_glow_alpha");
    p.rect_stroke(
        rect.shrink(2.0),
        (radius - 2.0).max(0.0),
        Stroke::new(5.0, kit::fade(accent, a * peak * 0.35)),
        StrokeKind::Inside,
    );
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(1.5, kit::fade(accent, a * peak)),
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A whole fold in: the window's end.
    const IN_S: f64 = 0.104 + 0.208;
    /// A whole fold out: the canvas's end.
    const OUT_S: f64 = 0.052 + 0.26;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn the_curves_start_and_end_in_place_and_never_go_back() {
        for curve in [Curve::OutCubic, Curve::InOutCubic] {
            assert_eq!(curve.at(0.0), 0.0);
            assert_eq!(curve.at(1.0), 1.0);
            assert_eq!(curve.at(-1.0), 0.0, "clamped below");
            assert_eq!(curve.at(2.0), 1.0, "clamped above");
            let mut last = 0.0;
            for i in 1..=100 {
                let v = curve.at(i as f32 / 100.0);
                assert!(v > last, "{curve:?} stalls or goes back at {i}");
                last = v;
            }
        }
        assert!(
            close(Curve::OutCubic.at(0.5), 0.875),
            "ease-out is fast early"
        );
        assert!(close(Curve::InOutCubic.at(0.5), 0.5), "in-out is even");
        assert!(Curve::InOutCubic.at(0.2) < 0.05, "and slow off the mark");
    }

    #[test]
    fn the_canvas_shrinks_to_a_speck_and_fades_over_the_last_part() {
        assert_eq!(canvas_look(0.0), (1.0, 1.0));
        let (k, a) = canvas_look(1.0);
        assert!(close(k, CANVAS_MIN_SCALE) && a < 1e-4);
        assert_eq!(canvas_look(0.6).1, 1.0, "still all there at 60 %");
        assert!(close(canvas_look(0.8).1, 0.5));
    }

    #[test]
    fn ten_sparks_fly_into_the_button_and_are_gone_by_the_end() {
        let from = Rect::from_min_max(pos2(236.0, 92.0), pos2(1236.0, 724.0));
        let to = pos2(360.0, 120.0);
        let at = |t| sparks(t, from, to);
        assert!(at(-0.01).is_empty());
        assert!(!at(0.001).is_empty(), "the first leaves at once");
        assert_eq!(at(0.1).len(), SPARKS as usize, "all ten in flight");
        assert!(at(SPARKS_S).is_empty(), "all in by {SPARKS_S} s");
        // Each starts on the canvas, moves faster and faster, and ends at
        // the button.
        let starts = at(0.085);
        for s in &starts {
            assert!(from.contains(s.at) && s.alpha > 0.9 && s.radius > 2.0);
        }
        let d = |t: f64| at(t).iter().map(|s| (s.at - to).length()).sum::<f32>();
        let (a, b, c) = (d(0.09), d(0.16), d(0.23));
        assert!(a - b < b - c, "accelerating: {a} {b} {c}");
        let near_end = at(0.33);
        assert!(near_end.iter().all(|s| s.alpha < 0.75));
    }

    #[test]
    fn the_glow_rises_fades_and_ends() {
        let f = Fold {
            glow: Some(5.0),
            ..Default::default()
        };
        assert_eq!(f.glow_at(5.0, 0.5), 0.0);
        assert!(close(f.glow_at(5.1, 0.5), 1.0));
        assert!(f.glow_at(5.3, 0.5) < 1.0 && f.glow_at(5.3, 0.5) > 0.0);
        assert_eq!(f.glow_at(5.5, 0.5), 0.0);
        assert_eq!(Fold::default().glow_at(5.1, 0.5), 0.0);
    }

    #[test]
    fn a_start_in_compact_mode_is_already_folded() {
        let f = Fold::at_start(true);
        assert!(f.folded && f.active() && f.at_rest_folded());
        assert_eq!((f.window, f.canvas), (1.0, 1.0));
        assert!(!Fold::at_start(false).active());
    }

    fn skin_view(fold: &Fold, full: Rect, drawer: Rect) -> View {
        let design = crate::theme::Design::load().unwrap();
        let theme = design.theme(&design.default_theme).clone();
        view(fold, Skin::new(&design, &theme), full, drawer)
    }

    /// The window and the drawer of a 1280 x 780 editor: the panel sits
    /// low and to the left, not at the window's top-left.
    const FULL: Rect = Rect {
        min: Pos2::new(0.0, 0.0),
        max: Pos2::new(1280.0, 780.0),
    };
    const DRAWER: Rect = Rect {
        min: Pos2::new(16.0, 92.0),
        max: Pos2::new(436.0, 724.0),
    };

    #[test]
    fn folding_in_the_canvas_goes_first_and_the_window_follows() {
        let mut f = Fold::default();
        f.toggle(10.0);
        assert!(f.animating());
        f.advance(10.05);
        assert!(f.canvas > 0.0, "the canvas starts at once");
        assert_eq!(f.window, 0.0, "the window waits");
        f.advance(10.104 + 0.104);
        assert!(close(f.window, 0.875), "then eases out: {}", f.window);
        assert!(f.advance(10.0 + IN_S), "done at about 300 ms");
        assert_eq!((f.window, f.canvas), (1.0, 1.0));
        assert!(f.glow.is_some(), "the glow starts as the move ends");
    }

    #[test]
    fn folding_out_the_window_goes_first_and_the_canvas_grows_back() {
        let mut f = Fold::at_start(true);
        f.toggle(5.0);
        f.advance(5.04);
        assert!(f.window < 1.0, "the window grows at once");
        assert_eq!(f.canvas, 1.0, "the canvas waits for it");
        assert!(f.advance(5.0 + OUT_S));
        assert_eq!((f.window, f.canvas), (0.0, 0.0));
        assert!(!f.active());
        assert!(
            f.sparks_at(5.1, Rect::ZERO, Pos2::ZERO).is_empty(),
            "no sparks out"
        );
    }

    #[test]
    fn the_panel_never_moves_while_the_drawn_window_closes_in_around_it() {
        let mut f = Fold::default();
        let start = skin_view(&f, FULL, DRAWER);
        assert!(start.plain && start.window == FULL && start.panel == DRAWER);
        f.toggle(0.0);
        let mut last = FULL;
        let mut t = 0.0;
        loop {
            t += 0.005;
            let ended = f.advance(t);
            let v = skin_view(&f, FULL, DRAWER);
            assert_eq!(v.panel.min, DRAWER.min, "the panel's corner at {t:.3} s");
            assert!(
                v.window.contains_rect(v.panel),
                "{:?} {:?}",
                v.window,
                v.panel
            );
            assert!(last.contains_rect(v.window), "the frame only closes in");
            last = v.window;
            if ended {
                break;
            }
        }
        let rest = skin_view(&f, FULL, DRAWER);
        assert!(rest.rest);
        assert_eq!(rest.window, rest.panel, "folded: the frame is the panel");
        assert_eq!(rest.panel.min, DRAWER.min);
        f.toggle(t + 1.0);
        let mut t2 = t + 1.0;
        loop {
            t2 += 0.005;
            let ended = f.advance(t2);
            let v = skin_view(&f, FULL, DRAWER);
            assert_eq!(v.panel.min, DRAWER.min, "unfolding, at {t2:.3} s");
            assert!(v.window.contains_rect(v.panel));
            if ended {
                break;
            }
        }
        let end = skin_view(&f, FULL, DRAWER);
        assert!(end.plain && end.window == FULL && end.panel == DRAWER);
    }

    #[test]
    fn a_click_halfway_turns_round_with_the_panel_still() {
        let mut f = Fold::default();
        f.toggle(0.0);
        f.advance(0.18);
        let (w, c) = (f.window, f.canvas);
        assert!(w > 0.0 && w < 1.0 && c > 0.0 && c < 1.0, "{w} {c}");
        let before = skin_view(&f, FULL, DRAWER).window;
        f.toggle(0.18);
        let (w1, c1) = f.parts_at(0.18);
        assert!(close(w1, w) && close(c1, c), "no jump at the turn");
        assert_eq!(skin_view(&f, FULL, DRAWER).window, before);
        let mut t = 0.18;
        while !f.advance(t) {
            t += 0.005;
            assert_eq!(skin_view(&f, FULL, DRAWER).panel.min, DRAWER.min);
        }
        assert!(!f.active());
    }

    #[test]
    fn the_region_is_the_panel_in_window_pixels() {
        let panel = Rect::from_min_size(pos2(16.0, 92.0), vec2(420.0, 540.0));
        assert_eq!(region_px(panel, Pos2::ZERO, 1.25), [20, 115, 525, 675]);
        assert_eq!(region_px(panel, Pos2::ZERO, 1.0), [16, 92, 420, 540]);
    }

    #[test]
    fn an_unfold_that_would_leave_the_monitor_glides_back_onto_it() {
        let work = [0, 0, 1920, 1040];
        assert_eq!(pull_back([100, 50, 1600, 975], work), None, "inside");
        assert_eq!(pull_back([1780, 785, 1600, 975], work), Some([320, 65]));
        assert_eq!(
            pull_back([-3400, 200, 1600, 975], [-1920, 0, 1920, 1040]),
            Some([-1920, 65]),
            "a monitor left of the main one"
        );
        let mut f = Fold::at_start(true);
        f.slide = Some(([320, 65], [1780, 785]));
        f.toggle(0.0);
        assert_eq!(f.frame_slide(), Some([1780, 785]), "starts where it is");
        assert_eq!(f.frame_slide(), None, "no resend when still");
        let mut last = 1780;
        let mut t = 0.0;
        while !f.advance(t) {
            t += 0.005;
            if let Some([x, _]) = f.frame_slide() {
                assert!(x <= last, "one way only");
                last = x;
            }
        }
        assert_eq!(f.slide_at(f.window), Some([320, 65]), "ends on the monitor");
    }
}
