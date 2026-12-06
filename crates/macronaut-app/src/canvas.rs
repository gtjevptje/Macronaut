// SPDX-License-Identifier: GPL-3.0-or-later
//! The node canvas: draws a script and lets the user move, wire and select
//! its nodes. Every number comes from `theme.toml`.
//!
//! The parts: `geo` (where things are), `router` and `routes` (where wires
//! run, cached), `edit` (what the gestures do to the script), `input`
//! (gestures and keys), `draw` and `node` (painting), `menu` (the context
//! menus), `chrome` (scroll bars, trash, empty state, tooltips), `thumbs`
//! (image thumbnails) and `requests` (what the canvas asks of the window).

mod chrome;
pub mod draw;
pub mod edit;
mod geo;
mod input;
mod menu;
mod node;
pub mod requests;
pub mod router;
mod routes;
pub mod run_view;
mod select;
pub mod shots;
mod thumbs;

use crate::theme::{Design, Theme};
use egui::{Color32, Pos2, Rect, Sense, Vec2};
use geo::{Geo, NodeShape, shape_of};
use macronaut_core::script::{Kind, Node, Port, Script};
use std::collections::{BTreeSet, HashMap};

/// Something the canvas asks the window around it to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// The node's editor. `fresh` when the node was made just now, so
    /// Cancel takes it away again.
    Edit {
        /// The node.
        id: String,
        /// Made just now.
        fresh: bool,
    },
    /// The node's editor, opened at its error handling.
    ErrorHandling(String),
    /// The "Name node" prompt.
    Name(String),
    /// The "Delay before" prompt.
    Delay(String),
}

/// What is under a point of the scene.
#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Nothing,
    OutPort(String, Port),
    Node(String),
    /// A comment box's title band.
    Frame(String),
    FrameGrip(String),
    Wire(String, Port),
}

/// What a pointer press started.
enum Gesture {
    Idle,
    /// Left button went down on empty canvas.
    Pan {
        press: Pos2,
        moved: bool,
    },
    /// Left button went down on a node or a box title.
    Nodes {
        press: Pos2,
        origins: Vec<(String, [f64; 2])>,
        moving: bool,
    },
    /// Dragging a new wire out of a port.
    Wire {
        from: String,
        port: Port,
    },
    /// Right button went down on a node; becomes a wire after a few pixels.
    RightWire {
        from: String,
        press: Pos2,
        active: bool,
    },
    Marquee {
        press: Pos2,
    },
    Resize {
        id: String,
        press: Pos2,
        size: (f64, f64),
    },
    /// A scroll bar's handle is dragged; `horizontal` says which.
    Scroll {
        horizontal: bool,
        press: Pos2,
        pan: Vec2,
    },
}

/// What a right-click was on, for the context menu.
#[derive(Clone, Debug, PartialEq)]
enum MenuTarget {
    Canvas(Pos2),
    Node(String),
    Frame(String),
    Wire(String, Port, Pos2),
}

