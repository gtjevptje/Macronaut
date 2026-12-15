// SPDX-License-Identifier: GPL-3.0-or-later
//! The main window around the canvas. `draw` lays the regions out with
//! `layout::areas` and hands each to its module; the order of the calls is
//! the stacking order (later is on top).

pub mod actions;
pub mod bottombar;
pub mod clicker;
pub mod coach;
pub mod compact;
pub mod editors;
pub mod feedback;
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
    let a = layout::areas(full, &design);

    // Compact mode (`compact`): the plain editor, only the auto-clicker
    // panel, or in between while the drawn window closes in around the
    // panel. The real window keeps its size; around the drawn one it is
    // see-through.
    app.ui.fold_button = None;
    app.ui.drawer_close_button = None;
    let drawer = compact::drawer_rect(sk, a.left);
    let folded_panel = Rect::from_min_size(drawer.min, compact::compact_size(sk));
    let region = compact::region_px(folded_panel, full.min, ctx.pixels_per_point());
    compact::step(app, &ctx, sk, region);
    let v = compact::view(&app.ui.fold, sk, full, drawer);
    app.ui.fold_panel = (!v.plain).then_some(v.panel);

    // The window itself: rounded where the platform lets a frameless
    // window be transparent, square when maximised.
    let radius = if maximised && v.plain {
        0.0
    } else {
        sk.n("window_radius")
    };
    ui.painter().rect(
        v.window,
        radius,
        sk.c("bg"),
        if maximised && v.plain {
            Stroke::NONE
        } else {
            Stroke::new(1.0, sk.c("border"))
        },
        StrokeKind::Inside,
    );

    let c = app.ui.fold.canvas;
    if v.plain {
        editor(app, ui, sk, &a);
    } else if !v.rest && c < 1.0 {
        let mut ed = ui.new_child(UiBuilder::new().max_rect(full));
        ed.set_clip_rect(v.window.shrink(1.0));
        compact::fold_editor(&mut ed, c, v.button, |ui| editor(app, ui, sk, &a));
    }
    if !v.plain {
        clicker::hold_open(&ctx);
        compact::panel(app, &ctx, sk, v.panel, app.ui.fold.window);
        compact::draw_sparks(app, &ctx, sk, a.canvas, v.button);
    } else if app.ui.drawer_open {
        // The glow after an unfold, on the drawer it landed in.
        compact::glow(app, &ctx, sk, drawer, sk.n("radius_card"));
    }
    // The feedback box sits over every overlay: one Escape closes only it.
    let feedback_escape = app.ui.feedback.is_some() && question::take_escape(&ctx);
    overlay::show(app, &ctx, sk, a.below_title);
    crate::startup::frame(app, &ctx, sk, a.below_title);
    feedback::show(app, &ctx, sk, a.below_title, feedback_escape);
    crate::outside::show(app, &ctx, sk, a.below_title);
    if v.plain {
        app.ui.toasts.show(&ctx, sk, a.canvas);
        zoom_hint::show(app, &ctx, sk, a.canvas);
    } else {
        app.ui.toasts.show(&ctx, sk, v.panel.shrink(sk.n("gap_m")));
    }

    hotkeys(app, &ctx);
    if app.run.tick(std::time::Instant::now()) {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    crate::runner::pump(app, &ctx);
    crate::history::on_frame(app, &ctx);
    app.dirty = app.script != app.saved;
    crate::store::on_frame(app, &ctx);
    if !maximised && v.plain {
        resize_edges(&ctx, sk, full);
    }
    intro::show(app, &ctx, sk, full);
}

