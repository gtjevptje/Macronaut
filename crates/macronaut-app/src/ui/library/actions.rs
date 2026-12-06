// SPDX-License-Identifier: GPL-3.0-or-later
//! What the Library's buttons, menu and keys do once a frame is drawn:
//! open, rename, duplicate, delete, merge, import, export, examples.

use super::{Act, files, refresh, scripts_dir};
use crate::app::App;
use crate::ui::overlay::{Leave, Overlay};
use std::path::Path;

/// Moves the scripts to the deleted folder and clears their launcher keys.
pub(super) fn delete(app: &mut App, names: &[String]) {
    let Some(data) = app.data.clone() else {
        return;
    };
    let failed = files::delete(
        &data.scripts_dir(),
        &data.deleted_dir(),
        names,
        &files::stamp_now(),
    );
    let gone: Vec<&String> = names
        .iter()
        .filter(|n| !failed.iter().any(|(f, _)| f == *n))
        .collect();
    let before = app.settings.script_hotkeys.0.len();
    app.settings
        .script_hotkeys
        .0
        .retain(|(_, v)| !gone.contains(&v));
    if app.settings.script_hotkeys.0.len() != before {
        crate::ui::settings::hotkeys_changed(app);
    }
    if let Some(p) = &app.path
        && p.file_stem()
            .is_some_and(|s| gone.iter().any(|g| **g == s.to_string_lossy()))
    {
        app.path = None;
    }
    app.ui.library.selected.clear();
    refresh(app);
    app.ui.library.message = if failed.is_empty() {
        None
    } else {
        let lines: Vec<String> = failed
            .iter()
            .take(8)
            .map(|(n, e)| format!("{n}: {e}"))
            .collect();
        Some((format!("Could not delete {}", lines.join("; ")), true))
    };
}

/// Carries out one request.
pub(super) fn apply(app: &mut App, act: Act) {
    let Some(dir) = scripts_dir(app) else {
        app.ui.library.message = Some(("There is no scripts folder to work in.".into(), true));
        return;
    };
    let one = (app.ui.library.selected.len() == 1)
        .then(|| app.ui.library.selected.first().cloned())
        .flatten();
    match act {
        Act::Open => {
            let Some(name) = one else {
                app.ui.library.message = Some(("Select a script to open.".into(), true));
                return;
            };
            let path = dir.join(format!("{name}.json"));
            if app.dirty {
                app.open(Overlay::Unsaved(Leave::Open(path)));
            } else {
                match crate::store::open_script(app, &path) {
                    Ok(()) => app.ui.overlay = Overlay::None,
                    Err(e) => app.ui.library.message = Some((e, true)),
                }
            }
        }
        Act::BeginRename(name) => {
            app.ui.library.renaming = Some((name.clone(), name));
        }
        Act::CommitRename => commit_rename(app, &dir),
        Act::Duplicate(name) => match files::duplicate(&dir, &name) {
            Ok(copy) => {
                refresh(app);
                app.ui.library.selected = vec![copy.clone()];
                app.ui.library.message = Some((format!("Duplicated as “{copy}”"), false));
            }
            Err(e) => {
                app.ui.library.message = Some((format!("“{name}” could not be copied: {e}"), true))
            }
        },
        Act::AskDelete => {
            if !app.ui.library.selected.is_empty() {
                app.ui.library.confirm_delete = Some(app.ui.library.selected.clone());
            }
        }
        Act::Merge => merge(app, &dir),
        Act::Import => {
            let picked = rfd::FileDialog::new()
                .set_title("Import scripts")
                .add_filter("JSON Scripts", &["json"])
                .pick_files();
            if let Some(files) = picked {
                imported(
                    app,
                    files::import(&dir, &files, crate::store::primary_scale()),
                );
            }
        }
        Act::Export => {
            let Some(name) = one else { return };
            let target = rfd::FileDialog::new()
                .set_title("Export script")
                .add_filter("JSON Scripts", &["json"])
                .set_file_name(format!("{name}.json"))
                .save_file();
            if let Some(target) = target {
                app.ui.library.message = Some(match files::export(&dir, &name, &target) {
                    Ok(()) => (format!("Exported to {}", target.display()), false),
                    Err(e) => (format!("“{name}” could not be exported: {e}"), true),
                });
            }
        }
        Act::AddExamples => {
            let skip = crate::store::skipped_starters(app);
            let added = macronaut_core::starters::add_missing(&dir, &skip);
            refresh(app);
            app.ui.library.message = Some((examples_text(&added), false));
            if let Some(first) = added.first() {
                app.ui.library.selected = vec![first.clone()];
            }
        }
        Act::OpenFolder => {
            if let Err(e) = std::process::Command::new("explorer").arg(&dir).spawn() {
                app.ui.library.message = Some((format!("Could not open folder: {e}"), true));
            }
        }
    }
}