/// The canvas's state between frames.
pub struct Canvas {
    /// The scene point at the top-left of the view.
    pub pan: Vec2,
    /// Screen pixels per scene unit.
    pub zoom: f32,
    /// The selected nodes and comment boxes.
    pub selected: BTreeSet<String>,
    /// The selected wires, by the node and port they leave.
    pub selected_wires: Vec<(String, Port)>,
    /// Something is open over the window: the canvas takes no keys.
    pub modal: bool,
    gesture: Gesture,
    wheel_points: f32,
    /// The user zoomed (wheel, trackpad or pinch) since the last
    /// [`Canvas::take_user_zoomed`].
    user_zoomed: bool,
    fit_pending: bool,
    menu: Option<MenuTarget>,
    /// Where the menu opens, screen coordinates: where the right button
    /// went down.
    menu_at: Pos2,
    /// A node whose menu opens on the next frame without a click (the
    /// screenshot run).
    menu_of: Option<String>,
    /// The last block copied in this window, for the menus' Paste.
    clipboard: Option<edit::Clip>,
    suppress_menu: bool,
    /// The screen rect the scene was last drawn into.
    view: Rect,
    /// What the canvas asked of the window since the last call.
    requests: Vec<Request>,
    /// The node added last, which the next palette add follows.
    last_added: Option<String>,
    routes: routes::Routes,
    /// Each comment box's title band height, as last laid out.
    frame_heads: HashMap<String, f32>,
    /// Nodes whose header or summary did not fit, for their tooltip.
    elided: BTreeSet<String>,
    thumbs: thumbs::Thumbs,
    /// The part of the scene the scroll bars span; it only grows.
    scene: Rect,
    /// The run as the canvas shows it.
    pub run: run_view::RunView,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas {
            pan: Vec2::ZERO,
            zoom: 1.0,
            selected: BTreeSet::new(),
            selected_wires: Vec::new(),
            modal: false,
            gesture: Gesture::Idle,
            wheel_points: 0.0,
            user_zoomed: false,
            fit_pending: true,
            menu: None,
            menu_at: Pos2::ZERO,
            menu_of: None,
            clipboard: None,
            suppress_menu: false,
            view: Rect::NOTHING,
            requests: Vec::new(),
            last_added: None,
            routes: routes::Routes::default(),
            frame_heads: HashMap::new(),
            elided: BTreeSet::new(),
            thumbs: thumbs::Thumbs::default(),
            scene: Rect::NOTHING,
            run: run_view::RunView::default(),
        }
    }
}

impl Canvas {
    /// Opens the right-click menu of node `id` on the next frame, as if it
    /// had been right-clicked in its middle.
    pub fn open_menu_of(&mut self, id: &str) {
        self.menu_of = Some(id.to_string());
    }

    /// A new script is on the canvas: fit it on the next frame and forget
    /// what belonged to the one before (the node added last, the wire
    /// paths, the scroll extent).
    pub fn request_fit(&mut self) {
        self.fit_pending = true;
        self.last_added = None;
        self.selected_wires.clear();
        self.routes.clear();
        self.scene = Rect::NOTHING;
        self.gesture = Gesture::Idle;
    }

    /// Fit the whole script in view on the next frame (the Fit button).
    pub fn fit_next_frame(&mut self) {
        self.fit_pending = true;
    }

    /// The screen rect the scene was last drawn into; empty before the
    /// first frame.
    pub fn view_rect(&self) -> Rect {
        self.view
    }

    /// Stands in for a wheel notch over the canvas in window-level tests.
    #[cfg(test)]
    pub fn zoom_by_user_for_test(&mut self) {
        self.user_zoomed = true;
    }

    /// Whether the user zoomed since the last call (wheel, trackpad or
    /// pinch over the canvas; a fit does not count).
    pub fn take_user_zoomed(&mut self) -> bool {
        std::mem::take(&mut self.user_zoomed)
    }

    /// What the canvas asked of the window since the last call: editors
    /// and prompts to open.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// How many steps the script has: every node but comment boxes and wire
    /// bends.
    pub fn node_count(script: &Script) -> usize {
        script
            .nodes
            .iter()
            .filter(|n| !matches!(n.kind, Kind::Frame(_) | Kind::Reroute))
            .count()
    }

