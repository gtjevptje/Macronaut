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

/// What a node placed at a point is wired from.
#[derive(Clone, Debug, PartialEq)]
enum Anchor {
    /// Dropped on this step: it goes in the column after it.
    Onto(String),
    /// Dropped on empty canvas with this step selected: at the point,
    /// wired from it.
    After(String),
    /// At the point, wired from nothing.
    Alone,
}

/// What a right-click was on, for the context menu.
#[derive(Clone, Debug, PartialEq)]
enum MenuTarget {
    Canvas(Pos2),
    Node(String),
    Frame(String),
    Wire(String, Port, Pos2),
    /// A wire dropped on empty canvas: the add-step menu, whose pick goes
    /// at the scene point, wired from the node's port.
    Wired(String, Port, Pos2),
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
    /// Screenshots only: the part of the view a fit should fill, when a
    /// panel (the run log, the auto-clicker drawer) covers the rest.
    pub fit_room: Option<Rect>,
    menu: Option<MenuTarget>,
    /// The menu was open last frame: the canvas keys wait, so a letter
    /// typed into the add-step menu does not also act on the canvas.
    menu_shown: bool,
    /// Open the menu on the next draw without a right-click (a wire
    /// dropped on empty canvas).
    open_menu_now: bool,
    /// The global hotkeys, in settings form ("ctrl+shift+w"): a
    /// Ctrl+Shift+letter among them is left to its hotkey.
    pub reserved_hotkeys: Vec<String>,
    /// Where the menu opens, screen coordinates: where the right button
    /// went down.
    menu_at: Pos2,
    /// A node whose menu opens on the next frame without a click (the
    /// screenshot run).
    menu_of: Option<String>,
    /// A node beside which the add-step menu of a dropped wire opens on
    /// the next frame (the screenshot run).
    add_menu_after: Option<String>,
    /// The last block copied in this window, for the menus' Paste.
    clipboard: Option<edit::Clip>,
    suppress_menu: bool,
    /// The scene point of the last press on the canvas, where Ctrl+V pastes
    /// when the pointer is off the canvas.
    last_click: Option<Pos2>,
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
            fit_room: None,
            menu: None,
            menu_shown: false,
            open_menu_now: false,
            reserved_hotkeys: Vec::new(),
            menu_at: Pos2::ZERO,
            menu_of: None,
            add_menu_after: None,
            clipboard: None,
            suppress_menu: false,
            last_click: None,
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

