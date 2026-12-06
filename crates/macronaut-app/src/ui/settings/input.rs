// SPDX-License-Identifier: GPL-3.0-or-later
//! The groups about input: Click region, Auto-pause on focus loss, Key
//! blacklist, Pointer movement and Typing defaults. Each change goes
//! straight into the settings.

use super::{SettingsRequest, enabled_if, group, row};
use crate::app::App;
use crate::ui::kit::{self, Button, NumberField, Skin};
use egui::{Sense, Ui, vec2};

/// An integer setting through a number field; true when it changed.
fn int_field(ui: &mut Ui, sk: Skin, v: &mut i64, lo: f64, hi: f64, step: f64, w: f32) -> bool {
    let mut f = *v as f64;
    let changed = NumberField::new(&mut f, lo, hi)
        .step(step)
        .width(w)
        .show(ui, sk)
        .changed();
    if changed {
        *v = f.round() as i64;
    }
    changed
}

/// An axis letter before a region field, in a fixed column so the X and
/// W fields (and Y and H) line up.
fn axis(ui: &mut Ui, sk: Skin, letter: &str) {
    kit::field_label(ui, sk, letter, sk.n("gap_l"));
}

/// 5.4 Click region · advanced.
pub fn region(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(
        app,
        ui,
        sk,
        "Click region",
        Some("advanced"),
        Some(
            "Keep every click inside a rectangle on screen, even in cursor-follow mode. Useful to avoid clicking outside a game or app window.",
        ),
        |app, ui| {
            let s = &mut app.settings;
            kit::checkbox(
                ui,
                sk,
                &mut s.use_region,
                "Keep clicks inside a region",
                true,
            );
            let on = s.use_region;
            let w = sk.n("library_region_field_w");
            enabled_if(ui, sk, on, |ui| {
                row(ui, sk, "Top-left", |ui| {
                    axis(ui, sk, "X");
                    int_field(ui, sk, &mut s.region_x, -32000.0, 32000.0, 1.0, w);
                    axis(ui, sk, "Y");
                    int_field(ui, sk, &mut s.region_y, -32000.0, 32000.0, 1.0, w);
                });
                row(ui, sk, "Size", |ui| {
                    axis(ui, sk, "W");
                    int_field(ui, sk, &mut s.region_w, 1.0, 32000.0, 1.0, w);
                    axis(ui, sk, "H");
                    int_field(ui, sk, &mut s.region_h, 1.0, 32000.0, 1.0, w);
                });
            });
            let pick = row(ui, sk, "", |ui| {
                Button::new("Select region on screen…")
                    .tooltip("Drag a rectangle to set the region")
                    .show(ui, sk)
                    .clicked()
            });
            if pick {
                app.ui.settings_request = Some(SettingsRequest::PickRegion);
            }
        },
    );
}

/// 5.5 Auto-pause on focus loss.
pub fn pause(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(
        app,
        ui,
        sk,
        "Auto-pause on focus loss",
        None,
        Some(
            "Automatically pause clicking whenever your chosen window isn’t the active one — so it won’t click on your desktop by mistake.",
        ),
        |app, ui| {
            let s = &mut app.settings;
            kit::checkbox(
                ui,
                sk,
                &mut s.pause_on_focus_loss,
                "Pause when the target window isn’t focused",
                true,
            );
            let on = s.pause_on_focus_loss;
            enabled_if(ui, sk, on, |ui| {
                row(ui, sk, "Window title contains", |ui| {
                    let w = ui.available_width();
                    kit::text_field(ui, sk, &mut s.focus_window_title, w, "e.g. Notepad");
                });
            });
        },
    );
}

/// The key a blacklist entry becomes: trimmed and lower-cased; `None` when
/// empty or already listed.
pub fn blacklist_entry(list: &[String], typed: &str) -> Option<String> {
    let k = typed.trim().to_lowercase();
    (!k.is_empty() && !list.contains(&k)).then_some(k)
}

