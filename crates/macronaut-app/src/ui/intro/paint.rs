// SPDX-License-Identifier: GPL-3.0-or-later
//! The painting of one moment of the opening: the layer, the lit grid, the
//! orbit around the helmet, the helmet and the name.

use super::{Frame, Timing, dot_alpha, jitter, rest_alpha};
use crate::theme::Design;
use crate::ui::kit::{Skin, fade, mix};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use std::f32::consts::{PI, TAU};

/// Draws the moment `f` (at `t`) into `full`; `title` is the title bar the
/// helmet lands in.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    p: &Painter,
    sk: Skin,
    d: &Design,
    tm: &Timing,
    t: f32,
    f: &Frame,
    full: Rect,
    title: Rect,
    logo: egui::TextureId,
) {
    // The window's own outline: rounded, square when maximised.
    let maximised = p.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    p.rect(
        full,
        if maximised {
            0.0
        } else {
            sk.n("window_radius")
        },
        fade(sk.c("bg"), f.layer),
        Stroke::new(1.0, fade(sk.c("border"), f.layer)),
        StrokeKind::Inside,
    );

    let size = sk.n("intro_logo");
    let word_pt = sk.n("intro_word_pt");
    let gap = sk.n("intro_word_gap");
    // The helmet and the name are centred as one group.
    let centre = full.center() - vec2(0.0, (gap + word_pt) / 2.0);

    dots(p, sk, d, tm, t, f, centre);
    orbit(p, sk, f, centre, false);

    // The helmet: at the centre, then flying to the title bar's logo
    // (where `titlebar::show` draws it: `gap_l` in, centred on the bar).
    let small = sk.n("logo");
    let home = pos2(title.min.x + sk.n("gap_l") + small / 2.0, title.center().y);
    let at = centre + (home - centre) * f.travel;
    let px = size * f.logo_scale + (small - size * f.logo_scale) * f.travel;
    // A soft accent halo: many faint discs, so it has no visible steps;
    // fainter on a light theme, where a glow reads as haze.
    let strength = if sk.light() { 0.012 } else { 0.024 };
    let glow = fade(sk.c("accent"), strength * f.logo_alpha * f.layer);
    for k in 0..10 {
        p.circle_filled(at, px * (0.46 + 0.03 * k as f32), glow);
    }
    p.image(
        logo,
        Rect::from_center_size(at, vec2(px, px)),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::from_white_alpha((255.0 * f.logo_alpha).round() as u8),
    );

    orbit(p, sk, f, centre, true);

    // The name, rising into place under the helmet.
    let alpha = f.word_alpha * f.layer;
    if alpha > 0.0 {
        let mut job = LayoutJob::default();
        job.append(
            "Macronaut",
            0.0,
            TextFormat {
                font_id: sk.bold(word_pt),
                color: fade(sk.c("text"), alpha),
                extra_letter_spacing: sk.n("intro_word_spacing"),
                ..Default::default()
            },
        );
        let galley = p.layout_job(job);
        let top = centre.y + size / 2.0 + gap + sk.n("intro_word_rise") * f.word_drop;
        let pos = pos2(centre.x - galley.size().x / 2.0, top);
        p.galley(pos, galley, sk.c("text"));
    }
}

/// The canvas grid switching on: dots at the canvas spacing, centred on the
/// helmet, lit outward.
fn dots(p: &Painter, sk: Skin, d: &Design, tm: &Timing, t: f32, f: &Frame, centre: Pos2) {
    let step = d.n("grid");
    let reach = sk.n("intro_dots_radius");
    if step <= 0.0 || reach <= 0.0 {
        return;
    }
    let n = (reach / step).ceil() as i32;
    let rest = sk.c("grid_dot");
    let lit = mix(sk.c("grid_dot"), sk.c("accent"), 0.85);
    let r = sk.n("intro_dot_r");
    for i in -n..=n {
        for j in -n..=n {
            let off = vec2(i as f32 * step, j as f32 * step);
            let share = off.length() / reach;
            if share > 1.0 {
                continue;
            }
            let a = dot_alpha(t, share, jitter(i, j), tm);
            if a <= 0.0 {
                continue;
            }
            // The flare is the accent; the dot settles to the grid's own
            // colour, a little brighter near the helmet.
            let settle = rest_alpha(share);
            let warm = ((a - settle) / (1.0 - settle).max(0.01)).clamp(0.0, 1.0);
            let colour = mix(mix(rest, lit, 0.7), lit, warm);
            p.circle_filled(
                centre + off,
                r * (1.0 + 0.5 * warm),
                fade(colour, a.min(1.0) * f.layer),
            );
        }
    }
}

/// The orbit around the helmet: a tilted ellipse whose back half is drawn
/// before the helmet and its front half after, so the helmet sits inside
/// it. The sweep draws it from the satellite's start; the stretch just
/// behind the satellite glows.
fn orbit(p: &Painter, sk: Skin, f: &Frame, centre: Pos2, front: bool) {
    let alpha = f.ring_alpha * f.layer;
    if alpha <= 0.0 || f.sweep <= 0.0 {
        return;
    }
    let rx = sk.n("intro_ring_rx");
    let ry = rx * sk.n("intro_ring_ry_share");
    let tilt = sk.n("intro_ring_tilt").to_radians();
    let (st, ct) = tilt.sin_cos();
    let point = |a: f32| {
        let (x, y) = (rx * a.cos(), ry * a.sin());
        centre + vec2(x * ct - y * st, x * st + y * ct)
    };
    // The satellite sets off from the left, passes in front of the helmet
    // and comes back round behind it.
    let start = PI;
    let head = start - f.sweep * TAU;
    let accent = sk.c("accent");
    let width = sk.n("intro_ring_w");
    let steps = 120;
    for k in 0..steps {
        let a0 = start - (k as f32 / steps as f32) * TAU;
        let a1 = start - ((k + 1) as f32 / steps as f32) * TAU;
        if a1 < head {
            break;
        }
        let mid = (a0 + a1) / 2.0;
        if (mid.sin() > 0.0) != front {
            continue;
        }
        let behind = (mid - head).clamp(0.0, TAU);
        let glow = (-behind / 1.1).exp();
        let depth = if front { 1.0 } else { 0.45 };
        let c = mix(accent, sk.c("text"), 0.35 * glow);
        p.line_segment(
            [point(a0), point(a1)],
            Stroke::new(
                width * (1.0 + 0.5 * glow),
                fade(c, alpha * depth * (0.7 + 0.3 * glow)),
            ),
        );
    }
    // The satellite, the green of a Start node, on whichever side it is.
    if (head.sin() > 0.0) == front {
        let at = point(head);
        let green = sk.c("green");
        let r = sk.n("intro_satellite_r");
        p.circle_filled(at, r * 2.6, fade(green, 0.18 * alpha));
        p.circle_filled(at, r * 1.6, fade(green, 0.30 * alpha));
        p.circle_filled(at, r, fade(green, alpha));
    }
}
