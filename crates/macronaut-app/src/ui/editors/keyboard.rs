// SPDX-License-Identifier: GPL-3.0-or-later
//! The Type family's editors: Key / combo with its key
//! capture, and Type text.

use super::Ed;
use super::duration::DurationField;
use super::keys::capture_field;
use super::shell::{card, hint, row};
use super::widgets::{dec, int, multiline};
use crate::ui::kit;
use egui::Ui;
use macronaut_core::script::{KeyMode, KeyPositions, Kind, SendAs};

/// The Action choices, in order, with the hint each one shows.
const MODES: [(KeyMode, &str, &str); 4] = [
    (
        KeyMode::Tap,
        "Tap — press and release",
        "A quick press. Held just long enough (Settings → Key hold time) for a game that polls once a frame to see it at all.",
    ),
    (
        KeyMode::Hold,
        "Hold for a set time",
        "Presses, waits, releases — all inside this node. The script does not move on until the hold is over.",
    ),
    (
        KeyMode::Down,
        "Hold down — keep it pressed",
        "Presses and moves straight on, so the nodes after this one run with the key still down. Take it back up with a Release node; anything still held is freed automatically when the run ends or you press Stop.",
    ),
    (
        KeyMode::Up,
        "Release — take keys back up",
        "Releases the captured keys. Capture nothing and it releases everything a Hold down left pressed.",
    ),
];

/// The hold a Hold step shows when it has none yet.
pub const DEFAULT_HOLD_MS: f64 = 1000.0;

const SPEED_TIP: &str = "0 types at about 33 characters a second, holding each key long enough\nfor a game to notice it. Any rate is delivered exactly — slower for targets\nthat need human-paced typing, or up to 200 ch/s if you want speed.\n\nAbove ~33 the keys are held more briefly, so a game that reads its input\nonce a frame may start missing characters. If text comes out with gaps or\ntypos, lower this.";

const SEND_TIP: &str = "Automatic follows the input backend in Settings: characters on\nthe message queue, key presses on SendInput and Interception.\n\nCharacters send the letter itself. Correct on any keyboard layout\nand right for ordinary windows — but most games never see them.\n\nKey presses send the key's position, which a game does read. The\ntarget decides which letter that position makes, so if it arrives\nas QWERTY on an AZERTY board, switch Settings → Typing layout.";

/// The form of a Key / combo or a Type text step.
pub fn form(ui: &mut Ui, ed: &mut Ed, kind: &mut Kind) {
    let sk = ed.sk;
    let combo = sk.n("editors_combo_w");
    match kind {
        Kind::Key(k) => {
            card(ui, sk, "Keys", None, |ui| {
                row(ui, sk, "Keys", |ui| {
                    capture_field(ui, sk, &mut k.keys, &mut ed.st.capture, combo);
                });
                super::shell::indented(ui, sk, |ui| {
                    hint(
                        ui,
                        sk,
                        "Press one or more keys together — W+A to strafe, or Ctrl+C. Capture ends when you let go. Esc cancels.",
                    );
                });
            });
            card(ui, sk, "Action", None, |ui| {
                row(ui, sk, "Action", |ui| {
                    let names: Vec<String> = MODES.iter().map(|m| m.1.to_string()).collect();
                    let mut i = MODES.iter().position(|m| m.0 == k.mode).unwrap_or(0);
                    if kit::dropdown(ui, sk, "key-mode", &mut i, &names, combo).changed() {
                        k.mode = MODES[i].0;
                        if k.mode == KeyMode::Hold && k.hold_ms < 50.0 {
                            k.hold_ms = DEFAULT_HOLD_MS;
                        }
                    }
                });
                if let Some(m) = MODES.iter().find(|m| m.0 == k.mode) {
                    super::shell::indented(ui, sk, |ui| hint(ui, sk, m.2));
                }
                if k.mode == KeyMode::Hold {
                    row(ui, sk, "Hold for", |ui| {
                        DurationField::new(&mut k.hold_ms, 50.0, 600_000.0)
                            .width(sk.n("editors_dur_w"))
                            .show(ui, sk);
                    });
                }
                if matches!(k.mode, KeyMode::Tap | KeyMode::Hold) {
                    row(ui, sk, "Repeat", |ui| {
                        int(
                            ui,
                            sk,
                            &mut k.repeat,
                            1.0,
                            10_000.0,
                            sk.n("editors_num_w"),
                            "",
                        );
                        kit::unit(ui, sk, "times");
                    });
                }
            });
        }
        Kind::Type(t) => {
            card(ui, sk, "Text", None, |ui| {
                row(ui, sk, "Text to type", |ui| {
                    let w = ui.available_width();
                    let r = multiline(
                        ui,
                        sk,
                        &mut t.text,
                        w,
                        sk.n("editors_text_rows") as usize,
                        sk.n("editors_text_rows_max") as usize,
                    );
                    ed.st.multiline_focus = r.has_focus();
                });
                row(ui, sk, "Speed (chars/s)", |ui| {
                    dec(
                        ui,
                        sk,
                        &mut t.speed_cps,
                        (0.0, 200.0, 0.5, 1),
                        sk.n("editors_speed_w"),
                        " ch/s",
                        Some("as fast as reliable (~33 ch/s)"),
                        SPEED_TIP,
                    );
                });
            });
            card(ui, sk, "Delivery", None, |ui| {
                row(ui, sk, "Send as", |ui| {
                    let all = [SendAs::Auto, SendAs::Chars, SendAs::Keys];
                    let mut i = all.iter().position(|s| *s == t.send_as).unwrap_or(0);
                    let r = kit::segmented(
                        ui,
                        sk,
                        &mut i,
                        &["Automatic", "Characters", "Key presses"],
                        true,
                    );
                    if kit::tip(r, SEND_TIP).changed() {
                        t.send_as = all[i];
                    }
                });
                if t.send_as != SendAs::Chars {
                    row(ui, sk, "Key positions", |ui| {
                        let all = [
                            KeyPositions::Default,
                            KeyPositions::Layout,
                            KeyPositions::Us,
                        ];
                        let names = [
                            "As in Settings".to_string(),
                            "This keyboard's layout".into(),
                            "US keyboard".into(),
                        ];
                        let mut i = all.iter().position(|p| *p == t.key_positions).unwrap_or(0);
                        let r = kit::dropdown(ui, sk, "key-positions", &mut i, &names, combo);
                        if kit::tip(
                            r,
                            "Which key a character is pressed on when it goes out as a key press.",
                        )
                        .changed()
                        {
                            t.key_positions = all[i];
                        }
                    });
                }
                hint(
                    ui,
                    sk,
                    "Text vanishing in a game? Try Key presses. Coming out as the wrong letters? Try Characters.",
                );
            });
        }
        _ => {}
    }
}
