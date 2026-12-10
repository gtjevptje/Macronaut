// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything that reaches outside the window: global hotkeys, the tray,
//! screen overlays, match tests and the recorder. The live parts sit
//! behind one object that only [`start`] makes, on a real launch, so tests
//! and screenshot runs never install a hook, add a tray icon, grab the
//! screen or open a window over the desktop.

pub mod capture;
pub mod geometry;
pub mod hotkeys;
#[cfg(windows)]
mod live;
pub mod matchtest;
pub mod overlay;
pub mod preview;
pub mod recorder;
pub mod recording;
pub mod routing;
#[cfg(windows)]
mod screen;
pub mod shots;
pub mod tray;

use crate::app::App;
use crate::ui::kit::Skin;
use egui::{Context, Rect};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The main monitor's scale, read once on a real launch.
static PRIMARY_SCALE: OnceLock<f64> = OnceLock::new();

/// Physical pixels per logical pixel on the main monitor: the system's
/// answer on a real launch, 1.0 in tests and screenshot runs.
pub fn primary_scale() -> f64 {
    PRIMARY_SCALE.get().copied().unwrap_or(1.0)
}

/// Says `text` in a silent tray notification, or in the window's toast
/// when there is no tray (tests, screenshot runs, a tray Windows refused).
pub fn say(app: &mut App, ctx: &Context, text: &str) {
    #[cfg(windows)]
    if app.outside.live.is_some() {
        live::notify(app, ctx, text);
        return;
    }
    let now = ctx.input(|i| i.time);
    app.ui.toasts.push(text, now);
}

/// The outside world as the app holds it.
#[derive(Default)]
pub struct OutsideState {
    #[cfg(windows)]
    live: Option<live::Live>,
    #[cfg(windows)]
    screen: screen::ScreenState,
    preview: Option<preview::Shown>,
    preview_escape: bool,
    shot: Option<shots::ShotView>,
    last_ui: Option<Instant>,
}

/// Connects the app to the outside world on a real launch: reads the
/// monitor scale (before the settings are loaded, which convert 2.x
/// regions with it) and makes the live parts, which install themselves
/// once the data folder is known.
pub fn start(app: &mut App, ctx: &Context) {
    #[cfg(windows)]
    {
        let _ = PRIMARY_SCALE.set(macronaut_win::desktop::primary_scale());
        app.outside.live = Some(live::Live::new(ctx.clone()));
    }
    #[cfg(not(windows))]
    let _ = (app, ctx);
}

/// The way out (a hook on `Startup::on_quit`, pushed when the live parts
/// install): the recorder's hooks, the hotkey hook and the tray icon go,
/// and an overlay or match test still up is dropped unanswered.
pub fn release(app: &mut App) {
    #[cfg(windows)]
    {
        if let Some(l) = app.outside.live.take() {
            l.release();
        }
        app.outside.screen = screen::ScreenState::default();
    }
    app.outside.preview = None;
    app.outside.shot = None;
}

/// Called before every frame and while the window is hidden: hotkeys,
/// tray, recorder, overlays and tests move on here.
pub fn logic(app: &mut App, ctx: &Context) {
    if app.outside.preview.is_some() {
        // Escape closes the preview, not the editor under it.
        app.outside.preview_escape = crate::ui::question::take_escape(ctx);
    }
    #[cfg(windows)]
    if app.outside.live.is_some() {
        screen::logic(app, ctx);
        let up = app.outside.screen.overlay_up();
        live::logic(app, ctx, up);
        // A hidden or minimised window draws nothing, so the run would
        // not move on; move it here.
        let stale = app
            .outside
            .last_ui
            .is_none_or(|t| t.elapsed() > Duration::from_millis(200));
        if stale {
            if app.run.tick(Instant::now()) {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
            crate::runner::pump(app, ctx);
        }
    }
}

/// Draws what the outside world shows in the window: the overlay (its own
/// window on a real launch, inside this one in a screenshot run) and the
/// match test preview.
pub fn show(app: &mut App, ctx: &Context, sk: Skin, bounds: Rect) {
    app.outside.last_ui = Some(Instant::now());
    #[cfg(windows)]
    screen::show(app, ctx, sk);
    shots::show(app, ctx, sk);
    let escape = std::mem::take(&mut app.outside.preview_escape);
    if let Some(p) = app.outside.preview.as_mut()
        && preview::show(ctx, sk, bounds, p, escape)
    {
        app.outside.preview = None;
    }
}
