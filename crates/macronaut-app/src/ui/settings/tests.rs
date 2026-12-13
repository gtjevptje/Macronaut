// SPDX-License-Identifier: GPL-3.0-or-later
//! The drawer drawn headless at the start size and the two small ones:
//! the rail reaches every section, Statistics included, and the drawer
//! never leaves the window. No OS window, no real input: only events
//! handed to egui.

use super::{Section, rail};
use crate::app::App;
use crate::ui::kit::Skin;
use crate::ui::overlay::Overlay;
use egui::{Event, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

/// The window at one size with the drawer open.
struct Window {
    ctx: egui::Context,
    app: App,
    size: egui::Vec2,
    time: f64,
    /// What the last frame painted.
    shapes: Vec<egui::epaint::ClippedShape>,
}

impl Window {
    fn new(w: f32, h: f32) -> Window {
        let design = crate::theme::Design::load().unwrap();
        let mut app = App::new(design, crate::demo::script(), "test");
        crate::shot_fixtures::settings(&mut app);
        app.open(Overlay::Settings);
        let mut win = Window {
            ctx: egui::Context::default(),
            app,
            size: vec2(w, h),
            time: 0.0,
            shapes: Vec::new(),
        };
        win.settle();
        win
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| crate::ui::draw(app, ui));
        out.textures_delta.clear();
        self.shapes = out.shapes;
    }

    /// Where the last frame painted exactly `text`.
    fn text_at(&self, text: &str) -> Vec<Rect> {
        fn walk(s: &egui::Shape, text: &str, out: &mut Vec<Rect>) {
            match s {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    out.push(t.galley.rect.translate(t.pos.to_vec2()));
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for c in &self.shapes {
            walk(&c.shape, text, &mut out);
        }
        out
    }

    fn settle(&mut self) {
        for _ in 0..20 {
            self.frame(vec![]);
        }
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

    /// The centre of a rail entry, worked out as the rail lays it out.
    fn rail_entry(&self, s: Section) -> Pos2 {
        let sk = Skin::new(&self.app.design, self.app.design.theme("cosmic"));
        let drawer_w = sk.n("settings2_drawer_w").min(self.size.x);
        let (rail_w, _) = rail::width(sk, drawer_w);
        let pad = sk.n("gap_s");
        let top = sk.n("title_h") + sk.n("control_h") + 2.0 * sk.n("gap_m") + pad;
        let inner_h = self.size.y - top - pad;
        let (row_h, step) = rail::rows(sk, inner_h);
        let y = if s == Section::Statistics {
            top + inner_h - row_h / 2.0
        } else {
            top + step * s.index() as f32 + row_h / 2.0
        };
        pos2(self.size.x - drawer_w + rail_w / 2.0, y)
    }
}

#[test]
fn the_rail_reaches_every_section_at_every_size() {
    for (w, h) in [(1280.0, 780.0), (900.0, 560.0), (560.0, 380.0)] {
        let mut win = Window::new(w, h);
        for s in Section::ALL.iter().rev() {
            let at = win.rail_entry(*s);
            win.click(at);
            assert_eq!(
                Section::from_index(win.app.ui.settings_tab),
                *s,
                "{s:?} at {w} x {h}"
            );
            // A click on the drawer never lands on the backdrop behind it.
            assert_eq!(win.app.ui.overlay, Overlay::Settings, "{s:?} at {w} x {h}");
        }
    }
}

#[test]
fn the_smallest_window_gives_the_drawer_all_of_its_width() {
    let mut win = Window::new(560.0, 380.0);
    // The far left edge is still the drawer's rail, not the dimmed script.
    win.click(pos2(2.0, 300.0));
    assert_eq!(win.app.ui.overlay, Overlay::Settings);
}

/// The maintainer, 13 Dec 2026: the "?" left the title bar; Settings > About has a
/// Help button that opens the same dialog.
#[test]
fn about_has_the_help_button_and_it_opens_the_help() {
    let mut win = Window::new(1280.0, 780.0);
    let at = win.rail_entry(Section::About);
    win.click(at);
    assert_eq!(Section::from_index(win.app.ui.settings_tab), Section::About);
    let help = win.text_at("Help");
    assert_eq!(help.len(), 1, "one Help button: {help:?}");
    win.click(help[0].center());
    assert_eq!(win.app.ui.overlay, Overlay::Help);
}

#[test]
fn the_title_bar_has_no_help_button() {
    let mut win = Window::new(1280.0, 780.0);
    win.app.open(Overlay::None);
    win.settle();
    let sk = Skin::new(&win.app.design, win.app.design.theme("cosmic"));
    let y = sk.n("title_h") / 2.0;
    let gear = 1280.0 - 3.0 * sk.n("title_btn_w") - sk.n("title_icon_btn_w") / 2.0;
    // Where the "?" sat, left of the gear (now the Feedback button): the
    // help does not open.
    win.click(pos2(gear - sk.n("title_icon_btn_w"), y));
    assert_ne!(win.app.ui.overlay, Overlay::Help);
    win.app.ui.feedback = None;
    win.app.open(Overlay::None);
    win.settle();
    // The gear itself still opens Settings (the place is right).
    win.click(pos2(gear, y));
    assert_eq!(win.app.ui.overlay, Overlay::Settings);
}
