// SPDX-License-Identifier: GPL-3.0-or-later
//! The duration field: a value in milliseconds that reads
//! "500 ms" or "1.5 s", takes either unit when typed, and steps onto a
//! 50 / 100 / 1000 ms grid.

use crate::ui::kit::{self, Skin};
use egui::{Align2, Key, Response, Sense, Stroke, StrokeKind, TextEdit, Ui, vec2};

/// A duration as the field shows it: "<n> ms" under a second, else seconds
/// with up to two decimals and no trailing zeros ("1 s", "1.5 s").
pub fn duration_text(ms: f64) -> String {
    if ms < 1000.0 {
        return format!("{} ms", ms.round() as i64);
    }
    let s = format!("{:.2}", ms / 1000.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s} s")
}

/// Reads a typed duration: digits, an optional fraction, then `ms` or `s`.
/// A bare number is in the unit the field shows now (seconds when `current`
/// is a second or more). `None` for anything else.
pub fn parse_duration(text: &str, current: f64) -> Option<f64> {
    let t = text.trim().to_ascii_lowercase();
    let (num, scale) = if let Some(n) = t.strip_suffix("ms") {
        (n, 1.0)
    } else if let Some(n) = t.strip_suffix('s') {
        (n, 1000.0)
    } else if current >= 1000.0 {
        (t.as_str(), 1000.0)
    } else {
        (t.as_str(), 1.0)
    };
    let num = num.trim();
    let digits_ok = !num.is_empty()
        && num.chars().all(|c| c.is_ascii_digit() || c == '.')
        && num.matches('.').count() <= 1
        && num != ".";
    if !digits_ok {
        return None;
    }
    let v: f64 = num.parse().ok()?;
    Some((v * scale).round())
}

/// The step grid a duration snaps to: 50 ms under a second, 100 ms under a
/// minute, a second above.
fn grid(ms: f64) -> f64 {
    if ms < 1000.0 {
        50.0
    } else if ms < 60_000.0 {
        100.0
    } else {
        1000.0
    }
}

/// One step up (`dir` > 0) or down: snaps onto the grid rather than adding,
/// so 950 ms goes up to 1 s and 1 s comes down to 950 ms.
pub fn snap(ms: f64, dir: i32, min: f64, max: f64) -> f64 {
    let v = if dir > 0 {
        let g = grid(ms);
        (ms / g).floor() * g + g
    } else {
        let g = grid(ms - 1.0);
        (ms / g).ceil() * g - g
    };
    v.clamp(min, max)
}

/// The duration field: the value is milliseconds, the field
/// reads "500 ms" or "1.5 s", typing takes either unit, and the wheel and
/// arrow keys snap onto a 50 / 100 / 1000 ms grid.
pub struct DurationField<'a> {
    value: &'a mut f64,
    min: f64,
    max: f64,
    width: f32,
    tooltip: Option<&'a str>,
    enabled: bool,
}

impl<'a> DurationField<'a> {
    /// A field over `min..=max` milliseconds.
    pub fn new(value: &'a mut f64, min: f64, max: f64) -> Self {
        DurationField {
            value,
            min,
            max,
            width: 120.0,
            tooltip: None,
            enabled: true,
        }
    }
    /// The width in px.
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    /// The tooltip.
    pub fn tooltip(mut self, t: &'a str) -> Self {
        self.tooltip = Some(t);
        self
    }

