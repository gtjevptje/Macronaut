// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Give feedback" box (variant B, the maintainer, 13 Dec 2026): pick Bug, Idea
//! or Something else, write it, see exactly what goes along, and send it to
//! the developer: the same Sentry project as crash reports, never a public
//! page. No browser, no account. Pressing Send is the consent.
//!
//! A bug gets a picture of the window taken the moment the box opens. The
//! "Attached" row shows the thumbnail (× removes it) and a chip for each
//! thing that goes along; clicking a chip switches that one off or on.
//! Opened from About & legal and from the star question's "Report a
//! problem". A small link still offers the public GitHub page.

use crate::app::App;
use crate::ui::icons::{self, Icon};
use crate::ui::kit::{self, Button, Skin, Tone};
use crate::ui::question;
use crate::ui::settings::about::open_external;
use egui::{
    Align, Color32, Context, Id, Layout, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui,
    vec2,
};
use macronaut_shell::crash::feedback::{self as fb, Feedback, Kind};
use macronaut_shell::version::ISSUES_URL;
use std::sync::{Arc, Mutex};

/// The panel title.
pub const TITLE: &str = "Give feedback";
/// The heading of the row of what goes along.
pub const ATTACHED: &str = "ATTACHED";
/// The line under the attachments.
pub const WARNING: &str = "Don't include personal information.";
/// The reply address field's hint.
pub const EMAIL_HINT: &str = "Email, if you'd like a reply (optional)";
/// The public alternative.
pub const PUBLIC_LINK: &str = "Report publicly on GitHub";
/// The screenshot's chip.
pub const SHOT_CHIP: &str = "Screenshot";
/// The log's chip.
pub const LOG_CHIP: &str = "Last 200 log lines";
/// The confirmation.
pub const SENT_TEXT: &str = "Sent, thank you.";
/// Added to it by the send that opens the Legacy look.
pub const UNLOCKED_TEXT: &str = "Legacy appearance unlocked";
/// The most a user can type (Sentry takes 4096).
pub const MAX_CHARS: usize = 4000;
/// Frames the box stays hidden waiting for the window picture.
const CAPTURE_GIVE_UP: u32 = 30;

/// The switch's label of a kind.
pub fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Bug => "Bug",
        Kind::Idea => "Idea",
        Kind::Other => "Something else",
    }
}

/// The text box's grey hint for a kind.
pub fn placeholder(k: Kind) -> &'static str {
    match k {
        Kind::Bug => "What did you do, and what happened instead?",
        Kind::Idea => "What would you like Macronaut to do, and why?",
        Kind::Other => "Tell us what's on your mind.",
    }
}

fn kind_icon(k: Kind) -> Icon {
    match k {
        Kind::Bug => icons::warning,
        Kind::Idea => icons::star,
        Kind::Other => icons::speech,
    }
}

/// Where the box is.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Being written.
    Editing,
    /// On its way; the buttons wait.
    Sending,
    /// Sentry took it.
    Sent,
    /// It did not go: why, in words. The text stays.
    Failed(String),
}

/// The attached window picture.
#[derive(Clone)]
pub struct Shot {
    /// The PNG that is sent.
    pub png: Vec<u8>,
    /// The thumbnail on screen.
    pub texture: Option<egui::TextureHandle>,
    /// Pixel size of the picture.
    pub size: [usize; 2],
}

/// A window picture as the callback hands it over: width, height, RGBA.
type Picture = (usize, usize, Vec<u8>);

/// A picture of the window on its way: the box is hidden meanwhile, so it
/// is not in the picture.
#[derive(Clone, Default)]
pub struct Capture {
    /// Frames since the box hid.
    frames: u32,
    /// Filled by the screenshot callback.
    got: Arc<Mutex<Option<Picture>>>,
}

