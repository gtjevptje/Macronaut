// SPDX-License-Identifier: GPL-3.0-or-later
//! The auto-clicker, 2.3.7's Basic face, as a drawer of the main window.
//!
//! At rest it is one quiet chip at the foot of the palette column. A click
//! slides the drawer up over the column and widens it to 420 px; it holds
//! the controls of the Basic face in the same order and wording. While it
//! clicks, the chip (and the drawer's header) turn green and count.

use crate::app::{App, ClickerSettings, RunState, group_thousands, join_interval, split_interval};
use crate::ui::icons::{self, square_in};
use crate::ui::kit::{self, Button, NumberField, Size, Skin, Tone};
use egui::{
    Align, Align2, Context, Id, Layout, Order, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    pos2, vec2,
};

/// What the chip says: "Auto-clicker" at rest, the live count while the
/// auto-clicker runs.
pub fn chip_text(state: RunState, clicker_busy: bool) -> String {
    match (state, clicker_busy) {
        (RunState::Running { clicks, .. }, true) => {
            format!("Clicking · {}", group_thousands(clicks))
        }
        (RunState::Countdown { left_s }, true) => format!("Starting {left_s}s…"),
        _ => "Auto-clicker".into(),
    }
}

/// What a Start will do, in words: the Start button's tooltip.
pub fn pace_text(s: &ClickerSettings) -> String {
    let pace = match (s.clicks_per_second(), s.effective_interval_ms()) {
        (Some(cps), _) if cps >= 1.0 => {
            let n = format!("{cps:.1}");
            let n = n.trim_end_matches(".0");
            let noun = if n == "1" { "click" } else { "clicks" };
            format!("{n} {noun} a second")
        }
        (_, Some(ms)) => {
            let secs = ms as f64 / 1000.0;
            let n = format!("{secs:.1}");
            format!("One click every {} s", n.trim_end_matches(".0"))
        }
        _ => "As fast as this machine can".to_string(),
    };
    match s.click_limit() {
        0 => format!("{pace}, until stopped"),
        1 => format!("{pace}, once"),
        n => format!("{pace}, {} times", group_thousands(n)),
    }
}

/// The chip's rect at the foot of the palette column.
pub fn chip_rect(sk: Skin, left: Rect) -> Rect {
    Rect::from_min_max(
        pos2(left.min.x, left.max.y - sk.n("clicker_chip_h")),
        left.max,
    )
}

/// Draws the chip (when the drawer is not fully over it) and the drawer
/// (while it is open or sliding).
pub fn show(app: &mut App, ui: &mut Ui, sk: Skin, left: Rect) {
    let ctx = ui.ctx().clone();
    let id = Id::unique("macronaut-clicker");
    let time = sk.n(if app.ui.drawer_open {
        "slide_in_s"
    } else {
        "slide_out_s"
    });
    let t = ctx.animate_bool_with_time(id.with("open"), app.ui.drawer_open, time);
    let t = 1.0 - (1.0 - t).powi(3);
    let chip = chip_rect(sk, left);
    if t < 1.0 {
        draw_chip(app, ui, sk, chip, 1.0 - t);
    }
    if t > 0.0 {
        drawer(app, &ctx, sk, id, left, chip, t);
    }
}

