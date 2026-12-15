// SPDX-License-Identifier: GPL-3.0-or-later
//! A run, as the canvas shows it:
//! the node being run is selected in the accent and fills a 4 px bar along
//! its bottom, predicted from its estimate; a node of unknown length gets a
//! sliding shimmer instead; a node whose keys are still down gets the orange
//! stripe and border; the wire just taken flashes. Steps that finished get a
//! small tick and a step that failed a red cross and border, so a run that
//! stopped on an error shows where.
//!
//! [`RunView`] is plain state fed with the run's events; the painting lives
//! in `impl Canvas` below so it can use the canvas's own geometry.

mod follow;

use super::{Canvas, Geo, NodeShape, shape_of};
use crate::theme::{Design, Theme, with_alpha};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};
use macronaut_core::estimate::{self, Estimate, Source};
use macronaut_core::exec::Status;
use macronaut_core::interp::Event;
use macronaut_core::script::{Node, Port, Script};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A key the run holds down.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldKey {
    /// The key's name.
    pub key: String,
    /// The node that pressed it.
    pub node: String,
    /// When it went down (UI time, seconds).
    pub since: f64,
}

/// How far the running node's bar is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// A share of the bar, 0..=cap.
    Fill(f32),
    /// The length is unknown: a band sliding across, at this phase 0..1.
    Shimmer(f32),
}

/// The run state the canvas draws.
#[derive(Clone, Debug, Default)]
pub struct RunView {
    active: bool,
    status: Option<Status>,
    current: Option<String>,
    since: f64,
    estimates: HashMap<String, Estimate>,
    done: BTreeSet<String>,
    failed: BTreeSet<String>,
    flash: Option<(String, Port, f64)>,
    leaving: Option<Port>,
    held: Vec<HeldKey>,
    /// How much of the canvas's right edge the run log covers, in points.
    cover_right: f32,
    /// The node and cover the view last followed, so each pans at most once.
    followed: Option<(String, u32)>,
}

impl RunView {
    /// A run of `script` starts at `now`. `measured` are this machine's
    /// medians per node id, in ms.
    pub fn begin(
        &mut self,
        script: &Script,
        settings: &estimate::Settings,
        measured: &BTreeMap<String, i64>,
        now: f64,
    ) {
        *self = RunView {
            active: true,
            since: now,
            estimates: script
                .nodes
                .iter()
                .map(|n| {
                    let m = measured.get(&n.id).map(|v| *v as f64);
                    (n.id.clone(), estimate::estimate(n, settings, m))
                })
                .collect(),
            cover_right: self.cover_right,
            ..RunView::default()
        };
    }

    /// Look again whether the running node is in sight on the next frame,
    /// after the view was moved by something other than the user.
    pub fn refollow(&mut self) {
        self.followed = None;
    }

    /// How much of the canvas's right edge is covered (the run log), so
    /// the running node is kept in the part that shows.
    pub fn set_cover(&mut self, right: f32) {
        self.cover_right = right.max(0.0);
    }

    /// How much of the canvas's right edge the open run log covers.
    pub fn cover(&self) -> f32 {
        self.cover_right
    }

    /// Take one of the run's events, seen at `now`.
    pub fn apply(&mut self, ev: &Event, script: &Script, now: f64) {
        match ev {
            Event::NodeEnter { id, .. } => {
                if let Some(prev) = self.current.take() {
                    self.done.insert(prev.clone());
                    let port = self.leaving.take();
                    let wire = script
                        .wires
                        .iter()
                        .filter(|w| w.from == prev && w.to == *id)
                        .find(|w| port.is_none_or(|p| p == w.port))
                        .or_else(|| script.wires.iter().find(|w| w.from == prev && w.to == *id));
                    if let Some(w) = wire {
                        self.flash = Some((w.from.clone(), w.port, now));
                    }
                }
                self.leaving = None;
                self.current = Some(id.clone());
                self.since = now;
            }
            Event::Branch { port, .. } => self.leaving = Some(*port),
            Event::LoopIter { .. } => self.leaving = Some(Port::Body),
            Event::LoopDone { .. } => self.leaving = Some(Port::Done),
            Event::Recover { via, .. } if via == "error_port" => self.leaving = Some(Port::Error),
            Event::Action { id, ok, .. } => {
                if *ok {
                    self.failed.remove(id);
                } else {
                    self.failed.insert(id.clone());
                }
            }
            Event::Abort { id: Some(id), .. } => {
                self.failed.insert(id.clone());
            }
            Event::RunEnd { status, .. } => self.end(*status),
            _ => {}
        }
    }

