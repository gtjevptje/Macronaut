// SPDX-License-Identifier: GPL-3.0-or-later
//! Buttons: four tones (ghost, accent, primary and
//! danger), two heights, icons and the hotkey
//! badge.

use super::{Skin, fade, focus_ring, hover_press, shade};
use crate::ui::icons::{Icon, square_in};
use egui::{
    Align2, Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};

/// The four looks a button can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Border only; the default for secondary actions.
    Ghost,
    /// Filled in the theme accent (Record, chosen segments).
    Accent,
    /// Filled green (Play, Start).
    Primary,
    /// Filled red (Clear, Stop).
    Danger,
}

/// The button heights of the one rhythm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// 32 px: bottom bar, dialogs.
    Normal,
    /// 36 px, bold text: Record and Play, a step above the bar's buttons
    /// without crowding the action row.
    Medium,
    /// 44 px, bold 14 px text: the auto-clicker's Start.
    Big,
}

/// A themed button.
///
/// ```ignore
/// let play = kit::Button::new("Play")
///     .tone(Tone::Primary)
///     .size(Size::Big)
///     .icon(icons::play)
///     .hotkey("F8")
///     .show(ui, sk);
/// if play.clicked() { app.run.toggle(drawer_open) }
/// ```
pub struct Button<'a> {
    text: &'a str,
    tone: Tone,
    size: Size,
    icon: Option<Icon>,
    hotkey: Option<&'a str>,
    enabled: bool,
    width: Option<f32>,
    tooltip: Option<&'a str>,
    pulse: bool,
    ink: Option<Color32>,
}

impl<'a> Button<'a> {
    /// A ghost button of normal height with this label.
    pub fn new(text: &'a str) -> Self {
        Button {
            text,
            tone: Tone::Ghost,
            size: Size::Normal,
            icon: None,
            hotkey: None,
            enabled: true,
            width: None,
            tooltip: None,
            pulse: false,
            ink: None,
        }
    }

    /// Sets the tone (`Tone::Primary` for a green button).
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// Sets the height (`Size::Big` for 44 px, `Size::Medium` for 36 px).
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Draws a painted icon before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Shows a hotkey badge ("F8") at the right end of the button.
    pub fn hotkey(mut self, key: &'a str) -> Self {
        self.hotkey = Some(key).filter(|k| !k.is_empty());
        self
    }

    /// Greys the button out at 45 % and stops it reacting.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// A fixed width instead of the label's own; the content centres in it.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The tooltip shown on hover.
    pub fn tooltip(mut self, text: &'a str) -> Self {
        self.tooltip = Some(text);
        self
    }

    /// Text and icon in this colour instead of the tone's own (Record's
    /// dark ink).
    pub fn ink(mut self, ink: Color32) -> Self {
        self.ink = Some(ink);
        self
    }

    /// Breathes slowly while something runs (the Play button as Stop).
    /// Keeps the window repainting while on, which is what a running state
    /// is for.
    pub fn pulse(mut self, on: bool) -> Self {
        self.pulse = on;
        self
    }

