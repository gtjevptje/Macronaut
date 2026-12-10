// SPDX-License-Identifier: GPL-3.0-or-later
//! The dev screenshot run (`--screenshot <file> [--theme] [--zoom]
//! [--state]`): puts the window in a named state, draws a few frames, saves
//! the window as a PNG and quits. Used to look at every state of the shell
//! without driving the desktop.

use crate::app::{App, RunState, RunTarget, Shot};
use crate::canvas::shots::CanvasShot;
use crate::runner::scripted::Stage;
use crate::ui::editors::{MatchResult, Session};
use crate::ui::overlay::Overlay;
use crate::ui::settings::Section;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The frame on which the picture is taken: late enough for fonts, the
/// first fit and every opening animation to have settled.
const SHOT_FRAME: u32 = 24;
/// Give up after this many frames if the picture never arrives.
const GIVE_UP_FRAME: u32 = 600;

/// A state of the window that `--state` can photograph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShotState {
    /// The window as it opens.
    #[default]
    Default,
    /// The auto-clicker drawer open.
    Clicker,
    /// The Library panel open.
    Library,
    /// The run log panel open.
    Runlog,
    /// The script in the middle of a run: the running node lit, a key
    /// held, the run log open.
    Running,
    /// The auto-clicker running with its drawer closed.
    Clicking,
    /// A run that stopped on a failed step.
    RunFailed,
    /// A whole run in the run log.
    RunlogFull,
    /// The Library with no scripts in it.
    LibraryEmpty,
    /// The Settings & Stats drawer open on this section; Statistics with
    /// a run in progress and a history.
    SettingsAt(Section),
    /// Statistics before anything has run.
    StatsEmpty,
    /// The Help panel.
    Help,
    /// The unsaved-changes question on closing.
    ConfirmUnsaved,
    /// A node editor open: Click, Key, Type, Detect image, Detect text,
    /// If / Else, Loop or Auto-click.
    Edit(EditShot),
    /// `readme-*`: a picture for the README.
    Readme(crate::shot_readme::ReadmeShot),
    /// The one-time zoom hint over the default canvas (every other shot
    /// leaves it out).
    ZoomHint,
    /// The guide's Clear step: Star Macronaut on the canvas after its run.
    ClearHint,
    /// The Node settings panel.
    NodeSettings,
    /// A canvas state: routes, a node menu, empty, zoomed out, 300 nodes.
    Canvas(crate::canvas::shots::CanvasShot),
    /// A start-up moment: an update, the crash consent, the star question
    /// or the recovery offer.
    Startup(crate::startup::shots::StartupShot),
    /// A screen overlay, the recording window or the match preview.
    Outside(crate::outside::shots::OutsideShot),
}

/// Which node editor an `edit-*` state opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditShot {
    /// `edit-click`.
    Click,
    /// `edit-key`.
    Key,
    /// `edit-type`.
    Type,
    /// `edit-detect-image`.
    DetectImage,
    /// `edit-detect-text`.
    DetectText,
    /// `edit-if`.
    If,
    /// `edit-loop`.
    Loop,
    /// `edit-autoclick`.
    AutoClick,
}

impl ShotState {
    /// The state named on the command line.
    pub fn from_name(name: &str) -> Option<ShotState> {
        Some(match name {
            "default" => ShotState::Default,
            "clicker" => ShotState::Clicker,
            "library" => ShotState::Library,
            "runlog" => ShotState::Runlog,
            "running" => ShotState::Running,
            "library-empty" => ShotState::LibraryEmpty,
            "settings-hotkeys" => ShotState::SettingsAt(Section::Hotkeys),
            "settings-safety" => ShotState::SettingsAt(Section::Safety),
            "settings-mouse" => ShotState::SettingsAt(Section::Mouse),
            "settings-typing" => ShotState::SettingsAt(Section::Typing),
            "settings-appearance" => ShotState::SettingsAt(Section::Appearance),
            "settings-updates" => ShotState::SettingsAt(Section::Updates),
            "settings-privacy" => ShotState::SettingsAt(Section::Privacy),
            "settings-about" => ShotState::SettingsAt(Section::About),
            "stats" => ShotState::SettingsAt(Section::Statistics),
            "stats-empty" => ShotState::StatsEmpty,
            "help" => ShotState::Help,
            "confirm-unsaved" => ShotState::ConfirmUnsaved,
            "edit-click" => ShotState::Edit(EditShot::Click),
            "edit-key" => ShotState::Edit(EditShot::Key),
            "edit-type" => ShotState::Edit(EditShot::Type),
            "edit-detect-image" => ShotState::Edit(EditShot::DetectImage),
            "edit-detect-text" => ShotState::Edit(EditShot::DetectText),
            "edit-if" => ShotState::Edit(EditShot::If),
            "edit-loop" => ShotState::Edit(EditShot::Loop),
            "edit-autoclick" => ShotState::Edit(EditShot::AutoClick),
            "node-settings" => ShotState::NodeSettings,
            "zoom-hint" => ShotState::ZoomHint,
            "clear-hint" => ShotState::ClearHint,
            "clicking" => ShotState::Clicking,
            "run-failed" => ShotState::RunFailed,
            "runlog-full" => ShotState::RunlogFull,
            "canvas-routes" => ShotState::Canvas(CanvasShot::Routes),
            "canvas-menu-node" => ShotState::Canvas(CanvasShot::MenuNode),
            "canvas-empty" => ShotState::Canvas(CanvasShot::Empty),
            "canvas-zoomed-out" => ShotState::Canvas(CanvasShot::ZoomedOut),
            "canvas-300" => ShotState::Canvas(CanvasShot::Big),
            other if other.starts_with("readme-") => ShotState::Readme(
                crate::shot_readme::ReadmeShot::from_name(&other["readme-".len()..])?,
            ),
            other if other.starts_with("starter-") => {
                ShotState::Canvas(CanvasShot::Starter(other["starter-".len()..].parse().ok()?))
            }
            other => match crate::startup::shots::StartupShot::from_name(other) {
                Some(shot) => ShotState::Startup(shot),
                None => ShotState::Outside(crate::outside::shots::OutsideShot::from_name(other)?),
            },
        })
    }
}

