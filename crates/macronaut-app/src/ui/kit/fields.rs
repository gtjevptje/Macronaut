// SPDX-License-Identifier: GPL-3.0-or-later
//! Value fields: the number field, the text field and the dropdown.

use super::{Skin, fade, focus_ring, hover_press, mix};
use crate::ui::icons;
use egui::{
    Align2, Color32, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder,
    vec2,
};

/// Puts `widget` inside `rect`, a space the caller has already allocated,
/// without moving the layout on again. `Ui::put` would allocate the inner
/// rect a second time and pull the next control in over the field's own
/// padding, so a field and the button after it would touch.
///
/// ```ignore
/// let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
/// let resp = kit::place(ui, rect.shrink(4.0), TextEdit::singleline(&mut text));
/// ```
pub fn place(ui: &mut Ui, rect: Rect, widget: impl egui::Widget) -> Response {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(
        egui::Layout::centered_and_justified(egui::Direction::TopDown),
    ));
    child.add(widget)
}

/// Reads what the user typed into a number field: digits with an optional
/// sign and one decimal point or comma; any unit text around it is ignored.
/// The result is clamped to `min..=max` and rounded to `decimals` places.
/// `None` when there is no number in it at all.
pub fn parse_number(text: &str, min: f64, max: f64, decimals: usize) -> Option<f64> {
    let cleaned: String = text
        .trim()
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    let v: f64 = cleaned.parse().ok()?;
    if !v.is_finite() {
        return None;
    }
    Some(round_to(v.clamp(min, max), decimals))
}

/// `v` rounded to `decimals` places.
fn round_to(v: f64, decimals: usize) -> f64 {
    let k = 10f64.powi(decimals as i32);
    (v * k).round() / k
}

/// One step up (`dir` > 0) or down from `v`, clamped and rounded so a 0.1
/// step never drifts into 0.30000000000000004.
pub fn step_value(v: f64, step: f64, dir: i32, min: f64, max: f64, decimals: usize) -> f64 {
    round_to((v + step * dir as f64).clamp(min, max), decimals)
}

/// How a number field shows its value at rest.
pub fn format_number(v: f64, decimals: usize, suffix: &str, zero_text: Option<&str>) -> String {
    if let Some(z) = zero_text
        && v == 0.0
    {
        return z.to_string();
    }
    format!("{v:.decimals$}{suffix}")
}

/// A number field: 32 px high, centred digits, the wheel and the arrow
/// keys step the value, typing is clamped to the range. The unit belongs
/// outside the field (see [`super::unit`]); `suffix` is only for values
/// that carry their unit inside, like the speed's "×".
///
/// ```ignore
/// let mut h = s.hours as f64;
/// if kit::NumberField::new(&mut h, 0.0, 23.0).width(44.0).show(ui, sk).changed() {
///     s.hours = h as u32;
/// }
/// kit::unit(ui, sk, "h");
/// ```
pub struct NumberField<'a> {
    value: &'a mut f64,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    width: f32,
    suffix: &'a str,
    zero_text: Option<&'a str>,
    enabled: bool,
    tooltip: Option<&'a str>,
}

impl<'a> NumberField<'a> {
    /// A whole-number field over `min..=max`, 64 px wide.
    pub fn new(value: &'a mut f64, min: f64, max: f64) -> Self {
        NumberField {
            value,
            min,
            max,
            step: 1.0,
            decimals: 0,
            width: 64.0,
            suffix: "",
            zero_text: None,
            enabled: true,
            tooltip: None,
        }
    }

    /// How much one wheel notch or arrow key changes the value.
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    /// Decimal places shown and kept.
    pub fn decimals(mut self, d: usize) -> Self {
        self.decimals = d;
        self
    }

    /// The field's width in px.
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    /// Text shown right after the digits ("×").
    pub fn suffix(mut self, s: &'a str) -> Self {
        self.suffix = s;
        self
    }

    /// Text shown instead of a zero ("Never").
    pub fn zero_text(mut self, s: &'a str) -> Self {
        self.zero_text = Some(s);
        self
    }

    /// Greys the field out and stops it reacting.
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    /// The tooltip shown on hover.
    pub fn tooltip(mut self, t: &'a str) -> Self {
        self.tooltip = Some(t);
        self
    }

    /// Lays the field out and draws it; `changed()` when the value moved.
    pub fn show(self, ui: &mut Ui, sk: Skin) -> Response {
        let h = sk.n("control_h");
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, mut resp) = ui.allocate_exact_size(vec2(self.width, h), sense);
        let edit_id = resp.id.with("edit");
        let buf_id = resp.id.with("buf");
        let mut editing: Option<String> = ui.data(|d| d.get_temp(buf_id));
        let before = *self.value;
        let font = sk.font(sk.n("font_control"));

