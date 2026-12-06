// SPDX-License-Identifier: GPL-3.0-or-later
//! Node settings: one change across the whole script or
//! the selection. Each row has a box; only ticked rows are applied, and a
//! setting is changed only on the nodes that have it.

use super::shell::{self, Choice, hint};
use crate::app::App;
use crate::canvas::Canvas;
use crate::ui::icons;
use crate::ui::kit::{self, Skin};
use crate::ui::overlay::Overlay;
use egui::{Context, Id, Rect, Ui};
use macronaut_core::script::{ErrorMode, Kind, Script, Test};
use std::collections::BTreeSet;

/// The rows of the panel and what each is set to.
#[derive(Clone, Debug, PartialEq)]
pub struct Bulk {
    /// Apply to the selected nodes rather than all of them.
    pub selected_only: bool,
    /// Change "Delay before".
    pub delay_on: bool,
    /// Add to the delay rather than set it.
    pub delay_add: bool,
    /// The delay to set or add, in ms (may be negative when adding).
    pub delay_ms: f64,
    /// Change Wait durations.
    pub wait_on: bool,
    /// Scale the waits rather than set them.
    pub wait_scale: bool,
    /// The wait to set, in ms.
    pub wait_ms: f64,
    /// The factor to scale waits by.
    pub wait_factor: f64,
    /// Change "Give up looking after".
    pub timeout_on: bool,
    /// The time-out in seconds.
    pub timeout_s: f64,
    /// Change image match confidence.
    pub confidence_on: bool,
    /// The confidence, 0.1 to 1.
    pub confidence: f64,
    /// Change error handling.
    pub errors_on: bool,
    /// Retries.
    pub retries: u32,
    /// The pause between retries, in seconds.
    pub retry_delay_s: f64,
    /// Skip and continue rather than stop the run.
    pub skip: bool,
    /// The panel was open last frame; opening it again starts afresh.
    pub live: bool,
    /// What the last Apply had to say when it changed nothing.
    pub message: Option<(String, String)>,
}

impl Default for Bulk {
    fn default() -> Self {
        Bulk {
            selected_only: false,
            delay_on: false,
            delay_add: false,
            delay_ms: 0.0,
            wait_on: false,
            wait_scale: false,
            wait_ms: 500.0,
            wait_factor: 1.0,
            timeout_on: false,
            timeout_s: 5.0,
            confidence_on: false,
            confidence: 0.85,
            errors_on: false,
            retries: 0,
            retry_delay_s: 0.5,
            skip: false,
            live: false,
            message: None,
        }
    }
}

impl Bulk {
    /// Whether any row is ticked.
    pub fn any(&self) -> bool {
        self.delay_on || self.wait_on || self.timeout_on || self.confidence_on || self.errors_on
    }
}

/// The image and text checks of an If or a Loop.
fn tests_of(kind: &mut Kind) -> Option<&mut Test> {
    match kind {
        Kind::If(i) => Some(&mut i.condition.test),
        Kind::Loop(l) => Some(&mut l.condition.test),
        _ => None,
    }
}