    /// Adds what a palette button or the canvas menu adds. A step follows
    /// the node added last (see [`edit::add_chained`]) and its editor
    /// opens at once. A comment box wraps the selection when nodes are
    /// selected and `at` is `None` (a click, not a drop); otherwise a new
    /// box goes at the point and asks for its text. `at` is a scene point;
    /// `None` is the centre of the view. Returns the new id.
    pub fn add(&mut self, script: &mut Script, kind: Kind, at: Option<Pos2>, d: &Design) -> String {
        let geo = Geo { d };
        let point = at.unwrap_or_else(|| self.view_centre());
        if matches!(kind, Kind::Frame(_)) {
            let steps: BTreeSet<String> = self
                .selected
                .iter()
                .filter(|id| {
                    script
                        .node(id)
                        .is_some_and(|n| shape_of(&n.kind) != NodeShape::Frame)
                })
                .cloned()
                .collect();
            if at.is_none()
                && let Some(id) = edit::wrap_in_frame(script, &steps, &geo)
            {
                self.select_only(&id);
                return id;
            }
            let size = geo.size(&Node::new("", kind, 0.0, 0.0));
            let id = edit::add_frame(script, point - size / 2.0, &geo);
            self.select_only(&id);
            self.requests.push(Request::Edit {
                id: id.clone(),
                fresh: true,
            });
            return id;
        }
        let id = edit::add_chained(script, kind, point, self.last_added.as_deref(), &geo);
        self.last_added = Some(id.clone());
        self.select_only(&id);
        self.requests.push(Request::Edit {
            id: id.clone(),
            fresh: true,
        });
        id
    }

    /// [`Canvas::add`] at a screen point something was dropped on; `None`
    /// when the point is outside the canvas.
    pub fn drop_at(
        &mut self,
        script: &mut Script,
        kind: Kind,
        screen: Pos2,
        d: &Design,
    ) -> Option<String> {
        if !self.view.contains(screen) {
            return None;
        }
        let at = self.to_scene(self.view, screen);
        Some(self.add(script, kind, Some(at), d))
    }

    fn select_only(&mut self, id: &str) {
        self.selected = BTreeSet::from([id.to_string()]);
        self.selected_wires.clear();
    }

    fn view_centre(&self) -> Pos2 {
        if self.view.is_positive() {
            self.to_scene(self.view, self.view.center())
        } else {
            Pos2::ZERO
        }
    }

    fn to_screen(&self, view: Rect, p: Pos2) -> Pos2 {
        view.min + (p.to_vec2() - self.pan) * self.zoom
    }
    fn to_scene(&self, view: Rect, p: Pos2) -> Pos2 {
        (self.pan + (p - view.min) / self.zoom).to_pos2()
    }
    fn rect_to_screen(&self, view: Rect, r: Rect) -> Rect {
        Rect::from_min_max(self.to_screen(view, r.min), self.to_screen(view, r.max))
    }

    /// The zoom at which everything fits, never magnifying past 1.
    fn fit_zoom(&self, view: Rect, script: &Script, geo: &Geo) -> f32 {
        let pad = geo.d.n("fit_padding");
        match edit::bounds(script, geo) {
            Some(b) if b.width() > 1.0 && b.height() > 1.0 => {
                let z = ((view.width() - 2.0 * pad) / b.width())
                    .min((view.height() - 2.0 * pad) / b.height());
                z.clamp(geo.d.n("zoom_min_hard"), geo.d.n("fit_max"))
            }
            _ => 1.0,
        }
    }

    /// The furthest out the wheel may go: far enough to see everything.
    fn zoom_min(&self, view: Rect, script: &Script, geo: &Geo) -> f32 {
        let d = geo.d;
        (self.fit_zoom(view, script, geo) * d.n("zoom_min_fit_factor"))
            .min(d.n("zoom_min_default"))
            .max(d.n("zoom_min_hard"))
    }

    fn fit(&mut self, view: Rect, script: &Script, geo: &Geo) {
        self.zoom = self.fit_zoom(view, script, geo);
        if let Some(b) = edit::bounds(script, geo) {
            self.pan = b.center().to_vec2() - view.size() / (2.0 * self.zoom);
        }
    }

    /// The drawn path of a wire, scene coordinates, as last routed.
    fn wire_path(&self, w: &macronaut_core::script::Wire) -> Option<&[Pos2]> {
        self.routes.path(&w.from, w.port)
    }

    fn port_color(&self, d: &Design, t: &Theme, port: Port) -> Color32 {
        match port {
            Port::True => d.fixed("port_true"),
            Port::False => d.fixed("port_false"),
            Port::Body => d.fixed("port_body"),
            Port::Error => d.fixed("port_error"),
            Port::Out => t.c("port_out"),
            Port::Done => t.c("port_done"),
        }
    }

