// SPDX-License-Identifier: GPL-3.0-or-later
//! Checks on the finish every screen shares: text contrast measured from
//! the theme file, the colour maths the kit fades and mixes with, and the
//! kit's own sizes.

use super::{Button, Skin, fade, mix};
use crate::theme::Design;
use egui::{Color32, Rect, pos2, vec2};

/// WCAG relative luminance of an opaque colour.
fn wcag_luminance(c: Color32) -> f64 {
    let lin = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// WCAG contrast ratio of two opaque colours, 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (wcag_luminance(a), wcag_luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The surfaces body text is set on: the window, cards and panels, inset
/// wells, fields and hovered rows.
const SURFACES: [&str; 5] = ["bg", "panel", "panel2", "input_bg", "hover"];

#[test]
fn body_and_secondary_text_read_on_every_surface_of_every_theme() {
    let d = Design::load().unwrap();
    let mut failures = Vec::new();
    for t in &d.themes {
        for fg in ["text", "muted"] {
            for bg in SURFACES {
                let r = contrast(t.c(fg), t.c(bg));
                if r < 4.5 {
                    failures.push(format!("{} {fg} on {bg}: {r:.2}", t.key));
                }
            }
        }
    }
    assert!(failures.is_empty(), "below 4.5:1: {failures:?}");
}

#[test]
fn ink_on_every_filled_button_stays_readable() {
    // Filled buttons carry 14 px bold or 13 px labels; the kit picks dark
    // or light ink per fill so none falls under 3:1 (the 2.3.7 fills keep
    // their colours; a white label on Cosmic's mint green would be 1.9:1).
    let d = Design::load().unwrap();
    for t in &d.themes {
        let sk = Skin::new(&d, t);
        for fill in ["accent", "green", "red", "amber"] {
            let r = contrast(sk.ink_on(t.c(fill)), t.c(fill));
            assert!(r >= 3.0, "{} ink on {fill}: {r:.2}", t.key);
        }
    }
}

#[test]
fn a_mix_of_translucent_colours_keeps_their_hue() {
    // The alternate run-log row: panel2 at 55 %. A mix that misreads
    // premultiplied channels turned it into a grey bar on a light fill.
    let d = Design::load().unwrap();
    let t = d.theme("cosmic_soft");
    let row = fade(t.c("panel2"), 0.55);
    let mixed = mix(row, t.c("hover"), 0.0);
    assert_eq!(mixed, row);
    let half = mix(Color32::TRANSPARENT, t.c("hover"), 0.5);
    let [r, g, b, a] = half.to_srgba_unmultiplied();
    let [hr, hg, hb, _] = t.c("hover").to_srgba_unmultiplied();
    assert!(a.abs_diff(128) <= 1, "alpha {a}");
    for (x, y) in [(r, hr), (g, hg), (b, hb)] {
        assert!(
            x.abs_diff(y) <= 2,
            "{:?} drifted from {:?}",
            half,
            t.c("hover")
        );
    }
}

/// Lays out one button headless and returns its width.
fn button_width(make: impl Fn() -> Button<'static>) -> f32 {
    let d = Design::load().unwrap();
    let t = d.theme("cosmic").clone();
    let ctx = egui::Context::default();
    let mut w = 0.0;
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            w = make().show(ui, Skin::new(&d, &t)).rect.width();
        });
        out.textures_delta.clear();
    }
    w
}

#[test]
fn short_text_buttons_share_the_family_minimum_width() {
    let d = Design::load().unwrap();
    let min = d.s("polish_button_min_w");
    assert!(min > d.s("control_h"));
    assert_eq!(button_width(|| Button::new("OK")), min);
    assert_eq!(button_width(|| Button::new("No")), min);
    // An explicit width still wins, and a long label keeps its own size.
    assert_eq!(button_width(|| Button::new("OK").width(96.0)), 96.0);
    assert!(button_width(|| Button::new("Install and restart")) > min);
}