    /// The keys held changed: (key, node that pressed it).
    pub fn set_held(&mut self, keys: &[(String, String)], now: f64) {
        self.held = keys
            .iter()
            .map(|(k, n)| {
                let since = self
                    .held
                    .iter()
                    .find(|h| h.key == *k)
                    .map_or(now, |h| h.since);
                HeldKey {
                    key: k.clone(),
                    node: n.clone(),
                    since,
                }
            })
            .collect();
    }

    /// The run is over.
    pub fn end(&mut self, status: Status) {
        if !self.active {
            return;
        }
        self.active = false;
        self.status = Some(status);
        if let Some(cur) = self.current.take()
            && !self.failed.contains(&cur)
            && status == Status::Done
        {
            self.done.insert(cur);
        }
        self.held.clear();
        self.leaving = None;
    }

    /// Whether a run is going.
    #[cfg(test)]
    pub fn is_active(&self) -> bool {
        self.active
    }
    /// How the last run ended; `None` while it goes or before any.
    #[cfg(test)]
    pub fn status(&self) -> Option<Status> {
        self.status
    }
    /// The node being run.
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }
    /// Whether this node ran to its end in the run.
    pub fn is_done(&self, id: &str) -> bool {
        self.done.contains(id) && !self.failed.contains(id)
    }
    /// Whether this node failed in the run.
    pub fn is_failed(&self, id: &str) -> bool {
        self.failed.contains(id)
    }
    /// The keys held, in press order.
    pub fn held(&self) -> &[HeldKey] {
        &self.held
    }
    /// The wire last taken: (from node, port, when).
    pub fn flash(&self) -> Option<(&str, Port, f64)> {
        self.flash.as_ref().map(|(f, p, t)| (f.as_str(), *p, *t))
    }

    /// How far the running node's bar is at `now` (predicted
    /// from the estimate and capped; unknown lengths shimmer).
    pub fn progress(&self, now: f64, cap: f32, hz: f32) -> Option<Progress> {
        let id = self.current.as_ref()?;
        let gone = (now - self.since).max(0.0);
        match self.estimates.get(id) {
            Some(e) if e.source != Source::Unknown => {
                if e.ms <= 0 {
                    return Some(Progress::Fill(cap));
                }
                let f = (gone * 1000.0 / e.ms as f64) as f32;
                Some(Progress::Fill(f.clamp(0.0, cap)))
            }
            _ => Some(Progress::Shimmer((gone as f32 * hz).fract())),
        }
    }

    /// How bright the wire flash is at `now`, 1 just taken to 0 gone.
    pub fn flash_strength(&self, now: f64, flash_s: f32) -> f32 {
        match &self.flash {
            Some((_, _, at)) if flash_s > 0.0 => (1.0 - ((now - at) as f32 / flash_s)).max(0.0),
            _ => 0.0,
        }
    }

    /// Whether the canvas has to keep repainting: a run is going or a flash
    /// is fading. Idle, it asks for nothing.
    pub fn animating(&self, now: f64, flash_s: f32) -> bool {
        self.active || self.flash_strength(now, flash_s) > 0.0
    }
}

impl Canvas {
    /// Centre the view on a node and select it alone.
    pub fn centre_on(&mut self, script: &Script, id: &str, d: &Design) {
        let Some(n) = script.node(id) else {
            return;
        };
        let geo = Geo { d };
        let c = geo.rect(n).center();
        let size = self.view.size();
        self.pan = c.to_vec2() - size / (2.0 * self.zoom);
        self.selected.clear();
        self.selected.insert(id.to_string());
    }

    /// The wire just taken, drawn over the others while it fades.
    pub(super) fn draw_run_wires(
        &self,
        painter: &Painter,
        view: Rect,
        script: &Script,
        geo: &Geo,
        t: &Theme,
        now: f64,
    ) {
        let k = self.run.flash_strength(now, geo.d.s("runner_flash_s"));
        let Some((from, port, _)) = self.run.flash() else {
            return;
        };
        if k <= 0.0 {
            return;
        }
        let Some(w) = script
            .wires
            .iter()
            .find(|w| w.from == from && w.port == port)
        else {
            return;
        };
        let Some(path) = self.wire_path(w) else {
            return;
        };
        let pts: Vec<Pos2> = path.iter().map(|p| self.to_screen(view, *p)).collect();
        let width = geo.d.n("edge_w_selected") * self.zoom;
        let c = t.c("node_selected");
        painter.add(Shape::line(
            pts.clone(),
            Stroke::new((width * 3.0).max(2.0), with_alpha(c, (k * 70.0) as u8)),
        ));
        painter.add(Shape::line(
            pts,
            Stroke::new(width.max(1.5), with_alpha(c, (k * 255.0) as u8)),
        ));
    }