/// The quiet chip: border only at rest, green while clicking.
fn draw_chip(app: &mut App, ui: &mut Ui, sk: Skin, rect: Rect, alpha: f32) {
    let resp = ui.interact(rect, Id::unique("macronaut-clicker-chip"), Sense::click());
    let (hov, press) = kit::hover_press(ui, sk, &resp);
    let live = app.run.clicker_busy();
    let radius = sk.n("radius_control");
    let p = ui.painter();
    let (fill, border, ink) = if live {
        let g = sk.c("green");
        (kit::fade(g, 0.16 + 0.08 * hov), g, g)
    } else {
        (
            kit::mix(sk.c("panel2"), sk.c("hover"), hov),
            kit::mix(sk.c("border"), sk.c("accent"), hov * sk.n("hover_border")),
            kit::mix(sk.c("muted"), sk.c("text"), hov),
        )
    };
    let fill = kit::shade(sk, fill, 0.0, press);
    p.rect(
        rect,
        radius,
        kit::fade(fill, alpha),
        Stroke::new(1.0, kit::fade(border, alpha)),
        StrokeKind::Inside,
    );
    let icon_px = sk.n("icon");
    let ix = rect.min.x + sk.n("gap_m");
    let ir = square_in(
        Rect::from_min_size(pos2(ix, rect.min.y), vec2(icon_px, rect.height())),
        icon_px,
    );
    icons::cursor(p, ir, kit::fade(ink, alpha));
    let label = chip_text(app.run.state, live);
    p.text(
        pos2(ir.max.x + sk.n("gap_s"), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        if live {
            sk.bold(sk.n("font_control"))
        } else {
            sk.font(sk.n("font_control"))
        },
        kit::fade(ink, alpha),
    );
    let cr = square_in(
        Rect::from_min_size(
            pos2(rect.max.x - sk.n("gap_m") - icon_px, rect.min.y),
            vec2(icon_px, rect.height()),
        ),
        sk.n("icon_small"),
    );
    icons::chevron_up(p, cr, kit::fade(ink, alpha * 0.8));
    let resp = kit::tip(
        resp.on_hover_cursor(egui::CursorIcon::PointingHand),
        "Open the auto-clicker",
    );
    if resp.clicked() {
        app.ui.drawer_open = true;
    }
}

/// The drawer, at open progress `t`: grows from the chip up over the
/// column and out to its full width.
fn drawer(app: &mut App, ctx: &Context, sk: Skin, id: Id, left: Rect, chip: Rect, t: f32) {
    let full_w = sk.n("clicker_drawer_w");
    let w = chip.width() + (full_w - chip.width()) * t;
    let h = chip.height() + (left.height() - chip.height()) * t;
    let rect = Rect::from_min_max(
        pos2(left.min.x, left.max.y - h),
        pos2(left.min.x + w, left.max.y),
    );
    // The finished drawer's rect: content is laid out at full size and
    // revealed by the growing rect, so nothing reflows while it slides.
    let final_rect = Rect::from_min_max(
        pos2(left.min.x, left.min.y),
        pos2(left.min.x + full_w, left.max.y),
    );
    let close_on_escape = app.ui.drawer_open
        && app.ui.overlay == crate::ui::overlay::Overlay::None
        && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if close_on_escape {
        app.ui.drawer_open = false;
    }
    egui::Area::new(id.with("drawer"))
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(rect.expand(32.0));
            ui.interact(rect, id.with("sheet"), Sense::click());
            kit::panels::surface(ui, sk, rect);
            let inner = Rect::from_min_size(pos2(final_rect.min.x, rect.min.y), final_rect.size())
                .shrink(sk.n("gap_m"));
            let mut body = ui.new_child(UiBuilder::new().max_rect(inner));
            body.set_clip_rect(rect.shrink(1.0));
            body.multiply_opacity(((t - 0.35) / 0.65).clamp(0.0, 1.0));
            body.spacing_mut().item_spacing = vec2(sk.n("gap_s"), sk.n("gap_s"));
            contents(app, &mut body, sk);
        });
}

/// The drawer's header and the Basic face's controls.
fn contents(app: &mut App, ui: &mut Ui, sk: Skin) {
    let live = app.run.clicker_busy();
    let h = sk.n("control_h");
    ui.horizontal(|ui| {
        ui.set_height(h);
        let (r, _) = ui.allocate_exact_size(vec2(sk.n("icon_big"), h), Sense::hover());
        let ink = if live { sk.c("green") } else { sk.c("text") };
        icons::cursor(ui.painter(), square_in(r, sk.n("icon_big")), ink);
        let title = if live {
            chip_text(app.run.state, true)
        } else {
            "Auto-clicker".into()
        };
        ui.label(
            egui::RichText::new(title)
                .font(sk.bold(sk.n("font_heading")))
                .color(ink),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let r = kit::icon_button(ui, sk, icons::chevron_down, vec2(h, h), sk.c("hover"));
            if kit::tip(r, "Close the auto-clicker (Esc)").clicked() {
                app.ui.drawer_open = false;
            }
        });
    });
    ui.add_space(sk.n("gap_xs"));
    let editable = !app.run.clicker_busy();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .max_height(ui.available_height() - sk.n("control_h_big") - sk.n("gap_xl") - sk.n("gap_m"))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(sk.n("gap_s"), sk.n("gap_m"));
            interval_card(ui, sk, &mut app.clicker, editable);
            click_card(
                ui,
                sk,
                &mut app.clicker,
                editable,
                &mut app.ui.pick_spot_requested,
            );
            options_card(ui, sk, &mut app.clicker, editable);
        });
    run_row(app, ui, sk);
}