/// Applies the ticked rows of `b` to the nodes in `only` (every node when
/// `None`) and returns how many nodes changed.
pub fn bulk_apply(script: &mut Script, only: Option<&BTreeSet<String>>, b: &Bulk) -> usize {
    let mut changed = 0;
    for node in script.nodes.iter_mut() {
        if only.is_some_and(|ids| !ids.contains(&node.id)) {
            continue;
        }
        let before = node.clone();
        let carries_delay = node.kind.delay_applies()
            && !matches!(node.kind, Kind::Start | Kind::Frame(_) | Kind::Reroute);
        if b.delay_on && carries_delay {
            let ms = if b.delay_add {
                node.delay_ms.round() + b.delay_ms.round()
            } else {
                b.delay_ms.round()
            };
            node.delay_ms = ms.max(0.0);
        }
        if b.wait_on
            && let Kind::Wait(w) = &mut node.kind
        {
            w.ms = if b.wait_scale {
                (w.ms * b.wait_factor).round().max(0.0)
            } else {
                b.wait_ms.round().max(0.0)
            };
        }
        if b.timeout_on {
            let t = b.timeout_s.round().max(0.0);
            match &mut node.kind {
                Kind::DetectImage(d) => d.target.timeout_s = t,
                Kind::DetectText(d) => d.target.timeout_s = t,
                Kind::DetectPixel(d) => d.target.timeout_s = t,
                k => match tests_of(k) {
                    Some(Test::Image(i)) => i.timeout_s = t,
                    Some(Test::Text(x)) => x.timeout_s = t,
                    _ => {}
                },
            }
        }
        if b.confidence_on {
            match &mut node.kind {
                Kind::DetectImage(d) => d.target.confidence = b.confidence,
                k => {
                    if let Some(Test::Image(i)) = tests_of(k) {
                        i.confidence = b.confidence;
                    }
                }
            }
        }
        if b.errors_on && node.kind.common().is_some() {
            let mut e = node.on_error.clone().unwrap_or_default();
            e.retries = b.retries;
            e.retry_delay_s = b.retry_delay_s.max(0.0);
            e.mode = if b.skip {
                ErrorMode::Skip
            } else {
                ErrorMode::Stop
            };
            node.on_error = Some(e);
        }
        if *node != before {
            changed += 1;
        }
    }
    changed
}

/// What an Apply that changed `n` nodes says.
pub fn result_text(n: usize) -> String {
    match n {
        0 => "Nothing to change — no node in range uses those settings.".into(),
        1 => "Updated 1 node.".into(),
        n => format!("Updated {n} nodes."),
    }
}

/// The Node settings panel over `bounds`.
pub fn show(app: &mut App, ctx: &Context, sk: Skin, id: Id, open: bool, bounds: Rect) {
    if open && !app.ui.editor.node_settings.live {
        let selected_only = !app.canvas.selected.is_empty();
        app.ui.editor.node_settings = Bulk {
            selected_only,
            live: true,
            ..Default::default()
        };
    }
    let all = Canvas::node_count(&app.script);
    let picked = app.canvas.selected.len();
    let b = &mut app.ui.editor.node_settings;
    let message = b.message.clone();
    let mut choice = None;
    let head = Some((icons::sliders as icons::Icon, sk.c("muted")));
    let out = shell::frame(
        ctx,
        sk,
        id,
        open,
        bounds,
        sk.n("editors_node_settings_w"),
        "Node settings",
        head,
        |ui| rows(ui, sk, b, all, picked),
        |ui| choice = shell::footer(ui, sk, message.as_ref(), "Apply"),
    );
    if !open {
        return;
    }
    if out.close && choice.is_none() {
        choice = Some(Choice::Cancel);
    }
    match choice {
        Some(Choice::Ok) => {
            let b = app.ui.editor.node_settings.clone();
            if !b.any() {
                app.ui.editor.node_settings.message = Some((
                    "Node settings".into(),
                    "No row was ticked, so nothing changed.".into(),
                ));
                return;
            }
            let only = b.selected_only.then(|| app.canvas.selected.clone());
            let n = bulk_apply(&mut app.script, only.as_ref(), &b);
            if n > 0 {
                app.dirty = true;
            }
            let now = ctx.input(|i| i.time);
            app.ui.toasts.push(&result_text(n), now);
            app.ui.editor.node_settings.live = false;
            app.ui.overlay = Overlay::None;
        }
        Some(Choice::Cancel) => {
            app.ui.editor.node_settings.live = false;
            app.ui.overlay = Overlay::None;
        }
        None => {}
    }
}

/// A ticked row: the box in its own column, then the controls, greyed out
/// until ticked, and the row's hint under it.
fn tick_row(
    ui: &mut Ui,
    sk: Skin,
    on: &mut bool,
    label: &str,
    help: &str,
    add: impl FnOnce(&mut Ui, bool),
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        let w = sk.n("editors_node_settings_check_w");
        let start = ui.cursor().min.x;
        kit::checkbox(ui, sk, on, label, true);
        let used = ui.cursor().min.x - start;
        ui.add_space((w - used).max(0.0));
        add(ui, *on);
    });
    ui.horizontal(|ui| {
        ui.add_space(sk.n("editors_node_settings_check_w") + sk.n("gap_s"));
        hint(ui, sk, help);
    });
}