    /// The run state over one node: held keys, the running highlight and
    /// bar, and the finished or failed mark.
    pub(super) fn draw_run_node(
        &self,
        painter: &Painter,
        view: Rect,
        n: &Node,
        geo: &Geo,
        t: &Theme,
        now: f64,
    ) {
        let d = geo.d;
        let mark = d.s("runner_mark");
        let z = self.zoom;
        let r = geo.rect(n);
        let sr = Rect::from_min_max(self.to_screen(view, r.min), self.to_screen(view, r.max));
        if !view.intersects(sr.expand(12.0)) {
            return;
        }
        let shape = shape_of(&n.kind);
        if shape == NodeShape::Frame {
            return;
        }
        let rad = d.n("node_radius") * z;
        let run = &self.run;
        let running = run.current() == Some(n.id.as_str());
        let held = run.held().iter().any(|h| h.node == n.id);
        let failed = run.is_failed(&n.id);
        if held {
            let held_c = d.fixed("held_keys");
            let stripe = Rect::from_min_size(sr.min, vec2(d.n("held_stripe_w") * z, sr.height()));
            let rr = rad.round().clamp(0.0, 255.0) as u8;
            painter.rect_filled(
                stripe,
                egui::CornerRadius {
                    nw: rr,
                    sw: rr,
                    ne: 0,
                    se: 0,
                },
                held_c,
            );
            painter.rect_stroke(
                sr,
                rad,
                Stroke::new(d.n("node_border_w_selected"), held_c),
                StrokeKind::Inside,
            );
        } else if running {
            painter.rect_stroke(
                sr,
                rad,
                Stroke::new(d.n("node_border_w_selected"), t.c("node_selected")),
                StrokeKind::Inside,
            );
        } else if failed {
            painter.rect_stroke(
                sr,
                rad,
                Stroke::new(d.n("node_border_w_selected"), d.fixed("port_error")),
                StrokeKind::Inside,
            );
        }
        if running && shape == NodeShape::Card {
            self.draw_run_bar(painter, sr, n, d, t, now);
        }
        if z < d.n("lod_text") || shape == NodeShape::Dot || running {
            return;
        }
        let (fill, icon): (Color32, crate::ui::icons::Icon) = if failed {
            (d.fixed("port_error"), crate::ui::icons::cross)
        } else if run.is_done(&n.id) {
            (t.c("green"), crate::ui::icons::check)
        } else {
            return;
        };
        let size = mark * z.min(1.0);
        let head = if shape == NodeShape::Card {
            d.n("header_h") * z
        } else {
            sr.height()
        };
        let c = Pos2::new(sr.max.x - head / 2.0, sr.min.y + head / 2.0);
        let disc = Rect::from_center_size(c, vec2(size, size));
        painter.circle_filled(c, size / 2.0, fill);
        painter.circle_stroke(c, size / 2.0, Stroke::new(1.0, t.c("node_bg")));
        icon(painter, disc.shrink(size * 0.18), d.fixed("header_ink"));
    }

    fn draw_run_bar(&self, painter: &Painter, sr: Rect, n: &Node, d: &Design, t: &Theme, now: f64) {
        let z = self.zoom;
        let h = (d.n("progress_h") * z).max(2.0);
        let rad = d.n("node_radius") * z;
        let bar = Rect::from_min_max(Pos2::new(sr.min.x, sr.max.y - h), sr.max);
        // Clipped to the node's rounded bottom so the bar follows its corners.
        let inset = (rad * 0.5).min(bar.width() / 4.0);
        let bar = bar.shrink2(vec2(inset, 0.0)).translate(vec2(0.0, -1.0));
        let fill = self.header_color(d, t, n);
        let br = (h / 2.0).round().clamp(0.0, 255.0) as u8;
        painter.rect_filled(bar, br, t.c("progress_trough"));
        let progress = self
            .run
            .progress(now, d.n("progress_cap"), d.n("shimmer_hz"));
        match progress {
            Some(Progress::Fill(f)) => {
                let w = bar.width() * f;
                if w > 0.5 {
                    painter.rect_filled(
                        Rect::from_min_size(bar.min, vec2(w, bar.height())),
                        br,
                        fill,
                    );
                }
            }
            Some(Progress::Shimmer(phase)) => {
                let band = bar.width() * d.n("shimmer_w_frac");
                let x = bar.min.x - band + (bar.width() + band) * phase;
                let r = Rect::from_min_size(Pos2::new(x, bar.min.y), vec2(band, bar.height()))
                    .intersect(bar);
                if r.width() > 0.5 {
                    painter.rect_filled(r, br, fill);
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests;