/// The open box.
#[derive(Clone)]
pub struct FeedbackBox {
    /// Bug, idea or something else.
    pub kind: Kind,
    /// What the user wrote.
    pub text: String,
    /// The reply address.
    pub email: String,
    /// The attached picture.
    pub shot: Option<Shot>,
    /// The user took the picture away: a bug does not take a new one.
    pub shot_removed: bool,
    /// The picture's chip is on.
    pub send_shot: bool,
    /// The script's chip is on.
    pub send_script: bool,
    /// The log's chip is on.
    pub send_log: bool,
    /// The run log as it was when the box opened; `None` when there is none.
    pub log: Option<String>,
    /// The open script's name, as its chip shows it.
    pub script_name: String,
    /// Sending, sent or failed.
    pub phase: Phase,
    /// This send unlocked the Legacy appearance.
    pub unlocked_now: bool,
    /// A picture being taken.
    capture: Option<Capture>,
}

impl Default for FeedbackBox {
    fn default() -> Self {
        FeedbackBox {
            kind: Kind::Bug,
            text: String::new(),
            email: String::new(),
            shot: None,
            shot_removed: false,
            send_shot: true,
            send_script: true,
            send_log: true,
            log: None,
            script_name: String::new(),
            phase: Phase::Editing,
            unlocked_now: false,
            capture: None,
        }
    }
}

impl FeedbackBox {
    /// Send is allowed: something written, a sane address, not already on
    /// its way or sent.
    pub fn can_send(&self) -> bool {
        fb::has_text(&self.text)
            && fb::email_ok(&self.email)
            && matches!(self.phase, Phase::Editing | Phase::Failed(_))
    }

    /// The box is hidden for a picture of the window.
    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// Take a picture of the window on the next frame.
    pub fn take_screenshot(&mut self) {
        if self.capture.is_none() {
            self.capture = Some(Capture::default());
        }
        self.shot_removed = false;
        self.send_shot = true;
    }

    /// Drops a picture still to be taken (screenshot runs have no window
    /// to photograph).
    pub fn skip_capture(&mut self) {
        self.capture = None;
    }

    /// Switches the kind; a bug takes a picture when it has none yet (and
    /// the user did not take one away).
    pub fn set_kind(&mut self, k: Kind) {
        self.kind = k;
        if k == Kind::Bug && self.shot.is_none() && !self.shot_removed {
            self.take_screenshot();
        }
    }
}

/// The run log to offer: the live one, else the last run's saved log.
fn recent_log(app: &App) -> Option<String> {
    let live = app.live.log.text();
    let log = if live.trim().is_empty() {
        app.data
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.last_run_log()).ok())
    } else {
        Some(live)
    };
    log.filter(|l| !l.trim().is_empty())
}

/// Opens the box (a fresh one as a bug, which takes its picture at once;
/// or the one already open).
pub fn open(app: &mut App) {
    if app.ui.feedback.is_some() {
        return;
    }
    let mut b = FeedbackBox {
        log: recent_log(app),
        script_name: fb::script_file_name(&app.name),
        ..FeedbackBox::default()
    };
    b.set_kind(Kind::Bug);
    app.ui.feedback = Some(b);
    crate::startup::count_activity(app, macronaut_shell::usage::Activity::FeedbackOpened);
}

/// What is sent for the box as it stands.
pub fn feedback_of(app: &App, b: &FeedbackBox) -> Feedback {
    Feedback {
        kind: b.kind,
        message: b.text.clone(),
        email: b.email.trim().to_string(),
        screenshot: b
            .shot
            .as_ref()
            .filter(|_| b.send_shot)
            .map(|s| s.png.clone()),
        script: if b.send_script {
            serde_json::to_string_pretty(&app.script).ok()
        } else {
            None
        },
        script_name: b.script_name.clone(),
        log: b.log.clone().filter(|_| b.send_log),
    }
}

/// The job that sends the box, or `None` when Send is not allowed.
pub fn job(app: &App) -> Option<crate::startup::worker::Job> {
    let b = app.ui.feedback.as_ref()?;
    if !b.can_send() {
        return None;
    }
    Some(crate::startup::worker::Job::Feedback {
        feedback: feedback_of(app, b),
        now: macronaut_shell::platform::now_epoch(),
    })
}

/// Send (or Try again): hands the box to a background job; the window
/// never waits on the network.
pub fn send(app: &mut App) {
    let Some(job) = job(app) else { return };
    if let Some(b) = &mut app.ui.feedback {
        b.phase = Phase::Sending;
    }
    crate::startup::spawn_job(app, job);
}

