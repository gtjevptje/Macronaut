// SPDX-License-Identifier: GPL-3.0-or-later
//! The node and step editors: one centred panel per
//! node, all in the same frame ([`shell`]), each editing a working copy of
//! its node. OK writes the copy back into the script; Cancel, Escape or a
//! click outside drops it.
//!
//! Anything that needs the real screen (picking a point, a region or a
//! colour, capturing an image, testing a match) is not done here. The
//! editor raises a [`ScreenRequest`] on `app.ui.screen_request` and keeps
//! its working copy while the request is out; the lane that owns the screen
//! serves it and answers through [`fulfil`] (or [`show_match_result`] for a
//! match test). [`working`] gives that lane the unsaved values to work
//! with, for example the image a test should look for.

mod answer;
mod autoclick;
mod condition;
mod detect;
pub mod duration;
mod flow;
mod keyboard;
pub mod keys;
mod kinds;
pub mod node_settings;
mod on_error;
mod pointer;
mod preview;
pub mod prompts;
mod shell;
#[cfg(test)]
mod tests;
pub mod widgets;

use crate::app::App;
use crate::ui::kit::Skin;
use egui::{Context, Id, Rect};
use macronaut_core::script::{Kind, Node, Test};

/// Which point of a node a [`ScreenRequest::PickPoint`] fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointField {
    /// Click, Move and Scroll: the step's own point.
    Position,
    /// Drag: where the press happens.
    From,
    /// Drag: where the release happens.
    To,
    /// Auto-click: the fixed point it clicks at.
    Fixed,
    /// Detect pixel, or a pixel condition: the pixel to watch.
    Pixel,
}

/// Something an editor needs from the real screen (or a file picker). The
/// editor stays open with its working copy until the answer comes back
/// through [`fulfil`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenRequest {
    /// Pick a point on the screen; answer with [`ScreenAnswer::Point`].
    PickPoint {
        /// The node being edited.
        node: String,
        /// Which of its points.
        field: PointField,
    },
    /// Drag out a search area; answer with [`ScreenAnswer::Region`].
    PickRegion {
        /// The node being edited.
        node: String,
    },
    /// Drag out a crop and save it as an image; answer with
    /// [`ScreenAnswer::Image`] holding the saved file's path.
    CaptureImage {
        /// The node being edited.
        node: String,
    },
    /// Pick a pixel: its position and colour. Answer with
    /// [`ScreenAnswer::Pixel`] (or `Colour` / `Point` for one half).
    PickColour {
        /// The node being edited.
        node: String,
    },
    /// Test the node's image or text against the screen now; answer with
    /// [`show_match_result`] (or `fulfil(.., Cancelled)`).
    TestMatch {
        /// The node being edited.
        node: String,
    },
    /// Choose an image file ("Browse…"); answer with
    /// [`ScreenAnswer::Image`].
    BrowseImage {
        /// The node being edited.
        node: String,
    },
}

impl ScreenRequest {
    /// The id of the node the request is for.
    pub fn node(&self) -> &str {
        match self {
            ScreenRequest::PickPoint { node, .. }
            | ScreenRequest::PickRegion { node }
            | ScreenRequest::CaptureImage { node }
            | ScreenRequest::PickColour { node }
            | ScreenRequest::TestMatch { node }
            | ScreenRequest::BrowseImage { node } => node,
        }
    }
}

/// What the screen gave back for a [`ScreenRequest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenAnswer {
    /// A point, in logical virtual-desktop pixels.
    Point(i32, i32),
    /// A region: x, y, width, height.
    Region([i32; 4]),
    /// The path of a captured or chosen image.
    Image(String),
    /// A pixel: where it is and its colour.
    Pixel(i32, i32, [u8; 3]),
    /// The user backed out; nothing changes.
    Cancelled,
}

/// The outcome of a match test, handed to
/// [`show_match_result`] by whoever ran the test.
#[derive(Clone, Debug, PartialEq)]
pub enum MatchResult {
    /// The image path is empty.
    NoImage,
    /// The template image could not be read.
    Unreadable,
    /// The test itself failed.
    Failed(String),
    /// The best image match, in whole percent, against what is needed.
    Image {
        /// The best score found.
        pct: u32,
        /// The confidence the node asks for.
        need: u32,
    },
    /// The text to find is empty.
    NoText,
    /// Text recognition is not available; the message says why.
    NoOcr(String),
    /// What text recognition found.
    Text {
        /// The recogniser's own multi-line summary.
        summary: String,
        /// Whether the text was found.
        matched: bool,
        /// The score of the find, 0 to 1.
        score: f64,
        /// The Min. confidence the node asks for, 0 to 1.
        need: f64,
        /// A first-tier (exact) match rather than a fuzzy one.
        strong: bool,
    },
}

