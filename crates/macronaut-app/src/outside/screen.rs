// SPDX-License-Identifier: GPL-3.0-or-later
//! Serving the window's screen requests on a real launch: the overlays
//! (one at a time, over a frozen screenshot of the whole desktop), the
//! match tests and the image browser. The window gets out of the way where
//! 2.3.7's did, and comes back when the answer is in.

use super::geometry::Desk;
use super::matchtest::{self, JobMsg, Probe};
use super::overlay::{self, Done, Mode, Picture, Pointer, Purpose};
use crate::app::App;
use crate::ui::editors::{self, MatchResult, ScreenAnswer, ScreenRequest};
use crate::ui::kit::Skin;
use crate::ui::settings::SettingsRequest;
use egui::{Context, TextureHandle, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// The frozen screen under an overlay.
struct Shot {
    desk: Desk,
    rgba: Vec<u8>,
    texture: Option<TextureHandle>,
}

/// An overlay from request to answer.
struct Up {
    purpose: Purpose,
    mode: Mode,
    asked: Instant,
    shot: Option<Shot>,
    pointer: Pointer,
    /// Corrections of the overlay window's place sent so far.
    placed: u8,
    hid: bool,
}

/// A match test going on.
struct Job {
    node: String,
    rx: Receiver<JobMsg>,
    hid: bool,
}

/// The overlay or test in progress.
#[derive(Default)]
pub struct ScreenState {
    up: Option<Up>,
    job: Option<Job>,
}

impl ScreenState {
    /// A screen overlay shows or is about to.
    pub fn overlay_up(&self) -> bool {
        self.up.is_some()
    }
}

fn settle(app: &App) -> Duration {
    Duration::from_secs_f32(app.design.s("screen_settle_s"))
}

fn window(ctx: &Context, visible: bool) {
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(visible));
    if visible {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
    }
}

