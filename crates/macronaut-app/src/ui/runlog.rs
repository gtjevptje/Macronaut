// SPDX-License-Identifier: GPL-3.0-or-later
//! The run log: a vertical "RUN LOG" tab on the right edge that slides a
//! 320 px panel over the canvas edge. One row per event of
//! the run, coloured by what it says; until a run reports any, the panel
//! shows its empty state. It opens by itself when a script run starts.

pub mod lines;
mod rows;

use crate::app::App;
use crate::ui::icons::{self, square_in};
use crate::ui::kit::{self, Skin};
use egui::{
    Align, Context, Id, Layout, Order, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, epaint,
    pos2, vec2,
};

/// Draws the tab into `tab` and, while open or sliding, the panel over the
/// right edge of `canvas`.
pub fn show(app: &mut App, ui: &mut Ui, sk: Skin, tab: Rect, canvas: Rect) {
    draw_tab(app, ui, sk, tab);
    let ctx = ui.ctx().clone();
    let id = Id::unique("macronaut-runlog");
    let time = sk.n(if app.ui.runlog_open {
        "slide_in_s"
    } else {
        "slide_out_s"
    });
    let t = ctx.animate_bool_with_time(id, app.ui.runlog_open, time);
    if t > 0.0 {
        panel(app, &ctx, sk, id, canvas, 1.0 - (1.0 - t).powi(3));
    }
}

/// The vertical tab, centred on the column.
fn draw_tab(app: &mut App, ui: &mut Ui, sk: Skin, column: Rect) {
    let text = "RUN LOG";
    let g = ui
        .painter()
        .layout_job(kit::panels::spaced_caps(sk, text, sk.c("muted")));
    let h = g.size().x + sk.n("icon") + 3.0 * sk.n("gap_m");
    let rect = Rect::from_center_size(column.center(), vec2(column.width(), h));
    let resp = ui.interact(rect, Id::unique("macronaut-runlog-tab"), Sense::click());
    let (hov, press) = kit::hover_press(ui, sk, &resp);
    let open = app.ui.runlog_open;
    let fill = kit::shade(
        sk,
        kit::mix(
            sk.c("panel2"),
            sk.c("hover"),
            hov.max(if open { 1.0 } else { 0.0 }),
        ),
        0.0,
        press,
    );
    let border = kit::mix(sk.c("border"), sk.c("accent"), hov * sk.n("hover_border"));
    let p = ui.painter();
    p.rect(
        rect,
        sk.n("radius_control"),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let ink = kit::mix(sk.c("muted"), sk.c("text"), hov);
    let job = kit::panels::spaced_caps(sk, text, ink);
    let g = p.layout_job(job);
    // Read bottom to top, as a spine label on the right edge does.
    let text_pos = pos2(
        rect.center().x - g.size().y / 2.0,
        rect.max.y - sk.n("gap_m"),
    );
    p.add(
        epaint::TextShape::new(text_pos, g.clone(), ink).with_angle(-std::f32::consts::FRAC_PI_2),
    );
    let icon = sk.n("icon_small");
    let ir = square_in(
        Rect::from_center_size(
            pos2(rect.center().x, rect.min.y + sk.n("gap_m") + icon / 2.0),
            vec2(icon, icon),
        ),
        icon,
    );
    let chevron: icons::Icon = if open {
        icons::chevron_right
    } else {
        icons::chevron_left
    };
    chevron(p, ir, ink);
    let tip = if open {
        "Hide the run log"
    } else {
        "Show the run log"
    };
    if kit::tip(resp.on_hover_cursor(egui::CursorIcon::PointingHand), tip).clicked() {
        app.ui.runlog_open = !open;
    }
}

/// The sliding panel at progress `t`.
fn panel(app: &mut App, ctx: &Context, sk: Skin, id: Id, canvas: Rect, t: f32) {
    let w = sk.n("runlog_panel_w").min(canvas.width());
    let rect = Rect::from_min_max(pos2(canvas.max.x - w * t, canvas.min.y), canvas.max);
    egui::Area::new(id.with("panel"))
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(canvas);
            ui.interact(rect, id.with("sheet"), Sense::click());
            kit::panels::surface(ui, sk, rect);
            let full = Rect::from_min_size(rect.min, vec2(w, rect.height()));
            let inner = full.shrink(sk.n("gap_l"));
            let mut body = ui.new_child(UiBuilder::new().max_rect(inner));
            body.horizontal(|ui| {
                ui.set_height(sk.n("control_h"));
                kit::section_header(ui, sk, "Run log");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = kit::icon_button(
                        ui,
                        sk,
                        icons::close,
                        vec2(sk.n("control_h"), sk.n("control_h")),
                        sk.c("hover"),
                    );
                    if kit::tip(r, "Hide the run log").clicked() {
                        app.ui.runlog_open = false;
                    }
                    rows::tools(app, ui, sk);
                });
            });
            body.add_space(sk.n("gap_s"));
            if app.live.log.is_empty() {
                kit::empty_state(
                    &mut body,
                    sk,
                    Some(icons::clock),
                    "Nothing has run yet",
                    "Press Play and every step the script takes is listed here, as it happens.",
                );
            } else {
                rows::list(app, &mut body, sk);
            }
        });
}
