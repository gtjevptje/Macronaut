// SPDX-License-Identifier: GPL-3.0-or-later
//! The condition editor of If and Loop: image, text, pixel,
//! the window in front or always, and NOT. A variable test (and "never") from an older script
//! opens as itself and keeps its fields, rather than turning into an image
//! check the way 2.3.7 did.

use super::detect::{colour_row, image_row, result};
use super::shell::{indented, row};
use super::widgets::{dec, int, pick_button, search_area};
use super::{Ed, EdState, ScreenRequest};
use crate::ui::kit::{self, Button};
use egui::Ui;
use macronaut_core::script::{Condition, ImageTarget, PixelTarget, Test, TextTarget, WindowTarget};
use macronaut_core::vars::CmpOp;

/// The tests the choice can show, by position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Image,
    Text,
    Pixel,
    Window,
    Always,
    Var,
    Never,
}

impl Choice {
    fn of(t: &Test) -> Choice {
        match t {
            Test::Image(_) => Choice::Image,
            Test::Text(_) => Choice::Text,
            Test::Pixel(_) => Choice::Pixel,
            Test::Window(_) => Choice::Window,
            Test::Always => Choice::Always,
            Test::Var { .. } => Choice::Var,
            Test::Never => Choice::Never,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Choice::Image => "Image on screen",
            Choice::Text => "Text on screen",
            Choice::Pixel => "Pixel colour",
            Choice::Window => "Window in front",
            Choice::Always => "Always",
            Choice::Var => "Variable",
            Choice::Never => "Never",
        }
    }
    /// A new test of this kind with the editor's defaults; `waits` is false
    /// for a Loop, whose checks are instant.
    fn fresh(self, waits: bool) -> Test {
        let timeout_s = if waits { 5.0 } else { 0.0 };
        match self {
            Choice::Image => Test::Image(ImageTarget {
                confidence: 0.85,
                timeout_s,
                ..Default::default()
            }),
            Choice::Text => Test::Text(TextTarget {
                timeout_s,
                ..Default::default()
            }),
            Choice::Pixel => Test::Pixel(PixelTarget {
                color: "#ffffff".into(),
                ..Default::default()
            }),
            Choice::Window => Test::Window(WindowTarget {
                timeout_s,
                ..Default::default()
            }),
            Choice::Always => Test::Always,
            Choice::Var => Test::Var {
                name: String::new(),
                op: CmpOp::Eq,
                value: String::new(),
            },
            Choice::Never => Test::Never,
        }
    }
}

/// The choices on offer: the four of 2.3.7, the window in front and a
/// variable (what Set Var keeps), plus "never" while the condition is (or
/// was, in this session) one.
fn choices(current: &Test, st: &EdState) -> Vec<Choice> {
    let mut out = vec![
        Choice::Image,
        Choice::Text,
        Choice::Pixel,
        Choice::Window,
        Choice::Var,
        Choice::Always,
    ];
    let never = Choice::Never;
    if Choice::of(current) == never || st.tests.iter().any(|t| Choice::of(t) == never) {
        out.push(never);
    }
    out
}

/// Switches the condition to `to`, keeping the old test aside so choosing
/// it again restores what was typed.
pub(super) fn switch(test: &mut Test, st: &mut EdState, to: Choice, waits: bool) {
    let old = std::mem::take(test);
    st.tests.retain(|t| Choice::of(t) != Choice::of(&old));
    st.tests.push(old);
    *test = match st.tests.iter().position(|t| Choice::of(t) == to) {
        Some(i) => st.tests.remove(i),
        None => to.fresh(waits),
    };
    st.result = None;
}

/// "Wait up to": how long a check keeps looking (If only).
fn wait_up_to(ui: &mut Ui, sk: kit::Skin, timeout_s: &mut f64, what: &str) {
    row(ui, sk, "Wait up to", |ui| {
        dec(
            ui,
            sk,
            timeout_s,
            (0.0, 3600.0, 1.0, 0),
            sk.n("editors_dur_w"),
            " s",
            Some("instant (0 s)"),
            &format!(
                "Wait up to this long for the {what} before the condition counts as not-found."
            ),
        );
    });
}

