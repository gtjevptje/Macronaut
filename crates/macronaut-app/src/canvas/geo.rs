// SPDX-License-Identifier: GPL-3.0-or-later
//! Where things are on the canvas: a node's size and rect, its ports, and
//! what kind of shape it is drawn as. Scene coordinates throughout.

use crate::theme::Design;
use crate::ui::icons::{self, Icon};
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use macronaut_core::script::{Family, Kind, Node, Port};

/// How a node is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeShape {
    /// A card: header band, body, ports on the right.
    Card,
    /// Start and End: one coloured bar.
    Terminal,
    /// A reroute: a small ring.
    Dot,
    /// A comment box behind the graph.
    Frame,
}

/// The shape a node of this kind is drawn as.
pub fn shape_of(kind: &Kind) -> NodeShape {
    match kind {
        Kind::Start | Kind::End => NodeShape::Terminal,
        Kind::Reroute => NodeShape::Dot,
        Kind::Frame(_) => NodeShape::Frame,
        _ => NodeShape::Card,
    }
}

/// The `[family_colors]` key of a family.
pub fn family_key(f: Family) -> &'static str {
    match f {
        Family::Start => "start",
        Family::End => "end",
        Family::Click => "click",
        Family::Type => "type",
        Family::Wait => "wait",
        Family::Detect => "detect",
        Family::If => "if",
        Family::Loop => "loop",
        Family::Goto => "goto",
        Family::SetVar => "set_var",
        Family::Label => "label",
        Family::Note => "legacy_comment",
        Family::Reroute => "goto",
        Family::Frame => "comment",
    }
}

/// The painted icon and the title a node's header shows. A scroll, a move
/// and a drag keep the mouse colour but say what they are.
pub fn title_of(kind: &Kind) -> (Icon, &'static str) {
    match kind {
        Kind::Start => (icons::play, "Start"),
        Kind::End => (icons::stop, "End"),
        Kind::Move(_) => (icons::mouse, "Move"),
        Kind::Scroll(_) => (icons::mouse, "Scroll"),
        Kind::Drag(_) => (icons::mouse, "Drag"),
        Kind::Click(_) | Kind::AutoClick(_) => (icons::mouse, "Click"),
        Kind::Key(_) | Kind::Type(_) => (icons::keyboard, "Type"),
        Kind::Wait(_) => (icons::clock, "Wait"),
        Kind::DetectImage(_) | Kind::DetectText(_) | Kind::DetectPixel(_) => {
            (icons::lens, "Detect")
        }
        Kind::If(_) => (icons::branch, "If / Else"),
        Kind::Loop(_) => (icons::loop_arrow, "Loop"),
        Kind::Goto(_) => (icons::goto_arrow, "Goto"),
        Kind::SetVar(_) => (icons::variable, "Set Var"),
        Kind::Label => (icons::tag, "Label"),
        Kind::Note(_) | Kind::Frame(_) => (icons::speech, "Comment"),
        Kind::Reroute => (icons::plus, ""),
        Kind::Unset(_) => match kind.family() {
            Family::Type => (icons::keyboard, "Type"),
            Family::Wait => (icons::clock, "Wait"),
            Family::Detect => (icons::lens, "Detect"),
            _ => (icons::mouse, "Click"),
        },
    }
}

/// Between a node's title and its name in the header.
const TITLE_SEP: &str = "  \u{b7}  ";

/// The header line: `"Title  ·  name"`, the name dropped when it only
/// repeats the title.
pub fn header_text(n: &Node) -> String {
    let (_, title) = title_of(&n.kind);
    let name = n.name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case(title.trim()) {
        title.to_string()
    } else {
        format!("{title}{TITLE_SEP}{name}")
    }
}

/// Snap a scene coordinate to the grid.
pub fn snap(v: f64, grid: f64) -> f64 {
    (v / grid).round() * grid
}

/// Node geometry from the design numbers.
pub struct Geo<'a> {
    /// The design numbers.
    pub d: &'a Design,
}

impl Geo<'_> {
    /// A node's size. Cards grow only past two output ports.
    pub fn size(&self, n: &Node) -> Vec2 {
        let d = self.d;
        match &n.kind {
            Kind::Frame(f) => vec2(f.w as f32, f.h as f32),
            k => match shape_of(k) {
                NodeShape::Terminal => vec2(d.n("node_w"), d.n("terminal_h")),
                NodeShape::Dot => Vec2::splat(d.n("reroute_d")),
                _ => {
                    let ports = k.ports().len() as f32;
                    vec2(
                        d.n("node_w"),
                        d.n("node_h")
                            .max(d.n("header_h") + 16.0 + ports * d.n("node_h_per_port")),
                    )
                }
            },
        }
    }

    /// A node's rect.
    pub fn rect(&self, n: &Node) -> Rect {
        Rect::from_min_size(pos2(n.pos[0] as f32, n.pos[1] as f32), self.size(n))
    }

    /// Where wires enter a node.
    pub fn in_port(&self, n: &Node) -> Pos2 {
        let r = self.rect(n);
        pos2(r.left(), r.center().y)
    }

    /// Where the wire of `port` leaves a node.
    pub fn out_port(&self, n: &Node, port: Port) -> Pos2 {
        let r = self.rect(n);
        let ports = n.kind.ports();
        if shape_of(&n.kind) != NodeShape::Card {
            return pos2(r.right(), r.center().y);
        }
        let i = ports.iter().position(|p| *p == port).unwrap_or(0) as f32;
        let hh = self.d.n("header_h");
        let gap = (r.height() - hh) / (ports.len().max(1) as f32 + 1.0);
        pos2(r.right(), r.top() + hh + gap * (i + 1.0))
    }
}
