// SPDX-License-Identifier: GPL-3.0-or-later
//! What is drawn over the scene rather than in it: the wire being dragged,
//! the marquee, the trash can, the thin scroll bars, the empty-canvas
//! help, and the tooltips.

use super::draw::{Ink, pt};
use super::edit;
use super::geo::{Geo, NodeShape, header_text, shape_of};
use super::node::body_text;
use super::{Canvas, Gesture, Hit, router};
use crate::theme::{Design, Theme, with_alpha};
use crate::ui::icons;
use egui::{Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use macronaut_core::script::{Kind, Node, Port, Script};

/// The help line of an empty canvas, in 2.3.7's words.
pub const EMPTY_HELP: &str = "Add a node, record something, or load a script first.";
/// How long the pointer rests on empty canvas before its help shows.
pub const CANVAS_TIP_REST_S: f32 = 1.5;
/// The canvas's own tooltip, in 2.3.7's words.
pub const CANVAS_TIP: &str = "Drag to pan \u{b7} click empty space to deselect \u{b7} Ctrl+drag to select a region \u{b7} scroll to zoom \u{b7} right-drag a node to wire it, again to unwire";

/// Where the two scroll bars are: track and handle, in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bar {
    pub track: Rect,
    pub handle: Rect,
    /// Scene units per pixel along the track.
    pub scale: f32,
}

impl Canvas {
    /// The trash can a dragged node can be dropped on.
    pub(super) fn trash_rect(&self, view: Rect, d: &Design) -> Rect {
        let s = d.n("trash_size");
        let m = d.n("trash_margin");
        // Left of an open run log, which is drawn over the canvas's right
        // edge (the maintainer, 15 Dec: the bin vanished under it).
        let right = (view.max.x - self.run.cover()).max(view.min.x + s + 2.0 * m);
        Rect::from_min_size(
            egui::pos2(right - s - m, view.max.y - s - m),
            Vec2::splat(s),
        )
    }

    /// Grows the scrollable part of the scene round what is on it. It
    /// never shrinks while the same script is open.
    pub(super) fn grow_scene(&mut self, script: &Script, geo: &Geo) {
        let d = geo.d;
        if !self.scene.is_positive() {
            let half = d.s("router_scene_half");
            self.scene = Rect::from_center_size(Pos2::ZERO, Vec2::splat(2.0 * half));
        }
        if let Some(b) = edit::bounds(script, geo)
            && !self.scene.contains_rect(b)
        {
            self.scene = self.scene.union(b.expand(d.n("scene_grow_margin")));
        }
    }

    /// The scroll bars, `(horizontal, vertical)`; a bar is `None` when the
    /// view already shows the whole scrollable extent along it.
    pub(super) fn bars(&self, view: Rect, d: &Design) -> (Option<Bar>, Option<Bar>) {
        let visible =
            Rect::from_min_max(self.to_scene(view, view.min), self.to_scene(view, view.max));
        let ext = if self.scene.is_positive() {
            self.scene.union(visible)
        } else {
            visible
        };
        let th = d.n("scrollbar_thickness");
        let min = d.n("scrollbar_handle_min");
        let need_h = visible.width() < ext.width() - 0.5;
        let need_v = visible.height() < ext.height() - 0.5;
        let h = need_h.then(|| {
            let right = view.max.x - 2.0 - if need_v { th } else { 0.0 };
            let track = Rect::from_min_max(
                pos2(view.min.x + 2.0, view.max.y - th),
                pos2(right, view.max.y - 2.0),
            );
            bar(
                track,
                true,
                visible.min.x - ext.min.x,
                visible.width(),
                ext.width(),
                min,
            )
        });
        let v = need_v.then(|| {
            let bottom = view.max.y - 2.0 - if need_h { th } else { 0.0 };
            let track = Rect::from_min_max(
                pos2(view.max.x - th, view.min.y + 2.0),
                pos2(view.max.x - 2.0, bottom),
            );
            bar(
                track,
                false,
                visible.min.y - ext.min.y,
                visible.height(),
                ext.height(),
                min,
            )
        });
        (h, v)
    }

    /// Thin handles with no track, in the border colour; the one under the
    /// pointer or being dragged lights up.
    pub(super) fn draw_scrollbars(
        &self,
        ui: &egui::Ui,
        painter: &Painter,
        view: Rect,
        d: &Design,
        t: &Theme,
    ) {
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let (h, v) = self.bars(view, d);
        let rad = d.n("scrollbar_handle_radius");
        for (bar, horizontal) in [(h, true), (v, false)] {
            let Some(bar) = bar else { continue };
            let dragged =
                matches!(self.gesture, Gesture::Scroll { horizontal: hz, .. } if hz == horizontal);
            let hot = dragged || pointer.is_some_and(|p| bar.handle.contains(p));
            let c = if hot {
                t.c("scrollbar_handle_hover")
            } else {
                t.c("scrollbar_handle")
            };
            painter.rect_filled(bar.handle, rad, c);
        }
    }

