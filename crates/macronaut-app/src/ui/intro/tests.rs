// SPDX-License-Identifier: GPL-3.0-or-later
//! The opening's timeline as numbers, and the opening in a headless window:
//! it plays once, ends on a click or key, and leaves no repaint behind.

use super::*;
use crate::app::App;
use egui::{Event, PointerButton, Pos2, RawInput, ViewportId, ViewportInfo, pos2, vec2};
use std::time::Duration;

fn timing() -> Timing {
    Timing::of(&crate::theme::Design::load().unwrap())
}

#[test]
fn the_timeline_runs_from_a_small_faint_helmet_to_nothing() {
    let tm = timing();
    let total = tm.total();
    assert!(
        (0.9..=1.2).contains(&total),
        "a flourish, not a loading screen: {total} s"
    );

    let start = frame_at(0.0, &tm);
    assert_eq!(start.logo_alpha, 0.0);
    assert!((start.logo_scale - tm.logo_from).abs() < 1e-6);
    assert_eq!(start.sweep, 0.0);
    assert_eq!(start.word_alpha, 0.0);
    assert_eq!(start.layer, 1.0);
    assert!(!start.over);

    // Everything in place and still fully covering, before the exit.
    let mid = frame_at(tm.exit_from - 0.01, &tm);
    assert!((mid.logo_scale - 1.0).abs() < 1e-3);
    assert_eq!(mid.logo_alpha, 1.0);
    assert_eq!(mid.sweep, 1.0);
    assert!(mid.word_alpha > 0.99);
    assert_eq!(mid.layer, 1.0);
    assert_eq!(mid.travel, 0.0);

    // Half way out: the layer fades with an ease-in, so it is still more
    // there than gone, and the helmet is on its way.
    let late = frame_at(tm.exit_from + tm.exit_s / 2.0, &tm);
    assert!((0.5..1.0).contains(&late.layer), "{}", late.layer);
    assert!((late.travel - 0.5).abs() < 1e-3);

    let end = frame_at(total, &tm);
    assert_eq!(end.layer, 0.0);
    assert_eq!(end.travel, 1.0);
    assert!(end.over);
    assert!(frame_at(total + 5.0, &tm).over);
}

#[test]
fn the_entrance_eases_out() {
    let tm = timing();
    // Ease-out: more than half the growth in the first half of the time.
    let half = frame_at(tm.logo_in / 2.0, &tm);
    let grown = (half.logo_scale - tm.logo_from) / (1.0 - tm.logo_from);
    assert!(grown > 0.75, "{grown}");
    assert_eq!(ease_in_out(0.5), 0.5);
    assert!(ease_in(0.5) < 0.5 && ease_out(0.5) > 0.5);
}

#[test]
fn grid_dots_light_outward_flare_and_settle() {
    let tm = timing();
    let lit_at = |reach: f32| {
        (0..2000)
            .map(|k| k as f32 / 1000.0)
            .find(|&t| dot_alpha(t, reach, 0.0, &tm) > 0.0)
            .unwrap()
    };
    assert!(lit_at(0.1) < lit_at(0.5) && lit_at(0.5) < lit_at(0.9));
    // A dot near the centre flares to full, then settles lower.
    let at = tm.dots_from + 0.1 * tm.dots_s;
    assert!(dot_alpha(at + tm.dot_pop * 0.4, 0.1, 0.0, &tm) > 0.99);
    let rest = dot_alpha(at + tm.dot_pop * 2.0, 0.1, 0.0, &tm);
    assert!((0.3..0.95).contains(&rest), "{rest}");
    // The edge settles to nothing, so the lit grid has no hard rim.
    assert!(dot_alpha(5.0, 1.0, 0.0, &tm) < 1e-3);
    for (i, j) in [(0, 0), (3, -7), (-12, 5)] {
        assert!((-1.0..=1.0).contains(&jitter(i, j)));
    }
}

#[test]
fn a_start_with_animations_off_has_no_opening() {
    assert_eq!(Intro::on_start(true), Intro::Armed);
    assert_eq!(Intro::on_start(false), Intro::Off);
    assert_eq!(Intro::default(), Intro::Off);
}

/// A headless window with the opening in `intro`.
struct Window {
    ctx: egui::Context,
    app: App,
    time: f64,
    minimised: bool,
}