/// Everything about the editor that is open, beside the node itself.
#[derive(Default)]
pub struct EdState {
    /// The Key editor's key capture.
    pub capture: keys::Capture,
    /// The result of the last match test.
    pub result: Option<MatchResult>,
    /// The validation problem OK ran into: title and text.
    pub problem: Option<(String, String)>,
    /// The error-handling block is expanded.
    pub errors_open: bool,
    /// Kinds the family choice switched away from, so switching back
    /// restores what was typed.
    pub stash: Vec<Kind>,
    /// Condition tests the condition choice switched away from.
    pub tests: Vec<Test>,
    /// The image shown in the click-point picker.
    pub preview: Option<preview::Preview>,
    /// A multi-line text box has the keyboard, so Enter is a new line.
    pub multiline_focus: bool,
}

/// One open node editor: the node's id, the working copy and its state.
pub struct Session {
    /// The id of the node being edited.
    pub id: String,
    /// The working copy every field edits.
    pub work: Node,
    /// The node was dropped from the palette and never set: Cancel removes it.
    pub is_new: bool,
    /// OK or Cancel was pressed; the panel is sliding out.
    pub closed: bool,
    /// The editor's own state.
    pub state: EdState,
}

impl Session {
    /// A session on the node `id`, or `None` when there is no such node.
    pub fn open(script: &macronaut_core::script::Script, id: &str) -> Option<Session> {
        let node = script.node(id)?.clone();
        let is_new = matches!(node.kind, Kind::Unset(_));
        let mut work = node;
        if let Kind::Unset(u) = &work.kind {
            work.kind = kinds::first_kind(&u.family);
        }
        Some(Session {
            id: id.to_string(),
            work,
            is_new,
            closed: false,
            state: EdState::default(),
        })
    }
}

/// The editors' part of the window state.
#[derive(Default)]
pub struct Editors {
    /// The node editor that is open (or sliding out).
    pub session: Option<Session>,
    /// The Node settings panel's rows.
    pub node_settings: node_settings::Bulk,
    /// The Name or Delay before prompt's value.
    pub prompt: prompts::Prompt,
}

/// The editor's view of the world for one frame: the skin, the node id,
/// the script's node names and the screen request that is out.
pub(crate) struct Ed<'a> {
    /// The look.
    pub sk: Skin<'a>,
    /// The id of the node being edited.
    pub id: &'a str,
    /// Every node name in the script, for the Go to and recovery lists.
    pub names: &'a [String],
    /// The screen request that is out for this editor, if any.
    pub pending: Option<&'a ScreenRequest>,
    /// A request raised this frame.
    pub ask: Option<ScreenRequest>,
    /// The editor's own state.
    pub st: &'a mut EdState,
}

impl Ed<'_> {
    /// Whether `req` is the request that is out.
    pub fn waiting(&self, req: &ScreenRequest) -> bool {
        self.pending == Some(req)
    }
    /// Whether any request is out, so the controls that raise one rest.
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
}

/// Draws the editor of node `node_id` in a centred panel over `bounds`
/// and applies OK or Cancel. Called by the overlay for
/// `Overlay::NodeEditor`; `open` is false while the panel slides out.
pub fn node_editor(
    app: &mut App,
    ctx: &Context,
    sk: Skin,
    id: Id,
    open: bool,
    bounds: Rect,
    node_id: &str,
) {
    shell::node_editor(app, ctx, sk, id, open, bounds, node_id);
}

/// Writes the answer to `request` into the open editor's working copy and
/// clears the request. An answer for a node whose editor is not open is
/// dropped.
pub fn fulfil(app: &mut App, request: &ScreenRequest, answer: ScreenAnswer) {
    if app.ui.screen_request.as_ref() == Some(request) {
        app.ui.screen_request = None;
    }
    let Some(s) = app.ui.editor.session.as_mut() else {
        return;
    };
    if s.id != request.node() || s.closed {
        return;
    }
    answer::apply_answer(&mut s.work, &mut s.state, request, answer);
}

/// Shows the result of a match test in the open editor of `node` and clears
/// a `TestMatch` request for it.
pub fn show_match_result(app: &mut App, node: &str, result: MatchResult) {
    if matches!(&app.ui.screen_request, Some(ScreenRequest::TestMatch { node: n }) if n == node) {
        app.ui.screen_request = None;
    }
    if let Some(s) = app.ui.editor.session.as_mut()
        && s.id == node
    {
        s.state.result = Some(result);
    }
}

/// The working copy of `node` while its editor is open: the values a match
/// test or picker should use, saved or not.
pub fn working<'a>(app: &'a App, node: &str) -> Option<&'a Node> {
    app.ui
        .editor
        .session
        .as_ref()
        .filter(|s| s.id == node && !s.closed)
        .map(|s| &s.work)
}
