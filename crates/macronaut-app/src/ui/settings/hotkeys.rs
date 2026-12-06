// SPDX-License-Identifier: GPL-3.0-or-later
//! The three groups with an Apply button: Hotkeys, Script launcher keys
//! and Failsafe. Applying stores the keys and raises `hotkeys_changed`; the
//! hotkey lane registers them with Windows.

use super::capture::Capture;
use super::{CaptureTarget, group, hint, hotkeys_changed, note, problem, row, row_tip};
use crate::app::{App, fmt_hotkey};
use crate::ui::icons;
use crate::ui::kit::{self, Button, Skin, Tone};
use egui::Ui;
use macronaut_shell::settings::{Settings, StrMap, canonical_hotkey};

/// The F13–F24 hint under the launcher rows.
pub const LAUNCHER_HINT: &str = "F13–F24 are the safest keys to bind: no application uses them, so they can never collide with something you meant to type. Macro keys (G1, G2…) usually need remapping in your keyboard's own software first — many send an ordinary key such as “1”, which Windows cannot tell apart from the real one.";

/// What the launcher rows say when a key has a problem, in 2.3.7's
/// words; `Ok` holds the bindings to store, in row order. Half-filled rows
/// are skipped. Keys are compared in settings form, lower case.
pub fn validate_launchers(
    rows: &[(String, String)],
    start: &str,
    trigger: &str,
    panic: &str,
) -> Result<Vec<(String, String)>, Vec<String>> {
    let reserved: Vec<(String, &str)> = [
        (start, "Start/Stop"),
        (trigger, "the extra trigger key"),
        (panic, "the panic key"),
    ]
    .iter()
    .map(|(k, what)| (k.trim().to_lowercase(), *what))
    .filter(|(k, _)| !k.is_empty())
    .collect();
    let mut out: Vec<(String, String)> = Vec::new();
    let mut problems = Vec::new();
    for (key, script) in rows {
        let hk = key.trim().to_lowercase();
        let name = script.trim();
        if hk.is_empty() || name.is_empty() {
            continue;
        }
        if let Some((_, what)) = reserved.iter().find(|(k, _)| *k == hk) {
            problems.push(format!("{} is already {what}.", fmt_hotkey(&hk)));
        } else if out.iter().any(|(k, _)| *k == hk) {
            problems.push(format!("{} is bound twice.", fmt_hotkey(&hk)));
        } else if hk.chars().count() == 1 {
            problems.push(format!(
                "{} is a single character — it would fire every time you type it. Use a function key or add a modifier.",
                fmt_hotkey(&hk)
            ));
        } else {
            out.push((hk, name.to_string()));
        }
    }
    if problems.is_empty() {
        Ok(out)
    } else {
        Err(problems)
    }
}

/// A key field with its Capture… button.
fn key_field(
    app: &mut App,
    ui: &mut Ui,
    sk: Skin,
    target: CaptureTarget,
    width: f32,
    placeholder: &str,
    tip: &str,
) {
    let page = &mut app.ui.settings_page;
    let text = match target {
        CaptureTarget::Start => &mut page.start,
        CaptureTarget::Trigger => &mut page.trigger,
        CaptureTarget::Panic => &mut page.failsafe.panic,
        CaptureTarget::Launcher(i) => match page.launchers.get_mut(i) {
            Some(r) => &mut r.0,
            None => return,
        },
    };
    // In a scope so the next control keeps its full gap: the field's inner
    // editor would otherwise leave the cursor short of the frame's edge.
    ui.scope(|ui| kit::text_field(ui, sk, text, width, placeholder));
    if Button::new("Capture…").tooltip(tip).show(ui, sk).clicked() {
        page.capture = Some(Capture {
            target,
            keys: String::new(),
        });
    }
}

/// Puts a finished capture into its field (on OK, when something was
/// pressed) and closes the dialog.
pub fn finish_capture(app: &mut App, keep: bool) {
    let page = &mut app.ui.settings_page;
    let Some(cap) = page.capture.take() else {
        return;
    };
    if !keep || cap.keys.is_empty() {
        return;
    }
    match cap.target {
        CaptureTarget::Start => page.start = cap.keys,
        CaptureTarget::Trigger => page.trigger = cap.keys,
        CaptureTarget::Panic => page.failsafe.panic = cap.keys,
        CaptureTarget::Launcher(i) => {
            if let Some(r) = page.launchers.get_mut(i) {
                r.0 = cap.keys;
            }
        }
    }
}