/// Takes up a new request, grabs the screen once the window is out of the
/// way, and reads a running test.
pub fn logic(app: &mut App, ctx: &Context) {
    take_request(app, ctx);
    let settle = settle(app);
    if let Some(up) = app.outside.screen.up.as_mut()
        && up.shot.is_none()
    {
        let wait = if up.hid { settle } else { Duration::ZERO };
        if up.asked.elapsed() >= wait {
            match macronaut_win::capture::grab() {
                Ok(f) => {
                    up.shot = Some(Shot {
                        desk: Desk {
                            x: f.desktop.x,
                            y: f.desktop.y,
                            w: f.width,
                            h: f.height,
                        },
                        rgba: f.rgba,
                        texture: None,
                    });
                }
                Err(e) => {
                    tracing::error!("the screen could not be grabbed: {e}");
                    finish(app, ctx, Done::Cancel);
                    return;
                }
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
    if app.outside.screen.up.is_some() {
        // The overlay is a child of the window: keep its frames coming
        // while the window itself is hidden.
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::RequestPaintWhileHidden);
    }
    read_job(app, ctx);
}

/// Starts serving the request waiting in the window, if any.
fn take_request(app: &mut App, ctx: &Context) {
    let st = &app.outside.screen;
    if st.up.is_some() || st.job.is_some() {
        return;
    }
    let purpose = if let Some(req) = app.ui.screen_request.clone() {
        match req {
            ScreenRequest::TestMatch { node } => return test(app, ctx, node),
            ScreenRequest::BrowseImage { .. } => return browse(app, req),
            r => Purpose::Editor(r),
        }
    } else if app.ui.settings_request == Some(SettingsRequest::PickRegion) {
        Purpose::SettingsRegion
    } else if app.ui.pick_spot_requested {
        Purpose::Spot
    } else {
        return;
    };
    let Some(mode) = purpose.mode() else {
        return;
    };
    let hid = purpose.hides_window();
    if hid {
        window(ctx, false);
    }
    app.outside.screen.up = Some(Up {
        purpose,
        mode,
        asked: Instant::now(),
        shot: None,
        pointer: Pointer::default(),
        placed: 0,
        hid,
    });
    ctx.request_repaint_after(Duration::from_millis(50));
}

/// Ends the overlay with `done`: answers whoever asked and brings the
/// window back.
fn finish(app: &mut App, ctx: &Context, done: Done) {
    let Some(up) = app.outside.screen.up.take() else {
        return;
    };
    if up.hid {
        window(ctx, true);
    }
    match up.purpose {
        Purpose::Editor(req) => {
            let answer = editor_answer(app, ctx, &req, done, up.shot.as_ref());
            editors::fulfil(app, &req, answer);
        }
        Purpose::SettingsRegion => {
            app.ui.settings_request = None;
            if let Done::Region(r) = done {
                crate::ui::settings::set_click_region(app, r);
            }
        }
        Purpose::Spot => {
            app.ui.pick_spot_requested = false;
            if let Done::Point(x, y) = done {
                app.clicker.fixed_x = i64::from(x);
                app.clicker.fixed_y = i64::from(y);
                app.clicker.use_fixed = true;
            }
        }
    }
}

/// What a node editor gets back: a capture is saved first.
fn editor_answer(
    app: &mut App,
    ctx: &Context,
    req: &ScreenRequest,
    done: Done,
    shot: Option<&Shot>,
) -> ScreenAnswer {
    match (req, done) {
        (_, Done::Cancel) => ScreenAnswer::Cancelled,
        (ScreenRequest::CaptureImage { .. }, Done::Region(r)) => {
            let (Some(data), Some(shot)) = (app.data.as_ref(), shot) else {
                return ScreenAnswer::Cancelled;
            };
            let now = macronaut_shell::clock::now_naive();
            match super::capture::save(&data.captures_dir(), now, &shot.rgba, shot.desk, r) {
                Ok(path) => ScreenAnswer::Image(path.to_string_lossy().into_owned()),
                Err(e) => {
                    let t = ctx.input(|i| i.time);
                    app.ui.toasts.push(&format!("Capture failed: {e}"), t);
                    ScreenAnswer::Cancelled
                }
            }
        }
        (_, Done::Region(r)) => ScreenAnswer::Region(r),
        (_, Done::Point(x, y)) => ScreenAnswer::Point(x, y),
        // A pixel target is stored in screenshot pixels, counted from the
        // desktop's top-left rather than the main monitor's.
        (_, Done::Pixel(x, y, c)) => match shot {
            Some(s) => ScreenAnswer::Pixel(x - s.desk.x, y - s.desk.y, c),
            None => ScreenAnswer::Cancelled,
        },
    }
}

/// Escape from the global hook: the overlay ends as if Escape was pressed
/// in it.
pub fn cancel(app: &mut App, ctx: &Context) {
    finish(app, ctx, Done::Cancel);
}

/// Draws the overlay window and reads what the user does in it.
pub fn show(app: &mut App, ctx: &Context, sk: Skin) {
    let Some(up) = app.outside.screen.up.as_mut() else {
        return;
    };
    let Some(shot) = up.shot.as_mut() else {
        return;
    };
    let texture = shot
        .texture
        .get_or_insert_with(|| {
            super::shots::upload(ctx, "macronaut-screen-overlay", shot.desk, &shot.rgba)
        })
        .id();
    let scale = super::primary_scale() as f32;
    let (pos, size) = super::geometry::placement(shot.desk, scale);
    let builder = ViewportBuilder::default()
        .with_title("Macronaut")
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_active(true)
        .with_position(pos2(pos[0], pos[1]))
        .with_inner_size(vec2(size[0], size[1]));
    let id = ViewportId::from_hash_of("macronaut-screen-overlay");
    let (mode, desk) = (up.mode, shot.desk);
    let rgba = std::mem::take(&mut shot.rgba);
    let mut pointer = std::mem::take(&mut up.pointer);
    let mut placed = up.placed;
    let done = ctx.show_viewport_immediate(id, builder, |ui, _class| {
        // Windows may scale the window by another monitor's DPI than the
        // main one: once its real scale is known, put it right.
        let ppp = ui.ctx().pixels_per_point();
        if placed < 2 {
            let (p, s) = super::geometry::placement(desk, ppp);
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::OuterPosition(pos2(p[0], p[1])));
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::InnerSize(vec2(s[0], s[1])));
            placed += 1;
        }
        let rect = ui.ctx().content_rect();
        let pic = Picture {
            desk,
            texture,
            rgba: &rgba,
        };
        let done = overlay::interact(ui, rect, mode, &pic, &mut pointer);
        overlay::paint(ui.painter(), rect, sk, mode, &pic, &pointer);
        ui.ctx().request_repaint();
        done
    });
    if let Some(up) = app.outside.screen.up.as_mut() {
        up.pointer = pointer;
        up.placed = placed;
        if let Some(shot) = up.shot.as_mut() {
            shot.rgba = rgba;
        }
    }
    if let Some(done) = done {
        finish(app, ctx, done);
    }
}

