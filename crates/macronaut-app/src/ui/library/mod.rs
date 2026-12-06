// SPDX-License-Identifier: GPL-3.0-or-later
//! The script library: a panel over the window with the saved scripts,
//! search and sort, and Open, Rename, Duplicate, Delete, Merge, Import,
//! Export, Add examples and Open folder. The wording is 2.3.7's.

mod actions;
pub mod files;
mod row;

use crate::app::{App, fmt_hotkey};
use crate::ui::icons;
use crate::ui::kit::{self, Button, Outcome, Skin, Tone};
use crate::ui::question;
use egui::{Align, Context, Id, Key, Layout, Rect, Ui, UiBuilder, vec2};
use files::{Entry, Sort};
use std::path::PathBuf;

/// What the Library remembers while it is open.
#[derive(Debug, Default)]
pub struct LibraryState {
    /// The scripts, read when the panel opens and after every change.
    pub entries: Vec<Entry>,
    /// `entries` is current; cleared when the panel closes.
    pub loaded: bool,
    /// The search text.
    pub query: String,
    /// The order of the list.
    pub sort: Sort,
    /// The selected scripts, by name.
    pub selected: Vec<String>,
    /// The row Shift-click extends from.
    pub anchor: Option<String>,
    /// A rename in progress: the old name and the text typed so far.
    pub renaming: Option<(String, String)>,
    /// The last thing that happened, and whether it went wrong.
    pub message: Option<(String, bool)>,
    /// The scripts the delete question is about, while it is up.
    pub confirm_delete: Option<Vec<String>>,
}

/// Something the user asked for this frame, carried out after drawing.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Open the one selected script.
    Open,
    /// Start renaming this script.
    BeginRename(String),
    /// Finish the rename in progress.
    CommitRename,
    /// Copy this script.
    Duplicate(String),
    /// Ask before deleting the selection.
    AskDelete,
    /// Merge the selection into a new script.
    Merge,
    /// Copy files into the library.
    Import,
    /// Copy the selected script out.
    Export,
    /// Put back the missing starters.
    AddExamples,
    /// Show the folder in Explorer.
    OpenFolder,
}

/// The scripts folder, when there is a data folder.
fn scripts_dir(app: &App) -> Option<PathBuf> {
    app.data.as_ref().map(|d| d.scripts_dir())
}

/// Reads the folder again.
pub fn refresh(app: &mut App) {
    if let Some(dir) = scripts_dir(app) {
        app.ui.library.entries = files::entries(&dir);
        let names: Vec<String> = app
            .ui
            .library
            .entries
            .iter()
            .map(|e| e.name.clone())
            .collect();
        app.ui.library.selected.retain(|s| names.contains(s));
    }
    app.ui.library.loaded = true;
}

/// The launcher keys bound to `name`, as shown.
pub fn bound_keys(app: &App, name: &str) -> Vec<String> {
    app.settings
        .script_hotkeys
        .0
        .iter()
        .filter(|(_, v)| v == name)
        .map(|(k, _)| fmt_hotkey(k))
        .collect()
}

/// Draws the Library and carries out what was asked in it.
pub fn show(app: &mut App, ctx: &Context, sk: Skin, id: Id, open: bool, bounds: Rect) -> Outcome {
    if open && !app.ui.library.loaded {
        refresh(app);
    }
    let nested = app.ui.library.confirm_delete.is_some() || app.ui.library.renaming.is_some();
    let escape = open && nested && question::take_escape(ctx);
    let size = vec2(sk.n("library_panel_w"), sk.n("library_panel_h"));
    let mut acts = Vec::new();
    let out = kit::panel(ctx, sk, id, open, bounds, size, "Script Library", |ui| {
        body(app, ui, sk, &mut acts);
    });
    if !open {
        app.ui.library.loaded = false;
        app.ui.library.message = None;
        app.ui.library.renaming = None;
        app.ui.library.confirm_delete = None;
        return out;
    }
    if escape && app.ui.library.confirm_delete.is_none() {
        app.ui.library.renaming = None;
    }
    if let Some(names) = app.ui.library.confirm_delete.clone() {
        confirm_delete(app, ctx, sk, id, bounds, &names, escape);
    }
    for act in acts {
        actions::apply(app, act);
    }
    out
}

