// SPDX-License-Identifier: GPL-3.0-or-later
//! 5.9 Appearance: the nine themes as swatch cards, a family per row, painted in each theme's
//! own colours, and "Keep Macronaut above other windows".

use crate::app::App;
use crate::theme::Theme;
use crate::ui::kit::{self, Skin};
use egui::{Align2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Makes `key` the theme: the whole app restyles on the next frame and the
/// choice is remembered as the user's own.
pub fn choose_theme(app: &mut App, key: &str) {
    app.theme = key.to_string();
    app.settings.theme = key.to_string();
    app.settings.theme_chosen = true;
}

/// What each theme is, for its swatch's tooltip.
pub fn theme_blurb(key: &str) -> &'static str {
    match key {
        "cosmic" => "Cosmic is the default",
        "cosmic_deep" => "Cosmic, darker, for a dim room",
        "cosmic_soft" => "Cosmic, softer, with less contrast",
        "graphite" => "Graphite is a tight pro dark look",
        "graphite_deep" => "Graphite, almost black",
        "graphite_soft" => "Graphite, softer, with less contrast",
        "ember" => "Ember is warm charcoal with a copper accent",
        "ember_deep" => "Ember, darker, for a dim room",
        "ember_soft" => "Ember, softer, with less contrast",
        _ => "",
    }
}

/// Swatches per row: one family (the theme and its deep and soft cuts) per
/// row, in the design file's order.
const PER_ROW: usize = 3;

/// 5.9 Appearance: the swatches, then the window's one option.
pub fn appearance(app: &mut App, ui: &mut Ui, sk: Skin) {
    let gap = sk.n("gap_s");
    let cols = PER_ROW as f32;
    let w = ((ui.available_width() - gap * (cols - 1.0)) / cols).floor();
    let mut picked = None;
    ui.spacing_mut().item_spacing.y = gap;
    for row in sk.d.themes.chunks(PER_ROW) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for t in row {
                let r = swatch(ui, sk, t, w, t.key == app.theme);
                if kit::tip(r, theme_blurb(&t.key)).clicked() {
                    picked = Some(t.key.clone());
                }
            }
        });
    }
    if let Some(k) = picked {
        choose_theme(app, &k);
    }
    ui.add_space(sk.n("gap_s"));
    let r = kit::checkbox(
        ui,
        sk,
        &mut app.settings.always_on_top,
        "Keep Macronaut above other windows",
        true,
    );
    kit::tip(
        r,
        "Useful while automating something fullscreen — you can still see whether a script is running.",
    );
}

/// One theme's card: a miniature of the window in that theme's colours
/// (background, a panel with text lines, the accent and green buttons)
/// over its name. The chosen one carries an accent ring.
fn swatch(ui: &mut Ui, sk: Skin, t: &Theme, w: f32, chosen: bool) -> egui::Response {
    let h = sk.n("library_swatch_h");
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let hov = kit::hover_press(ui, sk, &resp).0;
    let p = ui.painter();
    let radius = sk.n("radius_control");
    let label_h = sk.n("library_swatch_label_h");
    let art = Rect::from_min_max(r.min, pos2(r.max.x, r.max.y - label_h));
    p.rect(
        art,
        radius,
        t.c("bg"),
        Stroke::new(1.0, t.c("border")),
        StrokeKind::Inside,
    );
    let inner = art.shrink(sk.n("gap_s"));
    let panel = Rect::from_min_max(
        inner.min,
        pos2(inner.min.x + inner.width() * 0.62, inner.max.y),
    );
    p.rect(
        panel,
        4.0,
        t.c("panel"),
        Stroke::new(1.0, t.c("border")),
        StrokeKind::Inside,
    );
    let line = |y: f32, frac: f32, c| {
        let a = pos2(panel.min.x + 6.0, panel.min.y + y);
        p.line_segment(
            [a, pos2(a.x + (panel.width() - 12.0) * frac, a.y)],
            Stroke::new(3.0, c),
        );
    };
    line(9.0, 0.8, t.c("text"));
    line(17.0, 0.55, t.c("muted"));
    line(25.0, 0.7, t.c("muted"));
    let bx = panel.max.x + sk.n("gap_xs");
    let bw = inner.max.x - bx;
    let bh = (inner.height() - sk.n("gap_xs")) / 2.0;
    p.rect_filled(
        Rect::from_min_size(pos2(bx, inner.min.y), vec2(bw, bh)),
        3.0,
        t.c("accent"),
    );
    p.rect_filled(
        Rect::from_min_size(pos2(bx, inner.min.y + bh + sk.n("gap_xs")), vec2(bw, bh)),
        3.0,
        t.c("green"),
    );
    let font = if chosen {
        sk.bold(sk.n("font_control"))
    } else {
        sk.font(sk.n("font_control"))
    };
    p.text(
        pos2(r.center().x, r.max.y - label_h / 2.0 + 1.0),
        Align2::CENTER_CENTER,
        &t.label,
        font,
        if chosen { sk.c("text") } else { sk.c("muted") },
    );
    let ring = if chosen {
        Stroke::new(2.0, sk.c("accent"))
    } else {
        Stroke::new(1.0, kit::fade(sk.c("accent"), hov * sk.n("hover_border")))
    };
    p.rect_stroke(art.expand(2.0), radius + 2.0, ring, StrokeKind::Inside);
    kit::focus_ring(ui, sk, &resp, radius);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Design;
    use macronaut_shell::settings::{DEFAULT_THEME, VALID_THEMES};

    #[test]
    fn the_picker_offers_exactly_the_themes_a_settings_file_may_name() {
        let d = Design::load().unwrap();
        let keys: Vec<&str> = d.themes.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, VALID_THEMES);
        assert_eq!(d.default_theme, DEFAULT_THEME);
        for k in keys {
            assert!(!theme_blurb(k).is_empty(), "{k} has no tooltip");
        }
    }
}