        let starting = self.enabled && resp.clicked() && editing.is_none();
        if starting {
            let text = format!("{:.*}", self.decimals, *self.value);
            let mut st =
                egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
            st.cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&text)));
            st.store(ui.ctx(), edit_id);
            ui.memory_mut(|m| m.request_focus(edit_id));
            editing = Some(text);
        }
        if !self.enabled {
            editing = None;
        }

        // The wheel steps the value when the pointer is over the field, and
        // is consumed so the panel behind it does not scroll as well.
        if self.enabled && resp.hovered() {
            let notches = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { delta, .. } if delta.y != 0.0 => {
                            Some(delta.y.signum() as i32)
                        }
                        _ => None,
                    })
                    .sum::<i32>()
            });
            if notches != 0 {
                *self.value = step_value(
                    *self.value,
                    self.step,
                    notches,
                    self.min,
                    self.max,
                    self.decimals,
                );
                if let Some(t) = editing.as_mut() {
                    *t = format!("{:.*}", self.decimals, *self.value);
                }
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
        }

        let focused = ui.memory(|m| m.has_focus(edit_id));
        let (hov, _) = hover_press(ui, sk, &resp);
        let alpha = if self.enabled {
            1.0
        } else {
            sk.n("disabled_alpha")
        };
        let radius = sk.n("radius_control");
        let border = if focused {
            sk.c("accent")
        } else {
            mix(sk.c("border"), sk.c("accent"), hov * sk.n("hover_border"))
        };
        ui.painter().rect(
            rect,
            radius,
            fade(sk.c("input_bg"), alpha),
            Stroke::new(if focused { 1.5 } else { 1.0 }, fade(border, alpha)),
            StrokeKind::Inside,
        );

        if let Some(mut text) = editing {
            let (up, down, enter, esc) = ui.input(|i| {
                (
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::Enter),
                    i.key_pressed(Key::Escape),
                )
            });
            if focused && (up || down) {
                let dir = if up { 1 } else { -1 };
                let cur =
                    parse_number(&text, self.min, self.max, self.decimals).unwrap_or(*self.value);
                *self.value = step_value(cur, self.step, dir, self.min, self.max, self.decimals);
                text = format!("{:.*}", self.decimals, *self.value);
            }
            let te = TextEdit::singleline(&mut text)
                .id(edit_id)
                .frame(egui::Frame::NONE)
                .align(Align2::CENTER_CENTER)
                .font(font)
                .text_color(sk.c("text"))
                .desired_width(rect.width() - 8.0);
            let out = place(ui, rect.shrink2(vec2(4.0, 4.0)), te);
            if starting {
                // The editor did not exist when this click was hit-tested,
                // so egui counts the click as one outside it and takes its
                // focus away; hand it back for the frames that follow.
                ui.memory_mut(|m| m.request_focus(edit_id));
            }
            let done =
                !starting && (out.lost_focus() || enter || esc || (!focused && !out.has_focus()));
            if done {
                if !esc && let Some(v) = parse_number(&text, self.min, self.max, self.decimals) {
                    *self.value = v;
                }
                ui.data_mut(|d| d.remove::<String>(buf_id));
            } else {
                ui.data_mut(|d| d.insert_temp(buf_id, text));
            }
        } else {
            let shown = format_number(*self.value, self.decimals, self.suffix, self.zero_text);
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                shown,
                font,
                fade(sk.c("text"), alpha),
            );
            if self.enabled {
                resp = resp.on_hover_cursor(egui::CursorIcon::Text);
            }
        }
        if *self.value != before {
            resp.mark_changed();
        }
        if let Some(t) = self.tooltip {
            resp = super::tip(resp, t);
        }
        resp
    }
}

/// A single-line text field in the theme, `width` px wide, with grey `hint`
/// text while it is empty.
///
/// ```ignore
/// kit::text_field(ui, sk, &mut app.rename_buf, 220.0, "Script name");
/// ```
pub fn text_field(ui: &mut Ui, sk: Skin, text: &mut String, width: f32, hint: &str) -> Response {
    let h = sk.n("control_h");
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let radius = sk.n("radius_control");
    let pad = sk.n("gap_m");
    let te = TextEdit::singleline(text)
        .frame(egui::Frame::NONE)
        .align(Align2::LEFT_CENTER)
        .font(sk.font(sk.n("font_control")))
        .text_color(sk.c("text"))
        .hint_text(egui::RichText::new(hint).color(sk.c("muted")))
        .desired_width(width - 2.0 * pad);
    // Paint the frame first so the editor's text sits on top of it.
    let frame_idx = ui.painter().add(egui::Shape::Noop);
    let resp = place(ui, rect.shrink2(vec2(pad, 4.0)), te);
    let border = if resp.has_focus() {
        sk.c("accent")
    } else {
        mix(
            sk.c("border"),
            sk.c("accent"),
            if resp.hovered() { 0.5 } else { 0.0 },
        )
    };
    ui.painter().set(
        frame_idx,
        egui::epaint::RectShape::new(
            rect,
            radius,
            sk.c("input_bg"),
            Stroke::new(if resp.has_focus() { 1.5 } else { 1.0 }, border),
            StrokeKind::Inside,
        ),
    );
    resp
}