/// The job's answer. The first send that goes opens the Legacy (Cosmic)
/// appearance, saved at once (an atomic write of settings.json).
pub fn on_sent(app: &mut App, result: Result<(), String>) {
    let ok = result.is_ok();
    if ok {
        crate::startup::count_activity(app, macronaut_shell::usage::Activity::FeedbackSent);
    }
    let unlocked_now = ok && !app.settings.legacy_unlocked;
    if unlocked_now {
        app.settings.legacy_unlocked = true;
        if let Some(d) = app.data.clone() {
            crate::store::flush_settings(app, &d);
        }
    }
    if let Some(b) = &mut app.ui.feedback {
        b.phase = match result {
            Ok(()) => Phase::Sent,
            Err(why) => Phase::Failed(why),
        };
        if ok {
            b.unlocked_now = unlocked_now;
        }
    }
}

/// PNG bytes of an RGBA picture.
pub fn encode_png(w: usize, h: usize, rgba: &[u8]) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, w as u32, h as u32, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

/// Turns a finished picture into the attachment.
fn take_capture(ctx: &Context, b: &mut FeedbackBox) {
    let Some(cap) = &mut b.capture else { return };
    let got = cap.got.lock().ok().and_then(|mut g| g.take());
    if let Some((w, h, rgba)) = got {
        b.capture = None;
        if let Some(png) = encode_png(w, h, &rgba) {
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let texture = ctx.load_texture("feedback-shot", img, egui::TextureOptions::LINEAR);
            b.shot = Some(Shot {
                png,
                texture: Some(texture),
                size: [w, h],
            });
            b.send_shot = true;
        }
        return;
    }
    cap.frames += 1;
    if cap.frames == 1 {
        // This frame is drawn without the box: photograph it.
        let slot = cap.got.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.resolution();
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                if let Ok(mut g) = slot.lock() {
                    *g = Some((w, h, bytes));
                }
            }),
        ));
    }
    if cap.frames > CAPTURE_GIVE_UP {
        b.capture = None;
    }
    ctx.request_repaint();
}

/// What a click in the box asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Send,
    Close,
    Kind(Kind),
    Screenshot,
    RemoveShot,
    ToggleShot,
    ToggleScript,
    ToggleLog,
    Public,
}

/// Draws the box, if open, over `bounds`. `escape` is an Escape press
/// taken from the overlay underneath.
pub fn show(app: &mut App, ctx: &Context, sk: Skin, bounds: Rect, escape: bool) {
    let Some(mut b) = app.ui.feedback.take() else {
        return;
    };
    if b.capturing() {
        take_capture(ctx, &mut b);
        if b.capturing() {
            app.ui.feedback = Some(b);
            return;
        }
    }
    let id = Id::unique("macronaut-feedback");
    let size = vec2(sk.n("feedback_w"), height(sk, &b));
    let mut act = None;
    let (out, _) = question::modal(ctx, sk, id, bounds, size, TITLE, escape, |ui| {
        act = body(ui, sk, &mut b);
    });
    let mut keep = true;
    match act {
        Some(Act::Send) => {
            app.ui.feedback = Some(b);
            send(app);
            return;
        }
        Some(Act::Close) => keep = false,
        Some(Act::Kind(k)) => b.set_kind(k),
        Some(Act::Screenshot) => b.take_screenshot(),
        Some(Act::RemoveShot) => {
            b.shot = None;
            b.shot_removed = true;
        }
        Some(Act::ToggleShot) => b.send_shot = !b.send_shot,
        Some(Act::ToggleScript) => b.send_script = !b.send_script,
        Some(Act::ToggleLog) => b.send_log = !b.send_log,
        Some(Act::Public) => open_external(ISSUES_URL),
        None => {}
    }
    // Escape or the cross close it, except while it is on its way.
    if out.close && b.phase != Phase::Sending {
        keep = false;
    }
    if keep {
        if b.capturing() {
            ctx.request_repaint();
        }
        app.ui.feedback = Some(b);
    }
}