/// The condition editor. `waits` shows the "Wait up to" rows (If); a Loop
/// checks instantly and has none.
pub fn editor(ui: &mut Ui, ed: &mut Ed, cond: &mut Condition, waits: bool) {
    let sk = ed.sk;
    row(ui, sk, "Condition", |ui| {
        let all = choices(&cond.test, ed.st);
        let names: Vec<String> = all.iter().map(|c| c.label().to_string()).collect();
        let mut i = all
            .iter()
            .position(|c| *c == Choice::of(&cond.test))
            .unwrap_or(0);
        if kit::dropdown(ui, sk, "cond-type", &mut i, &names, sk.n("editors_combo_w")).changed()
            && let Some(to) = all.get(i)
        {
            switch(&mut cond.test, ed.st, *to, waits);
        }
        let r = kit::checkbox(ui, sk, &mut cond.negate, "NOT (invert)", true);
        kit::tip(
            r,
            "Flip the result: the check counts as met when the thing is not there.",
        );
    });
    let small = sk.n("editors_small_w");
    match &mut cond.test {
        Test::Image(t) => {
            image_row(ui, ed, &mut t.image_path);
            if !t.image_path.trim().is_empty() {
                let path = t.image_path.trim().to_string();
                indented(ui, sk, |ui| {
                    super::preview::thumbnail(ui, sk, &mut ed.st.preview, &path);
                });
            }
            row(ui, sk, "Confidence", |ui| {
                dec(
                    ui,
                    sk,
                    &mut t.confidence,
                    (0.1, 1.0, 0.01, 2),
                    small,
                    "",
                    None,
                    "",
                );
                let req = ScreenRequest::TestMatch {
                    node: ed.id.to_string(),
                };
                let text = if ed.waiting(&req) {
                    "Testing…"
                } else {
                    "Test match"
                };
                let r = Button::new(text)
                    .icon(crate::ui::icons::lens)
                    .enabled(!ed.busy())
                    .tooltip("Grab the screen now and report how well this image matches")
                    .show(ui, sk);
                if r.clicked() {
                    ed.st.result = None;
                    ed.ask = Some(req);
                }
            });
            if let Some(r) = ed.st.result.clone() {
                indented(ui, sk, |ui| result(ui, sk, &r));
            }
            row(ui, sk, "Search area", |ui| {
                search_area(ui, ed, &mut t.region)
            });
            if waits {
                wait_up_to(ui, sk, &mut t.timeout_s, "image");
            }
        }
        Test::Text(t) => {
            row(ui, sk, "Text", |ui| {
                let w = ui.available_width();
                kit::text_field(ui, sk, &mut t.text, w, "e.g. Loading complete");
            });
            indented(ui, sk, |ui| {
                kit::checkbox(ui, sk, &mut t.case_sensitive, "Case sensitive", true);
                kit::checkbox(ui, sk, &mut t.fuzzy, "Fuzzy (tolerate OCR slips)", true);
                kit::checkbox(
                    ui,
                    sk,
                    &mut t.active_window,
                    "Only in the window in front",
                    true,
                );
            });
            if t.active_window {
                row(ui, sk, "Window title", |ui| {
                    let w = ui.available_width();
                    kit::text_field(ui, sk, &mut t.window_title, w, "optional, e.g. owner/repo");
                });
            }
            row(ui, sk, "Search area", |ui| {
                search_area(ui, ed, &mut t.region)
            });
            if waits {
                wait_up_to(ui, sk, &mut t.timeout_s, "text");
            }
        }
        Test::Pixel(t) => {
            row(ui, sk, "Position", |ui| {
                let w = sk.n("editors_num_w");
                kit::unit(ui, sk, "X");
                int(ui, sk, &mut t.x, 0.0, 32_000.0, w, "");
                kit::unit(ui, sk, "Y");
                int(ui, sk, &mut t.y, 0.0, 32_000.0, w, "");
                let req = ScreenRequest::PickColour {
                    node: ed.id.to_string(),
                };
                pick_button(
                    ui,
                    ed,
                    "Pick pixel",
                    req,
                    "Point at the target pixel: X, Y and colour are filled in for you.",
                );
            });
            colour_row(ui, sk, &mut t.color, &mut t.tolerance);
        }
        Test::Window(t) => {
            row(ui, sk, "Program", |ui| {
                let w = ui.available_width();
                kit::text_field(ui, sk, &mut t.program, w, "e.g. notepad.exe");
            });
            row(ui, sk, "Window kind", |ui| {
                let w = ui.available_width();
                kit::text_field(
                    ui,
                    sk,
                    &mut t.class,
                    w,
                    "optional, e.g. #32770 (a dialog box)",
                );
            });
            row(ui, sk, "Title", |ui| {
                let w = ui.available_width();
                kit::text_field(ui, sk, &mut t.title, w, "optional, e.g. owner/repo");
            });
            indented(ui, sk, |ui| {
                kit::checkbox(
                    ui,
                    sk,
                    &mut t.anywhere,
                    "Any window, not only the one in front (title only)",
                    true,
                );
                let can = t.anywhere && !t.title.trim().is_empty();
                kit::checkbox(
                    ui,
                    sk,
                    &mut t.bring_front,
                    "Bring that window to the front",
                    can,
                );
            });
            row(ui, sk, "Size", |ui| {
                let sizes = [
                    (None, "Any size"),
                    (Some(true), "Maximised"),
                    (Some(false), "Not maximised"),
                ];
                let names: Vec<String> = sizes.iter().map(|s| s.1.to_string()).collect();
                let mut i = sizes.iter().position(|s| s.0 == t.maximized).unwrap_or(0);
                if kit::dropdown(ui, sk, "cond-window-size", &mut i, &names, small).changed()
                    && let Some(s) = sizes.get(i)
                {
                    t.maximized = s.0;
                }
            });
            indented(ui, sk, |ui| {
                super::shell::hint(
                    ui,
                    sk,
                    "Holds while a window of this program is in front. Program names read                      the same in every Windows language, so this check never depends on                      what the window says.",
                )
            });
            if waits {
                wait_up_to(ui, sk, &mut t.timeout_s, "window");
            }
        }
        Test::Var { name, op, value } => {
            row(ui, sk, "Variable", |ui| {
                kit::text_field(ui, sk, name, sk.n("editors_combo_w"), "Variable name");
            });
            row(ui, sk, "Compare", |ui| {
                let ops = [
                    CmpOp::Eq,
                    CmpOp::Ne,
                    CmpOp::Lt,
                    CmpOp::Gt,
                    CmpOp::Le,
                    CmpOp::Ge,
                    CmpOp::Contains,
                ];
                let names: Vec<String> = ops.iter().map(|o| o.symbol().to_string()).collect();
                let mut i = ops.iter().position(|o| o == op).unwrap_or(0);
                if kit::dropdown(ui, sk, "cond-op", &mut i, &names, small).changed() {
                    *op = ops[i];
                }
                let w = ui.available_width();
                kit::text_field(ui, sk, value, w, "Value, or {name} of another variable");
            });
        }
        Test::Always => indented(ui, sk, |ui| {
            super::shell::hint(ui, sk, "No check: the condition always holds.")
        }),
        Test::Never => indented(ui, sk, |ui| {
            super::shell::hint(ui, sk, "No check: the condition never holds.")
        }),
    }
}
