// SPDX-License-Identifier: GPL-3.0-or-later
//! The Click family's editors: Click, Move, Drag and
//! Scroll. Their Delay before sits in the shared frame.

use super::Ed;
use super::PointField;
use super::duration::DurationField;
use super::shell::{card, row};
use super::widgets::{dec, int, modifiers, point};
use crate::ui::kit::{self, Skin};
use egui::Ui;
use macronaut_core::script::{Button, Direction, Kind};

const WHERE_HINT: &str = "Desktop coordinates, so a second monitor works the same as the first.";
const PICK_TIP: &str =
    "Move your cursor to the target and pick it; the position is filled in for you.";
const BUTTONS: [&str; 5] = ["Left", "Right", "Middle", "Back", "Forward"];
const BUTTON_TIP: &str =
    "Back and Forward are the two side buttons — Mouse 4 and Mouse 5 if you game with them.";

/// The index of a button in the Left … Forward choice.
pub fn button_index(b: Button) -> usize {
    match b {
        Button::Left => 0,
        Button::Right => 1,
        Button::Middle => 2,
        Button::X1 => 3,
        Button::X2 => 4,
    }
}

/// The button at an index of the Left … Forward choice.
pub fn button_at(i: usize) -> Button {
    match i {
        1 => Button::Right,
        2 => Button::Middle,
        3 => Button::X1,
        4 => Button::X2,
        _ => Button::Left,
    }
}

/// The Button row: a segmented choice of the five mouse buttons.
fn button_row(ui: &mut Ui, sk: Skin, b: &mut Button) {
    row(ui, sk, "Button", |ui| {
        let mut i = button_index(*b);
        let r = kit::segmented(ui, sk, &mut i, &BUTTONS, true);
        if kit::tip(r, BUTTON_TIP).changed() {
            *b = button_at(i);
        }
    });
}