/// The body: the scope and the five rows.
fn rows(ui: &mut Ui, sk: Skin, b: &mut Bulk, all: usize, picked: usize) {
    hint(
        ui,
        sk,
        "Tick a row to change it everywhere. Untouched rows are left exactly as they are.",
    );
    let combo = sk.n("editors_combo_w");
    let small = sk.n("editors_small_w");
    let field = sk.n("editors_dur_w");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        kit::field_label(ui, sk, "Apply to", sk.n("editors_node_settings_check_w"));
        let mut names = vec![format!("All nodes  ({all})")];
        if picked > 0 {
            names.push(format!("Selected nodes  ({picked})"));
        }
        let mut i = usize::from(b.selected_only && picked > 0);
        if kit::dropdown(ui, sk, "node-settings-scope", &mut i, &names, combo).changed() {
            b.selected_only = i == 1;
        }
    });
    kit::card(ui, sk, |ui| {
        ui.spacing_mut().item_spacing.y = sk.n("gap_xs");
        let set_add = ["set to".to_string(), "add".into()];
        tick_row(
            ui,
            sk,
            &mut b.delay_on,
            "Delay before",
            "0 clears it · skipped on Start and clicks, where it never fires",
            |ui, on| {
                ui.add_enabled_ui(on, |ui| {
                    let mut i = usize::from(b.delay_add);
                    if kit::dropdown(ui, sk, "node-settings-delay", &mut i, &set_add, small)
                        .changed()
                    {
                        b.delay_add = i == 1;
                    }
                    kit::NumberField::new(&mut b.delay_ms, -600_000.0, 600_000.0)
                        .step(50.0)
                        .width(field)
                        .enabled(on)
                        .show(ui, sk);
                    kit::unit(ui, sk, "ms");
                });
            },
        );
        let set_scale = ["set to".to_string(), "scale by".into()];
        tick_row(
            ui,
            sk,
            &mut b.wait_on,
            "Wait duration",
            "Wait steps only. The Speed control below the canvas scales these at run time instead.",
            |ui, on| {
                ui.add_enabled_ui(on, |ui| {
                    let mut i = usize::from(b.wait_scale);
                    if kit::dropdown(ui, sk, "node-settings-wait", &mut i, &set_scale, small)
                        .changed()
                    {
                        b.wait_scale = i == 1;
                    }
                    if b.wait_scale {
                        kit::NumberField::new(&mut b.wait_factor, 0.1, 20.0)
                            .step(0.1)
                            .decimals(1)
                            .suffix(" ×")
                            .width(field)
                            .enabled(on)
                            .show(ui, sk);
                    } else {
                        kit::NumberField::new(&mut b.wait_ms, 0.0, 3_600_000.0)
                            .step(50.0)
                            .width(field)
                            .enabled(on)
                            .show(ui, sk);
                        kit::unit(ui, sk, "ms");
                    }
                });
            },
        );
        tick_row(
            ui,
            sk,
            &mut b.timeout_on,
            "Give up looking after",
            "Every Detect step and every image/text check inside an If or Loop.",
            |ui, on| {
                kit::NumberField::new(&mut b.timeout_s, 0.0, 3600.0)
                    .width(field)
                    .enabled(on)
                    .show(ui, sk);
                kit::unit(ui, sk, "s");
            },
        );
        tick_row(
            ui,
            sk,
            &mut b.confidence_on,
            "Image match confidence",
            "Lower it when a script stops matching on a different screen or resolution.",
            |ui, on| {
                kit::NumberField::new(&mut b.confidence, 0.1, 1.0)
                    .step(0.01)
                    .decimals(2)
                    .width(field)
                    .enabled(on)
                    .show(ui, sk);
            },
        );
        tick_row(
            ui,
            sk,
            &mut b.errors_on,
            "Error handling",
            "Retries, the pause between them, and what to do if it still fails. Action nodes only.",
            |ui, on| {
                ui.add_enabled_ui(on, |ui| {
                    let mut r = b.retries as f64;
                    if kit::NumberField::new(&mut r, 0.0, 100.0)
                        .suffix(" ×")
                        .width(small * 0.7)
                        .enabled(on)
                        .show(ui, sk)
                        .changed()
                    {
                        b.retries = r as u32;
                    }
                    kit::NumberField::new(&mut b.retry_delay_s, 0.0, 60.0)
                        .step(0.1)
                        .decimals(1)
                        .suffix(" s")
                        .width(small * 0.7)
                        .enabled(on)
                        .show(ui, sk);
                    let modes = ["Stop the whole run".to_string(), "Skip & continue".into()];
                    let mut i = usize::from(b.skip);
                    if kit::dropdown(
                        ui,
                        sk,
                        "node-settings-mode",
                        &mut i,
                        &modes,
                        sk.n("editors_num_w") + small,
                    )
                    .changed()
                    {
                        b.skip = i == 1;
                    }
                });
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_core::script::{DetectImage, If, Node, Wait};

    fn script() -> Script {
        let mut s = Script::blank();
        s.add(
            Kind::Wait(Wait {
                ms: 400.0,
                ..Default::default()
            }),
            0.0,
            0.0,
        );
        s.add(Kind::DetectImage(DetectImage::default()), 0.0, 0.0);
        s.add(Kind::Click(Default::default()), 0.0, 0.0);
        let mut i = If::default();
        i.condition.test = Test::Image(Default::default());
        s.add(Kind::If(i), 0.0, 0.0);
        s
    }

    #[test]
    fn only_ticked_rows_change_and_only_where_they_apply() {
        let mut s = script();
        let b = Bulk {
            wait_on: true,
            wait_scale: true,
            wait_factor: 2.5,
            ..Default::default()
        };
        assert_eq!(bulk_apply(&mut s, None, &b), 1);
        assert!(matches!(&s.nodes[1].kind, Kind::Wait(w) if w.ms == 1000.0));

        let b = Bulk {
            timeout_on: true,
            timeout_s: 9.0,
            confidence_on: true,
            confidence: 0.7,
            ..Default::default()
        };
        assert_eq!(bulk_apply(&mut s, None, &b), 2, "the detect and the If");
        let Kind::If(i) = &s.nodes[4].kind else {
            panic!("not an If")
        };
        assert_eq!(
            i.condition.test,
            Test::Image(macronaut_core::script::ImageTarget {
                confidence: 0.7,
                timeout_s: 9.0,
                ..Default::default()
            })
        );
    }

    #[test]
    fn delays_skip_start_and_clicks_and_never_go_negative() {
        let mut s = script();
        let b = Bulk {
            delay_on: true,
            delay_ms: 300.0,
            ..Default::default()
        };
        // Wait, Detect and If; not Start, not the Click.
        assert_eq!(bulk_apply(&mut s, None, &b), 3);
        assert_eq!(s.nodes[0].delay_ms, 0.0);
        assert_eq!(s.nodes[3].delay_ms, 0.0);
        let b = Bulk {
            delay_on: true,
            delay_add: true,
            delay_ms: -1000.0,
            ..Default::default()
        };
        bulk_apply(&mut s, None, &b);
        assert!(s.nodes.iter().all(|n: &Node| n.delay_ms == 0.0));
    }

    #[test]
    fn error_handling_reaches_action_nodes_in_the_selection_only() {
        let mut s = script();
        let only: BTreeSet<String> = [s.nodes[3].id.clone(), s.nodes[4].id.clone()].into();
        let b = Bulk {
            errors_on: true,
            retries: 2,
            skip: true,
            ..Default::default()
        };
        assert_eq!(
            bulk_apply(&mut s, Some(&only), &b),
            1,
            "the Click; an If does not act"
        );
        assert_eq!(s.nodes[3].on_error.as_ref().map(|e| e.retries), Some(2));
        assert!(s.nodes[2].on_error.is_none());
    }

    #[test]
    fn the_result_reads_like_2_3_7() {
        assert_eq!(result_text(1), "Updated 1 node.");
        assert_eq!(result_text(4), "Updated 4 nodes.");
        assert!(result_text(0).starts_with("Nothing to change"));
    }
}
