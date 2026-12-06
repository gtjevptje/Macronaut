// SPDX-License-Identifier: GPL-3.0-or-later
//! The opening flourish: about a second, drawn over the whole window the
//! first time it appears on a normal start. The helmet eases in at the
//! centre, an orbit in the accent colour sweeps once around it with a
//! green satellite, the canvas grid switches on outward from the centre and
//! the name fades in; then the layer fades away and the helmet flies to its
//! place in the title bar.
//!
//! It is a picture, never a gate: it takes no input, so a click or key
//! ends it on the frame it arrives and still reaches the interface below.
//! It plays only when `main` arms it ([`Intro::on_start`]); tests and
//! screenshot runs leave it [`Intro::Off`], apart from the three frozen
//! `intro-*` states. Once over it never comes back and asks for no repaint.

use crate::app::App;
use crate::theme::Design;
use crate::ui::kit::Skin;
use egui::{Context, LayerId, Order, Rect};

mod paint;

/// Where the opening is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Intro {
    /// Never plays (tests, screenshot runs, animations switched off).
    #[default]
    Off,
    /// Plays from the first frame the window draws.
    Armed,
    /// Playing since this window time, in seconds.
    Playing {
        /// `egui` input time of the first frame.
        started: f64,
    },
    /// Held at this moment, in seconds, for a screenshot state.
    Frozen(f32),
    /// Over, for good.
    Done,
}

impl Intro {
    /// The opening a normal start gets: armed when Windows has animation
    /// effects on, off when the user switched them off.
    pub fn on_start(animations_on: bool) -> Intro {
        if animations_on {
            Intro::Armed
        } else {
            Intro::Off
        }
    }
}

/// The timeline and sizes, from the `intro_*` numbers of `[shell]`. Times
/// are seconds from the first frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    /// The helmet's entrance: scale and fade.
    pub logo_in: f32,
    /// The helmet's scale at the first frame.
    pub logo_from: f32,
    /// When the orbit starts its sweep.
    pub ring_from: f32,
    /// How long the sweep takes.
    pub ring_s: f32,
    /// When the first grid dot lights.
    pub dots_from: f32,
    /// How long the lighting takes to reach the edge.
    pub dots_s: f32,
    /// How long one dot takes to light and settle.
    pub dot_pop: f32,
    /// When the name starts to fade in.
    pub word_from: f32,
    /// How long it takes.
    pub word_s: f32,
    /// When the layer starts to fade away.
    pub exit_from: f32,
    /// How long that takes; the opening ends with it.
    pub exit_s: f32,
}

impl Timing {
    /// The numbers of the design file.
    pub fn of(d: &Design) -> Timing {
        Timing {
            logo_in: d.s("intro_logo_in_s"),
            logo_from: d.s("intro_logo_from"),
            ring_from: d.s("intro_ring_from_s"),
            ring_s: d.s("intro_ring_s"),
            dots_from: d.s("intro_dots_from_s"),
            dots_s: d.s("intro_dots_s"),
            dot_pop: d.s("intro_dot_pop_s"),
            word_from: d.s("intro_word_from_s"),
            word_s: d.s("intro_word_s"),
            exit_from: d.s("intro_exit_from_s"),
            exit_s: d.s("intro_exit_s"),
        }
    }

    /// The whole opening, in seconds.
    pub fn total(&self) -> f32 {
        self.exit_from + self.exit_s
    }
}

/// What one moment of the opening draws; every share is 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The helmet's scale at the centre (1 is `intro_logo` px).
    pub logo_scale: f32,
    /// The helmet's opacity.
    pub logo_alpha: f32,
    /// How far the helmet has flown to the title bar.
    pub travel: f32,
    /// How much of the orbit the satellite has swept.
    pub sweep: f32,
    /// The orbit's opacity.
    pub ring_alpha: f32,
    /// The name's opacity.
    pub word_alpha: f32,
    /// How far the name still sits below its place, 1 at the start.
    pub word_drop: f32,
    /// The opacity of the whole layer (background, dots, orbit, name).
    pub layer: f32,
    /// The opening is over and draws nothing.
    pub over: bool,
}

/// Ease-out cubic: quick start, soft landing (entrances).
pub fn ease_out(u: f32) -> f32 {
    1.0 - (1.0 - u.clamp(0.0, 1.0)).powi(3)
}

/// Ease-in quadratic: soft start, quick end (the exit).
pub fn ease_in(u: f32) -> f32 {
    u.clamp(0.0, 1.0).powi(2)
}

/// Ease-in-out cubic (the sweep and the flight).
pub fn ease_in_out(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    if u < 0.5 {
        4.0 * u * u * u
    } else {
        1.0 - (-2.0 * u + 2.0).powi(3) / 2.0
    }
}