/// Sets the app up for a screenshot run.
pub fn arm(app: &mut App, path: PathBuf, zoom: Option<f32>, state: ShotState) {
    // Absolute now: a state may change the working folder (readme-detect).
    let path = std::path::absolute(&path).unwrap_or(path);
    app.shot = Some(Shot {
        path,
        frames: 0,
        zoom,
        focus: None,
        done: Arc::new(AtomicBool::new(false)),
    });
    // The hint belongs to a first look, not to every picture of the app.
    app.settings.zoom_hint_shown = !matches!(state, ShotState::ZoomHint);
    apply(app, state);
}

/// Puts the window in `state`.
pub fn apply(app: &mut App, state: ShotState) {
    match state {
        ShotState::Default | ShotState::ZoomHint => {}
        ShotState::ClearHint => {
            if let Some((_, star)) = macronaut_core::starters::all()
                .into_iter()
                .find(|(n, _)| *n == macronaut_core::starters::STAR_MACRONAUT)
            {
                app.script = star;
                app.saved = app.script.clone();
                app.name = macronaut_core::starters::STAR_MACRONAUT.into();
            }
            crate::ui::clear_hint::arm(app);
        }
        ShotState::Clicker => app.ui.drawer_open = true,
        ShotState::Library => {
            crate::shot_fixtures::library(app);
            app.open(Overlay::Library);
        }
        ShotState::LibraryEmpty => {
            app.ui.library.loaded = true;
            app.open(Overlay::Library);
        }
        ShotState::SettingsAt(section) => {
            crate::shot_fixtures::settings(app);
            if section == Section::Statistics {
                crate::shot_fixtures::stats(app);
            }
            app.ui.settings_tab = section.index();
            app.open(Overlay::Settings);
        }
        ShotState::StatsEmpty => {
            crate::shot_fixtures::settings(app);
            app.ui.settings_tab = Section::Statistics.index();
            app.open(Overlay::Settings);
        }
        ShotState::Help => app.open(Overlay::Help),
        ShotState::ConfirmUnsaved => {
            app.script.add(
                macronaut_core::script::Kind::Wait(Default::default()),
                260.0,
                0.0,
            );
            app.name = "Farm loop".into();
            app.open(Overlay::Unsaved(crate::ui::overlay::Leave::Quit));
        }
        ShotState::Runlog => {
            app.ui.runlog_open = true;
        }
        ShotState::Running => replay(app, Stage::Running),
        ShotState::RunFailed => replay(app, Stage::Failed),
        ShotState::RunlogFull => replay(app, Stage::Done),
        ShotState::Clicking => {
            app.run.target = RunTarget::Clicker;
            app.run.state = RunState::Running {
                clicks: 1284,
                started: std::time::Instant::now(),
            };
        }
        ShotState::Edit(which) => {
            let id = edit_target(app, which);
            // The match tests' result lines, shown with a made-up result so
            // their look can be checked without a screen.
            let result = match which {
                EditShot::DetectImage => Some(MatchResult::Image { pct: 93, need: 80 }),
                EditShot::DetectText => Some(MatchResult::Text {
                    summary: "Found \"Play\" (score 0.96)
Read: Play  Options  Quit"
                        .into(),
                    matched: true,
                    score: 0.96,
                    need: 0.5,
                    strong: true,
                }),
                _ => None,
            };
            app.ui.editor.session = Session::open(&app.script, &id);
            if let (Some(s), Some(r)) = (app.ui.editor.session.as_mut(), result) {
                s.state.result = Some(r);
            }
            app.open(Overlay::NodeEditor(id));
        }
        ShotState::NodeSettings => app.open(Overlay::NodeSettings),
        ShotState::Readme(shot) => crate::shot_readme::apply(app, shot),
        ShotState::Canvas(shot) => crate::canvas::shots::apply(app, shot),
        ShotState::Startup(shot) => crate::startup::shots::apply(app, shot),
        ShotState::Outside(s) => crate::outside::shots::apply(app, s),
    }
}

