// SPDX-License-Identifier: GPL-3.0-or-later
//! 5.9 Appearance: the nine themes as swatch cards, a family per row, painted in each theme's
//! own colours, and "Keep Macronaut above other windows". Graphite is the
//! default; the Cosmic family (shown as "Legacy Macronaut") is the
//! "Legacy" look, locked until the user
//! sends feedback or a bug report once.

use crate::app::App;
use crate::theme::Theme;
use crate::ui::icons;
use crate::ui::kit::{self, Skin};
use egui::{Align, Align2, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use macronaut_shell::settings::is_legacy_theme;

/// The heading over the Cosmic family.
pub const LEGACY_LABEL: &str = "Legacy";
/// The line under the locked Cosmic family.
pub const LOCKED_LINE: &str = "Unlocks when you send feedback or report a bug";

/// Whether `key` is locked for this user.
pub fn locked(app: &App, key: &str) -> bool {
    is_legacy_theme(key) && !app.settings.legacy_unlocked
}

/// Makes `key` the theme: the whole app restyles on the next frame and the
/// choice is remembered as the user's own. A locked Legacy theme is
/// refused (`false`).
pub fn choose_theme(app: &mut App, key: &str) -> bool {
    if locked(app, key) {
        return false;
    }
    app.theme = key.to_string();
    app.settings.theme = key.to_string();
    app.settings.theme_chosen = true;
    true
}

/// What each theme is, for its swatch's tooltip.
pub fn theme_blurb(key: &str) -> &'static str {
    match key {
        "cosmic" => "Legacy Macronaut, the original look",
        "cosmic_deep" => "Legacy Macronaut, darker, for a dim room",
        "cosmic_soft" => "Legacy Macronaut, softer, with less contrast",
        "graphite" => "Graphite is the default: a tight pro dark look",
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
        let legacy = row.iter().any(|t| is_legacy_theme(&t.key));
        let row_locked = legacy && !app.settings.legacy_unlocked;
        if legacy {
            ui.add_space(gap);
            ui.label(
                RichText::new(LEGACY_LABEL.to_uppercase())
                    .font(sk.font(sk.n("font_body")))
                    .color(sk.c("muted"))
                    .extra_letter_spacing(1.0),
            );
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for t in row {
                let lock = locked(app, &t.key);
                let r = swatch(ui, sk, t, w, t.key == app.theme, lock);
                let tip = if lock {
                    LOCKED_LINE
                } else {
                    theme_blurb(&t.key)
                };
                if kit::tip(r, tip).clicked() && !lock {
                    picked = Some(t.key.clone());
                }
            }
        });
        if row_locked {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), sk.n("control_h") * 0.8),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = sk.n("gap_s");
                    let s = sk.n("font_body");
                    let (r, _) = ui.allocate_exact_size(vec2(s, s), Sense::hover());
                    icons::lock(ui.painter(), r, sk.c("muted"));
                    ui.label(
                        RichText::new(LOCKED_LINE)
                            .font(sk.font(sk.n("font_body")))
                            .color(sk.c("muted")),
                    );
                },
            );
        }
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
fn swatch(ui: &mut Ui, sk: Skin, t: &Theme, w: f32, chosen: bool, lock: bool) -> egui::Response {
    let h = sk.n("library_swatch_h");
    let (r, resp) = ui.allocate_exact_size(
        vec2(w, h),
        if lock { Sense::hover() } else { Sense::click() },
    );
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
    if lock {
        // Dimmed under the picker's own panel colour, with a lock on top.
        p.rect_filled(r, radius, kit::fade(sk.c("panel"), 0.62));
        let s = sk.n("icon");
        let badge = Rect::from_center_size(art.center(), vec2(s + 12.0, s + 12.0));
        p.circle(
            badge.center(),
            badge.width() / 2.0,
            sk.c("panel2"),
            Stroke::new(1.0, sk.c("border")),
        );
        icons::lock(
            p,
            Rect::from_center_size(badge.center(), vec2(s, s)),
            sk.c("text"),
        );
        return resp;
    }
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

    fn app() -> App {
        App::new(Design::load().unwrap(), crate::demo::script(), "t")
    }

    #[test]
    fn graphite_is_the_default_and_first_in_the_picker() {
        let d = Design::load().unwrap();
        assert_eq!(d.default_theme, "graphite");
        assert_eq!(d.themes[0].key, "graphite");
        assert_eq!(app().theme, "graphite", "a fresh app opens on Graphite");
        let legacy: Vec<&str> = d.themes[6..].iter().map(|t| t.key.as_str()).collect();
        assert_eq!(
            legacy,
            ["cosmic", "cosmic_deep", "cosmic_soft"],
            "Legacy last"
        );
    }

    #[test]
    fn the_legacy_family_is_called_legacy_macronaut_by_its_old_keys() {
        let d = Design::load().unwrap();
        let label = |k: &str| d.themes.iter().find(|t| t.key == k).unwrap().label.clone();
        assert_eq!(label("cosmic"), "Legacy Macronaut");
        assert_eq!(label("cosmic_deep"), "Legacy Macronaut Deep");
        assert_eq!(label("cosmic_soft"), "Legacy Macronaut Soft");
        for t in &d.themes {
            assert!(!t.label.contains("Cosmic"), "{}", t.key);
            assert!(!theme_blurb(&t.key).contains("Cosmic"), "{}", t.key);
        }
        // A settings file that chose the old look keeps it.
        let mut a = app();
        a.settings.legacy_unlocked = true;
        assert!(choose_theme(&mut a, "cosmic_deep"));
        assert_eq!(a.settings.theme, "cosmic_deep");
    }

    #[test]
    fn the_legacy_family_is_locked_until_feedback_is_sent() {
        let mut a = app();
        for shade in ["cosmic", "cosmic_deep", "cosmic_soft"] {
            assert!(locked(&a, shade));
            assert!(!choose_theme(&mut a, shade), "{shade} is locked");
            assert_eq!(a.theme, "graphite");
        }
        assert!(choose_theme(&mut a, "ember"), "other looks stay open");
        assert!(!a.settings.legacy_unlocked);
    }

    #[test]
    fn a_sent_feedback_unlocks_legacy_and_says_so() {
        let mut a = app();
        crate::ui::feedback::open(&mut a);
        a.ui.feedback.as_mut().unwrap().text = "a bug".into();
        crate::ui::feedback::on_sent(&mut a, Err("down".into()));
        assert!(!a.settings.legacy_unlocked, "a failed send unlocks nothing");
        crate::ui::feedback::on_sent(&mut a, Ok(()));
        assert!(a.settings.legacy_unlocked);
        assert!(a.ui.feedback.as_ref().unwrap().unlocked_now);
        assert!(choose_theme(&mut a, "cosmic_deep"));
        assert_eq!(a.settings.theme, "cosmic_deep");
        // The next send has nothing new to unlock.
        crate::ui::feedback::on_sent(&mut a, Ok(()));
        assert!(!a.ui.feedback.as_ref().unwrap().unlocked_now);
    }

    #[test]
    fn an_old_cosmic_user_opens_on_graphite_with_legacy_open() {
        let mut a = app();
        a.settings = macronaut_shell::settings::Settings::from_text(
            r#"{"theme":"cosmic_soft","theme_chosen":true}"#,
        );
        crate::store::app_from_settings(&mut a);
        assert_eq!(a.theme, "graphite_soft", "moved once, shade kept");
        assert!(!locked(&a, "cosmic"), "can switch back without feedback");
        assert!(choose_theme(&mut a, "cosmic_soft"));
    }

    #[test]
    fn a_user_who_picked_cosmic_after_the_move_keeps_it() {
        let mut a = app();
        a.settings = macronaut_shell::settings::Settings::from_text(
            r#"{"theme":"cosmic_soft","theme_chosen":true,"graphite_migrated":true}"#,
        );
        crate::store::app_from_settings(&mut a);
        assert_eq!(a.theme, "cosmic_soft");
        assert!(!locked(&a, "cosmic"));
    }
}