/// 5.1 Hotkeys.
pub fn hotkeys(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(
        app,
        ui,
        sk,
        "Hotkeys",
        None,
        Some(
            "Keyboard shortcuts that start and stop automation even when the app is in the background. Click “Capture…”, then press the key you want.",
        ),
        |app, ui| {
            let w = sk.n("library_key_field_w");
            row(ui, sk, "Start / Stop", |ui| {
                key_field(
                    app,
                    ui,
                    sk,
                    CaptureTarget::Start,
                    w,
                    "",
                    "Press a key to use as Start/Stop",
                );
            });
            row_tip(
                ui,
                sk,
                "Extra trigger key",
                Some("The extra trigger is optional — leave it blank to use only the main hotkey."),
                |ui| {
                    key_field(
                        app,
                        ui,
                        sk,
                        CaptureTarget::Trigger,
                        w,
                        "optional",
                        "A second key that also starts/stops",
                    );
                },
            );
            let applied = row(ui, sk, "", |ui| {
                let hit = Button::new("Apply hotkeys")
                    .tone(Tone::Primary)
                    .tooltip("Activate the keys above")
                    .show(ui, sk)
                    .clicked();
                // What is armed now, beside the drafts above it.
                ui.add_space(sk.n("gap_s"));
                kit::unit(ui, sk, "Active:");
                kit::hotkey_badge(ui, sk, &fmt_hotkey(&app.settings.start_stop_hotkey));
                if !app.settings.trigger_key.is_empty() {
                    kit::hotkey_badge(ui, sk, &fmt_hotkey(&app.settings.trigger_key));
                }
                hit
            });
            if applied {
                let now = ui.input(|i| i.time);
                apply_hotkeys(app, now);
            }
        },
    );
}

/// Stores Start / Stop (empty becomes F8) and the trigger key.
pub fn apply_hotkeys(app: &mut App, now: f64) {
    let page = &app.ui.settings_page;
    let mut start = canonical_hotkey(&page.start);
    if start.is_empty() {
        start = "f8".into();
    }
    let trigger = canonical_hotkey(&page.trigger);
    app.settings.start_stop_hotkey = start.clone();
    app.settings.trigger_key = trigger.clone();
    app.hotkey = start.clone();
    app.ui.settings_page.start = start.clone();
    app.ui.settings_page.trigger = trigger.clone();
    hotkeys_changed(app);
    let mut text = format!("Hotkeys applied · Start/Stop: {}", fmt_hotkey(&start));
    if !trigger.is_empty() {
        text.push_str(&format!(" · Trigger: {}", fmt_hotkey(&trigger)));
    }
    app.ui.toasts.push(&text, now);
}

/// 5.2 Script launcher keys. The rows scroll in their own list once there
/// are more than `settings2_list_rows` of them.
pub fn launchers(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(
        app,
        ui,
        sk,
        "Script launcher keys",
        None,
        Some(
            "Give a saved script its own key. Pressing it runs that script wherever you are; pressing it again stops it. Pressing a different one switches — only one script runs at a time, because two would be sharing one mouse and one keyboard.",
        ),
        |app, ui| {
            let mut remove = None;
            let n = app.ui.settings_page.launchers.len();
            if n == 0 {
                hint(ui, sk, "No script has a key yet.");
            }
            let row_h = sk.n("control_h") + sk.n("gap_s");
            egui::ScrollArea::vertical()
                .id_salt("launcher-rows")
                .max_height(row_h * sk.n("settings2_list_rows") - sk.n("gap_s"))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for i in 0..n {
                        if launcher_row(app, ui, sk, i) {
                            remove = Some(i);
                        }
                    }
                });
            if let Some(i) = remove {
                app.ui.settings_page.launchers.remove(i);
            }
            let (add, apply) = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = sk.n("gap_s");
                    let add = Button::new("Add binding")
                        .icon(icons::plus)
                        .tooltip("Bind another script to a key")
                        .show(ui, sk)
                        .clicked();
                    let apply = Button::new("Apply launcher keys")
                        .tone(Tone::Primary)
                        .tooltip("Activate the bindings above")
                        .show(ui, sk)
                        .clicked();
                    (add, apply)
                })
                .inner;
            if add {
                app.ui
                    .settings_page
                    .launchers
                    .push((String::new(), String::new()));
            }
            if apply {
                let now = ui.input(|i| i.time);
                apply_launchers(app, now);
            }
            let problems = app.ui.settings_page.launcher_problems.clone();
            if !problems.is_empty() {
                problem(ui, sk, "Not applied:");
                for p in &problems {
                    problem(ui, sk, &format!("•  {p}"));
                }
            }
            note(ui, sk, icons::info, LAUNCHER_HINT);
        },
    );
}

