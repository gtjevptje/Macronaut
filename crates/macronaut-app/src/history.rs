// SPDX-License-Identifier: GPL-3.0-or-later
//! Undo and redo for the open script, and the editor's own keys:
//! Ctrl+Z, Ctrl+Y / Ctrl+Shift+Z and Ctrl+S.
//!
//! The history is a list of snapshots (the script and its name) taken
//! between edits, so every way of changing the script is covered without
//! each one taking part: the canvas, the node editors, paste, rename, a
//! recording. A change becomes a step once it stands still: never while a
//! mouse button is held (a drag is one step, not one per frame) or while a
//! text field has focus (typing in a field is one step, and the field keeps
//! its own Ctrl+Z).

use crate::app::App;
use crate::ui::overlay::Overlay;
use macronaut_core::script::Script;
use std::collections::VecDeque;

/// The most steps Ctrl+Z goes back.
pub const LIMIT: usize = 100;

/// The open script at one moment.
#[derive(Clone, Debug, PartialEq)]
struct Snap {
    script: Script,
    name: String,
}

impl Snap {
    fn of(app: &App) -> Snap {
        Snap {
            script: app.script.clone(),
            name: app.name.clone(),
        }
    }
}

/// The undo and redo steps of the open script.
#[derive(Default)]
pub struct History {
    undo: VecDeque<Snap>,
    redo: Vec<Snap>,
    /// The script as of the last step; `None` before the first frame.
    base: Option<Snap>,
    /// `app.saved` as last seen, to tell a save or an opened script from an
    /// edit.
    saved: Option<Script>,
}

impl History {
    /// Takes a change that stands still as one step. A script that
    /// replaced the old one from disk (opened, a starter, the next launch)
    /// starts a fresh history instead; a save that renamed the script is
    /// no step either.
    fn settle(&mut self, app: &App) {
        let now = Snap::of(app);
        let saved_moved = self.saved.as_ref() != Some(&app.saved);
        if saved_moved {
            self.saved = Some(app.saved.clone());
        }
        let Some(base) = &self.base else {
            self.base = Some(now);
            return;
        };
        if *base == now {
            return;
        }
        if saved_moved && app.script == app.saved {
            if base.script == now.script {
                // Saved: the name may have followed the file.
                self.base = Some(now);
            } else {
                // Another script came in from disk.
                self.undo.clear();
                self.redo.clear();
                self.base = Some(now);
            }
            return;
        }
        if let Some(old) = self.base.replace(now) {
            self.undo.push_back(old);
            if self.undo.len() > LIMIT {
                self.undo.pop_front();
            }
        }
        self.redo.clear();
    }

    /// Goes one step back; false when there is none.
    fn undo(&mut self, app: &mut App) -> bool {
        let Some(prev) = self.undo.pop_back() else {
            return false;
        };
        if let Some(cur) = self.base.replace(prev.clone()) {
            self.redo.push(cur);
        }
        put(app, prev);
        true
    }

    /// Goes one step forward again; false when there is none.
    fn redo(&mut self, app: &mut App) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        if let Some(cur) = self.base.replace(next.clone()) {
            self.undo.push_back(cur);
        }
        put(app, next);
        true
    }
}

/// Puts a snapshot on the canvas; the selection keeps only what is still
/// there.
fn put(app: &mut App, snap: Snap) {
    app.script = snap.script;
    app.name = snap.name;
    let script = &app.script;
    app.canvas
        .selected
        .retain(|id| script.nodes.iter().any(|n| &n.id == id));
    app.canvas.selected_wires.clear();
}

/// The editor keys pressed this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Keys {
    /// Ctrl+Z.
    pub undo: bool,
    /// Ctrl+Y or Ctrl+Shift+Z.
    pub redo: bool,
    /// Ctrl+S.
    pub save: bool,
}

impl Keys {
    /// The editor keys among this frame's input. The modifiers are read off
    /// each key event, as the canvas does.
    pub fn read(i: &egui::InputState) -> Keys {
        let pressed = |key: egui::Key, shift: bool| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. }
                    if *k == key
                        && modifiers.command
                        && modifiers.shift == shift
                        && !modifiers.alt)
            })
        };
        Keys {
            undo: pressed(egui::Key::Z, false),
            redo: pressed(egui::Key::Y, false) || pressed(egui::Key::Z, true),
            save: pressed(egui::Key::S, false),
        }
    }
}

/// Once per frame, after everything that edits the script: the keys, then
/// a change that stands still becomes a step.
pub fn on_frame(app: &mut App, ctx: &egui::Context) {
    let (keys, held, now) = ctx.input(|i| (Keys::read(i), i.pointer.any_down(), i.time));
    let typing = ctx.text_edit_focused();
    let free = app.ui.overlay == Overlay::None;
    let mut history = std::mem::take(&mut app.history);
    if free && !typing && !held && (keys.undo || keys.redo) {
        // An edit not yet taken as a step is taken first, so Ctrl+Z
        // undoes exactly it.
        history.settle(app);
        if keys.undo {
            history.undo(app);
        } else {
            history.redo(app);
        }
    }
    if !typing && !held {
        history.settle(app);
    }
    app.history = history;
    if free && keys.save {
        app.save(now);
    }
}
