// SPDX-License-Identifier: GPL-3.0-or-later
//! The number field driven by pointer and keyboard events, headless.

use super::{NumberField, Skin};
use crate::theme::Design;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};

/// A context, a value and the field's place on screen.
struct Bench {
    ctx: egui::Context,
    design: Design,
    value: f64,
    rect: Rect,
}

impl Bench {
    fn new(value: f64) -> Bench {
        let mut b = Bench {
            ctx: egui::Context::default(),
            design: Design::load().unwrap(),
            value,
            rect: Rect::NOTHING,
        };
        b.frame(vec![]);
        b
    }

    /// One frame with `events`; the field is the only widget.
    fn frame(&mut self, events: Vec<Event>) {
        let theme = self.design.theme("cosmic").clone();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
            events,
            ..Default::default()
        };
        let mut out = self.ctx.run_ui(input, |ui| {
            let sk = Skin::new(&self.design, &theme);
            self.rect = NumberField::new(&mut self.value, 0.1, 50.0)
                .decimals(1)
                .suffix("×")
                .show(ui, sk)
                .rect;
        });
        out.textures_delta.clear();
    }

    fn click(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    fn key(&mut self, key: Key) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        self.frame(vec![]);
    }
}

#[test]
fn a_click_then_typing_and_enter_sets_the_value() {
    let mut b = Bench::new(1.0);
    b.click(b.rect.center());
    b.frame(vec![Event::Text("3".into())]);
    b.key(Key::Enter);
    assert_eq!(b.value, 3.0);
}

#[test]
fn typing_stays_open_across_frames_until_the_field_is_left() {
    let mut b = Bench::new(1.0);
    b.click(b.rect.center());
    b.frame(vec![Event::Text("2".into())]);
    b.frame(vec![]);
    b.frame(vec![Event::Text("5".into())]);
    // A click elsewhere commits what was typed.
    b.click(pos2(300.0, 150.0));
    b.frame(vec![]);
    assert_eq!(b.value, 25.0);
}

#[test]
fn escape_leaves_the_value_as_it_was() {
    let mut b = Bench::new(1.0);
    b.click(b.rect.center());
    b.frame(vec![Event::Text("9".into())]);
    b.key(Key::Escape);
    assert_eq!(b.value, 1.0);
}
