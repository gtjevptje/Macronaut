// SPDX-License-Identifier: GPL-3.0-or-later
//! Toasts: one line at the bottom centre of the canvas, for things that
//! happened without a question ("Saved"). One at a time; a new one replaces
//! the old.

use crate::ui::kit::{self, Skin};
use egui::{Align2, Context, Id, Order, Rect, Stroke, StrokeKind, pos2, vec2};

/// The toast being shown, if any.
#[derive(Default)]
pub struct Toasts {
    current: Option<(String, f64)>,
}

impl Toasts {
    /// Shows `text` from time `now` (egui's `input.time`).
    pub fn push(&mut self, text: &str, now: f64) {
        self.current = Some((text.to_string(), now));
    }

    /// The text of the toast being shown, if any (tests read it).
    #[cfg(test)]
    pub fn text(&self) -> Option<&str> {
        self.current.as_ref().map(|(t, _)| t.as_str())
    }

    /// The opacity of a toast `age` seconds old that lives `life` seconds
    /// and fades over `fade` at both ends; 0 once it is gone.
    pub fn opacity(age: f64, life: f64, fade: f64) -> f32 {
        if age < 0.0 || age >= life {
            return 0.0;
        }
        let fade = fade.max(1e-3);
        (age / fade).min((life - age) / fade).min(1.0) as f32
    }

    /// Draws the toast over the bottom of `canvas`. Asks for a repaint only
    /// while one is up.
    pub fn show(&mut self, ctx: &Context, sk: Skin, canvas: Rect) {
        let Some((text, since)) = &self.current else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let life = sk.n("toast_s") as f64;
        let a = Self::opacity(now - since, life, sk.n("toast_fade_s") as f64);
        if a <= 0.0 && now - since >= life {
            self.current = None;
            return;
        }
        ctx.request_repaint();
        let font = sk.font(sk.n("font_control"));
        let g = ctx.fonts_mut(|f| f.layout_no_wrap(text.clone(), font.clone(), sk.c("text")));
        let h = sk.n("toast_h");
        let w = g.size().x + 2.0 * sk.n("gap_l");
        let centre = pos2(
            canvas.center().x,
            canvas.max.y - sk.n("gap_l") - h / 2.0 + (1.0 - a) * sk.n("slide_offset") / 2.0,
        );
        let rect = Rect::from_center_size(centre, vec2(w, h));
        egui::Area::new(Id::unique("macronaut-toast"))
            .order(Order::Tooltip)
            .fixed_pos(rect.min)
            .interactable(false)
            .show(ctx, |ui| {
                let p = ui.painter();
                p.add(kit::shadow(sk).as_shape(rect, h / 2.0));
                p.rect(
                    rect,
                    h / 2.0,
                    kit::fade(sk.c("panel2"), a),
                    Stroke::new(1.0, kit::fade(sk.c("border"), a)),
                    StrokeKind::Inside,
                );
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    text,
                    font,
                    kit::fade(sk.c("text"), a),
                );
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toast_fades_in_holds_and_fades_out() {
        assert_eq!(Toasts::opacity(-1.0, 3.0, 0.2), 0.0);
        assert!((Toasts::opacity(0.1, 3.0, 0.2) - 0.5).abs() < 1e-6);
        assert_eq!(Toasts::opacity(1.5, 3.0, 0.2), 1.0);
        assert!((Toasts::opacity(2.9, 3.0, 0.2) - 0.5).abs() < 1e-4);
        assert_eq!(Toasts::opacity(3.0, 3.0, 0.2), 0.0);
    }
}