/// The editor: title bar, action row, palette, canvas, run log, bottom
/// bar and the auto-clicker drawer, laid out as `a`.
fn editor(app: &mut App, ui: &mut Ui, sk: Skin, a: &layout::Areas) {
    let maximised = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    let design = app.design.clone();
    let theme = design.theme(&app.theme).clone();
    titlebar::show(app, ui, sk, a.title, maximised);
    actions::show(app, ui, sk, a.action);
    let chip = clicker::chip_rect(sk, a.left);
    let palette_room = Rect::from_min_max(
        a.left.min,
        egui::pos2(a.left.max.x, chip.min.y - sk.n("gap_m")),
    );
    palette::show(app, ui, sk, palette_room);

    if app.shot.is_some() {
        // A picture frames the script in the canvas the panels leave free.
        let mut room = a.canvas;
        if app.ui.drawer_open {
            room.min.x = room.min.x.max(compact::drawer_rect(sk, a.left).max.x);
        }
        if app.ui.runlog_open {
            room.max.x -= sk.n("runlog_panel_w").min(room.width());
        }
        app.canvas.fit_room = Some(room);
    }
    let mut well = ui.new_child(UiBuilder::new().max_rect(a.canvas));
    app.canvas.modal = app.ui.overlay != Overlay::None || app.ui.feedback.is_some();
    app.canvas.reserved_hotkeys = crate::outside::routing::taken_keys(&app.settings);
    app.canvas.ui(&mut well, &mut app.script, &design, &theme);
    crate::canvas::requests::serve(app);
    zoom_hint::after_canvas(app);

    runlog::show(app, ui, sk, a.runlog_tab, a.canvas);
    bottombar::show(app, ui, sk, a.bottom);
    if !app.ui.fold.active() {
        clicker::show(app, ui, sk, a.left);
    }
    palette::drag_and_drop(app, ui, sk);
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
        // A user who has opened the auto-clicker: its button no longer
        // shimmers (a fresh profile's does, on purpose).
        h.app.settings.panel_intro_done = true;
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
    fn a_palette_drop_is_one_undo_step() {
        let mut h = Harness::new();
        let before = h.app.script.clone();
        let at = h.app.canvas.view_rect().center();
        let kind = palette::kind_for(0);
        let (canvas, script, d) = (&mut h.app.canvas, &mut h.app.script, &h.app.design);
        assert!(canvas.drop_at(script, kind, at, d).is_some());
        h.settle();
        assert_eq!(h.app.ui.overlay, Overlay::None, "no editor on a drop");
        assert_eq!(h.app.script.nodes.len(), before.nodes.len() + 1);
        h.ctrl(Key::Z);
        assert_eq!(h.app.script, before, "one Ctrl+Z takes the drop away");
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

    /// The compact-mode button, as the header drew it last frame.
    fn fold_button(h: &Harness) -> Rect {
        h.app
            .ui
            .fold_button
            .expect("the header drew the fold button")
    }

    /// The window sizes the frames asked for.
    fn sizes(out: &egui::FullOutput) -> Vec<egui::Vec2> {
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .filter_map(|c| match c {
                ViewportCommand::InnerSize(s) | ViewportCommand::MinInnerSize(s) => Some(*s),
                ViewportCommand::OuterPosition(p) => Some(p.to_vec2()),
                _ => None,
            })
            .collect()
    }

    fn skin_compact(h: &Harness) -> egui::Vec2 {
        let design = h.app.design.clone();
        let theme = design.theme(&h.app.theme).clone();
        compact::compact_size(Skin::new(&design, &theme))
    }

    #[test]
    fn the_fold_button_sits_just_left_of_the_close_chevron() {
        let mut h = Harness::new();
        h.app.ui.drawer_open = true;
        h.settle();
        let fold = fold_button(&h);
        let close = h.app.ui.drawer_close_button.expect("the chevron");
        assert!(fold.max.x <= close.min.x, "{fold:?} {close:?}");
        assert!(
            close.min.x - fold.max.x <= 12.0,
            "next to it: {fold:?} {close:?}"
        );
        assert!((fold.center().y - close.center().y).abs() < 0.5, "one row");
        assert_eq!(fold.size(), close.size());
        assert_eq!(clicker::fold_tip(false), "Shrink to the auto-clicker");
        assert_eq!(clicker::fold_tip(true), "Show the editor");
    }

    #[test]
    fn the_button_folds_the_window_and_unfolds_it_again() {
        let mut h = Harness::new();
        h.app.ui.drawer_open = true;
        h.settle();
        let at = fold_button(&h).center();
        let compact = skin_compact(&h);
        let drawer = h.app.ui.fold_panel;
        assert!(drawer.is_none(), "no fold panel in the plain editor");
        h.frame(vec![Event::PointerMoved(at)]);
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        h.frame(vec![press(true)]);
        h.frame(vec![press(false)]);
        assert!(h.app.ui.fold.folded);
        let mut asked = Vec::new();
        let mut shown = Vec::new();
        for _ in 0..12 {
            let out = h.frame(vec![]);
            asked.extend(sizes(&out));
            shown.push(h.app.ui.fold.window);
        }
        assert!(
            asked.is_empty(),
            "the real window is never moved or resized: {asked:?}"
        );
        assert!(shown.windows(2).all(|w| w[1] >= w[0]), "{shown:?}");
        assert!(h.app.ui.fold.at_rest_folded());
        h.settle();
        let panel = h.app.ui.fold_panel.expect("the folded panel");
        assert_eq!(panel.size(), compact, "folded to the panel's size");
        assert!(
            h.app.ui.drawer_close_button.is_none(),
            "no chevron while folded"
        );
        assert!(
            !h.app.ui.clicker_scrolls,
            "the controls fit the compact window"
        );
        assert!(h.app.settings.compact_clicker, "kept in the settings");

        h.click(fold_button(&h).center());
        assert!(!h.app.ui.fold.folded);
        assert!(!h.app.ui.fold.active());
        assert!(
            h.app.ui.drawer_open,
            "the drawer was open, so it stays open"
        );
        assert!(!h.app.settings.compact_clicker);
        assert!(h.app.ui.drawer_close_button.is_some(), "the editor is back");
    }

    #[test]
    fn the_folded_window_fits_the_panel() {
        let mut h = Harness::new();
        let compact = skin_compact(&h);
        h.app.ui.fold = compact::Fold::at_start(true);
        h.app.ui.drawer_open = true;
        let input = |time| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 780.0))),
            time: Some(time),
            ..Default::default()
        };
        for i in 0..10 {
            let app = &mut h.app;
            let mut out = h.ctx.run_ui(input(f64::from(i) * 0.05), |ui| draw(app, ui));
            out.textures_delta.clear();
        }
        assert!(
            !h.app.ui.clicker_scrolls,
            "every control shows without a scroll"
        );
        let fold = h.app.ui.fold_button.expect("the unfold button");
        let panel = h.app.ui.fold_panel.expect("the panel");
        assert_eq!(panel.size(), compact);
        assert!(panel.contains_rect(fold));
    }

    #[test]
    fn a_second_click_mid_fold_turns_it_back() {
        let mut h = Harness::new();
        h.app.ui.drawer_open = false;
        h.settle();
        h.app.ui.drawer_open = true;
        h.settle();
        h.app.ui.fold.drawer_before = false;
        compact::toggle(&mut h.app, &h.ctx);
        h.app.ui.fold.drawer_before = false;
        h.frame(vec![]);
        h.frame(vec![]);
        let mid = h.app.ui.fold.canvas;
        assert!(mid > 0.0 && mid < 1.0, "{mid}");
        compact::toggle(&mut h.app, &h.ctx);
        let mut shown = vec![mid];
        for _ in 0..8 {
            h.frame(vec![]);
            shown.push(h.app.ui.fold.canvas);
        }
        assert!(shown.windows(2).all(|w| w[1] <= w[0]), "{shown:?}");
        assert!(shown.iter().all(|s| *s < 1.0), "never reached the panel");
        assert!(!h.app.ui.fold.active());
        assert!(!h.app.ui.drawer_open, "back as it was: drawer shut");
    }

    #[test]
    fn the_hotkey_starts_the_auto_clicker_while_folded() {
        let mut h = Harness::new();
        h.app.ui.drawer_open = false;
        h.settle();
        compact::toggle(&mut h.app, &h.ctx);
        h.settle();
        assert!(h.app.ui.fold.at_rest_folded());
        assert_eq!(
            hotkey_key(&h.app.hotkey),
            Some(Key::F8),
            "F8 is still bound"
        );
        h.key(Key::F8);
        assert!(h.app.run.clicker_busy(), "F8 starts the auto-clicker");
        h.key(Key::F8);
        assert_eq!(h.app.run.state, RunState::Idle);
        // The global hook asks the same question.
        h.app.run.toggle(h.app.ui.drawer_open);
        assert!(h.app.run.clicker_busy());
    }

    #[test]
    fn a_window_closed_folded_opens_folded() {
        let mut a = App::new(
            crate::theme::Design::load().unwrap(),
            crate::demo::script(),
            "t",
        );
        // Folded, the panel is open (as a fold leaves it), which also ends
        // the first-start intro.
        a.ui.fold = compact::Fold::at_start(true);
        a.ui.drawer_open = true;
        crate::store::settings_from_app(&mut a);
        assert!(a.settings.compact_clicker);
        assert!(a.settings.panel_intro_done);
        a.settings.advanced_x = -1500;
        a.settings.advanced_y = 120;
        let text = a.settings.to_text();
        let mut b = App::new(
            crate::theme::Design::load().unwrap(),
            crate::demo::script(),
            "t",
        );
        b.settings = macronaut_shell::settings::Settings::from_text(&text);
        crate::store::app_from_settings(&mut b);
        assert!(b.ui.fold.at_rest_folded());
        assert!(b.ui.drawer_open, "the hotkey starts the auto-clicker");
    }

    #[test]
    fn folding_in_draws_sparks_and_the_panel_glows_at_the_end() {
        let mut h = Harness::new();
        h.app.ui.drawer_open = true;
        h.settle();
        compact::toggle(&mut h.app, &h.ctx);
        let t0 = h.app.ui.fold.sparks_from.expect("a fold in sends sparks");
        let canvas = h.areas().canvas;
        assert!(
            !h.app
                .ui
                .fold
                .sparks_at(t0 + 0.1, canvas, pos2(300.0, 120.0))
                .is_empty()
        );
        let mut repaints = 0;
        for _ in 0..12 {
            let out = h.frame(vec![]);
            if out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                == std::time::Duration::ZERO
            {
                repaints += 1;
            }
        }
        assert!(
            repaints >= 8,
            "it keeps painting while it moves: {repaints}"
        );
        assert!(h.app.ui.fold.at_rest_folded());
        assert!(h.app.ui.fold.glow.is_some(), "the glow ran");
    }

    /// Where the frame moved the window to, if it did.
    fn moved_to(out: &egui::FullOutput) -> Option<Pos2> {
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .find_map(|c| match c {
                ViewportCommand::OuterPosition(p) => Some(*p),
                _ => None,
            })
    }

    #[test]
    fn the_panel_never_moves_on_screen_while_the_window_folds_around_it() {
        let mut h = Harness::new();
        h.app.ui.drawer_open = true;
        h.settle();
        let drawer = {
            let design = h.app.design.clone();
            let theme = design.theme(&h.app.theme).clone();
            compact::drawer_rect(Skin::new(&design, &theme), h.areas().left)
        };
        assert!(
            drawer.min.y > 80.0,
            "the panel is low in the window: {drawer:?}"
        );
        let at = fold_button(&h).center();
        h.frame(vec![Event::PointerMoved(at)]);
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        h.frame(vec![press(true)]);
        let mut checked = 0;
        for i in 0..14 {
            let out = h.frame(if i == 0 { vec![press(false)] } else { vec![] });
            // The real window never moves or resizes: nothing can twitch.
            assert_eq!(moved_to(&out), None, "frame {i} moved the window");
            assert!(sizes(&out).is_empty(), "frame {i} resized the window");
            let Some(panel) = h.app.ui.fold_panel else {
                continue;
            };
            checked += 1;
            assert!(
                (panel.min - drawer.min).abs().max_elem() <= 1.0,
                "the panel moved to {:?}",
                panel.min
            );
        }
        assert!(checked >= 5, "{checked} frames");
        assert!(h.app.ui.fold.at_rest_folded());
    }

    fn repaint_in(out: &egui::FullOutput) -> std::time::Duration {
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    #[test]
    fn the_closed_auto_clicker_shimmers_on_a_fresh_profile() {
        let mut h = Harness::new();
        assert!(!h.app.ui.drawer_open);
        assert!(!h.app.settings.panel_intro_done);
        // Within one cycle it asks for a frame: every frame in the sweep,
        // once at the end of the pause.
        let mut soon = 0;
        for _ in 0..60 {
            let out = h.frame(vec![]);
            assert!(repaint_in(&out).as_secs_f64() <= 2.0 + 1e-6);
            soon += usize::from(repaint_in(&out).is_zero());
        }
        assert!(soon >= 10, "frames during the sweep: {soon}");
    }

    #[test]
    fn opening_the_auto_clicker_ends_the_shimmer_and_its_frames() {
        let mut h = Harness::new();
        h.app.ui.drawer_open = true;
        h.settle();
        assert!(h.app.settings.panel_intro_done);
        h.app.ui.drawer_open = false;
        h.settle();
        for _ in 0..60 {
            let out = h.frame(vec![]);
            assert!(
                repaint_in(&out).as_secs_f64() > 3.0,
                "a frame asked for at rest: {:?}",
                repaint_in(&out)
            );
        }
    }

    #[test]
    fn the_shimmer_asks_for_no_frames_while_the_window_is_away() {
        let mut h = Harness::new();
        for _ in 0..60 {
            h.time += 0.05;
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 780.0))),
                time: Some(h.time),
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .focused = Some(false);
            let app = &mut h.app;
            let mut out = h.ctx.run_ui(input, |ui| draw(app, ui));
            out.textures_delta.clear();
            assert!(repaint_in(&out).as_secs_f64() > 3.0);
        }
    }

    #[test]
    fn the_shimmer_sweeps_for_0_8_s_after_a_2_s_pause() {
        use crate::ui::clicker::{shimmer_at, shimmer_wait};
        assert_eq!(shimmer_at(1.0), None);
        assert_eq!(shimmer_at(2.0), Some(0.0));
        assert!((shimmer_at(2.4).unwrap() - 0.5).abs() < 1e-4);
        assert!(shimmer_at(2.799).unwrap() > 0.99);
        assert_eq!(shimmer_at(2.8), None, "the next pause");
        assert!((shimmer_wait(0.5) - 1.5).abs() < 1e-9);
        assert_eq!(shimmer_wait(2.3), 0.0);
    }

    fn shows_text(out: &egui::FullOutput, want: &str) -> bool {
        fn walk(shape: &egui::Shape, want: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text() == want,
                egui::Shape::Vec(v) => v.iter().any(|s| walk(s, want)),
                _ => false,
            }
        }
        out.shapes.iter().any(|c| walk(&c.shape, want))
    }

    #[test]
    fn the_panel_says_when_clicks_pause_over_macronaut_and_clears_after() {
        use crate::ui::clicker::PAUSED_OVER_SELF;
        let mut h = Harness::new();
        h.app.ui.drawer_open = true;
        h.settle();
        h.app.run.target = crate::app::RunTarget::Clicker;
        h.app.run.state = RunState::Running {
            clicks: 0,
            started: std::time::Instant::now(),
        };
        let out = h.frame(vec![]);
        assert!(!shows_text(&out, PAUSED_OVER_SELF));
        h.app
            .run
            .over_self
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let out = h.frame(vec![]);
        assert!(shows_text(&out, PAUSED_OVER_SELF), "the hint shows");
        h.app
            .run
            .over_self
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let out = h.frame(vec![]);
        assert!(!shows_text(&out, PAUSED_OVER_SELF), "and clears");
        assert!(shows_text(&out, "1 click a second, until stopped"));
    }
}
