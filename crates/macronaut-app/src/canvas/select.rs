// SPDX-License-Identifier: GPL-3.0-or-later
//! What the keys and the menus do to the selection: delete, copy, cut,
//! paste, duplicate, and a comment box round it.

use super::Canvas;
use super::edit::{self, Clip};
use super::geo::{Geo, NodeShape, shape_of};
use egui::Pos2;
use macronaut_core::script::Script;
use std::collections::BTreeSet;

impl Canvas {
    pub(super) fn has_steps_selected(&self, script: &Script) -> bool {
        self.selected.iter().any(|id| {
            script
                .node(id)
                .is_some_and(|n| shape_of(&n.kind) != NodeShape::Frame)
        })
    }

    /// Deletes what is selected (see [`edit::delete`]).
    pub(super) fn delete_selection(&mut self, script: &mut Script) {
        let ids = std::mem::take(&mut self.selected);
        let wires = std::mem::take(&mut self.selected_wires);
        edit::delete(script, &ids, &wires);
        // Start stays, and stays selected if it was.
        self.selected = ids
            .into_iter()
            .filter(|id| script.node(id).is_some())
            .collect();
    }

    /// Copies the selection into this window and onto the system clipboard.
    pub(super) fn copy_selection(&mut self, ctx: &egui::Context, script: &Script) {
        if let Some(clip) = edit::copy(script, &self.selected) {
            ctx.copy_text(clip.to_text());
            self.clipboard = Some(clip);
        }
    }

    /// Copy and paste in one, leaving the clipboard as it was.
    pub(super) fn duplicate(&mut self, script: &mut Script, geo: &Geo) {
        if let Some(clip) = edit::copy(script, &self.selected) {
            self.paste_clip(script, &clip, geo);
        }
    }

    /// Pastes the block this window copied last.
    pub(super) fn paste(&mut self, script: &mut Script, geo: &Geo) {
        if let Some(clip) = self.clipboard.clone() {
            self.paste_clip(script, &clip, geo);
        }
    }

    /// Pastes a block a grid step or two down and right, and selects the
    /// copies; the next palette add follows the last pasted step.
    pub(super) fn paste_clip(&mut self, script: &mut Script, clip: &Clip, geo: &Geo) {
        self.paste_clip_at(script, clip, geo, None);
    }

    /// [`Self::paste_clip`], with the block's top-left corner on the scene
    /// point `at` when there is one (Ctrl+V pastes where the pointer is).
    pub(super) fn paste_clip_at(
        &mut self,
        script: &mut Script,
        clip: &Clip,
        geo: &Geo,
        at: Option<Pos2>,
    ) {
        let ids = match at {
            Some(at) => edit::paste_at(script, clip, at, geo.d.n("grid") as f64),
            None => edit::paste(script, clip, geo.d.n("paste_offset") as f64),
        };
        if ids.is_empty() {
            return;
        }
        if let Some(last) = ids.iter().rev().find(|id| {
            script
                .node(id)
                .is_some_and(|n| shape_of(&n.kind) != NodeShape::Frame)
        }) {
            self.last_added = Some(last.clone());
        }
        self.selected = ids.into_iter().collect();
        self.selected_wires.clear();
    }

    /// A comment box round the selected steps, selected alone.
    pub(super) fn comment_around_selection(&mut self, script: &mut Script, geo: &Geo) {
        if let Some(id) = edit::wrap_in_frame(script, &self.selected, geo) {
            self.selected = BTreeSet::from([id]);
            self.selected_wires.clear();
        }
    }

    /// The selection a menu acts on: the clicked node, unless it is part
    /// of a wider selection.
    pub(super) fn menu_selection(&mut self, id: &str) -> usize {
        if !self.selected.contains(id) {
            self.selected = BTreeSet::from([id.to_string()]);
            self.selected_wires.clear();
        }
        self.selected.len()
    }
}
