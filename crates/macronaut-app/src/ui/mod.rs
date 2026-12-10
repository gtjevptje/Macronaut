// SPDX-License-Identifier: GPL-3.0-or-later
//! The main window around the canvas. `draw` lays the regions out with
//! `layout::areas` and hands each to its module; the order of the calls is
//! the stacking order (later is on top).

pub mod actions;
pub mod bottombar;
pub mod clear_hint;
pub mod clicker;
pub mod coach;
pub mod editors;
pub mod help;
pub mod icons;
pub mod intro;
pub mod kit;
pub mod layout;
pub mod library;
pub mod overlay;
pub mod palette;
pub mod question;
pub mod runlog;
pub mod settings;
pub mod titlebar;
pub mod toast;
pub mod unsaved;
pub mod zoom_hint;

use crate::app::App;
use crate::theme;
use egui::{Key, Rect, ResizeDirection, Stroke, StrokeKind, Ui, UiBuilder, ViewportCommand};
use kit::Skin;
use overlay::Overlay;

/// Draws one frame of the whole window.
pub fn draw(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let design = app.design.clone();
    if app.applied != app.theme {
        theme::apply_visuals(&ctx, &design, design.theme(&app.theme));
        app.applied = app.theme.clone();
    }
    let theme = design.theme(&app.theme).clone();
    let sk = Skin::new(&design, &theme);
    let full = ctx.content_rect();
    let maximised = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

    // The window itself: rounded where the platform lets a frameless
    // window be transparent, square when maximised.
    let radius = if maximised {
        0.0
    } else {
        sk.n("window_radius")
    };
    ui.painter().rect(
        full,
        radius,
        sk.c("bg"),
        if maximised {
            Stroke::NONE
        } else {
            Stroke::new(1.0, sk.c("border"))
        },
        StrokeKind::Inside,
    );

    let a = layout::areas(full, &design);
    titlebar::show(app, ui, sk, a.title, maximised);
    actions::show(app, ui, sk, a.action);
    let chip = clicker::chip_rect(sk, a.left);
    let palette_room = Rect::from_min_max(
        a.left.min,
        egui::pos2(a.left.max.x, chip.min.y - sk.n("gap_m")),
    );
    palette::show(app, ui, sk, palette_room);

    let mut well = ui.new_child(UiBuilder::new().max_rect(a.canvas));
    app.canvas.modal = app.ui.overlay != Overlay::None;
    app.canvas.ui(&mut well, &mut app.script, &design, &theme);
    crate::canvas::requests::serve(app);
    zoom_hint::after_canvas(app);

    runlog::show(app, ui, sk, a.runlog_tab, a.canvas);
    bottombar::show(app, ui, sk, a.bottom);
    clicker::show(app, ui, sk, a.left);
    palette::drag_and_drop(app, ui, sk);
    overlay::show(app, &ctx, sk, a.below_title);
    crate::startup::frame(app, &ctx, sk, a.below_title);
    crate::outside::show(app, &ctx, sk, a.below_title);
    app.ui.toasts.show(&ctx, sk, a.canvas);
    zoom_hint::show(app, &ctx, sk, a.canvas);
    clear_hint::show(app, &ctx, sk, a.canvas);

    hotkeys(app, &ctx);
    if app.run.tick(std::time::Instant::now()) {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    crate::runner::pump(app, &ctx);
    crate::history::on_frame(app, &ctx);
    app.dirty = app.script != app.saved;
    clear_hint::after_frame(app);
    crate::store::on_frame(app, &ctx);
    if !maximised {
        resize_edges(&ctx, sk, full);
    }
    intro::show(app, &ctx, sk, full);
}

/// The keys the window answers itself: the Start / Stop hotkey while the
/// window has focus (the global hook covers it when it does not) and F1 for
/// help. Typing in a field never triggers them.
fn hotkeys(app: &mut App, ctx: &egui::Context) {
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    let key = hotkey_key(&app.hotkey);
    let (start_stop, help) = ctx.input(|i| {
        (
            key.is_some_and(|k| i.key_pressed(k) && i.modifiers.is_none()),
            i.key_pressed(Key::F1),
        )
    });
    if start_stop {
        app.run.toggle(app.ui.drawer_open);
    }
    if help && app.ui.overlay == Overlay::None {
        app.open(Overlay::Help);
    }
}

/// The egui key of a plain function-key hotkey ("f8"); `None` for anything
/// with modifiers, which only the global hook handles.
pub fn hotkey_key(hotkey: &str) -> Option<Key> {
    let k = hotkey.trim().to_ascii_lowercase();
    if k.contains('+') {
        return None;
    }
    Key::from_name(&k.to_ascii_uppercase())
}

/// Resizing from the window's edges and corners, since a frameless window
/// has no OS border to grab.
fn resize_edges(ctx: &egui::Context, sk: Skin, full: Rect) {
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let g = sk.n("resize_grip");
    let (l, r) = (p.x - full.min.x < g, full.max.x - p.x < g);
    let (t, b) = (p.y - full.min.y < g, full.max.y - p.y < g);
    let dir = match (l, r, t, b) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return,
    };
    let icon = match dir {
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => egui::CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => egui::CursorIcon::ResizeNeSw,
        ResizeDirection::West | ResizeDirection::East => egui::CursorIcon::ResizeHorizontal,
        _ => egui::CursorIcon::ResizeVertical,
    };
    ctx.set_cursor_icon(icon);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::RunState;
    use egui::{Event, PointerButton, Pos2, RawInput, pos2, vec2};

    /// Drives the whole window in a headless egui context: no OS window,
    /// no real input, only events handed to egui.
    struct Harness {
        ctx: egui::Context,
        app: App,
        time: f64,
    }

    impl Harness {
        fn new() -> Harness {
            let design = crate::theme::Design::load().unwrap();
            let mut h = Harness {
                ctx: egui::Context::default(),
                app: App::new(design, crate::demo::script(), "test"),
                time: 0.0,
            };
            h.settle();
            h
        }

        fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
            self.time += 0.05;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 780.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let mut out = self.ctx.run_ui(input, |ui| draw(app, ui));
            out.textures_delta.clear();
            out
        }

        fn settle(&mut self) -> egui::FullOutput {
            let mut out = self.frame(vec![]);
            for _ in 0..30 {
                out = self.frame(vec![]);
            }
            out
        }

        fn click(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at)]);
            let press = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![press(true)]);
            self.frame(vec![press(false)]);
            self.settle();
        }

        fn key(&mut self, key: Key) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]);
            self.settle();
        }

        /// A key with modifiers, as one event of one frame.
        fn chord(&mut self, key: Key, modifiers: egui::Modifiers) {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            self.settle();
        }

        fn ctrl(&mut self, key: Key) {
            self.chord(key, egui::Modifiers::COMMAND);
        }

        /// Where a node's centre is on screen.
        fn node_centre(&self, i: usize) -> Pos2 {
            let n = &self.app.script.nodes[i];
            let d = &self.app.design;
            let scene =
                pos2(n.pos[0] as f32, n.pos[1] as f32) + vec2(d.n("node_w"), d.n("node_h")) / 2.0;
            let view = self.app.canvas.view_rect();
            view.min + (scene - self.app.canvas.pan.to_pos2()) * self.app.canvas.zoom
        }

        /// Selects a node and deletes it with Delete, the pointer over it.
        fn delete_node(&mut self, i: usize) {
            let at = self.node_centre(i);
            let before = self.app.script.nodes.len();
            let id = self.app.script.nodes[i].id.clone();
            self.app.canvas.selected = [id].into_iter().collect();
            self.frame(vec![Event::PointerMoved(at)]);
            self.key(Key::Delete);
            assert_eq!(
                self.app.script.nodes.len(),
                before - 1,
                "Delete took the node"
            );
        }

        fn areas(&self) -> layout::Areas {
            layout::areas(
                Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 780.0)),
                &self.app.design,
            )
        }
    }

    #[test]
    fn a_window_at_rest_asks_for_no_repaint() {
        let mut h = Harness::new();
        let out = h.settle();
        let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert_eq!(
            delay,
            std::time::Duration::MAX,
            "the idle window keeps repainting"
        );
    }

    #[test]
    fn the_chip_opens_the_drawer_and_escape_closes_it() {
        let mut h = Harness::new();
        let left = h.areas().left;
        let design = h.app.design.clone();
        let theme = design.theme("cosmic").clone();
        let chip = clicker::chip_rect(Skin::new(&design, &theme), left);
        h.click(chip.center());
        assert!(h.app.ui.drawer_open);
        h.key(Key::Escape);
        assert!(!h.app.ui.drawer_open);
    }

    #[test]
    fn a_palette_click_adds_a_step_at_the_view_centre() {
        let mut h = Harness::new();
        let before = h.app.script.nodes.len();
        let left = h.areas().left;
        // The first button (Click) sits under the "ADD NODE" header.
        h.click(pos2(left.center().x, left.min.y + 50.0));
        assert_eq!(h.app.script.nodes.len(), before + 1);
        let added = h.app.script.nodes.last().unwrap();
        assert!(matches!(
            added.kind.family(),
            macronaut_core::script::Family::Click
        ));
        let view = h.app.canvas.view_rect();
        let centre = (h.app.canvas.pan + view.size() / (2.0 * h.app.canvas.zoom)).to_pos2();
        let grid = h.app.design.n("grid");
        let pos = pos2(added.pos[0] as f32, added.pos[1] as f32);
        let node_centre = pos + vec2(h.app.design.n("node_w"), h.app.design.n("node_h")) / 2.0;
        assert!(
            (node_centre - centre).length() < grid * 1.5,
            "added at {node_centre:?}, view centre {centre:?}"
        );
        assert!(h.app.dirty, "an added step leaves unsaved changes");
    }

    #[test]
    fn the_hotkey_starts_what_the_drawer_says() {
        let mut h = Harness::new();
        h.key(Key::F8);
        assert!(h.app.run.busy());
        assert_eq!(h.app.run.target, crate::app::RunTarget::Script);
        h.key(Key::F8);
        assert_eq!(h.app.run.state, RunState::Idle);
        h.app.ui.drawer_open = true;
        h.key(Key::F8);
        assert!(h.app.run.clicker_busy());
    }

    #[test]
    fn clear_asks_first_and_then_empties_the_canvas() {
        let mut h = Harness::new();
        let bottom = h.areas().bottom;
        // Clear is the right-most button of the bottom bar.
        h.click(pos2(bottom.max.x - 30.0, bottom.center().y));
        assert!(matches!(h.app.ui.overlay, Overlay::Confirm(_)));
        assert!(h.app.script.nodes.len() > 1, "nothing goes before the yes");
        h.key(Key::Escape);
        assert_eq!(h.app.ui.overlay, Overlay::None);
        assert!(h.app.script.nodes.len() > 1);
    }

    #[test]
    fn only_a_bare_key_is_handled_in_the_window() {
        assert_eq!(hotkey_key("f8"), Some(Key::F8));
        assert_eq!(hotkey_key("F12"), Some(Key::F12));
        assert_eq!(hotkey_key("ctrl+f8"), None);
    }

    #[test]
    fn ctrl_z_undoes_a_delete_and_ctrl_y_or_ctrl_shift_z_redoes_it() {
        let mut h = Harness::new();
        let before = h.app.script.clone();
        h.delete_node(3);
        let after = h.app.script.clone();
        h.ctrl(Key::Z);
        assert_eq!(h.app.script, before, "Ctrl+Z brings the node back");
        assert!(!h.app.dirty, "back where it was saved");
        h.ctrl(Key::Y);
        assert_eq!(h.app.script, after, "Ctrl+Y puts it back");
        h.ctrl(Key::Z);
        assert_eq!(h.app.script, before);
        h.chord(Key::Z, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT);
        assert_eq!(h.app.script, after, "Ctrl+Shift+Z redoes too");
        h.ctrl(Key::Y);
        assert_eq!(h.app.script, after, "nothing more to redo");
    }

    #[test]
    fn a_new_edit_after_an_undo_drops_the_redo() {
        let mut h = Harness::new();
        let before = h.app.script.clone();
        h.delete_node(3);
        h.ctrl(Key::Z);
        h.app.script.nodes.truncate(2);
        h.settle();
        let edited = h.app.script.clone();
        h.ctrl(Key::Y);
        assert_eq!(h.app.script, edited, "the old redo is gone");
        h.ctrl(Key::Z);
        assert_eq!(h.app.script, before);
    }

    #[test]
    fn a_drag_over_many_frames_is_one_undo_step() {
        let mut h = Harness::new();
        let before = h.app.script.clone();
        let from = h.node_centre(3);
        assert!(h.app.canvas.view_rect().contains(from), "{from:?}");
        h.frame(vec![Event::PointerMoved(from)]);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        h.frame(vec![press(from, true)]);
        let mut at = from;
        for _ in 0..12 {
            at += vec2(15.0, 10.0);
            h.frame(vec![Event::PointerMoved(at)]);
        }
        h.frame(vec![press(at, false)]);
        h.settle();
        assert_ne!(
            h.app.script.nodes[3].pos, before.nodes[3].pos,
            "the drag moved the node"
        );
        h.ctrl(Key::Z);
        assert_eq!(h.app.script, before, "one Ctrl+Z undoes the whole drag");
    }

    #[test]
    fn ctrl_z_leaves_the_script_alone_while_a_text_field_has_focus() {
        let mut h = Harness::new();
        h.delete_node(3);
        let after = h.app.script.clone();
        h.app.ui.renaming = Some("typing".into());
        h.settle();
        assert!(h.ctx.text_edit_focused(), "the name field has focus");
        h.ctrl(Key::Z);
        assert_eq!(h.app.script, after, "the field gets its own Ctrl+Z");
        h.key(Key::Escape);
        assert!(!h.ctx.text_edit_focused());
        h.ctrl(Key::Z);
        assert_eq!(
            h.app.script.nodes.len(),
            after.nodes.len() + 1,
            "out of the field it undoes"
        );
    }

    #[test]
    fn a_rename_is_one_undo_step() {
        let mut h = Harness::new();
        h.app.ui.renaming = Some("Renamed".into());
        h.settle();
        h.key(Key::Enter);
        assert_eq!(h.app.name, "Renamed");
        h.ctrl(Key::Z);
        assert_eq!(h.app.name, "test");
        h.ctrl(Key::Y);
        assert_eq!(h.app.name, "Renamed");
    }

    #[test]
    fn opening_another_script_starts_a_fresh_history() {
        let mut h = Harness::new();
        h.delete_node(3);
        let other = macronaut_core::script::Script::blank();
        h.app.script = other.clone();
        h.app.saved = other.clone();
        h.settle();
        h.ctrl(Key::Z);
        assert_eq!(
            h.app.script, other,
            "undo never brings back the last script"
        );
    }

    #[test]
    fn ctrl_s_saves_the_open_script_like_the_save_button() {
        let tmp = crate::store::tests::TempDir::new("ctrl-s");
        let data = tmp.data();
        std::fs::create_dir_all(data.scripts_dir()).unwrap();
        let mut h = Harness::new();
        h.app.data = Some(data.clone());
        h.delete_node(3);
        assert!(h.app.dirty);
        h.ctrl(Key::S);
        assert!(!h.app.dirty, "saved");
        let path = h.app.path.clone().expect("the script has a file now");
        assert!(path.is_file());
        assert_eq!(path, data.scripts_dir().join("test.json"));
        assert_eq!(h.app.ui.toasts.text(), Some("Saved"));
    }
}