impl Window {
    fn new(intro: Intro, time: f64) -> Window {
        let design = crate::theme::Design::load().unwrap();
        let mut app = App::new(design, crate::demo::script(), "test");
        app.ui.intro = intro;
        Window {
            ctx: egui::Context::default(),
            app,
            time,
            minimised: false,
        }
    }

    /// One frame at 20 fps; returns the shapes drawn and the repaint
    /// delay asked for.
    fn frame(&mut self, events: Vec<Event>) -> (usize, Duration) {
        self.time += 0.05;
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 780.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        input.viewports.insert(
            ViewportId::ROOT,
            ViewportInfo {
                minimized: Some(self.minimised),
                ..Default::default()
            },
        );
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| crate::ui::draw(app, ui));
        out.textures_delta.clear();
        (
            out.shapes.len(),
            out.viewport_output[&ViewportId::ROOT].repaint_delay,
        )
    }

    fn click(&mut self) {
        let at = pos2(640.0, 390.0);
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }]);
    }
}

#[test]
fn it_plays_once_and_the_frame_after_the_end_asks_for_no_repaint() {
    let mut w = Window::new(Intro::Armed, 0.0);
    // Not the auto-clicker's first-launch shimmer, which runs on its own.
    w.app.settings.panel_intro_done = true;
    let (_, delay) = w.frame(vec![]);
    assert!(matches!(w.app.ui.intro, Intro::Playing { .. }));
    assert_eq!(delay, Duration::ZERO, "the opening runs at frame rate");
    let mut frames = 1;
    while w.app.ui.intro != Intro::Done {
        w.frame(vec![]);
        frames += 1;
        assert!(frames < 40, "the opening never ended");
    }
    // The frame that finds the opening over asks for nothing itself; egui
    // still owes the one extra frame every repaint request carries, so the
    // frame after it is the first to rest.
    let (_, delay) = w.frame(vec![]);
    assert_eq!(delay, Duration::MAX, "the opening left a repaint behind");
    let total = timing().total() as f64;
    assert!(
        (frames as f64 * 0.05 - total).abs() <= 0.1,
        "{frames} frames"
    );
    // Never again, not even when the window comes back from the tray.
    for _ in 0..5 {
        assert_eq!(w.frame(vec![]).1, Duration::MAX);
    }
    assert_eq!(w.app.ui.intro, Intro::Done);
}

#[test]
fn a_click_ends_it_at_once_and_reaches_the_window() {
    let mut w = Window::new(Intro::Armed, 0.0);
    let (with_intro, _) = w.frame(vec![]);
    w.click();
    assert_eq!(w.app.ui.intro, Intro::Done);
    let (after, _) = w.frame(vec![]);
    assert!(after < with_intro, "the layer is still drawn");
    // The press went on to the canvas underneath: it is not swallowed.
    assert!(w.ctx.input(|i| i.pointer.primary_down()));
}

#[test]
fn a_key_ends_it_at_once() {
    let mut w = Window::new(Intro::Armed, 0.0);
    w.frame(vec![]);
    w.frame(vec![Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }]);
    assert_eq!(w.app.ui.intro, Intro::Done);
}

#[test]
fn a_window_first_drawn_late_or_minimised_skips_it() {
    let mut late = Window::new(Intro::Armed, 3.0);
    late.frame(vec![]);
    assert_eq!(late.app.ui.intro, Intro::Done);

    let mut hidden = Window::new(Intro::Armed, 0.0);
    hidden.minimised = true;
    hidden.frame(vec![]);
    assert_eq!(hidden.app.ui.intro, Intro::Done);
}

#[test]
fn a_frozen_moment_draws_and_asks_for_nothing() {
    let mut plain = Window::new(Intro::Off, 0.0);
    let mut frozen = Window::new(Intro::Frozen(SHOT_MID), 0.0);
    for _ in 0..3 {
        plain.frame(vec![]);
        frozen.frame(vec![]);
    }
    let (bare, rest) = plain.frame(vec![]);
    let (drawn, delay) = frozen.frame(vec![]);
    assert!(drawn > bare + 100, "{drawn} shapes against {bare}");
    // Whatever the window below still asks for, the frozen layer adds
    // nothing: the screenshot run drives its own frames.
    assert_eq!(delay, rest);
    assert_eq!(frozen.app.ui.intro, Intro::Frozen(SHOT_MID));
    assert_eq!(plain.app.ui.intro, Intro::Off);
}