/// 5.6 Key blacklist · advanced.
pub fn blacklist(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(
        app,
        ui,
        sk,
        "Key blacklist",
        Some("advanced"),
        Some(
            "A safety net: any key listed here will never be sent by scripts or keystroke automation (e.g. block Win or Alt+F4).",
        ),
        |app, ui| {
            let page = &mut app.ui.settings_page;
            let list = &mut app.settings.keystroke_blacklist;
            let row_h = sk.n("library_blacklist_row_h");
            let h = row_h * sk.n("settings2_list_rows") + 2.0 * sk.n("gap_xs");
            let frame = egui::Frame::new()
                .fill(sk.c("input_bg"))
                .stroke(egui::Stroke::new(1.0, sk.c("border")))
                .corner_radius(sk.n("radius_control"))
                .inner_margin(sk.n("gap_xs"));
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(h - 2.0 * sk.n("gap_xs"));
                if list.is_empty() {
                    ui.add_space(sk.n("gap_xs"));
                    ui.label(
                        egui::RichText::new("No keys are blocked.")
                            .font(sk.font(sk.n("font_body")))
                            .color(sk.c("muted")),
                    );
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt("blacklist")
                    .max_height(h - 2.0 * sk.n("gap_xs"))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (i, k) in list.iter().enumerate() {
                            let w = ui.available_width();
                            let (r, resp) = ui.allocate_exact_size(vec2(w, row_h), Sense::click());
                            let chosen = page.blacklist_selected == Some(i);
                            if chosen || resp.hovered() {
                                let c = if chosen {
                                    sk.c("sel_bg")
                                } else {
                                    sk.c("hover")
                                };
                                ui.painter().rect_filled(r, sk.n("radius_control") - 2.0, c);
                            }
                            ui.painter().text(
                                r.left_center() + vec2(sk.n("gap_s"), 0.0),
                                egui::Align2::LEFT_CENTER,
                                crate::app::fmt_hotkey(k),
                                sk.font(sk.n("font_control")),
                                sk.c("text"),
                            );
                            if resp.clicked() {
                                page.blacklist_selected = Some(i);
                            }
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = sk.n("gap_s");
                let w = ui.available_width() - sk.n("library_blacklist_buttons_w");
                // In a scope so the buttons keep their full gap after the field.
                let field = ui
                    .scope(|ui| {
                        kit::text_field(
                            ui,
                            sk,
                            &mut page.blacklist_input,
                            w,
                            "key name, e.g. f4 or win",
                        )
                    })
                    .inner;
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if Button::new("Add")
                    .tooltip("Block this key")
                    .show(ui, sk)
                    .clicked()
                    || enter
                {
                    if let Some(k) = blacklist_entry(list, &page.blacklist_input) {
                        list.push(k);
                    }
                    page.blacklist_input.clear();
                }
                let can_remove = page.blacklist_selected.is_some_and(|i| i < list.len());
                if Button::new("Remove")
                    .tooltip("Unblock the selected key")
                    .enabled(can_remove)
                    .show(ui, sk)
                    .clicked()
                    && let Some(i) = page.blacklist_selected.take()
                    && i < list.len()
                {
                    list.remove(i);
                }
            });
        },
    );
}

/// The pointer tooltip of 2.3.7.
const SMOOTH_TIP: &str = "Clicks, moves, drags and “click what you found” steps travel to their target the way a hand would, accelerating away and slowing onto it.\n\nSome targets need this: a program reads the cursor once per frame and works out what happened from where it has been, so a pointer that appears on a button having never approached it can leave hover effects unfired and menus unopened — and the click then does nothing.\n\nTurn it off for the fastest possible clicking on targets that don't care.";

/// 5.7 Pointer movement.
pub fn pointer(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(
        app,
        ui,
        sk,
        "Pointer movement",
        None,
        Some(
            "How the cursor gets to the place a step clicks — a glide across the screen, or straight there in one jump.

Human mode (in the auto-clicker) also bows the path slightly and adds a pixel of tremor.",
        ),
        |app, ui| {
            let s = &mut app.settings;
            let r = kit::checkbox(
                ui,
                sk,
                &mut s.smooth_mouse,
                "Move the cursor to the target instead of jumping",
                true,
            );
            kit::tip(r, SMOOTH_TIP);
            let on = s.smooth_mouse;
            enabled_if(ui, sk, on, |ui| {
                row(ui, sk, "Travel speed", |ui| {
                    let mut v = s.mouse_travel_pps as f64;
                    if NumberField::new(&mut v, 200.0, 40000.0)
                    .step(250.0)
                    .width(sk.n("library_number_w"))
                    .tooltip("How fast the cursor travels. Every glide still takes at least 40 ms and never more than 1.5 s, so a nudge is still a movement and crossing a large desktop is not a pause.")
                    .show(ui, sk)
                    .changed()
                {
                    s.mouse_travel_pps = v.round() as i64;
                }
                    kit::unit(ui, sk, "px/s");
                });
            });
        },
    );
}

/// The input backends: the settings value and the label.
pub const BACKENDS: [(&str, &str); 3] = [
    ("pynput", "Standard"),
    ("sendinput", "SendInput scancodes — raw-input games"),
    (
        "interception",
        "Interception driver — games that block injection",
    ),
];

