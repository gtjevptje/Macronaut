// SPDX-License-Identifier: GPL-3.0-or-later
//! The run log's list and its Copy and Clear buttons. Rows alternate their
//! fill, take their colour from what they say, follow the tail only while
//! the list is scrolled to the bottom, and select their node when clicked.

use super::lines::{LogLine, Tone};
use crate::app::App;
use crate::ui::kit::{self, Button, Skin};
use egui::{Align2, Color32, Rect, Sense, Ui, pos2, vec2};

/// The colour of a line's text.
fn ink(sk: Skin, tone: Tone) -> Color32 {
    match tone {
        Tone::Plain => sk.c("text"),
        Tone::Muted => sk.c("muted"),
        Tone::Good => sk.c("green"),
        Tone::Bad => sk.c("red"),
        Tone::Warn => sk.c("amber"),
        Tone::Accent => sk.c("accent_hover"),
    }
}

/// Copy and Clear, right to left after the close button.
pub fn tools(app: &mut App, ui: &mut Ui, sk: Skin) {
    let empty = app.live.log.is_empty();
    let clear = Button::new("Clear")
        .enabled(!empty)
        .tooltip("Clear the run log")
        .show(ui, sk);
    if clear.clicked() {
        app.live.log.clear();
    }
    let copy = Button::new("Copy")
        .enabled(!empty)
        .tooltip("Copy the run log as text")
        .show(ui, sk);
    if copy.clicked() {
        ui.ctx().copy_text(app.live.log.text());
        let now = ui.input(|i| i.time);
        app.ui.toasts.push("Run log copied", now);
    }
}

/// The rows, in a list that sticks to its end while a run adds to it.
pub fn list(app: &mut App, ui: &mut Ui, sk: Skin) {
    let row_h = sk.n("runner_log_row_h");
    let rows: Vec<&LogLine> = app.live.log.rows().collect();
    let selected: Option<&str> = app.canvas.selected.iter().next().map(String::as_str);
    let mut clicked: Option<String> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show_rows(ui, row_h, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let Some(line) = rows.get(i) else { continue };
                if let Some(id) = row(ui, sk, line, i, row_h, selected) {
                    clicked = Some(id);
                }
            }
        });
    if let Some(id) = clicked {
        let design = app.design.clone();
        app.canvas.centre_on(&app.script, &id, &design);
    }
}

/// One row; returns the node to select when it was clicked.
fn row(
    ui: &mut Ui,
    sk: Skin,
    line: &LogLine,
    i: usize,
    h: f32,
    selected: Option<&str>,
) -> Option<String> {
    let w = ui.available_width();
    let sense = if line.node.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), sense);
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mine = line.node.is_some() && line.node.as_deref() == selected;
    let base = if mine {
        kit::fade(sk.c("sel_bg"), 0.9)
    } else if i % 2 == 1 {
        kit::fade(sk.c("panel2"), 0.55)
    } else {
        Color32::TRANSPARENT
    };
    let (hov, _) = kit::hover_press(ui, sk, &resp);
    let hov = if line.node.is_some() { hov } else { 0.0 };
    p.rect_filled(rect, sk.n("gap_xs"), kit::mix(base, sk.c("hover"), hov));
    let font = sk.font(sk.n("font_body"));
    let pad = sk.n("gap_s");
    let stamp = p.text(
        pos2(rect.min.x + pad, rect.center().y),
        Align2::LEFT_CENTER,
        &line.stamp,
        font.clone(),
        sk.c("muted"),
    );
    let indent = if line.nested { sk.n("gap_l") } else { 0.0 };
    let x = stamp.max.x + pad + indent;
    let body = p.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        &line.body,
        font,
        ink(sk, line.tone),
    );
    let cut = body.max.x > rect.max.x - pad;
    let resp = if line.node.is_some() {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };
    let resp = if cut {
        resp.on_hover_text(line.text())
    } else {
        resp
    };
    if cut {
        // A soft edge where the text runs out of room, in the row's fill.
        let fade_w = sk.n("gap_xl");
        let edge = Rect::from_min_max(pos2(rect.max.x - fade_w, rect.min.y), rect.max);
        let fill = kit::mix(sk.c("panel"), sk.c("hover"), hov);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(edge.left_top(), Color32::TRANSPARENT);
        mesh.colored_vertex(edge.right_top(), fill);
        mesh.colored_vertex(edge.right_bottom(), fill);
        mesh.colored_vertex(edge.left_bottom(), Color32::TRANSPARENT);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(egui::Shape::mesh(mesh));
    }
    if resp.clicked() {
        line.node.clone()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::runlog::lines::warning_line;

    #[test]
    fn every_tone_has_its_own_colour() {
        let design = crate::theme::Design::load().unwrap();
        let theme = design.theme("cosmic").clone();
        let sk = Skin::new(&design, &theme);
        let tones = [
            Tone::Plain,
            Tone::Muted,
            Tone::Good,
            Tone::Bad,
            Tone::Warn,
            Tone::Accent,
        ];
        for (i, a) in tones.iter().enumerate() {
            for b in &tones[i + 1..] {
                assert_ne!(ink(sk, *a), ink(sk, *b), "{a:?} and {b:?}");
            }
        }
        assert_eq!(warning_line("x").tone, Tone::Bad);
    }
}
