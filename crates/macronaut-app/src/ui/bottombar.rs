// SPDX-License-Identifier: GPL-3.0-or-later
//! The bottom bar: playback speed on the left (four presets and a field),
//! Fit, Node settings, Library, Save and Clear on the right.

use crate::app::App;
use crate::ui::icons;
use crate::ui::kit::{self, Button, Chip, NumberField, Skin, Tone};
use crate::ui::overlay::{Confirm, Overlay};
use egui::{Align, Layout, Rect, Ui, UiBuilder};

/// The label of a speed preset ("0.5×", "1×").
pub fn chip_label(mult: f32) -> String {
    let s = format!("{mult}");
    format!("{}×", s.trim_end_matches(".0"))
}

/// The preset that matches `speed`, if any.
pub fn chip_for(speed: f64, chips: &[f32]) -> Option<usize> {
    chips.iter().position(|c| (*c as f64 - speed).abs() < 1e-6)
}

/// Draws the bar into `rect`.
pub fn show(app: &mut App, ui: &mut Ui, sk: Skin, rect: Rect) {
    let mut left = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    left.spacing_mut().item_spacing.x = sk.n("gap_s");
    kit::unit(&mut left, sk, "Speed");
    left.add_space(sk.n("gap_xs"));
    let chips = sk.d.speed_chips.clone();
    let chosen = chip_for(app.speed, &chips);
    for (i, mult) in chips.iter().enumerate() {
        let label = chip_label(*mult);
        let r = Chip::new(&label)
            .selected(chosen == Some(i))
            .width(sk.n("speed_chip_w"))
            .show(&mut left, sk);
        if r.clicked() {
            app.speed = *mult as f64;
        }
    }
    NumberField::new(
        &mut app.speed,
        sk.n("speed_min") as f64,
        sk.n("speed_max") as f64,
    )
    .step(sk.n("speed_step") as f64)
    .decimals(1)
    .suffix("×")
    .width(sk.n("speed_field_w"))
    .tooltip(
        "Custom playback speed (2× = twice as fast). Click to type a value, or use the wheel or the arrow keys.",
    )
    .show(&mut left, sk);

    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    right.spacing_mut().item_spacing.x = sk.n("gap_s");
    let now = ui.input(|i| i.time);
    let clear = Button::new("Clear")
        .tone(Tone::Danger)
        .icon(icons::trash)
        .tooltip("Remove all nodes")
        .show(&mut right, sk);
    // The guide's Clear step points here (`ui::clear_hint`).
    app.ui.clear_rect = Some(clear.rect);
    if clear.clicked() && can_clear(app) {
        app.open(Overlay::Confirm(Confirm::clear_script()));
    }
    if Button::new("Save")
        .icon(icons::save)
        .tooltip("Save this script")
        .show(&mut right, sk)
        .clicked()
    {
        app.save(now);
    }
    if Button::new("Library")
        .icon(icons::folder)
        .tooltip("Browse and merge your saved scripts")
        .show(&mut right, sk)
        .clicked()
    {
        app.open(Overlay::Library);
    }
    if Button::new("Node settings")
        .icon(icons::sliders)
        .tooltip("Change delays, detection timeouts, match confidence and error handling across the whole script at once")
        .show(&mut right, sk)
        .clicked()
    {
        app.open(Overlay::NodeSettings);
    }
    if Button::new("Fit")
        .icon(icons::fit)
        .tooltip("Fit the whole script in view")
        .show(&mut right, sk)
        .clicked()
    {
        app.canvas.fit_next_frame();
    }
}

/// Clear asks only when there is more than Start to clear.
fn can_clear(app: &App) -> bool {
    app.script.nodes.len() > 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_presets_read_like_2_3_7() {
        let labels: Vec<String> = [0.5, 1.0, 2.0, 5.0]
            .iter()
            .map(|m| chip_label(*m))
            .collect();
        assert_eq!(labels, ["0.5×", "1×", "2×", "5×"]);
    }

    #[test]
    fn a_preset_lights_only_at_its_exact_speed() {
        let chips = [0.5, 1.0, 2.0, 5.0];
        assert_eq!(chip_for(1.0, &chips), Some(1));
        assert_eq!(chip_for(5.0, &chips), Some(3));
        assert_eq!(chip_for(1.1, &chips), None);
        assert_eq!(chip_for(0.1 + 0.4, &chips), Some(0));
    }

    #[test]
    fn the_design_file_has_the_four_presets() {
        let d = crate::theme::Design::load().unwrap();
        assert_eq!(d.speed_chips, [0.5, 1.0, 2.0, 5.0]);
    }

    #[test]
    fn clear_asks_2_3_7s_question_and_leaves_start_at_its_place() {
        let d = crate::theme::Design::load().unwrap();
        let mut app = App::new(d, macronaut_core::script::Script::blank(), "test");
        assert!(!can_clear(&app), "only Start: nothing to ask");
        app.script
            .add(macronaut_core::script::Kind::End, 300.0, 0.0);
        assert!(can_clear(&app));
        let q = Confirm::clear_script();
        assert_eq!(
            (
                q.title.as_str(),
                q.message.as_str(),
                q.yes.as_str(),
                q.no.as_str()
            ),
            ("Clear Script", "Delete all nodes?", "Yes", "No")
        );
        app.clear_script();
        assert_eq!(app.script.nodes.len(), 1);
        assert_eq!(app.script.nodes[0].pos, [-280.0, -20.0]);
    }
}