/// How far along `[from, from + len]` the time `t` is, 0..1.
fn span(t: f32, from: f32, len: f32) -> f32 {
    if len <= 0.0 {
        return if t >= from { 1.0 } else { 0.0 };
    }
    ((t - from) / len).clamp(0.0, 1.0)
}

/// The opening at `t` seconds.
pub fn frame_at(t: f32, tm: &Timing) -> Frame {
    let logo = ease_out(span(t, 0.0, tm.logo_in));
    let exit = span(t, tm.exit_from, tm.exit_s);
    let word = ease_out(span(t, tm.word_from, tm.word_s));
    // The orbit and the name leave in the first part of the exit: an orbit
    // with nothing in it, once the helmet has flown, reads as a leftover.
    let stay = 1.0 - ease_out(exit / 0.4);
    Frame {
        logo_scale: tm.logo_from + (1.0 - tm.logo_from) * logo,
        logo_alpha: ease_out(span(t, 0.0, tm.logo_in * 0.7)),
        travel: ease_in_out(exit),
        sweep: ease_out(span(t, tm.ring_from, tm.ring_s)),
        ring_alpha: ease_out(span(t, tm.ring_from, tm.ring_s * 0.3)) * stay,
        word_alpha: word * stay,
        word_drop: 1.0 - word,
        layer: 1.0 - ease_in(exit),
        over: t >= tm.total(),
    }
}

/// A grid dot's brightness at `t`: `reach` is its distance from the centre
/// as a share of the lit radius, `jitter` (-1..1) shifts its turn a little
/// so the grid twinkles on instead of rippling like a ring. The dot flares
/// past its resting brightness, then settles; dots fade toward the edge.
pub fn dot_alpha(t: f32, reach: f32, jitter: f32, tm: &Timing) -> f32 {
    let at = tm.dots_from + reach * tm.dots_s + jitter * tm.dot_pop * 0.3;
    let u = span(t, at, tm.dot_pop);
    if u <= 0.0 {
        return 0.0;
    }
    let rest = rest_alpha(reach);
    // Up to a flare at 40 % of the pop, then down to rest.
    let flare = if u < 0.4 {
        ease_out(u / 0.4)
    } else {
        1.0 - (1.0 - rest) * ease_out((u - 0.4) / 0.6)
    };
    flare.min(1.0)
}

/// The brightness a grid dot settles to: full at the centre, nothing at
/// the edge of the lit radius.
pub(super) fn rest_alpha(reach: f32) -> f32 {
    (1.0 - reach).clamp(0.0, 1.0).powf(0.8)
}

/// A steady pseudo-random -1..1 for grid cell `(i, j)`.
pub(super) fn jitter(i: i32, j: i32) -> f32 {
    let h = (i.wrapping_mul(73_856_093) ^ j.wrapping_mul(19_349_663)) as u32;
    let h = h.wrapping_mul(2_654_435_761);
    (h >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
}

/// Once per frame, last, over everything: moves the opening on and draws
/// it. `full` is the whole window.
pub fn show(app: &mut App, ctx: &Context, sk: Skin, full: Rect) {
    let now = ctx.input(|i| i.time);
    let t = match app.ui.intro {
        Intro::Off | Intro::Done => return,
        Intro::Frozen(t) => t,
        Intro::Armed => {
            // A window that comes up minimised, or draws its first frame
            // late because it started out of sight, skips the opening.
            let minimised = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
            if minimised || now > f64::from(sk.n("intro_first_frame_s")) {
                app.ui.intro = Intro::Done;
                return;
            }
            app.ui.intro = Intro::Playing { started: now };
            0.0
        }
        Intro::Playing { started } => {
            let pressed = ctx.input(|i| {
                i.pointer.any_pressed()
                    || i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
            });
            if pressed {
                app.ui.intro = Intro::Done;
                return;
            }
            (now - started) as f32
        }
    };
    let tm = Timing::of(&app.design);
    let f = frame_at(t, &tm);
    if f.over {
        app.ui.intro = Intro::Done;
        return;
    }
    let Some(logo) = app.logo.clone() else {
        return;
    };
    let p = ctx
        .layer_painter(LayerId::new(Order::Tooltip, egui::Id::unique("intro")))
        .with_clip_rect(full);
    let title = crate::ui::layout::areas(full, &app.design).title;
    paint::paint(&p, sk, &app.design, &tm, t, &f, full, title, logo.id());
    if matches!(app.ui.intro, Intro::Playing { .. }) {
        ctx.request_repaint();
    }
}

/// The three frozen moments of the screenshot states, in seconds.
pub const SHOT_EARLY: f32 = 0.22;
/// Everything in place, before the exit.
pub const SHOT_MID: f32 = 0.80;
/// Half way through the exit.
pub const SHOT_LATE: f32 = 0.98;

#[cfg(test)]
mod tests;
