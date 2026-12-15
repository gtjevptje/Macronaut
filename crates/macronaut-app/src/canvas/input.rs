// SPDX-License-Identifier: GPL-3.0-or-later
//! The canvas's gestures and keys: pan,
//! zoom, move, wire, marquee, resize, the scroll bars, double-click, and
//! Delete, C, Ctrl+C / X / V / D / A, and Ctrl+Shift+letter to add a step
//! (issue #7). A wire dropped on empty canvas opens the add-step menu.

use super::edit::{self, Clip};
use super::geo::{Geo, snap};
use super::{Canvas, Gesture, Hit, MenuTarget, Request};
use crate::ui::palette;
use egui::{Pos2, Rect, Vec2};
use macronaut_core::script::{Kind, Port, Script};
use std::collections::BTreeSet;

/// The canvas keys pressed this frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys {
    /// Delete or Backspace.
    pub delete: bool,
    /// Ctrl+A.
    pub select_all: bool,
    /// Ctrl+D.
    pub duplicate: bool,
    /// Ctrl+X.
    pub cut: bool,
    /// Ctrl+C.
    pub copy: bool,
    /// Ctrl+V, with the clipboard's text.
    pub paste: Option<String>,
    /// A bare C.
    pub comment: bool,
    /// Ctrl+Shift+letter: the palette button whose step to add.
    pub add_step: Option<usize>,
}

impl Keys {
    /// The canvas keys among this frame's input.
    pub fn read(i: &egui::InputState) -> Keys {
        // The modifiers are read off each key event rather than from the
        // frame's state, so a key and its Ctrl arriving together count.
        let pressed = |key: egui::Key, command: bool| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. }
                    if *k == key
                        && modifiers.command == command
                        && !modifiers.shift
                        && (command || modifiers.is_none()))
            })
        };
        Keys {
            delete: i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
            select_all: pressed(egui::Key::A, true),
            duplicate: pressed(egui::Key::D, true),
            cut: i.events.iter().any(|e| matches!(e, egui::Event::Cut)),
            copy: i.events.iter().any(|e| matches!(e, egui::Event::Copy)),
            paste: i.events.iter().find_map(|e| match e {
                egui::Event::Paste(t) => Some(t.clone()),
                _ => None,
            }),
            comment: pressed(egui::Key::C, false),
            add_step: i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.command && modifiers.shift && !modifiers.alt => {
                    let mut name = key.name().chars();
                    match (name.next(), name.next()) {
                        (Some(c), None) => palette::index_for_letter(c),
                        _ => None,
                    }
                }
                _ => None,
            }),
        }
    }
}

fn manhattan(a: Pos2, b: Pos2) -> f32 {
    (a.x - b.x).abs() + (a.y - b.y).abs()
}

impl Canvas {
    /// Applies this frame's pointer and keys to the view and the script.
    pub(super) fn interact(
        &mut self,
        ui: &mut egui::Ui,
        resp: &egui::Response,
        view: Rect,
        script: &mut Script,
        geo: &Geo,
    ) {
        let (pointer, ctrl, wheel, keys) = ui.input(|i| {
            let mut notches = 0i32;
            let mut points = 0.0f32;
            let mut pinched = false;
            for e in &i.events {
                match e {
                    egui::Event::MouseWheel { unit, delta, .. } => match unit {
                        egui::MouseWheelUnit::Point => points += delta.y,
                        _ => notches += delta.y.signum() as i32,
                    },
                    egui::Event::Zoom(f) if (*f - 1.0).abs() > 1e-3 => pinched = true,
                    _ => {}
                }
            }
            (
                i.pointer.clone(),
                i.modifiers.command,
                (notches, points, pinched),
                Keys::read(i),
            )
        });
        let (notches, points, pinched) = wheel;
        let wheel = (notches, points);
        let pos = pointer.interact_pos();
        let scene = pos.map(|p| self.to_scene(view, p));
        // The pointer, on screen and in the scene, while it is over the
        // canvas and nothing covers it.
        let over = pos
            .zip(scene)
            .filter(|(p, _)| view.contains(*p) && resp.contains_pointer() && !self.modal);
        let inside = over.is_some();

        if pinched && inside {
            self.user_zoomed = true;
        }
        self.wheel(over, wheel, view, script, geo);
        if let Some((p, at)) = over.filter(|_| pointer.primary_pressed()) {
            resp.request_focus();
            self.press(p, at, ctrl, view, script, geo);
        }
        if let Some((p, at)) = over.filter(|_| pointer.secondary_pressed()) {
            self.right_press(p, at, script, geo);
        }
        self.drag(ui, pos, pointer.delta(), script, geo);
        if pointer.primary_released() {
            self.release(pos, scene, view, script, geo);
        }
        if pointer.secondary_released()
            && let Gesture::RightWire {
                from, active: true, ..
            } = std::mem::replace(&mut self.gesture, Gesture::Idle)
        {
            let port = script
                .node(&from)
                .and_then(|n| n.kind.ports().first().copied());
            if let (Some(port), Some((p, s))) = (port, pos.zip(scene)) {
                match self.hit(script, geo, s) {
                    Hit::Node(to) | Hit::OutPort(to, _) => {
                        edit::toggle_wire(script, &from, port, &to);
                    }
                    Hit::Nothing if view.contains(p) => self.open_add_menu(from, port, p, s),
                    _ => {}
                }
            }
        }
        if resp.double_clicked()
            && let Some((_, s)) = over
        {
            self.double_click(s, script, geo);
        }
        // Only a text field being typed in blocks the keys. Any focused
        // widget counted before, and the canvas itself takes focus on every
        // press, so after one click Ctrl+C / V / Delete did nothing.
        // While a menu is open its letters are its own (a bare C picks
        // Click there, not a comment box here).
        let typing = ui.ctx().text_edit_focused();
        if (resp.has_focus() || inside) && !typing && !self.modal && !self.menu_shown {
            self.keys(ui, &keys, over.map(|(_, at)| at), script, geo);
        }
    }