/// Starts a match test of the editor's working copy.
fn test(app: &mut App, ctx: &Context, node: String) {
    let probe = editors::working(app, &node).and_then(matchtest::probe_of);
    let Some(probe) = probe else {
        editors::show_match_result(app, &node, MatchResult::Failed("nothing to test".into()));
        return;
    };
    if let Some(r) = matchtest::precheck(&probe) {
        editors::show_match_result(app, &node, r);
        return;
    }
    if let Probe::Text(_) = &probe
        && !macronaut_win::ocr::WinOcr::available()
    {
        let why = "Text recognition unavailable.";
        editors::show_match_result(app, &node, MatchResult::NoOcr(why.into()));
        return;
    }
    window(ctx, false);
    let wake = {
        let ctx = ctx.clone();
        move || ctx.request_repaint()
    };
    let rx = matchtest::spawn(probe, settle(app), wake);
    app.outside.screen.job = Some(Job {
        node,
        rx,
        hid: true,
    });
}

/// Reads the running test: the window comes back once the screen is
/// grabbed, the result goes to the editor and the preview opens.
fn read_job(app: &mut App, ctx: &Context) {
    let Some(job) = app.outside.screen.job.as_mut() else {
        return;
    };
    let done = loop {
        match job.rx.try_recv() {
            Ok(JobMsg::Grabbed) => {
                if job.hid {
                    window(ctx, true);
                    job.hid = false;
                }
            }
            Ok(JobMsg::Done(r, p)) => break (r, p),
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                break (MatchResult::Failed("the test stopped".into()), None);
            }
        }
    };
    let Some(job) = app.outside.screen.job.take() else {
        return;
    };
    if job.hid {
        window(ctx, true);
    }
    let (result, preview) = done;
    editors::show_match_result(app, &job.node, result);
    if let Some(p) = preview {
        if let Some(data) = app.data.as_ref() {
            let path = data.match_test_file();
            if let Err(e) = super::capture::write_png(&path, p.width, p.height, p.rgba.clone()) {
                tracing::warn!("the match test picture was not saved: {e}");
            }
        }
        app.outside.preview = Some(super::preview::Shown::new(*p));
    }
}

/// "Browse…": an image file for the editor.
fn browse(app: &mut App, req: ScreenRequest) {
    let picked = rfd::FileDialog::new()
        .set_title("Select Image")
        .add_filter("Images", &["png", "jpg", "jpeg", "bmp"])
        .pick_file();
    let answer = match picked {
        Some(p) => ScreenAnswer::Image(p.to_string_lossy().into_owned()),
        None => ScreenAnswer::Cancelled,
    };
    editors::fulfil(app, &req, answer);
}