/// The demo node an `edit-*` state opens; the demo script has no Detect
/// image or Auto-click, so those are added beside it.
fn edit_target(app: &mut App, which: EditShot) -> String {
    use macronaut_core::script::*;
    let found = |app: &App, f: fn(&Kind) -> bool| {
        app.script
            .nodes
            .iter()
            .find(|n| f(&n.kind))
            .map(|n| n.id.clone())
            .unwrap_or_default()
    };
    match which {
        EditShot::Click => found(app, |k| matches!(k, Kind::Click(_))),
        EditShot::Key => found(app, |k| matches!(k, Kind::Key(_))),
        EditShot::Type => found(app, |k| matches!(k, Kind::Type(_))),
        EditShot::DetectText => found(app, |k| matches!(k, Kind::DetectText(_))),
        EditShot::If => found(app, |k| matches!(k, Kind::If(_))),
        EditShot::Loop => found(app, |k| matches!(k, Kind::Loop(_))),
        EditShot::DetectImage => app.script.add(
            Kind::DetectImage(DetectImage {
                target: ImageTarget {
                    image_path: concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/assets/macronaut_icon_256.png"
                    )
                    .into(),
                    region: Some([0, 0, 1280, 720]),
                    timeout_s: 10.0,
                    ..Default::default()
                },
                then: ThenClick {
                    click: true,
                    offset_x: 40,
                    offset_y: -30,
                    ..Default::default()
                },
                ..Default::default()
            }),
            0.0,
            520.0,
        ),
        EditShot::AutoClick => app.script.add(
            Kind::AutoClick(AutoClick {
                interval_ms: 100.0,
                use_fixed: true,
                fixed_x: 960,
                fixed_y: 540,
                click_limit: 500,
                ..Default::default()
            }),
            0.0,
            520.0,
        ),
    }
}

/// Puts the open script in the middle of a told run (no thread, no input).
fn replay(app: &mut App, stage: Stage) {
    let msgs = crate::runner::scripted::demo_run(&app.script, stage);
    crate::runner::glue::replay(app, msgs, 0.0);
}

