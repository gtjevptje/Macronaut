// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns what the canvas asked for this frame into what opens over the
//! window: a node's editor, its error handling, or the Name and Delay
//! before prompts. The canvas only queues [`Request`]s, so it never needs
//! the window state.

use super::Request;
use crate::app::App;
use crate::ui::editors::Session;
use crate::ui::overlay::Overlay;
use macronaut_core::script::Kind;

/// Nodes whose double-click or Edit… opens nothing: Start and End have no
/// settings (a name is set with Name…) and a bend's double-click removes it.
fn has_editor(kind: &Kind) -> bool {
    !matches!(kind, Kind::Start | Kind::End | Kind::Reroute)
}

/// Serves the canvas's requests of this frame.
pub fn serve(app: &mut App) {
    for request in app.canvas.take_requests() {
        match request {
            Request::Edit { id, fresh } => {
                let Some(kind) = app.script.node(&id).map(|n| n.kind.clone()) else {
                    continue;
                };
                if !has_editor(&kind) {
                    continue;
                }
                if fresh {
                    // A comment box just placed: Cancel takes it away again,
                    // as an unset step's Cancel does.
                    if let Some(mut s) = Session::open(&app.script, &id) {
                        s.is_new = true;
                        app.ui.editor.session = Some(s);
                    }
                }
                app.open(Overlay::NodeEditor(id));
            }
            Request::ErrorHandling(id) => {
                if let Some(mut s) = Session::open(&app.script, &id) {
                    s.state.errors_open = true;
                    app.ui.editor.session = Some(s);
                    app.open(Overlay::NodeEditor(id));
                }
            }
            Request::Name(id) => app.open(Overlay::NodeName(id)),
            Request::Delay(id) => app.open(Overlay::NodeDelay(id)),
        }
    }
}