/// The panel's body: header, hint, list, status line, buttons.
fn body(app: &mut App, ui: &mut Ui, sk: Skin, acts: &mut Vec<Act>) {
    let st = &mut app.ui.library;
    ui.horizontal(|ui| {
        ui.set_height(sk.n("control_h"));
        kit::section_header(ui, sk, "Saved scripts");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = sk.n("gap_s");
            let mut which = st.sort as usize;
            let names = ["Sort by name".to_string(), "Recently changed".to_string()];
            if kit::dropdown(
                ui,
                sk,
                "library-sort",
                &mut which,
                &names,
                sk.n("library_sort_w"),
            )
            .changed()
            {
                st.sort = if which == 1 {
                    Sort::Changed
                } else {
                    Sort::Name
                };
            }
            kit::text_field(ui, sk, &mut st.query, sk.n("library_search_w"), "Search…");
        });
    });
    ui.label(
        egui::RichText::new(
            "Double-click to open · Right-click to rename, duplicate or export · Ctrl-click to select several, then Merge or Delete",
        )
        .font(sk.font(sk.n("font_body")))
        .color(sk.c("muted")),
    );
    ui.add_space(sk.n("gap_xs"));

    let foot = sk.n("control_h") * 2.0 + sk.n("gap_m") * 2.0;
    let list = Rect::from_min_max(
        ui.cursor().min,
        egui::pos2(ui.max_rect().max.x, ui.max_rect().max.y - foot),
    );
    let mut list_ui = ui.new_child(UiBuilder::new().max_rect(list));
    row::list(app, &mut list_ui, sk, list, acts);
    ui.advance_cursor_after_rect(list);

    let st = &app.ui.library;
    let shown = files::view(&st.entries, &st.query, st.sort).len();
    ui.add_space(sk.n("gap_s"));
    let (text, colour) = match &st.message {
        Some((m, true)) => (m.clone(), sk.c("red")),
        Some((m, false)) => (m.clone(), sk.c("text")),
        None => (
            files::status_line(st.entries.len(), shown, st.selected.len()),
            sk.c("muted"),
        ),
    };
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(sk.font(sk.n("font_body")))
                .color(colour),
        )
        .truncate(),
    );
    ui.add_space(sk.n("gap_s"));
    buttons(app, ui, sk, acts);
}

/// The button row: Import, Export, Add examples, Open folder on the left;
/// Delete, Merge, Open on the right.
fn buttons(app: &App, ui: &mut Ui, sk: Skin, acts: &mut Vec<Act>) {
    let n = app.ui.library.selected.len();
    let folder = scripts_dir(app)
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    let folder_tip = format!("Show the library in Explorer\n{folder}");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        if Button::new("Import…")
            .tooltip("Copy a .json script into your library")
            .show(ui, sk)
            .clicked()
        {
            acts.push(Act::Import);
        }
        if Button::new("Export…")
            .tooltip("Save a copy of the selected script somewhere else")
            .enabled(n == 1)
            .show(ui, sk)
            .clicked()
        {
            acts.push(Act::Export);
        }
        if Button::new("Add examples")
            .tooltip("Put back any of the built-in example scripts you do not have.\nNever overwrites a script you already have under that name.")
            .show(ui, sk)
            .clicked()
        {
            acts.push(Act::AddExamples);
        }
        if Button::new("Open folder")
            .icon(icons::folder)
            .tooltip(&folder_tip)
            .show(ui, sk)
            .clicked()
        {
            acts.push(Act::OpenFolder);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if Button::new("Open")
                .tone(Tone::Primary)
                .tooltip("Load the selected script into the builder")
                .enabled(n == 1)
                .show(ui, sk)
                .clicked()
            {
                acts.push(Act::Open);
            }
            if Button::new("Merge")
                .tooltip("Append the selected scripts end-to-end into one new script")
                .enabled(n >= 2)
                .show(ui, sk)
                .clicked()
            {
                acts.push(Act::Merge);
            }
            if Button::new("Delete")
                .tone(Tone::Danger)
                .icon(icons::trash)
                .tooltip("Move the selected scripts to the deleted folder")
                .enabled(n >= 1)
                .show(ui, sk)
                .clicked()
            {
                acts.push(Act::AskDelete);
            }
        });
    });
}

/// The delete question over the Library.
fn confirm_delete(
    app: &mut App,
    ctx: &Context,
    sk: Skin,
    parent: Id,
    bounds: Rect,
    names: &[String],
    escape: bool,
) {
    let bound: Vec<String> = names.iter().flat_map(|n| bound_keys(app, n)).collect();
    let deleted = app
        .data
        .as_ref()
        .map(|d| d.deleted_dir())
        .unwrap_or_else(|| PathBuf::from("_deleted"));
    let (title, text) = files::delete_question(names, &bound, &deleted);
    let size = question::fit(ctx, sk, &text);
    let id = question::child_id(parent, "delete");
    let (out, answer) = question::modal(ctx, sk, id, bounds, size, &title, escape, |ui| {
        question::message(ui, sk, &text);
        question::buttons(ui, sk, &[("Delete", Tone::Danger), ("Cancel", Tone::Ghost)])
    });
    match answer.flatten() {
        Some(0) => {
            app.ui.library.confirm_delete = None;
            actions::delete(app, names);
        }
        Some(_) => app.ui.library.confirm_delete = None,
        None if out.close => app.ui.library.confirm_delete = None,
        None => {}
    }
}

/// The keys the list answers while no text field has the keyboard: Delete
/// asks to delete the selection, F2 renames, Enter opens.
pub fn keys(app: &App, ui: &Ui, acts: &mut Vec<Act>) {
    if ui.ctx().egui_wants_keyboard_input() || app.ui.library.renaming.is_some() {
        return;
    }
    let (del, f2, enter) = ui.input(|i| {
        (
            i.key_pressed(Key::Delete),
            i.key_pressed(Key::F2),
            i.key_pressed(Key::Enter),
        )
    });
    let sel = &app.ui.library.selected;
    if del && !sel.is_empty() {
        acts.push(Act::AskDelete);
    }
    if f2 && sel.len() == 1 {
        acts.extend(sel.first().cloned().map(Act::BeginRename));
    }
    if enter && sel.len() == 1 {
        acts.push(Act::Open);
    }
}
