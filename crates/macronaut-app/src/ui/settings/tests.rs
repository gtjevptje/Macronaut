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