    /// The help and the ghost of a first step on a canvas that has no
    /// steps yet: it says what to do and shows where the first one goes.
    pub(super) fn draw_empty(
        &self,
        painter: &Painter,
        view: Rect,
        script: &Script,
        geo: &Geo,
        t: &Theme,
    ) {
        let d = geo.d;
        let steps = script
            .nodes
            .iter()
            .filter(|n| !matches!(n.kind, Kind::Start | Kind::Frame(_)))
            .count();
        if steps > 0 {
            return;
        }
        let z = self.zoom;
        let start = script.nodes.iter().find(|n| matches!(n.kind, Kind::Start));
        let size = vec2(d.n("node_w"), d.n("node_h"));
        let ghost = match start {
            Some(s) => {
                let r = geo.rect(s);
                Rect::from_min_size(
                    pos2(
                        r.left() + d.n("node_w") + d.n("auto_place_dx"),
                        r.center().y - size.y / 2.0,
                    ),
                    size,
                )
            }
            None => Rect::from_center_size(self.to_scene(view, view.center()), size),
        };
        let muted = t.c("node_subtext");
        let sg = self.rect_to_screen(view, ghost);
        let line = |pts: &[Pos2]| {
            Shape::dashed_line(pts, Stroke::new(1.5, with_alpha(muted, 150)), 6.0, 4.0)
        };
        let c = [
            sg.left_top(),
            sg.right_top(),
            sg.right_bottom(),
            sg.left_bottom(),
            sg.left_top(),
        ];
        painter.extend(line(&c));
        if let Some(s) = start
            && script.target(&s.id, Port::Out).is_none()
        {
            let p1 = self.to_screen(view, geo.out_port(s, Port::Out));
            let p2 = pos2(sg.left(), sg.center().y);
            let mut pts = Vec::new();
            let dx = (p2.x - p1.x).abs() * 0.5;
            router::bezier(p1, p1 + vec2(dx, 0.0), p2 - vec2(dx, 0.0), p2, &mut pts);
            painter.extend(line(&pts));
        }
        if z >= d.n("lod_text") {
            let s = d.s("router_node_icon") * z * 1.4;
            icons::plus(
                painter,
                Rect::from_center_size(sg.center(), vec2(s, s)),
                with_alpha(muted, 180),
            );
        }
        let help = self.text(
            painter,
            EMPTY_HELP,
            Ink::new(pt(10.0), false, muted),
            2000.0,
            1,
        );
        let at = pos2(sg.center().x - help.size().x / 2.0, sg.bottom() + 12.0);
        painter.galley(at, help, muted);
    }

    /// The wire being dragged, the marquee and the trash can.
    pub(super) fn draw_overlays(
        &self,
        ui: &egui::Ui,
        painter: &Painter,
        view: Rect,
        script: &Script,
        geo: &Geo,
        t: &Theme,
    ) {
        let d = geo.d;
        let pos = ui.input(|i| i.pointer.interact_pos());
        let accent = t.c("node_selected");
        let temp_from = match &self.gesture {
            Gesture::Wire { from, port } => Some((from.clone(), *port)),
            Gesture::RightWire {
                from, active: true, ..
            } => script
                .node(from)
                .and_then(|n| n.kind.ports().first().map(|p| (from.clone(), *p))),
            _ => None,
        };
        if let (Some((from, port)), Some(p)) = (temp_from, pos)
            && let Some(n) = script.node(&from)
        {
            // Always a bezier while it follows the pointer.
            let p1 = self.to_screen(view, geo.out_port(n, port));
            let dx = d
                .n("bezier_min_dx")
                .max((p.x - p1.x).abs() / self.zoom * d.n("bezier_dx_frac"))
                * self.zoom;
            let mut pts = Vec::new();
            router::bezier(p1, p1 + vec2(dx, 0.0), p - vec2(dx, 0.0), p, &mut pts);
            painter.extend(Shape::dashed_line(
                &pts,
                Stroke::new(d.n("temp_wire_w"), accent),
                6.0,
                4.0,
            ));
        }
        if let (Gesture::Marquee { press }, Some(p)) = (&self.gesture, pos) {
            let band = Rect::from_two_pos(*press, p);
            painter.rect_filled(band, 0.0, with_alpha(accent, 40));
            painter.rect_stroke(band, 0.0, Stroke::new(1.0, accent), StrokeKind::Inside);
        }
        if let Gesture::Nodes { moving: true, .. } = &self.gesture {
            let r = self.trash_rect(view, d);
            let hot = pos.is_some_and(|p| r.contains(p));
            let rad = d.n("trash_radius");
            let red = d.fixed("trash_border");
            let glyph = if hot {
                painter.rect_filled(r, rad, d.fixed("trash_hover_bg"));
                d.fixed("trash_hover_glyph")
            } else {
                painter.rect_filled(r, rad, d.fixed("trash_bg"));
                let c = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                painter.extend(Shape::dashed_line(&c, Stroke::new(2.0, red), 6.0, 4.0));
                d.fixed("trash_glyph")
            };
            let s = if hot { 27.0 } else { 24.0 };
            icons::trash(
                painter,
                Rect::from_center_size(r.center(), vec2(s, s)),
                glyph,
            );
        }
    }