    /// Opens, on the next frame, the add-step menu as if a wire from `id`'s
    /// output had been dropped on the empty canvas to its right (the
    /// screenshot run).
    pub fn open_add_menu_after(&mut self, id: &str) {
        self.add_menu_after = Some(id.to_string());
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

    /// Adds what a palette button click adds. A step follows the one
    /// selected step, else the node added last (see
    /// [`edit::add_chained`]), and its editor opens at once. A comment box wraps the selection when nodes are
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
            let id = edit::add_frame(
                script,
                edit::free_frame_spot(script, point - size / 2.0, &geo),
                &geo,
            );
            self.select_only(&id);
            self.requests.push(Request::Edit {
                id: id.clone(),
                fresh: true,
            });
            return id;
        }
        let id = match self.selected_step(script) {
            Some(after) => edit::add_after(script, kind, Some(&after), None, &geo),
            None => edit::add_chained(script, kind, point, self.last_added.as_deref(), &geo),
        };
        self.last_added = Some(id.clone());
        self.select_only(&id);
        self.requests.push(Request::Edit {
            id: id.clone(),
            fresh: true,
        });
        id
    }

    /// A palette button dropped at a screen point; `None` when the point is
    /// outside the canvas. See [`Canvas::place`].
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
        Some(self.place(script, kind, at, d))
    }

    /// Adds a node where the user put it (a drop, or Add node in the
    /// canvas menu): dropped on a step, it goes in the column after that
    /// step; elsewhere it lands at the point, after the one selected step
    /// if there is one, else on its own. No editor opens: a double-click
    /// opens it. A comment box goes at the point and asks for its text, as
    /// [`Canvas::add`] does. Returns the new id.
    pub fn place(&mut self, script: &mut Script, kind: Kind, at: Pos2, d: &Design) -> String {
        if matches!(kind, Kind::Frame(_)) {
            return self.add(script, kind, Some(at), d);
        }
        let geo = Geo { d };
        let id = match self.drop_anchor(script, &geo, at) {
            Anchor::Onto(after) => edit::add_after(script, kind, Some(&after), None, &geo),
            Anchor::After(after) => edit::add_after(script, kind, Some(&after), Some(at), &geo),
            Anchor::Alone => edit::add_after(script, kind, None, Some(at), &geo),
        };
        self.last_added = Some(id.clone());
        self.select_only(&id);
        id
    }

    /// The screen rect of the step a palette button dragged to screen
    /// point `screen` would be wired from, for its highlight; `None` when
    /// it would stand alone, is a comment box, or is off the canvas.
    pub fn drop_target(
        &self,
        script: &Script,
        kind: &Kind,
        screen: Pos2,
        d: &Design,
    ) -> Option<Rect> {
        if !kind.has_input() || !self.view.contains(screen) {
            return None;
        }
        let geo = Geo { d };
        let at = self.to_scene(self.view, screen);
        let id = match self.drop_anchor(script, &geo, at) {
            Anchor::Onto(id) | Anchor::After(id) => id,
            Anchor::Alone => return None,
        };
        let n = script.node(&id)?;
        Some(self.rect_to_screen(self.view, geo.rect(n)))
    }

    /// What a node dropped at scene point `at` follows: the step under
    /// the point; else the one selected step. A step under the point that
    /// cannot lead on (End, Go to) leaves the new node on its own.
    fn drop_anchor(&self, script: &Script, geo: &Geo, at: Pos2) -> Anchor {
        if let Hit::Node(id) | Hit::OutPort(id, _) = self.hit(script, geo, at) {
            return match script.node(&id) {
                Some(n) if !n.kind.ports().is_empty() => Anchor::Onto(id),
                _ => Anchor::Alone,
            };
        }
        self.selected_step(script)
            .map_or(Anchor::Alone, Anchor::After)
    }

    /// The selected step when exactly one step is selected and it can
    /// lead on; comment boxes do not count.
    fn selected_step(&self, script: &Script) -> Option<String> {
        let mut steps = self
            .selected
            .iter()
            .filter_map(|id| script.node(id))
            .filter(|n| shape_of(&n.kind) != NodeShape::Frame);
        let one = steps.next()?;
        if steps.next().is_some() || one.kind.ports().is_empty() {
            return None;
        }
        Some(one.id.clone())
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
        let room = self.fit_room.map_or(view, |r| r.intersect(view));
        let room = if room.width() > 50.0 && room.height() > 50.0 {
            room
        } else {
            view
        };
        self.zoom = self.fit_zoom(room, script, geo);
        if let Some(b) = edit::bounds(script, geo) {
            self.pan = b.center().to_vec2() - (room.center() - view.min) / self.zoom;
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
        // A port is grabbed within 9 screen pixels. Inside its own node only
        // the port itself counts, or at a low zoom the grab zone would eat
        // the node's body.
        let grab = d.n("port_r") + 5.0;
        let reach = grab.max(9.0 / self.zoom);
        // Topmost first, so a node standing on another one covers its ports
        // as well as its body.
        for n in script.nodes.iter().rev() {
            let body = shape_of(&n.kind) != NodeShape::Frame && geo.rect(n).contains(p);
            for port in n.kind.ports() {
                let dist = (geo.out_port(n, *port) - p).length();
                if dist <= reach && (!body || dist <= grab) {
                    return Hit::OutPort(n.id.clone(), *port);
                }
            }
            if body {
                return Hit::Node(n.id.clone());
            }
        }
        // Frames answer only on their title band and resize grip; the body
        // is see-through, so what stands on it stays clickable. Smaller
        // boxes sit in front of bigger ones and, of two the same size, the
        // newer one, as `draw_frames` paints them (issue #8: the click took
        // the box hidden underneath).
        let mut frames: Vec<&Node> = script
            .nodes
            .iter()
            .filter(|n| shape_of(&n.kind) == NodeShape::Frame)
            .collect();
        frames.reverse();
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
