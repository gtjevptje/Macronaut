// SPDX-License-Identifier: GPL-3.0-or-later
//! The README's pictures: `--state readme-hero`, `readme-clicker` and
//! `readme-detect`, made with
//! `Macronaut.exe --screenshot <png> --state readme-hero --size 1920x1080
//! --theme graphite`.
//!
//! All three show the example canvas (`demo`), saved and named, fitted to
//! the window. The hero's run is the scripted one the other run pictures
//! use (`runner::scripted`), replayed into the window: nothing runs, and
//! nothing touches the real screen or input.

use crate::app::App;
use crate::runner::scripted::{Stage, demo_run};
use crate::ui::overlay::Overlay;
use macronaut_core::script::*;

/// Which README picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadmeShot {
    /// The example after a run that went as it should, the run log open.
    Hero,
    /// The same canvas with the Auto-clicker drawer open.
    Clicker,
    /// The Detect Image editor over the same canvas.
    Detect,
}

impl ReadmeShot {
    /// The state named after `readme-`.
    pub fn from_name(name: &str) -> Option<ReadmeShot> {
        Some(match name {
            "hero" => ReadmeShot::Hero,
            "clicker" => ReadmeShot::Clicker,
            "detect" => ReadmeShot::Detect,
            _ => return None,
        })
    }
}

/// The name the pictures give the example.
pub const NAME: &str = "Example";

/// The Detect Image step the `detect` picture edits: the app's own icon,
/// found on screen and clicked. Its path is relative on purpose, so no
/// one's folder shows in the README.
fn detect_node(app: &mut App) -> String {
    let id = app.script.add(
        Kind::DetectImage(DetectImage {
            target: ImageTarget {
                image_path: r"images\macronaut-icon.png".into(),
                timeout_s: 10.0,
                ..Default::default()
            },
            then: ThenClick {
                click: true,
                ..Default::default()
            },
            ..Default::default()
        }),
        // Under Start and the Wait, where the example leaves room.
        0.0,
        26.0 * 11.0,
    );
    if let Some(n) = app.script.node_mut(&id) {
        n.name = "find the icon".into();
    }
    id
}

/// Writes the icon where the relative path finds it and works from there:
/// a folder of its own under the temp folder, for this screenshot run only.
fn icon_beside_cwd() {
    let dir = std::env::temp_dir().join("macronaut-readme-shot");
    let images = dir.join("images");
    let icon = include_bytes!("../assets/macronaut_icon_256.png");
    if std::fs::create_dir_all(&images).is_ok()
        && std::fs::write(images.join("macronaut-icon.png"), icon).is_ok()
    {
        let _ = std::env::set_current_dir(&dir);
    }
}

/// Puts the window in the README state `shot`.
pub fn apply(app: &mut App, shot: ReadmeShot) {
    // A settled copy: no first-look dot on Feedback, no shimmer on the
    // closed Auto-clicker button.
    app.settings.feedback_seen = true;
    app.settings.autoclicker_seen = true;
    app.settings.panel_intro_done = true;
    app.script = crate::demo::script();
    app.name = NAME.into();
    app.path = None;
    match shot {
        ReadmeShot::Hero => {
            let msgs = demo_run(&app.script, Stage::Done);
            app.ui.runlog_open = true;
            crate::runner::glue::replay(app, msgs, 0.0);
        }
        ReadmeShot::Clicker => app.ui.drawer_open = true,
        ReadmeShot::Detect => {
            icon_beside_cwd();
            let id = detect_node(app);
            app.ui.editor.session = crate::ui::editors::Session::open(&app.script, &id);
            if let Some(s) = app.ui.editor.session.as_mut() {
                s.state.result = Some(crate::ui::editors::MatchResult::Image { pct: 96, need: 80 });
            }
            app.open(Overlay::NodeEditor(id));
        }
    }
    app.saved = app.script.clone();
    app.dirty = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::RunMsg;
    use macronaut_core::exec::Status;

    #[test]
    fn the_hero_run_ends_as_it_should() {
        let msgs = demo_run(&crate::demo::script(), Stage::Done);
        assert!(matches!(
            msgs.last(),
            Some(RunMsg::Finished {
                status: Status::Done,
                ..
            })
        ));
    }

    #[test]
    fn every_state_has_a_name() {
        for n in ["hero", "clicker", "detect"] {
            assert!(ReadmeShot::from_name(n).is_some());
        }
        assert!(ReadmeShot::from_name("other").is_none());
    }
}