    /// One wheel notch is one zoom step, anchored under the cursor; the
    /// wheel never scrolls. Trackpad pixels add up to notches.
    fn wheel(
        &mut self,
        over: Option<(Pos2, Pos2)>,
        (mut notches, points): (i32, f32),
        view: Rect,
        script: &Script,
        geo: &Geo,
    ) {
        let d = geo.d;
        let Some((p, anchor)) = over else {
            self.wheel_points = 0.0;
            return;
        };
        self.wheel_points += points;
        while self.wheel_points.abs() >= 40.0 {
            notches += self.wheel_points.signum() as i32;
            self.wheel_points -= 40.0 * self.wheel_points.signum();
        }
        if notches == 0 {
            return;
        }
        self.user_zoomed = true;
        let step = d.n("zoom_step");
        let (lo, hi) = (self.zoom_min(view, script, geo), d.n("zoom_max"));
        for _ in 0..notches.abs() {
            self.zoom = if notches > 0 {
                self.zoom * step
            } else {
                self.zoom / step
            };
        }
        self.zoom = self.zoom.clamp(lo, hi);
        self.pan = anchor.to_vec2() - (p - view.min) / self.zoom;
    }

    fn press(&mut self, p: Pos2, at: Pos2, ctrl: bool, view: Rect, script: &Script, geo: &Geo) {
        let d = geo.d;
        let (h, v) = self.bars(view, d);
        for (bar, horizontal) in [(h, true), (v, false)] {
            let Some(bar) = bar else { continue };
            if bar.handle.contains(p) {
                self.gesture = Gesture::Scroll {
                    horizontal,
                    press: p,
                    pan: self.pan,
                };
                return;
            }
            if bar.track.expand(2.0).contains(p) {
                // A click beside the handle pages one view that way.
                let visible = view.size() / self.zoom;
                if horizontal {
                    let dir = if p.x < bar.handle.min.x { -1.0 } else { 1.0 };
                    self.pan.x += dir * visible.x;
                } else {
                    let dir = if p.y < bar.handle.min.y { -1.0 } else { 1.0 };
                    self.pan.y += dir * visible.y;
                }
                return;
            }
        }
        self.last_click = Some(at);
        if ctrl {
            self.gesture = Gesture::Marquee { press: p };
            return;
        }
        self.gesture = match self.hit(script, geo, at) {
            Hit::OutPort(id, port) => Gesture::Wire { from: id, port },
            Hit::FrameGrip(id) => {
                let size = match script.node(&id).map(|n| &n.kind) {
                    Some(Kind::Frame(f)) => (f.w, f.h),
                    _ => (0.0, 0.0),
                };
                Gesture::Resize { id, press: p, size }
            }
            Hit::Node(id) | Hit::Frame(id) => {
                if !self.selected.contains(&id) {
                    self.selected.clear();
                    self.selected.insert(id);
                }
                self.selected_wires.clear();
                let ids = edit::movers(script, &self.selected, geo);
                Gesture::Nodes {
                    press: p,
                    origins: script
                        .nodes
                        .iter()
                        .filter(|n| ids.contains(&n.id))
                        .map(|n| (n.id.clone(), n.pos))
                        .collect(),
                    moving: false,
                }
            }
            Hit::Wire(from, port) => {
                self.selected.clear();
                self.selected_wires = vec![(from, port)];
                Gesture::Idle
            }
            Hit::Nothing => Gesture::Pan {
                press: p,
                moved: false,
            },
        };
    }

