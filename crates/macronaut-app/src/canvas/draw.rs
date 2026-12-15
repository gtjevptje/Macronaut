// SPDX-License-Identifier: GPL-3.0-or-later
//! Painting the canvas: the dot grid, the comment boxes and the wires, and
//! the order everything goes down in. Nodes are in `node`, everything
//! drawn over the scene in `chrome`.

use super::geo::{Geo, NodeShape, shape_of};
use super::{Canvas, Hit};
use crate::theme::{Design, Theme, with_alpha};
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke,
    StrokeKind, Vec2, pos2, vec2,
};
use macronaut_core::script::{Kind, Node, Script};
use std::sync::Arc;

/// Qt point sizes to pixels at 96 dpi.
pub fn pt(points: f32) -> f32 {
    points * 96.0 / 72.0
}

/// How one line of canvas text is set: size in pixels at zoom 1, weight,
/// colour.
#[derive(Clone, Copy)]
pub(super) struct Ink {
    pub size: f32,
    pub bold: bool,
    pub color: Color32,
}

impl Ink {
    pub fn new(size: f32, bold: bool, color: Color32) -> Ink {
        Ink { size, bold, color }
    }
}

/// A corner radius from a float, the top corners only.
pub(super) fn top_corners(rad: f32) -> CornerRadius {
    let r = rad.round().clamp(0.0, 255.0) as u8;
    CornerRadius {
        nw: r,
        ne: r,
        sw: 0,
        se: 0,
    }
}