/// Moves a screenshot run on by one frame.
pub fn step(app: &mut App, ctx: &egui::Context) {
    let Some(shot) = app.shot.as_mut() else {
        return;
    };
    shot.frames += 1;
    if shot.frames == 2
        && let Some(z) = shot.zoom
    {
        let view = app.canvas.view_rect();
        let centre = app.canvas.pan + view.size() / (2.0 * app.canvas.zoom);
        app.canvas.zoom = z;
        app.canvas.pan = centre - view.size() / (2.0 * z);
        app.canvas.run.refollow();
    }
    if shot.frames == 2
        && let Some(r) = shot.focus
    {
        let view = app.canvas.view_rect();
        let mut free = view;
        let d = &app.design;
        if app.ui.runlog_open {
            free.max.x -= d.s("runlog_panel_w");
        }
        if app.ui.drawer_open {
            // The drawer hangs over the canvas's left edge from the window's.
            free.min.x = free.min.x.max(d.s("gap_l") + d.s("clicker_drawer_w"));
        }
        let free = free.shrink(d.s("gap_l"));
        let z = (free.width() / r.width()).min(free.height() / r.height());
        app.canvas.zoom = z;
        // Centred across, the top of the frame at the top: what is above
        // stays out of the picture, the free room goes below.
        let x = r.center().x - (free.center().x - view.min.x) / z;
        let y = r.min.y - (free.min.y - view.min.y) / z;
        app.canvas.pan = egui::vec2(x, y);
        app.canvas.run.refollow();
    }
    if shot.frames == SHOT_FRAME {
        let done = shot.done.clone();
        let path = shot.path.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.resolution();
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                let _ =
                    image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgba8);
                done.store(true, Ordering::SeqCst);
            }),
        ));
    }
    if shot.done.load(Ordering::SeqCst) || shot.frames > GIVE_UP_FRAME {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_has_a_name() {
        for name in [
            "default",
            "clicker",
            "library",
            "runlog",
            "running",
            "library-empty",
            "settings-hotkeys",
            "settings-safety",
            "settings-mouse",
            "settings-typing",
            "settings-appearance",
            "settings-updates",
            "settings-privacy",
            "settings-about",
            "stats",
            "stats-empty",
            "help",
            "confirm-unsaved",
            "edit-click",
            "edit-key",
            "edit-type",
            "edit-detect-image",
            "edit-detect-text",
            "edit-if",
            "edit-loop",
            "edit-autoclick",
            "node-settings",
            "zoom-hint",
            "clear-hint",
            "readme-hero",
            "readme-clicker",
            "readme-detect",
            "clicking",
            "run-failed",
            "runlog-full",
            "canvas-routes",
            "canvas-menu-node",
            "canvas-empty",
            "canvas-zoomed-out",
            "canvas-300",
            "update-available",
            "update-ready",
            "crash-consent",
            "star",
            "recovery",
            "overlay-point",
            "overlay-region",
            "overlay-colour",
            "recording",
            "match-preview",
        ] {
            assert!(ShotState::from_name(name).is_some(), "{name}");
        }
        assert_eq!(ShotState::from_name("Clicker"), None);
    }

    /// Draws each state for a few frames in a headless egui context (no
    /// window) and checks it paints and does not panic.
    fn draw_states(states: &[ShotState]) {
        use crate::ui::overlay::Overlay;
        for &state in states {
            let design = crate::theme::Design::load().unwrap();
            let mut app = App::new(design, crate::demo::script(), "test");
            apply(&mut app, state);
            let ctx = egui::Context::default();
            let input = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 780.0),
                )),
                ..Default::default()
            };
            let mut shapes = 0;
            for _ in 0..3 {
                let mut out = ctx.run_ui(input(), |ui| crate::ui::draw(&mut app, ui));
                out.textures_delta.clear();
                shapes = out.shapes.len();
            }
            assert!(shapes > 50, "{state:?} painted only {shapes} shapes");
            if state == ShotState::Library {
                assert_eq!(app.ui.overlay, Overlay::Library);
            }
        }
    }

    /// Every state, dealt over four tests so the harness draws them in
    /// parallel.
    fn every_state() -> Vec<ShotState> {
        use crate::outside::shots::OutsideShot;
        vec![
            ShotState::Default,
            ShotState::Clicker,
            ShotState::Library,
            ShotState::Runlog,
            ShotState::Running,
            ShotState::LibraryEmpty,
            ShotState::SettingsAt(Section::Hotkeys),
            ShotState::SettingsAt(Section::Safety),
            ShotState::SettingsAt(Section::Mouse),
            ShotState::SettingsAt(Section::Typing),
            ShotState::SettingsAt(Section::Appearance),
            ShotState::SettingsAt(Section::Updates),
            ShotState::SettingsAt(Section::Privacy),
            ShotState::SettingsAt(Section::About),
            ShotState::SettingsAt(Section::Statistics),
            ShotState::StatsEmpty,
            ShotState::Help,
            ShotState::ConfirmUnsaved,
            ShotState::Edit(EditShot::Click),
            ShotState::Edit(EditShot::DetectImage),
            ShotState::Edit(EditShot::AutoClick),
            ShotState::NodeSettings,
            ShotState::Clicking,
            ShotState::RunFailed,
            ShotState::RunlogFull,
            ShotState::Canvas(CanvasShot::Routes),
            ShotState::Canvas(CanvasShot::MenuNode),
            ShotState::Canvas(CanvasShot::Empty),
            ShotState::Canvas(CanvasShot::Big),
            ShotState::Startup(crate::startup::shots::StartupShot::UpdateAvailable),
            ShotState::Startup(crate::startup::shots::StartupShot::UpdateReady),
            ShotState::Startup(crate::startup::shots::StartupShot::CrashConsent),
            ShotState::Startup(crate::startup::shots::StartupShot::Star),
            ShotState::Startup(crate::startup::shots::StartupShot::Recovery),
            ShotState::Outside(OutsideShot::OverlayPoint),
            ShotState::Outside(OutsideShot::OverlayRegion),
            ShotState::Outside(OutsideShot::OverlayColour),
            ShotState::Outside(OutsideShot::Recording),
            ShotState::Outside(OutsideShot::MatchPreview),
        ]
    }

    fn every_nth_state(n: usize) -> Vec<ShotState> {
        every_state().into_iter().skip(n).step_by(4).collect()
    }

    #[test]
    fn every_state_draws_headless_first_quarter() {
        draw_states(&every_nth_state(0));
    }

    #[test]
    fn every_state_draws_headless_second_quarter() {
        draw_states(&every_nth_state(1));
    }

    #[test]
    fn every_state_draws_headless_third_quarter() {
        draw_states(&every_nth_state(2));
    }

    #[test]
    fn every_state_draws_headless_fourth_quarter() {
        draw_states(&every_nth_state(3));
    }
}