    fn right_press(&mut self, p: Pos2, at: Pos2, script: &Script, geo: &Geo) {
        self.suppress_menu = false;
        self.menu_at = p;
        let hit = self.hit(script, geo, at);
        self.menu = Some(match &hit {
            Hit::Node(id) | Hit::OutPort(id, _) => MenuTarget::Node(id.clone()),
            Hit::Frame(id) | Hit::FrameGrip(id) => MenuTarget::Frame(id.clone()),
            Hit::Wire(from, port) => MenuTarget::Wire(from.clone(), *port, at),
            Hit::Nothing => MenuTarget::Canvas(at),
        });
        if let Hit::Node(id) | Hit::OutPort(id, _) = hit
            && script.node(&id).is_some_and(|n| !n.kind.ports().is_empty())
        {
            self.gesture = Gesture::RightWire {
                from: id,
                press: p,
                active: false,
            };
        }
    }

    fn drag(
        &mut self,
        ui: &egui::Ui,
        pos: Option<Pos2>,
        delta: Vec2,
        script: &mut Script,
        geo: &Geo,
    ) {
        let d = geo.d;
        let grid = d.n("grid") as f64;
        let Some(p) = pos else { return };
        let zoom = self.zoom;
        let view = self.view;
        let bars = self.bars(view, d);
        match &mut self.gesture {
            Gesture::Pan { press, moved } => {
                if !*moved && manhattan(*press, p) >= d.n("pan_click_threshold") {
                    *moved = true;
                }
                if *moved {
                    self.pan -= delta / zoom;
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            }
            Gesture::Nodes {
                press,
                origins,
                moving,
            } => {
                if !*moving && manhattan(*press, p) >= d.n("drag_threshold") {
                    *moving = true;
                }
                if *moving {
                    let off = (p - *press) / zoom;
                    for (id, origin) in origins.iter() {
                        if let Some(n) = script.node_mut(id) {
                            n.pos = [
                                snap(origin[0] + off.x as f64, grid),
                                snap(origin[1] + off.y as f64, grid),
                            ];
                        }
                    }
                }
            }
            Gesture::Resize { id, press, size } => {
                if let Some(n) = script.node_mut(id)
                    && let Kind::Frame(f) = &mut n.kind
                {
                    let off = (p - *press) / zoom;
                    f.w = snap(size.0 + off.x as f64, grid).max(d.n("frame_min_w") as f64);
                    f.h = snap(size.1 + off.y as f64, grid).max(d.n("frame_min_h") as f64);
                }
            }
            Gesture::RightWire { press, active, .. } => {
                if !*active && manhattan(*press, p) >= d.n("rconnect_threshold") {
                    *active = true;
                    self.suppress_menu = true;
                }
            }
            Gesture::Scroll {
                horizontal,
                press,
                pan,
            } => {
                let bar = if *horizontal { bars.0 } else { bars.1 };
                if let Some(bar) = bar {
                    if *horizontal {
                        self.pan.x = pan.x + (p.x - press.x) * bar.scale;
                    } else {
                        self.pan.y = pan.y + (p.y - press.y) * bar.scale;
                    }
                }
            }
            _ => {}
        }
    }

    fn release(
        &mut self,
        pos: Option<Pos2>,
        scene: Option<Pos2>,
        view: Rect,
        script: &mut Script,
        geo: &Geo,
    ) {
        let d = geo.d;
        match std::mem::replace(&mut self.gesture, Gesture::Idle) {
            Gesture::Pan { moved: false, .. } => {
                self.selected.clear();
                self.selected_wires.clear();
            }
            Gesture::Nodes { moving: true, .. } => {
                if pos.is_some_and(|p| self.trash_rect(view, d).contains(p)) {
                    self.delete_selection(script);
                }
            }
            Gesture::Wire { from, port } => {
                let Some((p, s)) = pos.zip(scene) else { return };
                match self.hit(script, geo, s) {
                    Hit::Node(to) | Hit::OutPort(to, _) => {
                        edit::toggle_wire(script, &from, port, &to);
                    }
                    Hit::Nothing if view.contains(p) => self.open_add_menu(from, port, p, s),
                    _ => {}
                }
            }
            Gesture::Marquee { press } => {
                let Some(p) = pos else { return };
                let band = Rect::from_two_pos(press, p);
                let small = d.n("marquee_click_max");
                if band.width() < small && band.height() < small {
                    // A Ctrl+click: one node in or out of the selection.
                    match self.hit(script, geo, self.to_scene(view, p)) {
                        Hit::Node(id) => {
                            if !self.selected.remove(&id) {
                                self.selected.insert(id);
                            }
                        }
                        _ => {
                            self.selected.clear();
                            self.selected_wires.clear();
                        }
                    }
                } else {
                    let area = Rect::from_two_pos(
                        self.to_scene(view, band.min),
                        self.to_scene(view, band.max),
                    );
                    let (nodes, wires) = edit::marquee_pick(script, area, geo, |w| {
                        self.wire_path(w).map(|path| {
                            path.iter()
                                .fold(Rect::NOTHING, |r, q| r.union(Rect::from_min_max(*q, *q)))
                        })
                    });
                    self.selected = nodes;
                    self.selected_wires = wires;
                }
            }
            _ => {}
        }
    }

    /// A wire dropped on empty canvas at screen point `screen` (scene
    /// point `at`): the add-step menu opens there; what is picked goes at
    /// the point, wired from `from`'s `port`. Escape or a click outside
    /// closes it with nothing added.
    fn open_add_menu(&mut self, from: String, port: Port, screen: Pos2, at: Pos2) {
        self.menu = Some(MenuTarget::Wired(from, port, at));
        self.menu_at = screen;
        self.open_menu_now = true;
        self.suppress_menu = false;
    }

    /// Ctrl+Shift+letter: palette button `index`'s step goes after the one
    /// selected step, wired from it (and on to what it led to), else at
    /// the pointer, else in the middle of the view. It is selected, so the
    /// next letter follows it; no editor opens.
    pub(super) fn add_by_key(
        &mut self,
        script: &mut Script,
        index: usize,
        pointer: Option<Pos2>,
        geo: &Geo,
    ) -> String {
        let kind = palette::kind_for(index);
        let id = match self.selected_step(script) {
            Some(after) => edit::add_after(script, kind, Some(&after), None, geo),
            None => {
                let at = pointer.unwrap_or_else(|| self.view_centre());
                edit::add_after(script, kind, None, Some(at), geo)
            }
        };
        self.last_added = Some(id.clone());
        self.select_only(&id);
        id
    }

    /// Double-click: a node opens its editor, a bend comes out, a comment
    /// box asks for its text, a wire gets a bend where it was clicked.
    fn double_click(&mut self, at: Pos2, script: &mut Script, geo: &Geo) {
        match self.hit(script, geo, at) {
            Hit::Wire(from, port) => {
                if let Some(id) = edit::insert_reroute(script, &from, port, at, geo) {
                    self.selected = BTreeSet::from([id]);
                    self.selected_wires.clear();
                }
            }
            Hit::Node(id) if matches!(script.node(&id).map(|n| &n.kind), Some(Kind::Reroute)) => {
                edit::dissolve_reroute(script, &id);
                self.selected.remove(&id);
            }
            Hit::Node(id) | Hit::Frame(id) => {
                self.requests.push(Request::Edit { id, fresh: false })
            }
            _ => {}
        }
    }

    fn keys(
        &mut self,
        ui: &egui::Ui,
        keys: &Keys,
        pointer: Option<Pos2>,
        script: &mut Script,
        geo: &Geo,
    ) {
        if keys.delete {
            self.delete_selection(script);
        }
        if keys.select_all {
            self.selected = script.nodes.iter().map(|n| n.id.clone()).collect();
        }
        if keys.copy || keys.cut {
            self.copy_selection(ui.ctx(), script);
        }
        if keys.cut {
            self.delete_selection(script);
        }
        if keys.duplicate {
            self.duplicate(script, geo);
        }
        if let Some(text) = &keys.paste {
            match Clip::from_text(text) {
                Some(clip) => {
                    // Where the pointer is, else where the canvas was last
                    // clicked, else a step down and right of the original.
                    let at = pointer.or(self.last_click);
                    self.paste_clip_at(script, &clip, geo, at)
                }
                None if text.is_empty() => self.paste(script, geo),
                None => {}
            }
        }
        if keys.comment && self.has_steps_selected(script) {
            self.comment_around_selection(script, geo);
        }
        if let Some(index) = keys.add_step {
            // A global hotkey on the same keys keeps them.
            let taken = palette::ITEMS[index].letter.is_some_and(|l| {
                let combo = format!("ctrl+shift+{}", l.to_ascii_lowercase());
                self.reserved_hotkeys.contains(&combo)
            });
            if !taken {
                self.add_by_key(script, index, pointer, geo);
            }
        }
    }
}