/// One launcher row: key, Capture…, the script, and a cross. True when
/// the cross was pressed.
fn launcher_row(app: &mut App, ui: &mut Ui, sk: Skin, i: usize) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        key_field(
            app,
            ui,
            sk,
            CaptureTarget::Launcher(i),
            sk.n("library_launcher_key_w"),
            "no key",
            "Press the key you want to bind",
        );
        let page = &mut app.ui.settings_page;
        let current = page.launchers[i].1.clone();
        let mut options = vec!["— none —".to_string()];
        options.extend(page.scripts.iter().cloned());
        let mut which = if current.is_empty() {
            0
        } else if let Some(p) = page.scripts.iter().position(|s| *s == current) {
            p + 1
        } else {
            options.push(format!("{current}  (missing)"));
            options.len() - 1
        };
        let w = (ui.available_width() - sk.n("control_h") - sk.n("gap_s")).max(80.0);
        if kit::dropdown(ui, sk, &format!("launcher-{i}"), &mut which, &options, w).changed() {
            page.launchers[i].1 = match which {
                0 => String::new(),
                k => page.scripts.get(k - 1).cloned().unwrap_or(current),
            };
        }
        let x = kit::icon_button(
            ui,
            sk,
            icons::close,
            egui::vec2(sk.n("control_h"), sk.n("control_h")),
            sk.c("hover"),
        );
        kit::tip(x, "Remove this binding").clicked()
    })
    .inner
}

/// Checks and stores the launcher rows; on a problem nothing is stored and
/// the group lists why.
pub fn apply_launchers(app: &mut App, now: f64) {
    let s = &app.settings;
    let checked = validate_launchers(
        &app.ui.settings_page.launchers,
        &s.start_stop_hotkey,
        &s.trigger_key,
        &s.panic_hotkey,
    );
    match checked {
        Err(problems) => app.ui.settings_page.launcher_problems = problems,
        Ok(map) => {
            app.ui.settings_page.launcher_problems.clear();
            let text = if map.is_empty() {
                "Launcher keys applied · No launcher keys bound.".to_string()
            } else {
                let lines: Vec<String> = map
                    .iter()
                    .map(|(k, v)| format!("{}  →  {v}", fmt_hotkey(k)))
                    .collect();
                format!("Launcher keys applied · {}", lines.join(" · "))
            };
            app.settings.script_hotkeys = StrMap(map);
            hotkeys_changed(app);
            app.ui.toasts.push(&text, now);
        }
    }
}

/// The failsafe group's fields until Apply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FailsafeDraft {
    /// Enable panic hotkey.
    pub panic_enabled: bool,
    /// The panic key.
    pub panic: String,
    /// Abort if an unexpected window appears.
    pub guard_enabled: bool,
    /// 0 deny-list, 1 allow-list.
    pub guard_mode: usize,
    /// The window titles, comma-separated.
    pub titles: String,
}

impl FailsafeDraft {
    /// The draft as the settings hold it.
    pub fn from_settings(s: &Settings) -> FailsafeDraft {
        FailsafeDraft {
            panic_enabled: s.panic_enabled,
            panic: s.panic_hotkey.clone(),
            guard_enabled: s.guard_enabled,
            guard_mode: usize::from(s.guard_mode == "allow"),
            titles: s.guard_titles.join(", "),
        }
    }
}