/// A dropdown: a field showing the chosen option with a chevron, opening a
/// themed list under it. `changed()` when another option was picked.
///
/// ```ignore
/// let names = vec!["Cosmic".to_string(), "Graphite".to_string()];
/// kit::dropdown(ui, sk, "theme", &mut which, &names, 180.0);
/// ```
pub fn dropdown(
    ui: &mut Ui,
    sk: Skin,
    id_salt: &str,
    selected: &mut usize,
    options: &[String],
    width: f32,
) -> Response {
    let h = sk.n("control_h");
    let id = ui.make_persistent_id(id_salt);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    let (hov, press) = hover_press(ui, sk, &resp);
    let radius = sk.n("radius_control");
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    let border = if open {
        sk.c("accent")
    } else {
        mix(sk.c("border"), sk.c("accent"), hov * sk.n("hover_border"))
    };
    ui.painter().rect(
        rect,
        radius,
        super::shade(sk, sk.c("input_bg"), hov, press),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let pad = sk.n("gap_m");
    let label = options.get(*selected).map(String::as_str).unwrap_or("");
    ui.painter().text(
        Pos2::new(rect.min.x + pad, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        sk.font(sk.n("font_control")),
        sk.c("text"),
    );
    let icon = sk.n("icon_small");
    let chevron = Rect::from_center_size(
        Pos2::new(rect.max.x - pad - icon / 2.0, rect.center().y),
        vec2(icon, icon),
    );
    icons::chevron_down(ui.painter(), chevron, sk.c("muted"));
    focus_ring(ui, sk, &resp, radius);
    if resp.clicked() {
        egui::Popup::toggle_id(ui.ctx(), id);
    }
    let mut changed = false;
    let frame = egui::Frame::new()
        .fill(sk.c("panel"))
        .stroke(Stroke::new(1.0, sk.c("border")))
        .corner_radius(radius)
        .inner_margin(sk.n("gap_xs"))
        .shadow(super::shadow(sk));
    egui::Popup::new(id, ui.ctx().clone(), rect, ui.layer_id())
        .open_memory(None)
        .frame(frame)
        .width(width)
        .gap(sk.n("gap_xs"))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            for (i, name) in options.iter().enumerate() {
                let (r, row) = ui.allocate_exact_size(vec2(width - 8.0, h - 4.0), Sense::click());
                let chosen = i == *selected;
                let fill = if chosen {
                    sk.c("sel_bg")
                } else if row.hovered() {
                    sk.c("hover")
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect_filled(r, radius - 2.0, fill);
                ui.painter().text(
                    Pos2::new(r.min.x + pad - 4.0, r.center().y),
                    Align2::LEFT_CENTER,
                    name,
                    sk.font(sk.n("font_control")),
                    sk.c("text"),
                );
                if row.clicked() {
                    *selected = i;
                    changed = true;
                    egui::Popup::close_id(ui.ctx(), id);
                }
            }
        });
    if changed {
        resp.mark_changed();
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_is_read_and_clamped() {
        assert_eq!(parse_number("12", 0.0, 23.0, 0), Some(12.0));
        assert_eq!(parse_number("99", 0.0, 23.0, 0), Some(23.0));
        assert_eq!(parse_number("-4", 0.0, 23.0, 0), Some(0.0));
        assert_eq!(parse_number(" 1,5× ", 0.1, 50.0, 1), Some(1.5));
        assert_eq!(parse_number("2.25", 0.1, 50.0, 1), Some(2.3));
        assert_eq!(parse_number("300 s", 0.0, 86400.0, 0), Some(300.0));
        assert_eq!(parse_number("", 0.0, 1.0, 0), None);
        assert_eq!(parse_number("Never", 0.0, 1.0, 0), None);
        assert_eq!(parse_number("1.2.3", 0.0, 9.0, 0), None);
    }

    #[test]
    fn steps_stay_in_range_and_do_not_drift() {
        assert_eq!(step_value(0.1, 0.1, 1, 0.1, 50.0, 1), 0.2);
        assert_eq!(step_value(0.2, 0.1, 1, 0.1, 50.0, 1), 0.3);
        assert_eq!(step_value(0.1, 0.1, -1, 0.1, 50.0, 1), 0.1);
        assert_eq!(step_value(50.0, 0.1, 3, 0.1, 50.0, 1), 50.0);
        assert_eq!(step_value(10.0, 1.0, -3, 1.0, 1e7, 0), 7.0);
    }

    #[test]
    fn the_zero_text_replaces_only_zero() {
        assert_eq!(format_number(0.0, 0, " s", Some("Never")), "Never");
        assert_eq!(format_number(30.0, 0, " s", Some("Never")), "30 s");
        assert_eq!(format_number(1.0, 1, "×", None), "1.0×");
    }
}