    /// Draws the field; `changed()` when the value moved.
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
        let starting = self.enabled && resp.clicked() && editing.is_none();
        if starting {
            let text = duration_text(*self.value);
            let mut st =
                egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
            st.cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(&text)));
            st.store(ui.ctx(), edit_id);
            ui.memory_mut(|m| m.request_focus(edit_id));
            editing = Some(text);
        }
        if self.enabled && resp.hovered() {
            let notches: i32 = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { delta, .. } if delta.y != 0.0 => {
                            Some(delta.y.signum() as i32)
                        }
                        _ => None,
                    })
                    .sum()
            });
            if notches != 0 {
                *self.value = snap(*self.value, notches, self.min, self.max);
                if let Some(t) = editing.as_mut() {
                    *t = duration_text(*self.value);
                }
                ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
            }
        }
        let focused = ui.memory(|m| m.has_focus(edit_id));
        let (hov, _) = kit::hover_press(ui, sk, &resp);
        let alpha = if self.enabled {
            1.0
        } else {
            sk.n("disabled_alpha")
        };
        let border = if focused {
            sk.c("accent")
        } else {
            kit::mix(sk.c("border"), sk.c("accent"), hov * sk.n("hover_border"))
        };
        ui.painter().rect(
            rect,
            sk.n("radius_control"),
            kit::fade(sk.c("input_bg"), alpha),
            Stroke::new(if focused { 1.5 } else { 1.0 }, kit::fade(border, alpha)),
            StrokeKind::Inside,
        );
        let font = sk.font(sk.n("font_control"));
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
                let cur = parse_duration(&text, *self.value).unwrap_or(*self.value);
                *self.value = snap(cur, if up { 1 } else { -1 }, self.min, self.max);
                text = duration_text(*self.value);
            }
            let te = TextEdit::singleline(&mut text)
                .id(edit_id)
                .frame(egui::Frame::NONE)
                .align(Align2::CENTER_CENTER)
                .font(font)
                .text_color(sk.c("text"))
                .desired_width(rect.width() - 8.0);
            let out = kit::place(ui, rect.shrink2(vec2(4.0, 4.0)), te);
            if starting {
                // egui counts the opening click as one outside the editor,
                // which did not exist when it was hit-tested, and drops its
                // focus; hand it back for the frames that follow.
                ui.memory_mut(|m| m.request_focus(edit_id));
            }
            let done =
                !starting && (out.lost_focus() || enter || esc || (!focused && !out.has_focus()));
            if done {
                if !esc && let Some(v) = parse_duration(&text, *self.value) {
                    *self.value = v.clamp(self.min, self.max);
                }
                ui.data_mut(|d| d.remove::<String>(buf_id));
            } else {
                ui.data_mut(|d| d.insert_temp(buf_id, text));
            }
        } else {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                duration_text(*self.value),
                font,
                kit::fade(sk.c("text"), alpha),
            );
            if self.enabled {
                resp = resp.on_hover_cursor(egui::CursorIcon::Text);
            }
        }
        if *self.value != before {
            resp.mark_changed();
        }
        match self.tooltip {
            Some(t) => kit::tip(resp, t),
            None => resp,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_like_2_3_7() {
        assert_eq!(duration_text(0.0), "0 ms");
        assert_eq!(duration_text(950.0), "950 ms");
        assert_eq!(duration_text(1000.0), "1 s");
        assert_eq!(duration_text(1500.0), "1.5 s");
        assert_eq!(duration_text(12_250.0), "12.25 s");
    }

    #[test]
    fn typed_durations_take_either_unit() {
        assert_eq!(parse_duration("250ms", 0.0), Some(250.0));
        assert_eq!(parse_duration("1.5 s", 0.0), Some(1500.0));
        assert_eq!(parse_duration("2", 500.0), Some(2.0));
        assert_eq!(parse_duration("2", 1500.0), Some(2000.0));
        assert_eq!(parse_duration("abc", 0.0), None);
        assert_eq!(parse_duration("1.2.3", 0.0), None);
        assert_eq!(parse_duration("", 0.0), None);
    }

    #[test]
    fn steps_snap_onto_the_grid() {
        assert_eq!(snap(950.0, 1, 0.0, 1e6), 1000.0);
        assert_eq!(snap(1000.0, -1, 0.0, 1e6), 950.0);
        assert_eq!(snap(1000.0, 1, 0.0, 1e6), 1100.0);
        assert_eq!(snap(1030.0, 1, 0.0, 1e6), 1100.0);
        assert_eq!(snap(60_000.0, -1, 0.0, 1e6), 59_900.0);
        assert_eq!(snap(60_000.0, 1, 0.0, 1e6), 61_000.0);
        assert_eq!(snap(20.0, 1, 0.0, 1e6), 50.0);
        assert_eq!(snap(0.0, -1, 0.0, 1e6), 0.0);
    }
}