/// 5.3 Failsafe · safety.
pub fn failsafe(app: &mut App, ui: &mut Ui, sk: Skin) {
    group(
        app,
        ui,
        sk,
        "Failsafe",
        Some("safety"),
        Some(
            "A panic key that always aborts automation, plus an optional guard that stops a script if an unexpected window comes to the front.",
        ),
        |app, ui| {
            let w = sk.n("library_key_field_w");
            kit::checkbox(
                ui,
                sk,
                &mut app.ui.settings_page.failsafe.panic_enabled,
                "Enable panic hotkey (always aborts)",
                true,
            );
            row(ui, sk, "Panic key", |ui| {
                key_field(
                    app,
                    ui,
                    sk,
                    CaptureTarget::Panic,
                    w,
                    "",
                    "Press a key to use as the panic/abort key",
                );
            });
            let d = &mut app.ui.settings_page.failsafe;
            kit::checkbox(
                ui,
                sk,
                &mut d.guard_enabled,
                "Abort if an unexpected window appears",
                true,
            );
            row(ui, sk, "Guard mode", |ui| {
                let modes = [
                    "Abort if title matches (deny-list)".to_string(),
                    "Abort if title does NOT match (allow-list)".to_string(),
                ];
                let w = ui.available_width();
                kit::dropdown(ui, sk, "guard-mode", &mut d.guard_mode, &modes, w);
            });
            row(ui, sk, "Window titles", |ui| {
                let w = ui.available_width();
                kit::text_field(
                    ui,
                    sk,
                    &mut d.titles,
                    w,
                    "comma-separated window titles, e.g. Notepad, Chrome",
                );
            });
            let apply = row(ui, sk, "", |ui| {
                Button::new("Apply failsafe")
                    .tone(Tone::Primary)
                    .tooltip("Activate the panic key & guard")
                    .show(ui, sk)
                    .clicked()
            });
            if apply {
                let now = ui.input(|i| i.time);
                apply_failsafe(app, now);
            }
        },
    );
}

/// Stores the failsafe draft (an empty panic key becomes Esc).
pub fn apply_failsafe(app: &mut App, now: f64) {
    let d = app.ui.settings_page.failsafe.clone();
    let mut panic = canonical_hotkey(&d.panic);
    if panic.is_empty() {
        panic = "esc".into();
    }
    let s = &mut app.settings;
    s.panic_enabled = d.panic_enabled;
    s.panic_hotkey = panic.clone();
    s.guard_enabled = d.guard_enabled;
    s.guard_mode = if d.guard_mode == 1 { "allow" } else { "deny" }.into();
    s.guard_titles = d
        .titles
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    app.ui.settings_page.failsafe.panic = panic.clone();
    hotkeys_changed(app);
    let key = if d.panic_enabled {
        format!("Panic key: {}", fmt_hotkey(&panic))
    } else {
        "Panic key: off".into()
    };
    app.ui
        .toasts
        .push(&format!("Failsafe applied · {key}"), now);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(r: &[(&str, &str)]) -> Vec<(String, String)> {
        r.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn launcher_problems_read_word_for_word() {
        let r = validate_launchers(
            &rows(&[
                ("f8", "A"),
                ("F9", "B"),
                ("esc", "C"),
                ("f13", "D"),
                ("f13", "E"),
                ("q", "F"),
                ("", "G"),
                ("f14", ""),
            ]),
            "f8",
            "f9",
            "esc",
        );
        assert_eq!(
            r,
            Err(vec![
                "F8 is already Start/Stop.".to_string(),
                "F9 is already the extra trigger key.".to_string(),
                "Esc is already the panic key.".to_string(),
                "F13 is bound twice.".to_string(),
                "Q is a single character — it would fire every time you type it. Use a function key or add a modifier.".to_string(),
            ])
        );
    }

    #[test]
    fn good_rows_are_kept_and_half_rows_skipped() {
        let r = validate_launchers(
            &rows(&[("F13", "Farm"), ("ctrl+shift+k", "Bank"), ("f14", "")]),
            "f8",
            "",
            "esc",
        );
        assert_eq!(r, Ok(rows(&[("f13", "Farm"), ("ctrl+shift+k", "Bank")])));
    }
}