/// The panel height for what the box shows.
fn height(sk: Skin, b: &FeedbackBox) -> f32 {
    let row = sk.n("control_h");
    let (gs, gm, gl) = (sk.n("gap_s"), sk.n("gap_m"), sk.n("gap_l"));
    let chrome = 2.0 * gl + row + gs + gl + row;
    if b.phase == Phase::Sent {
        return chrome + row + if b.unlocked_now { row } else { 0.0 };
    }
    let attached = if b.shot.is_some() {
        sk.n("feedback_thumb_h").max(row)
    } else {
        row
    };
    let failed = if matches!(b.phase, Phase::Failed(_)) {
        row + gs
    } else {
        0.0
    };
    chrome
        + row // the switch
        + gm
        + sk.n("feedback_text_h")
        + gm
        + sk.n("font_body") + gs // "ATTACHED"
        + attached
        + gm
        + row // the warning
        + gs
        + row // the address
        + failed
        + gl // the label line and the button row run taller than their font
}

fn small(ui: &mut Ui, sk: Skin, text: &str, colour: Color32) {
    ui.label(
        RichText::new(text)
            .font(sk.font(sk.n("font_body")))
            .color(colour),
    );
}

/// The full-width Bug / Idea / Something else switch.
fn kind_switch(ui: &mut Ui, sk: Skin, current: Kind, enabled: bool) -> Option<Kind> {
    let h = sk.n("control_h");
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let radius = sk.n("radius_control");
    ui.painter().rect(
        outer,
        radius,
        sk.c("input_bg"),
        Stroke::new(1.0, sk.c("border")),
        StrokeKind::Inside,
    );
    let inner = outer.shrink(3.0);
    let n = Kind::ALL.len() as f32;
    let cell_w = (inner.width() - 3.0 * (n - 1.0)) / n;
    let mut picked = None;
    for (i, k) in Kind::ALL.into_iter().enumerate() {
        let cell = Rect::from_min_size(
            egui::pos2(inner.min.x + i as f32 * (cell_w + 3.0), inner.min.y),
            vec2(cell_w, inner.height()),
        );
        let resp = ui
            .interact(
                cell,
                ui.scope_id().with(("feedback-kind", i)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = k == current;
        if on {
            ui.painter().rect(
                cell,
                radius - 2.0,
                sk.c("panel2"),
                Stroke::new(1.0, sk.c("accent")),
                StrokeKind::Inside,
            );
        } else if resp.hovered() && enabled {
            ui.painter().rect_filled(cell, radius - 2.0, sk.c("hover"));
        }
        let ink = if on { sk.c("text") } else { sk.c("muted") };
        let font = sk.font(sk.n("font_control"));
        let galley = ui
            .painter()
            .layout_no_wrap(kind_label(k).to_string(), font, ink);
        let s = sk.n("font_control");
        let gap = sk.n("gap_s");
        let total = s + gap + galley.size().x;
        let x = cell.center().x - total / 2.0;
        let icon = Rect::from_min_size(egui::pos2(x, cell.center().y - s / 2.0), vec2(s, s));
        kind_icon(k)(ui.painter(), icon, ink);
        ui.painter().galley(
            egui::pos2(x + s + gap, cell.center().y - galley.size().y / 2.0),
            galley,
            ink,
        );
        if resp.clicked() && enabled && !on {
            picked = Some(k);
        }
    }
    picked
}

/// The multi-line text box in the theme.
fn text_box(ui: &mut Ui, sk: Skin, text: &mut String, hint: &str, enabled: bool) {
    let width = ui.available_width();
    let h = sk.n("feedback_text_h");
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let frame_idx = ui.painter().add(egui::Shape::Noop);
    let inner = rect.shrink(sk.n("gap_m") * 0.75);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let resp = egui::ScrollArea::vertical()
        .id_salt("feedback-text")
        .max_height(inner.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.add_enabled(
                enabled,
                TextEdit::multiline(text)
                    .frame(egui::Frame::NONE)
                    .font(sk.font(sk.n("font_control")))
                    .text_color(sk.c("text"))
                    .hint_text(RichText::new(hint).color(sk.c("muted")))
                    .char_limit(MAX_CHARS)
                    .desired_width(inner.width())
                    .desired_rows(5),
            )
        })
        .inner;
    let focus = resp.has_focus();
    ui.painter().set(
        frame_idx,
        egui::epaint::RectShape::new(
            rect,
            sk.n("radius_control"),
            sk.c("input_bg"),
            Stroke::new(
                if focus { 1.5 } else { 1.0 },
                sk.c(if focus { "accent" } else { "border" }),
            ),
            StrokeKind::Inside,
        ),
    );
}

/// A rounded chip: green with a tick when on, dashed-muted when off, or a
/// plain "+" chip that adds something.
fn chip(ui: &mut Ui, sk: Skin, text: &str, state: Option<bool>, enabled: bool) -> bool {
    let h = sk.n("control_h") * 0.8;
    let font = sk.font(sk.n("font_body"));
    let s = sk.n("font_body");
    let pad = sk.n("gap_m");
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
    let w = pad + s + sk.n("gap_s") + galley.size().x + pad;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(match state {
            Some(true) => "Goes along. Click to leave it out.",
            Some(false) => "Left out. Click to send it along.",
            None => "Take a picture of the Macronaut window",
        });
    let (ink, border) = match state {
        Some(true) => (sk.c("green"), sk.c("green")),
        _ => (sk.c("muted"), sk.c("border")),
    };
    let fill = if resp.hovered() && enabled {
        sk.c("hover")
    } else {
        sk.c("panel2")
    };
    ui.painter().rect_filled(rect, h / 2.0, fill);
    if state == Some(false) {
        // Dashed: the item is left out.
        let pts = [
            rect.left_top() + vec2(h / 2.0, 0.0),
            rect.right_top() - vec2(h / 2.0, 0.0),
        ];
        let bottom = [
            rect.left_bottom() + vec2(h / 2.0, 0.0),
            rect.right_bottom() - vec2(h / 2.0, 0.0),
        ];
        for line in [pts, bottom] {
            ui.painter().extend(egui::Shape::dashed_line(
                &line,
                Stroke::new(1.0, border),
                4.0,
                3.0,
            ));
        }
        for (c, a) in [(rect.left_center(), 90.0f32), (rect.right_center(), -90.0)] {
            let centre = c + vec2(if a > 0.0 { h / 2.0 } else { -h / 2.0 }, 0.0);
            ui.painter().add(egui::Shape::circle_stroke(
                centre,
                h / 2.0,
                Stroke::new(1.0, kit::fade(border, 0.6)),
            ));
        }
    } else {
        ui.painter()
            .rect_stroke(rect, h / 2.0, Stroke::new(1.0, border), StrokeKind::Inside);
    }
    let icon = Rect::from_min_size(
        egui::pos2(rect.min.x + pad, rect.center().y - s / 2.0),
        vec2(s, s),
    );
    match state {
        Some(true) => icons::check(ui.painter(), icon, ink),
        Some(false) => {}
        None => icons::plus(ui.painter(), icon, ink),
    }
    ui.painter().galley(
        egui::pos2(
            icon.max.x + sk.n("gap_s"),
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        ink,
    );
    resp.clicked() && enabled
}

/// The thumbnail with its remove cross.
fn thumbnail(ui: &mut Ui, sk: Skin, shot: &Shot, enabled: bool) -> bool {
    let h = sk.n("feedback_thumb_h");
    let aspect = shot.size[0] as f32 / shot.size[1].max(1) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(h * aspect, h), Sense::hover());
    if let Some(t) = &shot.texture {
        ui.painter().image(
            t.id(),
            rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    ui.painter().rect_stroke(
        rect,
        sk.n("radius_control") / 2.0,
        Stroke::new(1.0, sk.c("border")),
        StrokeKind::Inside,
    );
    let s = 18.0;
    let cross = Rect::from_center_size(rect.right_top() + vec2(-3.0, 3.0), vec2(s, s));
    let r = ui
        .interact(
            cross,
            ui.scope_id().with("feedback-remove-shot"),
            Sense::click(),
        )
        .on_hover_text("Remove the screenshot")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if r.hovered() {
        sk.c("red")
    } else {
        sk.c("panel2")
    };
    ui.painter().circle(
        cross.center(),
        s / 2.0,
        fill,
        Stroke::new(1.0, sk.c("border")),
    );
    icons::close(ui.painter(), cross.shrink(s * 0.28), sk.c("text"));
    r.clicked() && enabled
}

fn attached_row(ui: &mut Ui, sk: Skin, b: &FeedbackBox, enabled: bool) -> Option<Act> {
    let mut act = None;
    let h = if b.shot.is_some() {
        sk.n("feedback_thumb_h").max(sk.n("control_h"))
    } else {
        sk.n("control_h")
    };
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), h),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = sk.n("gap_s");
            if let Some(shot) = &b.shot {
                if thumbnail(ui, sk, shot, enabled) {
                    act = Some(Act::RemoveShot);
                }
                ui.add_space(sk.n("gap_s"));
                if chip(ui, sk, SHOT_CHIP, Some(b.send_shot), enabled) {
                    act = Some(Act::ToggleShot);
                }
            } else if chip(ui, sk, SHOT_CHIP, None, enabled) {
                act = Some(Act::Screenshot);
            }
            if chip(ui, sk, &b.script_name, Some(b.send_script), enabled) {
                act = Some(Act::ToggleScript);
            }
            if b.log.is_some() && chip(ui, sk, LOG_CHIP, Some(b.send_log), enabled) {
                act = Some(Act::ToggleLog);
            }
        },
    );
    act
}

