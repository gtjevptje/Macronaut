// SPDX-License-Identifier: GPL-3.0-or-later
//! Choices: the segmented group, checkbox, radio button and chip.

use super::{Skin, fade, focus_ring, hover_press, mix, shade};
use egui::{
    Align2, Color32, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

/// One rounded group of choices with the chosen one filled in accent, as
/// the Left / Right and At the cursor / Pick a spot rows of 2.3.7. Returns
/// a response that is `changed()` when the user picked another option.
///
/// ```ignore
/// let mut which = 0usize;
/// if kit::segmented(ui, sk, &mut which, &["Left", "Right"], true).changed() { /* ... */ }
/// ```
pub fn segmented(
    ui: &mut Ui,
    sk: Skin,
    selected: &mut usize,
    options: &[&str],
    enabled: bool,
) -> Response {
    let h = sk.n("control_h");
    let pad = sk.n("gap_l");
    let font = sk.font(sk.n("font_control"));
    let widths: Vec<f32> = options
        .iter()
        .map(|o| {
            ui.painter()
                .layout_no_wrap(o.to_string(), font.clone(), Color32::PLACEHOLDER)
                .size()
                .x
                + 2.0 * pad
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let (outer, mut group) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
    let radius = sk.n("radius_control");
    let alpha = if enabled { 1.0 } else { sk.n("disabled_alpha") };
    ui.painter().rect(
        outer,
        radius,
        fade(sk.c("input_bg"), alpha),
        Stroke::new(1.0, fade(sk.c("border"), alpha)),
        StrokeKind::Inside,
    );
    let mut x = outer.min.x + 2.0;
    let mut changed = false;
    for (i, (label, w)) in options.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, outer.min.y + 2.0), vec2(*w, h - 4.0));
        x += w;
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let resp = ui.interact(r, group.id.with(i), sense);
        let (hov, press) = hover_press(ui, sk, &resp);
        let chosen = *selected == i;
        let on = ui
            .ctx()
            .animate_bool_with_time(resp.id.with("on"), chosen, sk.n("hover_s"));
        let fill = mix(
            fade(sk.c("hover"), hov),
            shade(sk, sk.c("accent"), hov, press),
            on,
        );
        ui.painter().rect_filled(r, radius - 2.0, fade(fill, alpha));
        let ink = mix(sk.c("text"), sk.c("accent_text"), on);
        let f = if chosen {
            sk.bold(sk.n("font_control"))
        } else {
            font.clone()
        };
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            f,
            fade(ink, alpha),
        );
        focus_ring(ui, sk, &resp, radius - 2.0);
        if resp.clicked() && !chosen {
            *selected = i;
            changed = true;
        }
        if enabled {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    if changed {
        group.mark_changed();
    }
    group
}

/// The square tick box of a [`checkbox`], with its progress `on` (0..1).
fn tick_box(ui: &Ui, sk: Skin, r: Rect, on: f32, hov: f32, alpha: f32) {
    let radius = 5.0;
    let border = mix(
        mix(sk.c("border"), sk.c("accent"), hov * sk.n("hover_border")),
        sk.c("accent"),
        on,
    );
    let fill = mix(sk.c("input_bg"), sk.c("accent"), on);
    ui.painter().rect(
        r,
        radius,
        fade(fill, alpha),
        Stroke::new(1.5, fade(border, alpha)),
        StrokeKind::Inside,
    );
    if on > 0.01 {
        let s = r.width();
        let p = |x: f32, y: f32| r.min + vec2(x * s, y * s);
        ui.painter().add(egui::Shape::line(
            vec![p(0.26, 0.52), p(0.43, 0.68), p(0.75, 0.33)],
            Stroke::new(2.0, fade(sk.c("accent_text"), alpha * on)),
        ));
    }
}

/// A checkbox with its label to the right. Returns a response that is
/// `changed()` when it was toggled.
///
/// ```ignore
/// kit::checkbox(ui, sk, &mut settings.max_speed, "Max speed", true);
/// ```
pub fn checkbox(ui: &mut Ui, sk: Skin, value: &mut bool, label: &str, enabled: bool) -> Response {
    let (resp, r, alpha) = mark_row(ui, sk, label, enabled);
    let (hov, _) = hover_press(ui, sk, &resp);
    let on = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("on"), *value, sk.n("hover_s"));
    tick_box(ui, sk, r, on, hov, alpha);
    let mut resp = resp;
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    resp
}