    /// Lays the button out and draws it.
    pub fn show(self, ui: &mut Ui, sk: Skin) -> Response {
        let big = self.size != Size::Normal;
        let (h, font, pad, icon_px) = match self.size {
            Size::Normal => (
                sk.n("control_h"),
                sk.font(sk.n("font_control")),
                sk.n("gap_m"),
                sk.n("icon"),
            ),
            Size::Medium => (
                sk.n("control_h_mid"),
                sk.bold(sk.n("font_control")),
                sk.n("gap_l"),
                sk.n("icon"),
            ),
            Size::Big => (
                sk.n("control_h_big"),
                sk.bold(sk.n("font_primary")),
                sk.n("gap_xl"),
                sk.n("icon_big"),
            ),
        };
        let gap = sk.n("gap_s");
        let galley = ui
            .painter()
            .layout_no_wrap(self.text.to_string(), font, Color32::PLACEHOLDER);
        let badge = self.hotkey.map(|k| badge_size(ui, sk, k));
        let mut content = galley.size().x;
        if self.icon.is_some() {
            content += icon_px + if self.text.is_empty() { 0.0 } else { gap };
        }
        let badge_w = badge.map_or(0.0, |b| b.x + gap);
        let natural = content + badge_w + 2.0 * pad;
        // A text-only button never shrinks below the family's minimum, so
        // "OK" and "No" sit beside "Cancel" at a matching size.
        let floor = if self.icon.is_none() && !self.text.is_empty() && !big {
            sk.n("polish_button_min_w")
        } else {
            h
        };
        let w = self.width.unwrap_or(natural.max(floor)).max(h);
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);
        if ui.is_rect_visible(rect) {
            let (hov, press) = hover_press(ui, sk, &resp);
            let radius = sk.n("radius_control");
            let (fill, border, ink) = colours(sk, self.tone, hov, press);
            let ink = self.ink.unwrap_or(ink);
            let alpha = if self.enabled {
                1.0
            } else {
                sk.n("disabled_alpha")
            };
            let p = ui.painter();
            if self.pulse && self.enabled {
                let period = sk.n("pulse_period_s").max(0.1) as f64;
                let phase = (ui.input(|i| i.time) / period * std::f64::consts::TAU).sin();
                let glow = 0.5 + 0.5 * phase as f32;
                let (lo, hi) = (sk.n("pulse_alpha_min"), sk.n("pulse_alpha_max"));
                let ring = fill.linear_multiply(lo + (hi - lo) * glow);
                p.rect_stroke(
                    rect.expand(1.0 + 2.0 * glow),
                    radius + 2.0,
                    Stroke::new(2.0, ring),
                    StrokeKind::Outside,
                );
                ui.ctx().request_repaint();
            }
            p.rect(
                rect,
                radius,
                fade(fill, alpha),
                Stroke::new(1.0, fade(border, alpha)),
                StrokeKind::Inside,
            );
            if self.tone != Tone::Ghost {
                inner_highlight(p, sk, rect, radius, fade(fill, alpha));
            }
            // Content block: icon, label; centred in what the badge leaves.
            let inner = Rect::from_min_max(
                rect.min,
                Pos2::new(rect.max.x - badge_w.min(rect.width() / 2.0), rect.max.y),
            );
            let start_x = (inner.center().x - content / 2.0).max(rect.min.x + pad * 0.5);
            let mut x = start_x;
            let ink = fade(ink, alpha);
            if let Some(icon) = self.icon {
                let r = square_in(
                    Rect::from_min_size(
                        Pos2::new(x, rect.min.y),
                        Vec2::new(icon_px, rect.height()),
                    ),
                    icon_px,
                );
                icon(p, r, ink);
                x += icon_px + gap;
            }
            if !self.text.is_empty() {
                p.galley(
                    Pos2::new(x, rect.center().y - galley.size().y / 2.0),
                    galley,
                    ink,
                );
            }
            if let (Some(key), Some(_)) = (self.hotkey, badge) {
                let filled = self.tone != Tone::Ghost;
                let (bfill, bink) = if filled {
                    (Color32::from_black_alpha(46), ink)
                } else {
                    (sk.c("panel2"), sk.c("muted"))
                };
                paint_badge(
                    p,
                    sk,
                    Pos2::new(rect.max.x - pad * 0.5 - 2.0, rect.center().y),
                    key,
                    fade(bink, alpha),
                    fade(bfill, alpha),
                );
            }
            focus_ring(ui, sk, &resp, radius);
        }
        if self.enabled {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        if let Some(t) = self.tooltip {
            resp = super::tip(resp, t);
        }
        resp
    }
}

/// The 1 px lit edge along the top inside a filled button: the fill itself
/// lightened, so it reads as the same surface catching light in every
/// theme rather than as a new colour.
fn inner_highlight(p: &Painter, sk: Skin, rect: Rect, radius: f32, fill: Color32) {
    let y = rect.min.y + 1.5;
    let inset = radius * 0.75;
    p.line_segment(
        [
            Pos2::new(rect.min.x + inset, y),
            Pos2::new(rect.max.x - inset, y),
        ],
        Stroke::new(1.0, super::lighten(fill, sk.n("polish_highlight"))),
    );
}