/// A number field over a `u64`/`i64` value; returns true when it changed.
fn int_field(ui: &mut Ui, sk: Skin, v: &mut i64, min: i64, max: i64, w: &str, on: bool) -> bool {
    let mut f = *v as f64;
    let changed = NumberField::new(&mut f, min as f64, max as f64)
        .width(sk.n(w))
        .enabled(on)
        .show(ui, sk)
        .changed();
    *v = f as i64;
    changed
}

/// CLICK INTERVAL: h, m, s, ms and Max speed.
fn interval_card(ui: &mut Ui, sk: Skin, s: &mut ClickerSettings, on: bool) {
    kit::card(ui, sk, |ui| {
        kit::section_header(ui, sk, "Click interval");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = sk.n("gap_xs");
            let mut parts = split_interval(s.interval_ms).map(|p| p as i64);
            let fields_on = on && !s.max_speed;
            let spec = [
                (23, "h", "clicker_field_w"),
                (59, "m", "clicker_field_w"),
                (59, "s", "clicker_field_w"),
                (999, "ms", "clicker_field_ms_w"),
            ];
            let mut changed = false;
            for (part, (max, unit, w)) in parts.iter_mut().zip(spec) {
                changed |= int_field(ui, sk, part, 0, max, w, fields_on);
                kit::unit(ui, sk, unit);
                ui.add_space(sk.n("gap_xs"));
            }
            if changed {
                s.interval_ms = join_interval(parts.map(|p| p.max(0) as u64));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                kit::tip(
                    kit::checkbox(ui, sk, &mut s.max_speed, "Max speed", on),
                    "Click as fast as this machine can",
                );
            });
        });
    });
}

/// CLICK: Button, Where (with the picked spot) and Repeat.
fn click_card(ui: &mut Ui, sk: Skin, s: &mut ClickerSettings, on: bool, pick: &mut bool) {
    let label_w = sk.n("clicker_label_w");
    kit::card(ui, sk, |ui| {
        kit::section_header(ui, sk, "Click");
        ui.horizontal(|ui| {
            kit::field_label(ui, sk, "Button", label_w);
            let mut b = usize::from(s.right_button());
            if kit::segmented(ui, sk, &mut b, &["Left", "Right"], on).changed() {
                s.button = if b == 1 { "right" } else { "left" }.into();
            }
        });
        ui.horizontal(|ui| {
            kit::field_label(ui, sk, "Where", label_w);
            let mut w = usize::from(s.use_fixed);
            let r = kit::segmented(ui, sk, &mut w, &["At the cursor", "Pick a spot"], on);
            if r.changed() {
                s.use_fixed = w == 1;
                // Choosing "Pick a spot" asks the screen picker for a point,
                // as the button did in 2.3.7.
                *pick = s.use_fixed;
            }
            kit::tip(r, "Capture coordinates from the screen");
        });
        ui.horizontal(|ui| {
            ui.add_space(label_w + ui.spacing().item_spacing.x);
            ui.spacing_mut().item_spacing.x = sk.n("gap_xs");
            let xy_on = on && s.use_fixed;
            kit::unit(ui, sk, "X");
            int_field(
                ui,
                sk,
                &mut s.fixed_x,
                0,
                32000,
                "clicker_field_xy_w",
                xy_on,
            );
            ui.add_space(sk.n("gap_s"));
            kit::unit(ui, sk, "Y");
            int_field(
                ui,
                sk,
                &mut s.fixed_y,
                0,
                32000,
                "clicker_field_xy_w",
                xy_on,
            );
        });
        ui.horizontal(|ui| {
            kit::field_label(ui, sk, "Repeat", label_w);
            let until = s.limit_mode != "count";
            if kit::radio(ui, sk, until, "Until stopped", on).clicked() {
                s.limit_mode = "infinite".into();
            }
            ui.add_space(sk.n("gap_l"));
            ui.spacing_mut().item_spacing.x = sk.n("gap_xs");
            let r = kit::radio(ui, sk, !until, "", on);
            if kit::tip(r, "Stop after a set number of clicks").clicked() {
                s.limit_mode = "count".into();
            }
            let mut n = s.limit_count as i64;
            if int_field(
                ui,
                sk,
                &mut n,
                1,
                10_000_000,
                "clicker_field_count_w",
                on && !until,
            ) {
                s.limit_count = n.max(1) as u64;
            }
            kit::unit(ui, sk, "times");
        });
    });
}

