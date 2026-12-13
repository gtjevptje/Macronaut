// SPDX-License-Identifier: GPL-3.0-or-later
//! The action row: 2.3.7's hint line on the left, Record and Play on the
//! right. While something runs, Play becomes a pulsing red Stop.

use crate::app::{App, RunState};
use crate::ui::icons;
use crate::ui::kit::{Button, Size, Skin, Tone};
use egui::{Align, Align2, Layout, Rect, Ui, UiBuilder, pos2};

/// The hint line of 2.3.7's Advanced face, plus undo and redo.
pub const HINT: &str = "Drag a port onto another node to wire · double-click to edit · Ctrl+C / Ctrl+V to copy nodes · Ctrl+Z / Ctrl+Y to undo / redo";

/// What the Play button says and does in a run state.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayLook {
    /// The label.
    pub text: String,
    /// Stop (red, pulsing) instead of Play (green).
    pub stop: bool,
}

/// The Play button's look in `state`.
pub fn play_look(state: RunState) -> PlayLook {
    match state {
        RunState::Idle | RunState::Recording => PlayLook {
            text: "Play".into(),
            stop: false,
        },
        RunState::Countdown { left_s } => PlayLook {
            text: format!("Starting {left_s}s…"),
            stop: true,
        },
        RunState::Running { .. } => PlayLook {
            text: "Stop".into(),
            stop: true,
        },
    }
}

/// Draws the action row into `rect`.
pub fn show(app: &mut App, ui: &mut Ui, sk: Skin, rect: Rect) {
    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = sk.n("gap_s");
    let hotkey = app.hotkey_label();
    let look = play_look(app.run.state);
    // The badge sits on whichever button the hotkey will press: Play while
    // the drawer is closed or a run is going, the drawer's Start otherwise.
    let badge_here = !app.ui.drawer_open || app.run.busy();
    let mut play = Button::new(&look.text)
        .tone(if look.stop {
            Tone::Danger
        } else {
            Tone::Primary
        })
        .size(Size::Medium)
        .icon(if look.stop { icons::stop } else { icons::play })
        .pulse(look.stop)
        .enabled(app.run.state != RunState::Recording)
        .tooltip(if look.stop {
            "Stop the run"
        } else {
            "Run this script"
        });
    if badge_here {
        play = play.hotkey(&hotkey);
    }
    if play.show(&mut row, sk).clicked() {
        if app.run.busy() {
            app.run.stop();
        } else {
            app.run.start_script();
        }
    }
    let recording = app.run.state == RunState::Recording;
    let rec = Button::new(if recording {
        "Stop recording"
    } else {
        "Record"
    })
    .tone(Tone::Accent)
    .size(Size::Medium)
    .icon(if recording {
        icons::stop
    } else {
        icons::record
    })
    .pulse(recording)
    // Dark ink like Play's, in every theme (the maintainer, 13 Dec 2026).
    .ink(sk.d.fixed("header_ink"))
    .enabled(!app.run.busy())
    .tooltip("Capture live input into a chain of action nodes (F8/Esc to stop)")
    .show(&mut row, sk);
    if rec.clicked() {
        app.run.toggle_recording();
    }
    // The hint takes what the buttons leave and is cut off, not wrapped,
    // when the window is narrow.
    let room = Rect::from_min_max(
        rect.min,
        pos2(row.min_rect().min.x - sk.n("gap_l"), rect.max.y),
    );
    ui.painter().with_clip_rect(room).text(
        pos2(rect.min.x + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        HINT,
        sk.font(sk.n("font_hint")),
        sk.c("muted"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_turns_into_stop_while_anything_runs() {
        assert!(!play_look(RunState::Idle).stop);
        assert_eq!(
            play_look(RunState::Countdown { left_s: 3 }).text,
            "Starting 3s…"
        );
        let running = RunState::Running {
            clicks: 5,
            started: std::time::Instant::now(),
        };
        assert_eq!(play_look(running).text, "Stop");
        assert!(play_look(running).stop);
    }
}
