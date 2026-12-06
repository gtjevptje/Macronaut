// SPDX-License-Identifier: GPL-3.0-or-later
//! The widget kit: every control of the shell, drawn from the theme. Nothing
//! outside the kit picks a colour, a radius or a duration; it asks a [`Skin`].
//!
//! The pieces, each with a call example on its own doc comment:
//!
//! - [`Button`]: ghost, accent, primary and danger, 32 or 44 px, with an
//!   optional icon and hotkey badge. [`icon_button`] for bare icons.
//! - [`segmented`], [`checkbox`], [`radio`], [`Chip`] for choices.
//! - [`NumberField`], [`text_field`], [`dropdown`] for values.
//! - [`section_header`], [`card`], [`field_label`], [`unit`], [`tip`],
//!   [`hotkey_badge`], [`empty_state`] for structure and text.
//! - [`panel`] (dimmed backdrop, centred card) and [`drawer`] (slides in
//!   from the right) for everything that opens over the window;
//!   [`banded_drawer`] for a drawer with a category rail.
//!
//! Hover and press ease over `hover_s`; panels slide over `slide_in_s` and
//! `slide_out_s`. All motion goes through `Context::animate_*`, which asks
//! for repaints only while a value is still moving, so a window at rest
//! repaints nothing.

mod buttons;
mod choice;
mod fields;
pub mod panels;
mod sheet;

// The whole kit is public for the screens still to come (settings cards,
// the library, node editors); not every piece has a caller yet.
#[allow(unused_imports)]
pub use buttons::{Button, Size, Tone, corner_icon_button, hotkey_badge, icon_button, paint_badge};
#[allow(unused_imports)]
pub use choice::{Chip, checkbox, radio, segmented};
#[allow(unused_imports)]
pub use fields::{NumberField, dropdown, parse_number, place, text_field};
#[allow(unused_imports)]
pub use panels::{
    Outcome, card, empty_state, field_label, panel, section_header, shadow, spaced_caps, surface,
    tip, unit,
};
pub use sheet::banded_drawer;

use crate::theme::{Design, Theme};
use egui::{Color32, FontFamily, FontId, Response, Ui};

/// What every kit call draws with: the design numbers and the current theme.
/// Cheap to copy; build one per frame.
///
/// ```ignore
/// let sk = Skin::new(&design, design.theme("cosmic"));
/// if Button::new("Save").show(ui, sk).clicked() { /* ... */ }
/// ```
#[derive(Clone, Copy)]
pub struct Skin<'a> {
    /// The numbers of `theme.toml`.
    pub d: &'a Design,
    /// The colours of the theme in use.
    pub t: &'a Theme,
}

impl<'a> Skin<'a> {
    /// A skin for this design and theme.
    pub fn new(d: &'a Design, t: &'a Theme) -> Skin<'a> {
        Skin { d, t }
    }

    /// A shell number from `[shell]` (`sk.n("control_h")`).
    pub fn n(&self, key: &str) -> f32 {
        self.d.s(key)
    }

    /// A theme colour (`sk.c("accent")`).
    pub fn c(&self, key: &str) -> Color32 {
        self.t.c(key)
    }

    /// Whether the theme is light; light themes get borders, not shadows.
    pub fn light(&self) -> bool {
        self.t.light
    }

    /// Segoe UI at this pixel size.
    pub fn font(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Proportional)
    }

    /// Segoe UI Bold at this pixel size.
    pub fn bold(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Name("bold".into()))
    }

    /// The colour that text and icons take on a filled `tone`.
    pub fn ink_on(&self, fill: Color32) -> Color32 {
        // Light fills (green and amber in the dark themes) need dark ink to
        // keep their contrast; the accent and red fills keep white.
        if luminance(fill) > self.n("ink_flip_luminance") {
            self.d.fixed("header_ink")
        } else {
            self.c("accent_text")
        }
    }
}

/// Relative brightness of a colour, 0 (black) to 1 (white).
pub fn luminance(c: Color32) -> f32 {
    (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0
}

/// `c` moved toward white by `amount` (0..1).
pub fn lighten(c: Color32, amount: f32) -> Color32 {
    mix(c, Color32::WHITE, amount)
}

/// `c` moved toward black by `amount` (0..1).
pub fn darken(c: Color32, amount: f32) -> Color32 {
    mix(c, Color32::BLACK, amount)
}

/// The straight mix of two colours; `t = 0` is `a`, `t = 1` is `b`.
///
/// `Color32` holds premultiplied channels, so the mix is taken and kept
/// premultiplied: reading them as straight alpha would turn every mix of a
/// translucent colour toward black (grey bars on a light fill).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

/// `c` with its opacity multiplied by `f` (for disabled controls and fades).
pub fn fade(c: Color32, f: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * f.clamp(0.0, 1.0)).round() as u8)
}

/// The hover and press progress of a response, eased over `hover_s`:
/// `(hover 0..1, press 0..1)`. Repaints only while either is moving.
pub fn hover_press(ui: &Ui, sk: Skin, resp: &Response) -> (f32, f32) {
    let ctx = ui.ctx();
    let time = sk.n("hover_s");
    let h = ctx.animate_bool_with_time(resp.id.with("hover"), resp.hovered(), time);
    let p = ctx.animate_bool_with_time(
        resp.id.with("press"),
        resp.is_pointer_button_down_on(),
        time * 0.5,
    );
    (h, p)
}

/// A fill shaded for hover (lighter) and press (darker), by the
/// design rule: +6 % on hover, -6 % on press. In light themes "lighter" would vanish
/// into white, so hover darkens a little there instead.
pub fn shade(sk: Skin, fill: Color32, hover: f32, press: f32) -> Color32 {
    let lift = sk.n("hover_lighten") * hover;
    let base = if sk.light() {
        darken(fill, lift * 0.6)
    } else {
        lighten(fill, lift)
    };
    darken(base, sk.n("press_darken") * press)
}

/// Paints the 2 px accent focus ring around a control that has keyboard
/// focus. Mouse clicks do not give buttons focus in egui, so the ring only
/// shows for Tab navigation.
pub fn focus_ring(ui: &Ui, sk: Skin, resp: &Response, radius: f32) {
    if resp.has_focus() {
        let w = sk.n("focus_ring_w");
        ui.painter().rect_stroke(
            resp.rect.expand(w + sk.n("focus_ring_gap")),
            radius + w + sk.n("focus_ring_gap"),
            egui::Stroke::new(w, sk.c("accent")),
            egui::StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod fields_tests;
#[cfg(test)]
mod finish_tests;