/// Fill, border and ink of a tone at a hover/press progress.
fn colours(sk: Skin, tone: Tone, hov: f32, press: f32) -> (Color32, Color32, Color32) {
    match tone {
        Tone::Ghost => {
            let fill = super::mix(sk.c("panel2"), sk.c("hover"), hov.max(press * 0.8));
            let border = super::mix(sk.c("border"), sk.c("accent"), hov * sk.n("hover_border"));
            (shade(sk, fill, 0.0, press), border, sk.c("text"))
        }
        Tone::Accent | Tone::Primary | Tone::Danger => {
            let base = match tone {
                Tone::Accent => sk.c("accent"),
                Tone::Primary => sk.c("green"),
                _ => sk.c("red"),
            };
            let fill = shade(sk, base, hov, press);
            (fill, fill, sk.ink_on(base))
        }
    }
}

/// The size a hotkey badge with this text takes.
fn badge_size(ui: &Ui, sk: Skin, key: &str) -> Vec2 {
    let g = ui.painter().layout_no_wrap(
        key.to_string(),
        sk.bold(sk.n("font_section")),
        Color32::PLACEHOLDER,
    );
    let h = sk.n("badge_h");
    Vec2::new((g.size().x + 2.0 * sk.n("badge_pad")).max(h + 4.0), h)
}

/// Paints a hotkey badge whose right edge sits at `right_centre`; returns
/// the badge's rect. Used inside buttons and on their own.
///
/// ```ignore
/// kit::paint_badge(ui.painter(), sk, rect.right_center(), "F8", ink, fill);
/// ```
pub fn paint_badge(
    p: &Painter,
    sk: Skin,
    right_centre: Pos2,
    key: &str,
    ink: Color32,
    fill: Color32,
) -> Rect {
    let font = sk.bold(sk.n("font_section"));
    let g = p.layout_no_wrap(key.to_string(), font, ink);
    let h = sk.n("badge_h");
    let w = (g.size().x + 2.0 * sk.n("badge_pad")).max(h + 4.0);
    let rect = Rect::from_min_max(
        Pos2::new(right_centre.x - w, right_centre.y - h / 2.0),
        Pos2::new(right_centre.x, right_centre.y + h / 2.0),
    );
    p.rect_filled(rect, h / 2.0 - 3.0, fill);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        key,
        sk.bold(sk.n("font_section")),
        ink,
    );
    rect
}

/// A standalone hotkey badge in muted colours, laid out like a label.
///
/// ```ignore
/// kit::hotkey_badge(ui, sk, "F8");
/// ```
pub fn hotkey_badge(ui: &mut Ui, sk: Skin, key: &str) -> Response {
    let size = badge_size(ui, sk, key);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    paint_badge(
        ui.painter(),
        sk,
        rect.right_center(),
        key,
        sk.c("muted"),
        sk.c("panel2"),
    );
    resp
}

/// A bare icon button: no border at rest, a soft fill on hover, rounded
/// like every other control. `hover_fill`
/// is the hover colour (the theme `hover`, or `red` for a close button,
/// which also turns the icon white).
///
/// ```ignore
/// let r = kit::icon_button(ui, sk, icons::gear, vec2(40.0, 40.0), sk.c("hover"));
/// if r.clicked() { app.open(Overlay::Settings) }
/// ```
pub fn icon_button(ui: &mut Ui, sk: Skin, icon: Icon, size: Vec2, hover_fill: Color32) -> Response {
    let r = sk.n("radius_control") as u8;
    corner_icon_button(ui, sk, icon, size, hover_fill, CornerRadius::same(r))
}

/// An [`icon_button`] whose hover fill is rounded at `corners`: the close
/// button in the window's top-right corner follows the window's own
/// rounding instead of poking a square red corner out of it.
///
/// ```ignore
/// let corner = CornerRadius { ne: 8, ..Default::default() };
/// kit::corner_icon_button(ui, sk, icons::close, size, sk.c("red"), corner);
/// ```
pub fn corner_icon_button(
    ui: &mut Ui,
    sk: Skin,
    icon: Icon,
    size: Vec2,
    hover_fill: Color32,
    corners: CornerRadius,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let (hov, press) = hover_press(ui, sk, &resp);
        let danger = hover_fill != sk.c("hover");
        let fill = shade(sk, fade(hover_fill, hov), 0.0, press);
        ui.painter().rect_filled(rect, corners, fill);
        let rest = sk.c("muted");
        let lit = if danger { Color32::WHITE } else { sk.c("text") };
        let ink = super::mix(rest, lit, hov);
        icon(ui.painter(), square_in(rect, sk.n("icon")), ink);
        focus_ring(ui, sk, &resp, corners.nw.max(corners.ne) as f32);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