    /// The tooltip for what is under the pointer: a port's name, a node
    /// whose text was cut short in full, keys still held, the trash can,
    /// and the canvas's own help over empty space.
    pub(super) fn tooltips(
        &self,
        resp: &egui::Response,
        view: Rect,
        script: &Script,
        geo: &Geo,
        hover: Option<&Hit>,
        pointer: Option<Pos2>,
    ) {
        if !matches!(self.gesture, Gesture::Idle) || self.modal {
            if let (Gesture::Nodes { moving: true, .. }, Some(p)) = (&self.gesture, pointer)
                && self.trash_rect(view, geo.d).contains(p)
            {
                resp.clone()
                    .on_hover_text_at_pointer("Release here to delete the node");
            }
            return;
        }
        let (Some(hit), Some(p)) = (hover, pointer) else {
            return;
        };
        let text = match hit {
            Hit::OutPort(_, port) => format!("Out: {}", port.as_str()),
            Hit::Node(id) => match script.node(id) {
                Some(n) => match self.node_tip(n, geo, self.to_scene(view, p)) {
                    Some(t) => t,
                    None => return,
                },
                None => return,
            },
            Hit::Nothing => {
                // The canvas's own help waits for a real rest and leaves on
                // any move or press (the maintainer, 15 Dec: at the usual short
                // delay it clung to the pointer over empty space).
                let (still, down) = resp
                    .ctx
                    .input(|i| (i.pointer.time_since_last_movement(), i.pointer.any_down()));
                if down {
                    return;
                }
                if still < CANVAS_TIP_REST_S {
                    resp.ctx
                        .request_repaint_after(std::time::Duration::from_secs_f32(
                            CANVAS_TIP_REST_S - still,
                        ));
                    return;
                }
                CANVAS_TIP.to_string()
            }
            _ => return,
        };
        resp.clone().on_hover_text_at_pointer(text);
    }

    fn node_tip(&self, n: &Node, geo: &Geo, at: Pos2) -> Option<String> {
        if n.kind.has_input() && (geo.in_port(n) - at).length() <= geo.d.n("port_r") + 5.0 {
            return Some("In: in".into());
        }
        let held: Vec<String> = self
            .run
            .held()
            .iter()
            .filter(|h| h.node == n.id)
            .map(|h| h.key.to_uppercase())
            .collect();
        if !held.is_empty() {
            return Some(format!("Still held: {}\u{2026}", held.join("+")));
        }
        if self.elided.contains(&n.id) && shape_of(&n.kind) != NodeShape::Dot {
            let body = body_text(n);
            return Some(
                if body.is_empty() || shape_of(&n.kind) == NodeShape::Terminal {
                    header_text(n)
                } else {
                    format!("{}\n{body}", header_text(n))
                },
            );
        }
        None
    }
}

/// One scroll bar along `track`: the handle's share of it is the visible
/// share of the extent, at least `min` pixels long.
fn bar(track: Rect, horizontal: bool, offset: f32, visible: f32, extent: f32, min: f32) -> Bar {
    let len = if horizontal {
        track.width()
    } else {
        track.height()
    };
    let hl = (visible / extent * len).clamp(min.min(len), len);
    let room = (len - hl).max(0.0);
    let span = (extent - visible).max(1.0);
    let at = (offset / span).clamp(0.0, 1.0) * room;
    let handle = if horizontal {
        Rect::from_min_size(
            pos2(track.min.x + at, track.min.y),
            vec2(hl, track.height()),
        )
    } else {
        Rect::from_min_size(pos2(track.min.x, track.min.y + at), vec2(track.width(), hl))
    };
    Bar {
        track,
        handle,
        scale: if room > 0.0 { span / room } else { 0.0 },
    }
}