/// A round radio button with its label. Returns the response; the caller
/// sets its own state when it is `clicked()`.
///
/// ```ignore
/// if kit::radio(ui, sk, s.limit_mode == "infinite", "Until stopped", true).clicked() {
///     s.limit_mode = "infinite".into();
/// }
/// ```
pub fn radio(ui: &mut Ui, sk: Skin, selected: bool, label: &str, enabled: bool) -> Response {
    let (resp, r, alpha) = mark_row(ui, sk, label, enabled);
    let (hov, _) = hover_press(ui, sk, &resp);
    let on = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("on"), selected, sk.n("hover_s"));
    let c = r.center();
    let rad = r.width() / 2.0;
    let border = mix(
        mix(sk.c("border"), sk.c("accent"), hov * sk.n("hover_border")),
        sk.c("accent"),
        on,
    );
    ui.painter().circle(
        c,
        rad - 0.75,
        fade(mix(sk.c("input_bg"), sk.c("accent"), on), alpha),
        Stroke::new(1.5, fade(border, alpha)),
    );
    if on > 0.01 {
        ui.painter()
            .circle_filled(c, rad * 0.36 * on, fade(sk.c("accent_text"), alpha));
    }
    resp
}

/// Allocates the row of a checkbox or radio: an 18 px mark and the label.
/// Returns the row's response, the mark's rect and the opacity to draw at.
fn mark_row(ui: &mut Ui, sk: Skin, label: &str, enabled: bool) -> (Response, Rect, f32) {
    let mark = sk.n("mark");
    let gap = sk.n("gap_s");
    let font = sk.font(sk.n("font_control"));
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, sk.c("text"));
    let text_w = if label.is_empty() {
        0.0
    } else {
        galley.size().x + gap
    };
    let h = sk.n("control_h");
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(mark + text_w, h), sense);
    let alpha = if enabled { 1.0 } else { sk.n("disabled_alpha") };
    let r = Rect::from_center_size(
        pos2(rect.min.x + mark / 2.0, rect.center().y),
        Vec2::splat(mark),
    );
    if !label.is_empty() {
        ui.painter().galley(
            Pos2::new(
                rect.min.x + mark + gap,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            fade(sk.c("text"), alpha),
        );
    }
    focus_ring(ui, sk, &resp, 6.0);
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };
    (resp, r, alpha)
}

/// A small toggle chip (the speed presets): accent-filled when selected,
/// bordered otherwise.
///
/// ```ignore
/// if kit::Chip::new("2×").selected(speed == 2.0).show(ui, sk).clicked() { speed = 2.0 }
/// ```
pub struct Chip<'a> {
    text: &'a str,
    selected: bool,
    width: Option<f32>,
}

impl<'a> Chip<'a> {
    /// A chip with this label.
    pub fn new(text: &'a str) -> Self {
        Chip {
            text,
            selected: false,
            width: None,
        }
    }

    /// Whether the chip is the chosen one.
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }

    /// A fixed width, so a row of chips lines up.
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    /// Lays the chip out and draws it.
    pub fn show(self, ui: &mut Ui, sk: Skin) -> Response {
        let h = sk.n("control_h");
        let font = sk.bold(sk.n("font_control"));
        let galley = ui
            .painter()
            .layout_no_wrap(self.text.to_string(), font, Color32::PLACEHOLDER);
        let w = self.width.unwrap_or(galley.size().x + 2.0 * sk.n("gap_m"));
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let (hov, press) = hover_press(ui, sk, &resp);
        let on =
            ui.ctx()
                .animate_bool_with_time(resp.id.with("on"), self.selected, sk.n("hover_s"));
        let rest = mix(sk.c("panel2"), sk.c("hover"), hov);
        let fill = shade(sk, mix(rest, sk.c("accent"), on), 0.0, press);
        let border = mix(
            mix(sk.c("border"), sk.c("accent"), hov * sk.n("hover_border")),
            sk.c("accent"),
            on,
        );
        let radius = sk.n("radius_control");
        ui.painter().rect(
            rect,
            radius,
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let ink = mix(
            mix(sk.c("muted"), sk.c("text"), hov),
            sk.c("accent_text"),
            on,
        );
        ui.painter()
            .galley(rect.center() - galley.size() / 2.0, galley, ink);
        focus_ring(ui, sk, &resp, radius);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}