/// The form of a Click, Move, Drag or Scroll.
pub fn form(ui: &mut Ui, ed: &mut Ed, kind: &mut Kind) {
    let sk = ed.sk;
    match kind {
        Kind::Click(c) => {
            card(ui, sk, "Where", Some(WHERE_HINT), |ui| {
                point(
                    ui,
                    ed,
                    "Position",
                    &mut c.x,
                    &mut c.y,
                    PointField::Position,
                    -32_000.0,
                    PICK_TIP,
                );
            });
            card(
                ui,
                sk,
                "How",
                Some("Which button, and what kind of press."),
                |ui| {
                    button_row(ui, sk, &mut c.button);
                    row(ui, sk, "Press", |ui| {
                        let mut i = if c.hold {
                            2
                        } else if c.clicks == 2 {
                            1
                        } else {
                            0
                        };
                        if kit::segmented(ui, sk, &mut i, &["Single", "Double", "Hold"], true)
                            .changed()
                        {
                            c.hold = i == 2;
                            c.clicks = if i == 1 { 2 } else { 1 };
                        }
                    });
                    if c.hold {
                        row(ui, sk, "Hold for", |ui| {
                            DurationField::new(&mut c.hold_ms, 50.0, 600_000.0)
                                .width(sk.n("editors_dur_w"))
                                .show(ui, sk);
                        });
                    }
                    row(ui, sk, "Holding", |ui| {
                        modifiers(ui, sk, &mut c.mods, "click")
                    });
                },
            );
        }
        Kind::Move(m) => {
            card(ui, sk, "Where", Some(WHERE_HINT), |ui| {
                point(
                    ui,
                    ed,
                    "Position",
                    &mut m.x,
                    &mut m.y,
                    PointField::Position,
                    -32_000.0,
                    PICK_TIP,
                );
            });
            super::shell::hint(
                ui,
                sk,
                "Delay before is the pause before the pointer sets off. A recorded hover keeps the dwell that made it a hover.",
            );
        }
        Kind::Drag(d) => {
            card(
                ui,
                sk,
                "Where",
                Some(
                    "Press at the first point, let go at the second. Desktop coordinates, like a click.",
                ),
                |ui| {
                    point(
                        ui,
                        ed,
                        "From",
                        &mut d.x,
                        &mut d.y,
                        PointField::From,
                        -32_000.0,
                        "Move your cursor to where the drag starts and pick it.",
                    );
                    point(
                        ui,
                        ed,
                        "To",
                        &mut d.to_x,
                        &mut d.to_y,
                        PointField::To,
                        -32_000.0,
                        "Move your cursor to where the drag ends and pick it.",
                    );
                },
            );
            card(
                ui,
                sk,
                "How",
                Some("Which button is held, and how long the pointer takes to travel."),
                |ui| {
                    button_row(ui, sk, &mut d.button);
                    row(ui, sk, "Travel time", |ui| {
                        DurationField::new(&mut d.duration_ms, 0.0, 60_000.0)
                            .width(sk.n("editors_dur_w"))
                            .tooltip(
                                "How long the pointer spends travelling. This is the gesture's own speed, not a pause: a control that measures a swipe is measuring this number, and one that only checks the pointer moved will take any value. Macronaut sends one move per frame for the whole duration, so the target sees a path rather than a jump.",
                            )
                            .show(ui, sk);
                    });
                    row(ui, sk, "Holding", |ui| {
                        modifiers(ui, sk, &mut d.mods, "drag")
                    });
                },
            );
        }
        Kind::Scroll(s) => {
            card(
                ui,
                sk,
                "Where",
                Some("The wheel turns whatever the pointer is over, so this is about the pointer."),
                |ui| {
                    row(ui, sk, "Point at", |ui| {
                        let mut i = usize::from(!s.at_cursor);
                        if kit::segmented(
                            ui,
                            sk,
                            &mut i,
                            &["Where the cursor is", "At a position"],
                            true,
                        )
                        .changed()
                        {
                            s.at_cursor = i == 0;
                        }
                    });
                    if !s.at_cursor {
                        point(
                            ui,
                            ed,
                            "Position",
                            &mut s.x,
                            &mut s.y,
                            PointField::Position,
                            -32_000.0,
                            PICK_TIP,
                        );
                    }
                },
            );
            card(
                ui,
                sk,
                "How much",
                Some(
                    "Notches, the way a real wheel counts. How far one moves the page is the app's own business.",
                ),
                |ui| {
                    row(ui, sk, "Direction", |ui| {
                        let dirs = [
                            Direction::Up,
                            Direction::Down,
                            Direction::Left,
                            Direction::Right,
                        ];
                        let mut i = dirs.iter().position(|d| *d == s.direction).unwrap_or(1);
                        if kit::segmented(
                            ui,
                            sk,
                            &mut i,
                            &["↑ Up", "↓ Down", "← Left", "→ Right"],
                            true,
                        )
                        .changed()
                        {
                            s.direction = dirs[i];
                        }
                    });
                    row(ui, sk, "Notches", |ui| {
                        int(
                            ui,
                            sk,
                            &mut s.amount,
                            1.0,
                            999.0,
                            sk.n("editors_num_w"),
                            "How many notches to turn. One notch is one detent of a real wheel — Windows' default is three lines of text.",
                        );
                    });
                    row(ui, sk, "Speed", |ui| {
                        dec(
                            ui,
                            sk,
                            &mut s.speed_nps,
                            (0.0, 200.0, 1.0, 1),
                            sk.n("editors_speed_w"),
                            " notches/s",
                            Some("as fast as possible"),
                            "Notches per second. 0 sends them as fast as the backend will take them, which is right for a short flick. Slow it down when a list scrolls smoothly or lazily loads as you go — a receiver that reads input once a frame only takes so much per pass.",
                        );
                    });
                    row(ui, sk, "Holding", |ui| {
                        modifiers(ui, sk, &mut s.mods, "scroll")
                    });
                },
            );
        }
        _ => {}
    }
}