fn body(ui: &mut Ui, sk: Skin, b: &mut FeedbackBox) -> Option<Act> {
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut act = None;
    if b.phase == Phase::Sent {
        question::message(ui, sk, SENT_TEXT);
        if b.unlocked_now {
            ui.add_space(sk.n("gap_s"));
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), sk.n("control_h")),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = sk.n("gap_s");
                    let s = sk.n("font_body") + 2.0;
                    let (r, _) = ui.allocate_exact_size(vec2(s, s), Sense::hover());
                    icons::star(ui.painter(), r, sk.c("green"));
                    small(ui, sk, UNLOCKED_TEXT, sk.c("green"));
                },
            );
        }
        ui.add_space(sk.n("gap_l"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if Button::new("Close")
                .tone(Tone::Accent)
                .show(ui, sk)
                .clicked()
            {
                act = Some(Act::Close);
            }
        });
        return act;
    }
    let editable = b.phase != Phase::Sending;
    if let Some(k) = kind_switch(ui, sk, b.kind, editable) {
        act = Some(Act::Kind(k));
    }
    ui.add_space(sk.n("gap_m"));
    text_box(ui, sk, &mut b.text, placeholder(b.kind), editable);
    ui.add_space(sk.n("gap_m"));
    ui.label(
        RichText::new(ATTACHED)
            .font(sk.font(sk.n("font_body")))
            .color(sk.c("muted"))
            .extra_letter_spacing(1.0),
    );
    ui.add_space(sk.n("gap_s"));
    if let Some(a) = attached_row(ui, sk, b, editable) {
        act = Some(a);
    }
    ui.add_space(sk.n("gap_m"));
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), sk.n("control_h")),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = sk.n("gap_s");
            let s = sk.n("font_body") + 2.0;
            let (r, _) = ui.allocate_exact_size(vec2(s, s), Sense::hover());
            icons::warning(ui.painter(), r, sk.c("amber"));
            small(ui, sk, WARNING, sk.c("amber"));
        },
    );
    ui.add_space(sk.n("gap_s"));
    let email_ok = fb::email_ok(&b.email);
    let r = ui
        .add_enabled_ui(editable, |ui| {
            kit::text_field(ui, sk, &mut b.email, ui.available_width(), EMAIL_HINT)
        })
        .inner;
    if !email_ok && !r.has_focus() {
        ui.painter().rect_stroke(
            r.rect,
            sk.n("radius_control"),
            Stroke::new(1.5, sk.c("red")),
            StrokeKind::Inside,
        );
    }
    if b.email.chars().count() > fb::MAX_EMAIL_CHARS {
        b.email = b.email.chars().take(fb::MAX_EMAIL_CHARS).collect();
    }
    if let Phase::Failed(why) = &b.phase {
        ui.add_space(sk.n("gap_s"));
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), sk.n("control_h")),
            Layout::left_to_right(Align::Center),
            |ui| small(ui, sk, why, sk.c("red")),
        );
    }
    ui.add_space(sk.n("gap_l"));
    let failed = matches!(b.phase, Phase::Failed(_));
    let can_send = b.can_send();
    ui.horizontal(|ui| {
        let link = ui
            .add(
                egui::Label::new(
                    RichText::new(PUBLIC_LINK)
                        .font(sk.font(sk.n("font_body")))
                        .color(sk.c("muted"))
                        .underline(),
                )
                .sense(Sense::click()),
            )
            .on_hover_text("Opens a new GitHub issue in your browser (needs a GitHub account)")
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if link.clicked() {
            act = Some(Act::Public);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = sk.n("gap_s");
            let label = match b.phase {
                Phase::Sending => "Sending…",
                _ if failed => "Try again",
                _ => "Send",
            };
            if Button::new(label)
                .tone(Tone::Primary)
                .enabled(can_send)
                .tooltip(if fb::has_text(&b.text) {
                    "Send it to the developer"
                } else {
                    "Write something first"
                })
                .show(ui, sk)
                .clicked()
                && can_send
            {
                act = Some(Act::Send);
            }
            if Button::new("Cancel")
                .tone(Tone::Ghost)
                .enabled(b.phase != Phase::Sending)
                .show(ui, sk)
                .clicked()
            {
                act = Some(Act::Close);
            }
        });
    });
    act
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::startup::worker::{Job, Msg};

    fn app() -> App {
        let design = crate::theme::Design::load().unwrap();
        App::new(design, crate::demo::script(), "Roblox farm")
    }

    fn opened() -> App {
        let mut a = app();
        open(&mut a);
        a
    }

    fn sent(a: &App) -> Feedback {
        let Some(Job::Feedback { feedback, .. }) = job(a) else {
            panic!("no job")
        };
        feedback
    }

    #[test]
    fn send_waits_for_text_and_a_sane_address() {
        let mut b = FeedbackBox::default();
        assert!(!b.can_send(), "empty");
        b.text = "   \n".into();
        assert!(!b.can_send(), "blank");
        b.text = "The picker misses".into();
        assert!(b.can_send());
        b.email = "nope".into();
        assert!(!b.can_send());
        b.email = "a@b.co".into();
        assert!(b.can_send());
        b.phase = Phase::Sending;
        assert!(!b.can_send(), "not twice");
        b.phase = Phase::Failed("down".into());
        assert!(b.can_send(), "Try again");
    }

    #[test]
    fn a_bug_takes_its_picture_when_the_box_opens_and_ideas_do_not() {
        let a = opened();
        let b = a.ui.feedback.as_ref().unwrap();
        assert_eq!(b.kind, Kind::Bug);
        assert!(b.capturing(), "the picture is on its way");
        assert_eq!(b.script_name, "Roblox farm.json");

        let mut b = FeedbackBox::default();
        b.set_kind(Kind::Idea);
        assert!(!b.capturing());
        b.shot_removed = true;
        b.set_kind(Kind::Bug);
        assert!(!b.capturing(), "the user took it away: no new one");
        b.take_screenshot();
        assert!(b.capturing() && !b.shot_removed && b.send_shot);
    }

    #[test]
    fn the_kind_and_each_chip_reach_the_job() {
        let mut a = opened();
        assert!(job(&a).is_none(), "nothing written");
        let b = a.ui.feedback.as_mut().unwrap();
        b.text = "hello".into();
        b.log = Some("one\ntwo\n".into());
        b.shot = Some(Shot {
            png: b"\x89PNG".to_vec(),
            texture: None,
            size: [4, 3],
        });
        let f = sent(&a);
        assert_eq!((f.kind, f.message.as_str()), (Kind::Bug, "hello"));
        assert!(f.screenshot.is_some() && f.script.is_some() && f.log.is_some());
        assert_eq!(f.script_name, "Roblox farm.json");

        for (which, check) in [
            (Act::ToggleShot, 0usize),
            (Act::ToggleScript, 1),
            (Act::ToggleLog, 2),
        ] {
            let mut a2 = opened();
            *a2.ui.feedback.as_mut().unwrap() = a.ui.feedback.clone().unwrap();
            let b = a2.ui.feedback.as_mut().unwrap();
            match which {
                Act::ToggleShot => b.send_shot = false,
                Act::ToggleScript => b.send_script = false,
                _ => b.send_log = false,
            }
            let f = sent(&a2);
            let present = [f.screenshot.is_some(), f.script.is_some(), f.log.is_some()];
            for (i, p) in present.iter().enumerate() {
                assert_eq!(*p, i != check, "{which:?} switches off only its own");
            }
        }

        a.ui.feedback.as_mut().unwrap().kind = Kind::Idea;
        assert_eq!(sent(&a).kind, Kind::Idea);
    }

    #[test]
    fn the_answer_shows_sent_or_keeps_the_text_to_try_again() {
        let mut a = opened();
        a.ui.feedback.as_mut().unwrap().text = "keep me".into();
        send(&mut a);
        assert_eq!(a.ui.feedback.as_ref().unwrap().phase, Phase::Sending);
        crate::startup::handle(&mut a, Msg::FeedbackSent(Err("no network".into())));
        let b = a.ui.feedback.as_ref().unwrap();
        assert_eq!(b.phase, Phase::Failed("no network".into()));
        assert_eq!(b.text, "keep me");
        assert!(b.can_send());
        crate::startup::handle(&mut a, Msg::FeedbackSent(Ok(())));
        assert_eq!(a.ui.feedback.as_ref().unwrap().phase, Phase::Sent);
    }

    #[test]
    fn a_picture_becomes_a_png() {
        let rgba = [255u8, 0, 0, 255].repeat(4);
        let png = encode_png(2, 2, &rgba).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
    }

    #[test]
    fn no_word_says_privately() {
        for k in Kind::ALL {
            assert!(!placeholder(k).to_lowercase().contains("private"));
        }
        for t in [TITLE, WARNING, EMAIL_HINT, PUBLIC_LINK, SENT_TEXT, LOG_CHIP] {
            assert!(!t.to_lowercase().contains("private"), "{t}");
        }
    }

    /// Draws the window with the box open in a headless egui context, in
    /// each phase, and checks the box paints its words. The box hides for
    /// one picture first; with no real window the picture never comes, so
    /// it shows again after the give-up.
    #[test]
    fn the_box_draws_offscreen_in_every_phase() {
        for phase in [
            Phase::Editing,
            Phase::Sending,
            Phase::Failed("Could not reach the feedback service.".into()),
            Phase::Sent,
        ] {
            let mut a = opened();
            {
                let b = a.ui.feedback.as_mut().unwrap();
                b.phase = phase.clone();
                b.log = Some("x\n".into());
            }
            let ctx = egui::Context::default();
            let input = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 780.0),
                )),
                ..Default::default()
            };
            let mut texts = String::new();
            for _ in 0..(CAPTURE_GIVE_UP + 4) {
                let mut out = ctx.run_ui(input(), |ui| crate::ui::draw(&mut a, ui));
                out.textures_delta.clear();
                texts.clear();
                for s in &out.shapes {
                    collect_text(&s.shape, &mut texts);
                }
            }
            let b = a.ui.feedback.as_ref().expect("still open");
            assert!(!b.capturing(), "{phase:?}: gave up on the picture");
            assert!(texts.contains(TITLE), "{phase:?}: {texts}");
            if phase == Phase::Sent {
                assert!(texts.contains(SENT_TEXT));
            } else {
                for w in [
                    "Bug",
                    "Something else",
                    ATTACHED,
                    SHOT_CHIP,
                    "Roblox farm.json",
                    LOG_CHIP,
                    WARNING,
                    PUBLIC_LINK,
                ] {
                    assert!(texts.contains(w), "{phase:?}: {w} missing in {texts}");
                }
                assert!(!texts.to_lowercase().contains("privately"));
            }
        }
    }

    fn collect_text(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(t) => {
                out.push_str(&t.galley.job.text);
                out.push('\n');
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, out)),
            _ => {}
        }
    }
}