impl Canvas {
    /// Everything, in stacking order.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        well: Rect,
        view: Rect,
        script: &Script,
        geo: &Geo,
        t: &Theme,
    ) {
        let d = geo.d;
        let painter = ui.painter().with_clip_rect(view);
        self.draw_grid(&painter, view, d, t);
        self.draw_frames(&painter, view, script, geo, t);
        self.draw_wires(&painter, view, script, geo, t);
        let now = ui.input(|i| i.time);
        self.draw_run_wires(&painter, view, script, geo, t, now);
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| view.contains(*p));
        let hover = pointer.map(|p| self.hit(script, geo, self.to_scene(view, p)));
        let target = self.wire_target(script, geo, view, pointer);
        self.elided.clear();
        for n in &script.nodes {
            if shape_of(&n.kind) != NodeShape::Frame {
                self.draw_node(ui, &painter, view, n, geo, t, hover.as_ref());
                if target.as_deref() == Some(n.id.as_str()) {
                    self.draw_drop_target(&painter, view, n, geo, t);
                }
                self.draw_run_node(&painter, view, n, geo, t, now);
            }
        }
        self.draw_empty(&painter, view, script, geo, t);
        self.draw_overlays(ui, &painter, view, script, geo, t);
        self.draw_scrollbars(ui, &painter, view, d, t);
        draw_well(ui, &painter, well, view, d, t);
        self.tooltips(resp, view, script, geo, hover.as_ref(), pointer);
        if self.run.animating(now, d.s("runner_flash_s")) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f32(
                    d.n("anim_interval_ms") / 1000.0,
                ));
        }
    }

    fn draw_grid(&self, painter: &Painter, view: Rect, d: &Design, t: &Theme) {
        let base = d.n("grid");
        let mut step = base;
        while step * self.zoom < d.n("grid_min_dot_px") && step < base * d.n("grid_max_step_mult") {
            step *= 2.0;
        }
        let half = (d.n("grid_dot_width_at_step") * step / base * self.zoom / 2.0).max(0.6);
        let color = t.c("grid_dot");
        let tl = self.to_scene(view, view.min);
        let br = self.to_scene(view, view.max);
        let (x0, y0) = ((tl.x / step).floor() * step, (tl.y / step).floor() * step);
        let mut mesh = egui::Mesh::default();
        let mut y = y0;
        while y <= br.y {
            let mut x = x0;
            while x <= br.x {
                let c = self.to_screen(view, pos2(x, y));
                if half >= 1.6 {
                    painter.circle_filled(c, half, color);
                } else {
                    mesh.add_colored_rect(
                        Rect::from_center_size(c, Vec2::splat(half * 2.0)),
                        color,
                    );
                }
                x += step;
            }
            y += step;
        }
        painter.add(Shape::mesh(mesh));
    }

    /// One line of text laid out at the current zoom, elided to `max_w`
    /// scene units.
    pub(super) fn text(
        &self,
        painter: &Painter,
        s: &str,
        ink: Ink,
        max_w: f32,
        rows: usize,
    ) -> Arc<egui::Galley> {
        let family = if ink.bold {
            FontFamily::Name("bold".into())
        } else {
            FontFamily::Proportional
        };
        let mut job = egui::text::LayoutJob::single_section(
            s.to_string(),
            egui::TextFormat {
                font_id: FontId::new(ink.size * self.zoom, family),
                color: ink.color,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: max_w * self.zoom,
            max_rows: rows,
            break_anywhere: rows == 1,
            overflow_character: Some('\u{2026}'),
        };
        painter.layout_job(job)
    }

    /// Draws one line of text inside `rect` (scene coordinates), elided.
    /// Returns whether it had to be cut short.
    pub(super) fn label(
        &self,
        painter: &Painter,
        view: Rect,
        rect: Rect,
        align: Align2,
        s: &str,
        ink: Ink,
    ) -> bool {
        if s.is_empty() {
            return false;
        }
        let galley = self.text(painter, s, ink, rect.width(), 1);
        let elided = galley.elided;
        let r = self.rect_to_screen(view, rect);
        let pos = align.align_size_within_rect(galley.size(), r).min;
        painter.galley(pos, galley, ink.color);
        elided
    }

    fn draw_frames(
        &mut self,
        painter: &Painter,
        view: Rect,
        script: &Script,
        geo: &Geo,
        t: &Theme,
    ) {
        let d = geo.d;
        let z = self.zoom;
        let mut frames: Vec<&Node> = script
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, Kind::Frame(_)))
            .collect();
        frames.sort_by(|a, b| geo.rect(b).area().total_cmp(&geo.rect(a).area()));
        self.frame_heads.retain(|id, _| script.node(id).is_some());
        // A selected box's outline goes on after every box, so a box
        // standing over it never hides it (issue #8).
        let mut outlined: Vec<(Rect, f32)> = Vec::new();
        for n in frames {
            let Kind::Frame(f) = &n.kind else { continue };
            let r = geo.rect(n);
            let head = self.frame_head_for(painter, n, f.body(), r.width(), d);
            self.frame_heads.insert(n.id.clone(), head);
            let sr = self.rect_to_screen(view, r);
            if !view.intersects(sr) {
                continue;
            }
            let sel = self.selected.contains(&n.id);
            let col = self.header_color(d, t, n);
            let rad = d.n("frame_radius") * z;
            let alpha = if sel {
                d.n("frame_fill_alpha_selected")
            } else {
                d.n("frame_fill_alpha")
            } as u8;
            painter.rect_filled(sr, rad, with_alpha(col, alpha));
            let band = Rect::from_min_size(sr.min, vec2(sr.width(), (head * z).min(sr.height())));
            painter.rect_filled(band, top_corners(rad), col);
            if sel {
                outlined.push((sr, rad));
            } else {
                painter.rect_stroke(
                    sr,
                    rad,
                    Stroke::new(d.n("frame_border_w"), col),
                    StrokeKind::Inside,
                );
            }
            if z >= d.n("lod_text") {
                let ink = d.fixed("header_ink");
                let title = if f.title().is_empty() {
                    "Comment"
                } else {
                    f.title()
                };
                let tx = d.n("frame_title_x");
                let th = d.n("frame_title_h");
                self.label(
                    painter,
                    view,
                    Rect::from_min_size(r.min + vec2(tx, 0.0), vec2(r.width() - 2.0 * tx, th)),
                    Align2::LEFT_CENTER,
                    title,
                    Ink::new(pt(9.0), true, ink),
                );
                if !f.body().is_empty() {
                    let rows = (d.n("frame_note_max_h") / pt(9.0) / 1.25).floor().max(1.0);
                    let g = self.text(
                        painter,
                        f.body(),
                        Ink::new(pt(9.0), false, ink),
                        r.width() - 24.0,
                        rows as usize,
                    );
                    let at = self.to_screen(view, r.min + vec2(12.0, th - 4.0));
                    painter
                        .with_clip_rect(band.intersect(view))
                        .galley(at, g, ink);
                }
            }
            // The resize grip: three strokes in the corner.
            let grip = d.n("frame_grip");
            let g = self.rect_to_screen(view, Rect::from_min_max(r.max - Vec2::splat(grip), r.max));
            for off in [0.0f32, 5.0, 10.0] {
                let a = pos2(g.max.x - (3.0 + off) * z, g.max.y - 3.0 * z);
                let b = pos2(g.max.x - 3.0 * z, g.max.y - (3.0 + off) * z);
                painter.line_segment([a, b], Stroke::new((2.0 * z).max(1.0), col));
            }
        }
        let stroke = Stroke::new(d.n("node_border_w_selected"), t.c("node_selected"));
        for (sr, rad) in outlined {
            painter.rect_stroke(sr, rad, stroke, StrokeKind::Inside);
        }
    }

    /// A box's title band height: the title, plus its note wrapped to the
    /// box's width (at most `frame_note_max_h`) and a margin.
    fn frame_head_for(&self, painter: &Painter, n: &Node, note: &str, w: f32, d: &Design) -> f32 {
        let th = d.n("frame_title_h");
        if note.is_empty() {
            return th;
        }
        let font = FontId::proportional(pt(9.0));
        let g = painter.layout(note.to_string(), font, Color32::WHITE, (w - 24.0).max(10.0));
        let _ = n;
        th + g.size().y.min(d.n("frame_note_max_h")) + 10.0
    }

    fn draw_wires(&self, painter: &Painter, view: Rect, script: &Script, geo: &Geo, t: &Theme) {
        let d = geo.d;
        for w in &script.wires {
            let Some(path) = self.wire_path(w) else {
                continue;
            };
            let sel = self
                .selected_wires
                .iter()
                .any(|(f, p)| *f == w.from && *p == w.port);
            let (width, color) = if sel {
                (d.n("edge_w_selected"), t.c("node_selected"))
            } else {
                (d.n("edge_w"), self.wire_color(d, t, w.port))
            };
            let pts: Vec<Pos2> = path.iter().map(|p| self.to_screen(view, *p)).collect();
            painter.add(Shape::line(
                pts,
                Stroke::new((width * self.zoom).max(1.0), color),
            ));
        }
    }

    /// The node a wire being dragged would land on, outlined so the drop
    /// is visible before the button goes up.
    fn wire_target(
        &self,
        script: &Script,
        geo: &Geo,
        view: Rect,
        pointer: Option<Pos2>,
    ) -> Option<String> {
        let from = match &self.gesture {
            super::Gesture::Wire { from, .. } => from,
            super::Gesture::RightWire {
                from, active: true, ..
            } => from,
            _ => return None,
        };
        match self.hit(script, geo, self.to_scene(view, pointer?)) {
            Hit::Node(id) | Hit::OutPort(id, _)
                if id != *from && script.node(&id).is_some_and(|n| n.kind.has_input()) =>
            {
                Some(id)
            }
            _ => None,
        }
    }

    fn draw_drop_target(&self, painter: &Painter, view: Rect, n: &Node, geo: &Geo, t: &Theme) {
        let d = geo.d;
        let sr = self.rect_to_screen(view, geo.rect(n));
        let rad = d.n("node_radius") * self.zoom;
        painter.rect_stroke(
            sr.expand(2.0),
            rad + 2.0,
            Stroke::new(d.n("node_border_w_selected"), t.c("node_selected")),
            StrokeKind::Outside,
        );
    }
}

/// The well's inner top shadow, which stays put while the scene pans, and
/// its 1 px edge.
fn draw_well(ui: &egui::Ui, painter: &Painter, well: Rect, view: Rect, d: &Design, t: &Theme) {
    let shade = t.c("well_shade");
    let mut mesh = egui::Mesh::default();
    let h = d.n("well_shade_px");
    mesh.colored_vertex(view.left_top(), shade);
    mesh.colored_vertex(view.right_top(), shade);
    mesh.colored_vertex(view.right_top() + vec2(0.0, h), Color32::TRANSPARENT);
    mesh.colored_vertex(view.left_top() + vec2(0.0, h), Color32::TRANSPARENT);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
    ui.painter().rect_stroke(
        well,
        d.n("well_radius"),
        Stroke::new(1.0, t.c("well_edge")),
        StrokeKind::Inside,
    );
}