/// The backend dropdown's labels; the driver's says when it is missing.
pub fn backend_labels(installed: bool) -> Vec<String> {
    BACKENDS
        .iter()
        .map(|(k, l)| {
            if *k == "interception" && !installed {
                format!("{l}  (driver not installed)")
            } else {
                (*l).to_string()
            }
        })
        .collect()
}

/// The first option of the layout dropdown.
pub fn layout_label(family: Option<&str>) -> String {
    match family {
        Some(f) => format!("{f} — this keyboard"),
        None => "This keyboard's layout".into(),
    }
}

/// 5.8 Typing defaults.
pub fn typing(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(app, ui, sk, "Typing defaults", None, None, |app, ui| {
        let facts = app.ui.settings_page.facts.clone();
        let s = &mut app.settings;
        let w = sk.n("library_number_w");
        row(ui, sk, "Typing speed", |ui| {
            NumberField::new(&mut s.typing_speed_cps, 0.5, 200.0)
                .step(0.5)
                .decimals(1)
                .width(w)
                .tooltip("Macronaut types up to about 200 characters a second.\nEach key is held long enough for a game to see it, which is what sets that ceiling.")
                .show(ui, sk);
            kit::unit(ui, sk, "chars/s");
        });
        row(ui, sk, "Gap between keys", |ui| {
            int_field(ui, sk, &mut s.keystroke_interval_ms, 0.0, 10000.0, 1.0, w);
            kit::unit(ui, sk, "ms");
        });
        row(ui, sk, "Input backend", |ui| {
            let labels = backend_labels(facts.interception_installed);
            let mut which = BACKENDS
                .iter()
                .position(|(k, _)| *k == s.input_backend)
                .unwrap_or(0);
            let w = ui.available_width();
            let r = kit::dropdown(ui, sk, "input-backend", &mut which, &labels, w);
            if r.changed()
                && let Some((k, _)) = BACKENDS.get(which)
            {
                s.input_backend = (*k).to_string();
            }
            kit::tip(
                r,
                "How clicks and keys are sent. Games that ignore automation usually need SendInput scancodes or the Interception driver.\n\nInterception addresses the mouse and the keyboard as separate devices — identify each once, or input can silently go nowhere.",
            );
        });
        row(ui, sk, "Key hold time", |ui| {
            let r = ui
                .scope(|ui| int_field(ui, sk, &mut s.key_hold_ms, 0.0, 2000.0, 1.0, w))
                .response;
            kit::tip(
                r,
                "How long a tapped key stays pressed. Games sample input once per frame and miss instant taps — 40–100 ms is reliable.",
            );
            kit::unit(ui, sk, "ms");
        });
        let qwerty = facts
            .layout_family
            .as_deref()
            .is_none_or(|f| f.eq_ignore_ascii_case("QWERTY"));
        row(ui, sk, "Typing layout", |ui| {
            let labels = vec![
                layout_label(facts.layout_family.as_deref()),
                "QWERTY (US)".to_string(),
            ];
            let mut which = usize::from(s.type_key_positions == "us");
            let w = ui.available_width();
            let tip = if qwerty {
                "This keyboard is already QWERTY, so both options send the same keys. Nothing to choose."
            } else {
                "Which keyboard the target believes it is reading.\n\nA key press carries a position, not a letter — which letter it becomes is decided by whoever receives it. Windows apps ask your layout and get it right. Some games ignore layouts and read every key through a US table, so the key you know as “a” arrives as “q”. Switch to QWERTY (US) for those.\n\nAffects Type Text on the SendInput and Interception backends."
            };
            let r = enabled_if(ui, sk, !qwerty, |ui| {
                kit::dropdown(ui, sk, "typing-layout", &mut which, &labels, w)
            });
            if r.changed() {
                s.type_key_positions = if which == 1 { "us" } else { "layout" }.into();
            }
            kit::tip(r, tip);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blacklist_takes_each_key_once_in_lower_case() {
        let list = vec!["f4".to_string()];
        assert_eq!(blacklist_entry(&list, "  Win "), Some("win".into()));
        assert_eq!(blacklist_entry(&list, "F4"), None);
        assert_eq!(blacklist_entry(&list, "   "), None);
    }

    #[test]
    fn the_typing_labels_follow_the_machine() {
        assert_eq!(layout_label(Some("AZERTY")), "AZERTY — this keyboard");
        assert_eq!(layout_label(None), "This keyboard's layout");
        assert!(backend_labels(false)[2].ends_with("  (driver not installed)"));
        assert!(!backend_labels(true)[2].contains("not installed"));
    }
}