    fn wire_color(&self, d: &Design, t: &Theme, port: Port) -> Color32 {
        match port {
            Port::Out | Port::Done => t.c("edge"),
            p => self.port_color(d, t, p),
        }
    }

    fn header_color(&self, d: &Design, t: &Theme, n: &Node) -> Color32 {
        if let Some(c) = &n.color {
            return crate::theme::hex(c);
        }
        match n.kind {
            Kind::Reroute => t.c("reroute"),
            Kind::Frame(_) => d.fixed("frame_default"),
            _ => d.family(geo::family_key(n.kind.family())),
        }
    }

    /// A comment box's title band: the title, grown to hold its note.
    fn frame_head(&self, n: &Node, d: &Design) -> f32 {
        self.frame_heads
            .get(&n.id)
            .copied()
            .unwrap_or(d.n("frame_title_h"))
    }

    fn hit(&self, script: &Script, geo: &Geo, p: Pos2) -> Hit {
        let d = geo.d;
        let reach = (d.n("port_r") + 5.0).max(9.0 / self.zoom);
        for n in script.nodes.iter().rev() {
            for port in n.kind.ports() {
                if (geo.out_port(n, *port) - p).length() <= reach {
                    return Hit::OutPort(n.id.clone(), *port);
                }
            }
        }
        for n in script.nodes.iter().rev() {
            if shape_of(&n.kind) != NodeShape::Frame && geo.rect(n).contains(p) {
                return Hit::Node(n.id.clone());
            }
        }
        // Frames answer only on their title band and resize grip; the body
        // is see-through, so what stands on it stays clickable. Smaller
        // boxes sit in front of bigger ones.
        let mut frames: Vec<&Node> = script
            .nodes
            .iter()
            .filter(|n| shape_of(&n.kind) == NodeShape::Frame)
            .collect();
        frames.sort_by(|a, b| geo.rect(a).area().total_cmp(&geo.rect(b).area()));
        for n in frames {
            let r = geo.rect(n);
            let grip = d.n("frame_grip");
            if Rect::from_min_max(r.max - Vec2::splat(grip), r.max).contains(p) {
                return Hit::FrameGrip(n.id.clone());
            }
            let head = self.frame_head(n, d).min(r.height());
            if Rect::from_min_size(r.min, egui::vec2(r.width(), head)).contains(p) {
                return Hit::Frame(n.id.clone());
            }
        }
        let half = d.n("edge_hit_width") / 2.0 / self.zoom.min(1.0);
        for w in script.wires.iter().rev() {
            if let Some(path) = self.wire_path(w)
                && router::dist_to_polyline(p, path) <= half
            {
                return Hit::Wire(w.from.clone(), w.port);
            }
        }
        Hit::Nothing
    }

    /// Draws the canvas into the rest of `ui` and handles its input.
    pub fn ui(&mut self, ui: &mut egui::Ui, script: &mut Script, d: &Design, t: &Theme) {
        let geo = Geo { d };
        let (well, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let radius = d.n("well_radius");
        ui.painter().rect_filled(well, radius, t.c("canvas_bg"));
        let view = well.shrink(1.0);
        self.view = view;
        if self.fit_pending && view.width() > 50.0 {
            self.fit(view, script, &geo);
            self.fit_pending = false;
        }

        self.interact(ui, &resp, view, script, &geo);

        let prm = router::Params::from_design(d);
        let moving: Option<BTreeSet<String>> = match &self.gesture {
            Gesture::Nodes {
                origins,
                moving: true,
                ..
            } => Some(origins.iter().map(|(id, _)| id.clone()).collect()),
            _ => None,
        };
        self.routes.update(script, &geo, &prm, moving.as_ref());
        self.grow_scene(script, &geo);
        self.follow_run(view, script, &geo);
        self.paint(ui, &resp, well, view, script, &geo, t);
        self.context_menu(&resp, view, script, &geo);
    }
}

#[cfg(test)]
#[path = "canvas/tests.rs"]
mod tests;