/// OPTIONS: Human mode and Stop after.
fn options_card(ui: &mut Ui, sk: Skin, s: &mut ClickerSettings, on: bool) {
    kit::card(ui, sk, |ui| {
        kit::section_header(ui, sk, "Options");
        ui.horizontal(|ui| {
            kit::tip(
                kit::checkbox(ui, sk, &mut s.human_mode, "Human mode", on),
                "Jitter the cursor so the movement is not machine-perfect",
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = sk.n("gap_s");
                let mut v = s.stop_after_secs as f64;
                NumberField::new(&mut v, 0.0, 86_400.0)
                    .width(sk.n("clicker_field_stop_w"))
                    .suffix(" s")
                    .zero_text("Never")
                    .enabled(on)
                    .show(ui, sk);
                s.stop_after_secs = v.max(0.0) as u64;
                kit::unit(ui, sk, "Stop after");
            });
        });
    });
}

/// Start and Stop, with the hotkey badge on Start while the drawer is the
/// thing the hotkey starts.
fn run_row(app: &mut App, ui: &mut Ui, sk: Skin) {
    // What Start will do, in one muted line above it.
    ui.label(
        egui::RichText::new(pace_text(&app.clicker))
            .font(sk.font(sk.n("font_body")))
            .color(sk.c("muted")),
    );
    let busy = app.run.busy();
    let live = app.run.clicker_busy();
    let hotkey = app.hotkey_label();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        let w = ui.available_width();
        let gap = sk.n("gap_s");
        let start_w = ((w - gap) * sk.n("clicker_start_share")).floor();
        let label = match app.run.state {
            RunState::Countdown { left_s } if live => format!("Starting {left_s}s…"),
            _ => "Start".into(),
        };
        let mut start = Button::new(&label)
            .tone(Tone::Primary)
            .size(Size::Big)
            .width(start_w)
            .enabled(!busy);
        if !busy {
            start = start.hotkey(&hotkey);
        }
        if start.show(ui, sk).clicked() {
            app.run.start_clicker();
        }
        let stop = Button::new("Stop")
            .tone(if live { Tone::Danger } else { Tone::Ghost })
            .size(Size::Big)
            .width(w - start_w - gap)
            .enabled(live)
            .pulse(live);
        let stop = if live { stop.hotkey(&hotkey) } else { stop };
        if stop.show(ui, sk).clicked() {
            app.run.stop();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pace_reads_as_a_sentence() {
        let mut s = ClickerSettings::default();
        assert_eq!(pace_text(&s), "1 click a second, until stopped");
        s.interval_ms = 100;
        s.limit_mode = "count".into();
        s.limit_count = 1500;
        assert_eq!(pace_text(&s), "10 clicks a second, 1\u{a0}500 times");
        s.interval_ms = 2500;
        s.limit_count = 1;
        assert_eq!(pace_text(&s), "One click every 2.5 s, once");
        s.max_speed = true;
        assert_eq!(pace_text(&s), "As fast as this machine can, once");
    }

    #[test]
    fn the_chip_counts_only_for_the_auto_clicker() {
        let running = RunState::Running {
            clicks: 1284,
            started: std::time::Instant::now(),
        };
        assert_eq!(chip_text(running, true), "Clicking · 1\u{a0}284");
        assert_eq!(chip_text(running, false), "Auto-clicker");
        assert_eq!(chip_text(RunState::Idle, false), "Auto-clicker");
        assert_eq!(
            chip_text(RunState::Countdown { left_s: 2 }, true),
            "Starting 2s…"
        );
    }
}
