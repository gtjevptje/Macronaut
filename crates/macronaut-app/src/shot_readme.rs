// SPDX-License-Identifier: GPL-3.0-or-later
//! The README's pictures: `--state readme-hero`, `readme-clicker` and
//! `readme-detect`, made with
//! `Macronaut.exe --screenshot <png> --state readme-hero --size 1920x1080
//! --theme cosmic_deep`.
//!
//! All three show the Star Macronaut starter, saved and named, at a zoom
//! where its labels read: sections 3 and 4 ("Star it", "Leave no trace"),
//! which end at the lit End node. The whole script is too tall to read in
//! one window (fitted it sits at zoom 0.38, below the 0.42 where text is
//! drawn), so the picture shows the part where it does its job.
//!
//! The hero's run is a real one: the interpreter walks the script on a
//! pretend screen (signed in to GitHub, not starred yet), as the starter
//! tests do, and its reports are replayed into the window. Nothing touches
//! the real screen or input.

use crate::app::App;
use crate::runner::RunMsg;
use crate::ui::overlay::Overlay;
use egui::{Rect, pos2};
use macronaut_core::interp::Interpreter;
use macronaut_core::script::*;
use macronaut_core::starters::{self, STAR_MACRONAUT};
use macronaut_core::testing::FakeExecutor;
use std::cell::RefCell;
use std::rc::Rc;

/// Which README picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadmeShot {
    /// The showcase after a successful run, the run log open.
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

/// The showcase as the library hands it out.
pub fn showcase() -> Script {
    starters::all()
        .into_iter()
        .find(|(n, _)| *n == STAR_MACRONAUT)
        .map(|(_, s)| s)
        .unwrap_or_default()
}

/// The scene rectangle the picture frames: the comment boxes whose title
/// starts with "3 ·" or "4 ·".
pub fn focus(script: &Script) -> Option<Rect> {
    script
        .nodes
        .iter()
        .filter_map(|n| match &n.kind {
            Kind::Frame(f) if f.text.starts_with("3 ·") || f.text.starts_with("4 ·") => {
                let min = pos2(n.pos[0] as f32, n.pos[1] as f32);
                Some(Rect::from_min_size(min, egui::vec2(f.w as f32, f.h as f32)))
            }
            _ => None,
        })
        .reduce(|a, b| a.union(b))
}

/// The words GitHub shows someone signed in who has not starred.
const PAGE: [&str; 4] = ["Code", "Watch", "Fork", "Star"];
const RUN_UP: &str = "<run box>";
const MAXED: &str = "<maximised>";

/// The showcase's reports on a pretend screen where everything goes well,
/// spaced as a real run's would be.
pub fn happy_run(script: &Script) -> Vec<RunMsg> {
    let screen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let (seen, acted) = (screen.clone(), screen.clone());
    let mut ex = FakeExecutor::new()
        .sensing(move |c, _| {
            let sc = seen.borrow();
            let has = |w: &str| sc.iter().any(|x| x == w);
            Ok(match &c.test {
                Test::Text(t) => has(&t.text),
                // No GitHub page anywhere before the run; after Enter the
                // project page is in front.
                Test::Window(w) if w.anywhere => has("Fork"),
                Test::Window(w) if w.maximized == Some(false) => has("Fork") && !has(MAXED),
                Test::Window(w) if w.title.starts_with("Stargazers") => has("Code"),
                Test::Window(w) if !w.title.is_empty() => has("Fork"),
                Test::Window(w) => w.program == "explorer.exe" && has(RUN_UP),
                _ => false,
            })
        })
        .acting(move |n, _| {
            let mut sc = acted.borrow_mut();
            match &n.kind {
                Kind::DetectText(d) => {
                    let found = sc.contains(&d.target.text);
                    if found && d.then.click && d.target.text == "Code" {
                        sc.clear();
                        sc.extend(PAGE.iter().map(|w| w.to_string()));
                    }
                    if found && d.then.click && d.target.text == "Star" {
                        sc.retain(|w| w != "Star");
                        sc.push("Starred".into());
                    }
                    Ok(found)
                }
                Kind::Key(k) => {
                    let keys: Vec<&str> = k.keys.iter().map(String::as_str).collect();
                    match keys.as_slice() {
                        ["win", "r"] => sc.push(RUN_UP.into()),
                        ["enter"] if sc.iter().any(|w| w == RUN_UP) => {
                            sc.retain(|w| w != RUN_UP);
                            sc.extend(PAGE.iter().map(|w| w.to_string()));
                        }
                        ["ctrl", "w"] => sc.clear(),
                        _ => {}
                    }
                    Ok(true)
                }
                _ => Ok(true),
            }
        });
    let out: Rc<RefCell<Vec<RunMsg>>> = Rc::new(RefCell::new(vec![RunMsg::Backend {
        keyboard: "sendinput".into(),
        mouse: "sendinput".into(),
    }]));
    let at = Rc::new(RefCell::new(0.0f64));
    let (log, clock) = (out.clone(), at.clone());
    let status = Interpreter::new(script, &mut ex)
        .with_log(move |e| {
            *clock.borrow_mut() += 0.3;
            let t = *clock.borrow();
            log.borrow_mut().push(RunMsg::Event {
                at: t,
                event: e.clone(),
            });
        })
        .run();
    let t = *at.borrow();
    let mut msgs = out.take();
    msgs.push(RunMsg::Finished { at: t, status });
    msgs
}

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
        0.0,
        0.0,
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
    app.script = showcase();
    app.name = STAR_MACRONAUT.into();
    app.path = None;
    match shot {
        ReadmeShot::Hero => {
            let msgs = happy_run(&app.script);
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
    let focus = focus(&app.script);
    if let Some(s) = app.shot.as_mut() {
        s.focus = focus;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_core::exec::Status;

    #[test]
    fn the_happy_run_stars_and_thanks() {
        let s = showcase();
        let msgs = happy_run(&s);
        assert!(matches!(
            msgs.last(),
            Some(RunMsg::Finished {
                status: Status::Done,
                ..
            })
        ));
        let last_entered = msgs
            .iter()
            .filter_map(|m| match m {
                RunMsg::Event {
                    event: macronaut_core::interp::Event::NodeEnter { id, .. },
                    ..
                } => Some(id.clone()),
                _ => None,
            })
            .next_back()
            .unwrap_or_default();
        let end = s.node(&last_entered).map(|n| n.name.clone());
        assert_eq!(end.as_deref(), Some("thanks for becoming a stargazer"));
    }

    #[test]
    fn the_focus_holds_sections_three_and_four_and_the_ending() {
        let s = showcase();
        let r = focus(&s).expect("two sections");
        let end = s
            .nodes
            .iter()
            .find(|n| n.name == "thanks for becoming a stargazer")
            .expect("the ending");
        assert!(r.contains(pos2(end.pos[0] as f32, end.pos[1] as f32)));
        assert!(r.height() < 1200.0, "small enough to read: {r:?}");
    }

    #[test]
    fn every_state_has_a_name() {
        for n in ["hero", "clicker", "detect"] {
            assert!(ReadmeShot::from_name(n).is_some());
        }
        assert!(ReadmeShot::from_name("other").is_none());
    }
}