/// The status after Add examples, in 2.3.7's words.
pub fn examples_text(added: &[String]) -> String {
    match added.len() {
        0 => "You already have all the examples.".into(),
        1 => format!("Added 1 example: {}", added.join(", ")),
        n => format!("Added {n} examples: {}", added.join(", ")),
    }
}

/// Finishes a rename: the file, the launcher keys that point at it, the
/// script on the canvas and the script the next launch reopens.
fn commit_rename(app: &mut App, dir: &Path) {
    let Some((old, new)) = app.ui.library.renaming.take() else {
        return;
    };
    if new.trim() == old {
        return;
    }
    match files::rename(dir, &old, &new) {
        Ok(path) => {
            let new = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut keys_moved = false;
            for (_, v) in app.settings.script_hotkeys.0.iter_mut() {
                if *v == old {
                    *v = new.clone();
                    keys_moved = true;
                }
            }
            if keys_moved {
                crate::ui::settings::hotkeys_changed(app);
            }
            let old_path = dir.join(format!("{old}.json"));
            if app.path.as_deref() == Some(old_path.as_path()) {
                app.path = Some(path.clone());
                app.name = new.clone();
            }
            if Path::new(&app.settings.last_sequence_path) == old_path {
                app.settings.last_sequence_path = path.display().to_string();
            }
            refresh(app);
            app.ui.library.selected = vec![new];
            app.ui.library.message = None;
        }
        Err(e) => {
            app.ui.library.renaming = Some((old, new));
            app.ui.library.message = Some((e, true));
        }
    }
}

/// Merges the selection onto the canvas, asking first about unsaved work.
fn merge(app: &mut App, dir: &Path) {
    let mut scripts = Vec::new();
    for name in app.ui.library.selected.clone() {
        match macronaut_core::library::load(&dir.join(format!("{name}.json"))) {
            Ok((s, _)) => scripts.push(s),
            Err(e) => {
                app.ui.library.message = Some((format!("{name}.json: {e}"), true));
                return;
            }
        }
    }
    let Some(merged) = files::merge(&scripts) else {
        app.ui.library.message = Some(("The selected scripts have no action steps.".into(), true));
        return;
    };
    if app.dirty {
        app.open(Overlay::Unsaved(Leave::Merged(Box::new(merged))));
    } else {
        crate::store::put_merged(app, merged);
        app.ui.overlay = Overlay::None;
    }
}

/// Reports an import and selects what came in.
fn imported(app: &mut App, r: files::Imported) {
    refresh(app);
    let mut parts = Vec::new();
    match r.added.len() {
        0 => {}
        1 => parts.push(format!("Imported “{}”", r.added.join(""))),
        n => parts.push(format!("Imported {n} scripts")),
    }
    for (f, e) in r.failed.iter().take(3) {
        parts.push(format!("{f}: {e}"));
    }
    let error = !r.failed.is_empty();
    if !r.added.is_empty() {
        app.ui.library.selected = r.added;
    }
    if !parts.is_empty() {
        app.ui.library.message = Some((parts.join(" · "), error));
    }
}

#[cfg(test)]
mod tests {
    use super::examples_text;

    #[test]
    fn add_examples_reports_in_2_3_7_words() {
        assert_eq!(examples_text(&[]), "You already have all the examples.");
        assert_eq!(examples_text(&["A".into()]), "Added 1 example: A");
        assert_eq!(
            examples_text(&["A".into(), "B".into()]),
            "Added 2 examples: A, B"
        );
    }
}
