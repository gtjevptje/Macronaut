// SPDX-License-Identifier: GPL-3.0-or-later
//! The start-up moments as kit panels over the window: the update dialog
//! and its failure notice, the crash consent and the viewer
//! of what would be sent (7.5), and the star question (7.3). The words are
//! 2.3.7's, from the shell crate where it holds them. One shows at a time,
//! and only when nothing else is open over the window.

use super::{Moment, updates, use_question, welcome};
use crate::app::App;
use crate::ui::icons;
use crate::ui::kit::{Button, Skin, Tone};
use crate::ui::overlay::Overlay;
use crate::ui::question;
use crate::ui::settings::about::open_external;
use crate::ui::settings::updates::{UpdateChannel, UpdateStatus};
use egui::{Context, FontId, Id, Layout, Rect, RichText, Ui, Vec2, vec2};
use macronaut_shell::crash::{consent, harvest, send};
use macronaut_shell::star;
use macronaut_shell::version::APP_VERSION;

/// The panel title of the update dialog and every apply-mode message.
pub const UPDATE_TITLE: &str = "Macronaut update";
/// The title of the notice when the hand-over fails.
pub const UPDATE_FAILED_TITLE: &str = "Update failed";
/// The crash viewer's title.
pub const VIEWER_TITLE: &str = "Crash reports";

/// What the user did in a dialog this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    SkipVersion,
    Later,
    Install,
    Dismiss,
    SendYes,
    SendNo,
    SeeReports,
    DeleteReports,
    Star,
    Report,
    RunShowcase,
    WelcomeLater,
    Use(usize),
    UseSkip,
}

/// Height of `text` in `font` wrapped at `width`.
fn text_h(ctx: &Context, text: &str, font: FontId, width: f32) -> f32 {
    ctx.fonts_mut(|f| {
        f.layout(text.to_owned(), font, egui::Color32::WHITE, width)
            .size()
            .y
    })
}

/// A panel's full height around `content` of the given height: padding,
/// the title row, the gap under it, the button row.
fn panel_h(sk: Skin, content: f32) -> f32 {
    2.0 * sk.n("gap_l")
        + sk.n("control_h")
        + sk.n("gap_s")
        + content
        + sk.n("gap_l")
        + sk.n("control_h")
}

fn label(ui: &mut Ui, text: &str, font: FontId, colour: egui::Color32) {
    ui.label(RichText::new(text).font(font).color(colour));
}

/// Draws the first waiting moment and carries out the answer.
pub fn show(app: &mut App, ctx: &Context, sk: Skin, bounds: Rect) {
    let Some(moment) = app.startup.moments.first().cloned() else {
        return;
    };
    if app.ui.overlay != Overlay::None {
        return;
    }
    let id = Id::unique("macronaut-startup").with(moment_key(&moment));
    let escape = false;
    let (out, answer) = match &moment {
        Moment::Update => {
            let size = update_size(app, ctx, sk);
            question::modal(ctx, sk, id, bounds, size, UPDATE_TITLE, escape, |ui| {
                update_body(app, ui, sk)
            })
        }
        Moment::UpdateFailed(text) => {
            let size = text_size(ctx, sk, text, sk.n("startup_update_w"));
            question::modal(
                ctx,
                sk,
                id,
                bounds,
                size,
                UPDATE_FAILED_TITLE,
                escape,
                |ui| {
                    question::message(ui, sk, text);
                    question::buttons(ui, sk, &[("OK", Tone::Accent)]).map(|_| Answer::Dismiss)
                },
            )
        }
        Moment::CrashConsent { waiting } => {
            let size = consent_size(ctx, sk);
            question::modal(ctx, sk, id, bounds, size, consent::TITLE, escape, |ui| {
                consent_body(ui, sk, *waiting)
            })
        }
        Moment::CrashViewer { text, waiting } => {
            let size = vec2(sk.n("startup_viewer_w"), sk.n("startup_viewer_h"));
            question::modal(ctx, sk, id, bounds, size, VIEWER_TITLE, escape, |ui| {
                viewer_body(ui, sk, text, *waiting)
            })
        }
        Moment::Star => {
            let size = star_size(ctx, sk);
            question::modal(ctx, sk, id, bounds, size, star::TITLE, escape, |ui| {
                star_body(ui, sk)
            })
        }
        Moment::ShowcaseDone(title, text) => {
            let size = text_size(ctx, sk, text, sk.n("startup_update_w"));
            question::modal(ctx, sk, id, bounds, size, title, escape, |ui| {
                question::message(ui, sk, text);
                question::buttons(ui, sk, &[("OK", Tone::Accent)]).map(|_| Answer::Dismiss)
            })
        }
        Moment::Welcome => {
            let size = welcome_size(ctx, sk);
            question::modal(ctx, sk, id, bounds, size, welcome::TITLE, escape, |ui| {
                welcome_body(ui, sk)
            })
        }
        Moment::UseQuestion => {
            let size = use_size(ctx, sk);
            question::modal(
                ctx,
                sk,
                id,
                bounds,
                size,
                use_question::TITLE,
                escape,
                |ui| use_body(ui, sk),
            )
        }
    };
    let answer = answer.flatten();
    if let Some(a) = answer {
        act(app, ctx, &moment, a);
    } else if out.close {
        // The cross, Escape or a click outside: Later, Close, No thanks;
        // the crash question closed this way stays unanswered.
        if moment == Moment::Welcome {
            welcome::later(app);
        }
        if moment == Moment::UseQuestion {
            use_question::skip(app);
        }
        app.startup.moments.retain(|m| *m != moment);
    }
}

fn moment_key(m: &Moment) -> &'static str {
    match m {
        Moment::Update => "update",
        Moment::UpdateFailed(_) => "update-failed",
        Moment::CrashConsent { .. } => "consent",
        Moment::CrashViewer { .. } => "viewer",
        Moment::Star => "star",
        Moment::Welcome => "welcome",
        Moment::UseQuestion => "use-question",
        Moment::ShowcaseDone(..) => "showcase-done",
    }
}

fn act(app: &mut App, ctx: &Context, moment: &Moment, a: Answer) {
    let close = |app: &mut App| app.startup.moments.retain(|m| m != moment);
    match a {
        Answer::SkipVersion => {
            if let Some(info) = &app.startup.flow.info {
                app.settings.skip_version = info.version.clone();
            }
            super::save_settings(app);
            close(app);
        }
        Answer::Later | Answer::Dismiss => close(app),
        Answer::Install => super::install(app, ctx),
        Answer::SendYes | Answer::SendNo => {
            let yes = a == Answer::SendYes;
            let c = if yes {
                consent::Consent::On
            } else {
                consent::Consent::Off
            };
            app.settings.crash_reports = c.as_setting().into();
            if let Some(d) = &app.data
                && !yes
            {
                for p in harvest::pending(&d.crashes_dir()) {
                    harvest::discard(&p);
                }
                app.ui.settings_page.crash_pending = 0;
            }
            super::save_settings(app);
            close(app);
            if yes {
                super::upload_crashes(app);
            }
        }
        Answer::SeeReports => {
            let viewer = viewer_moment(app);
            app.startup.moments.insert(0, viewer);
        }
        Answer::DeleteReports => {
            if let Some(d) = &app.data {
                for p in harvest::pending(&d.crashes_dir()) {
                    harvest::discard(&p);
                }
            }
            app.ui.settings_page.crash_pending = 0;
            // Nothing is left to ask about; the one ask is not spent.
            app.startup
                .moments
                .retain(|m| !matches!(m, Moment::CrashViewer { .. } | Moment::CrashConsent { .. }));
        }
        Answer::Star | Answer::Report => {
            let choice = if a == Answer::Star {
                star::Choice::Star
            } else {
                star::Choice::Report
            };
            if let Some(url) = choice.url() {
                open_external(url);
            }
            close(app);
        }
        Answer::RunShowcase => welcome::run(app, ctx),
        Answer::WelcomeLater => welcome::later(app),
        Answer::Use(i) => use_question::answer(app, ctx, i),
        Answer::UseSkip => use_question::skip(app),
    }
}

/// The viewer: each waiting report as the exact event that would be sent.
pub fn viewer_moment(app: &App) -> Moment {
    let files = app
        .data
        .as_ref()
        .map(|d| harvest::pending(&d.crashes_dir()))
        .unwrap_or_default();
    let now = macronaut_shell::platform::now_epoch();
    let mut text = String::new();
    for f in &files {
        if let Some(report) = harvest::load(f) {
            let event = send::to_event(&report, &send::new_event_id(), now);
            text.push_str(&format!("── {} ──\n", harvest::summarize(&report)));
            text.push_str(&serde_json::to_string_pretty(&event).unwrap_or_default());
            text.push_str("\n\n");
        }
    }
    if text.is_empty() && !files.is_empty() {
        text = "(unreadable)".into();
    }
    Moment::CrashViewer {
        text,
        waiting: files.len(),
    }
}

fn text_size(ctx: &Context, sk: Skin, text: &str, width: f32) -> Vec2 {
    let inner = width - 2.0 * sk.n("gap_l");
    let h = text_h(ctx, text, sk.font(sk.n("font_control")), inner);
    vec2(width, panel_h(sk, h + sk.n("gap_l")))
}

fn update_size(app: &App, ctx: &Context, sk: Skin) -> Vec2 {
    let w = sk.n("startup_update_w");
    let inner = w - 2.0 * sk.n("gap_l");
    let gap = sk.n("gap_s");
    let pad = sk.n("gap_m");
    let mut h = text_h(ctx, "Mg", sk.bold(sk.n("startup_heading")), inner);
    h += gap + text_h(ctx, "Mg", sk.font(sk.n("font_control")), inner);
    if let Some(info) = &app.startup.flow.info
        && !info.notes.trim().is_empty()
    {
        let notes = text_h(
            ctx,
            &info.notes,
            sk.font(sk.n("font_body")),
            inner - 2.0 * pad,
        );
        h += sk.n("gap_m") + (notes + 2.0 * pad).min(sk.n("startup_notes_h"));
    }
    h += sk.n("gap_m") + text_h(ctx, "Mg", sk.font(sk.n("font_body")), inner);
    h += gap + sk.n("gap_xs");
    vec2(w, panel_h(sk, h + sk.n("gap_l")))
}

/// Ready to install: verified file staged, and a copy that replaces itself.
fn can_install(app: &App) -> bool {
    app.startup.flow.staged.is_some() && app.updates.channel == UpdateChannel::Direct
}

fn update_body(app: &mut App, ui: &mut Ui, sk: Skin) -> Option<Answer> {
    ui.spacing_mut().item_spacing.y = 0.0;
    let version = app
        .startup
        .flow
        .info
        .as_ref()
        .map(|i| i.version.clone())
        .unwrap_or_default();
    label(
        ui,
        &format!("Macronaut {version} is available"),
        sk.bold(sk.n("startup_heading")),
        sk.c("text"),
    );
    ui.add_space(sk.n("gap_s"));
    label(
        ui,
        &format!("You're on {APP_VERSION}."),
        sk.font(sk.n("font_control")),
        sk.c("muted"),
    );
    if let Some(info) = &app.startup.flow.info
        && !info.notes.trim().is_empty()
    {
        ui.add_space(sk.n("gap_m"));
        notes_box(ui, sk, &info.notes);
    }
    ui.add_space(sk.n("gap_m"));
    let facts = app.startup.facts.clone().unwrap_or(super::Facts {
        exe: None,
        pid: 0,
        development: false,
        store_managed: false,
        installed_copy: false,
    });
    let status = updates::dialog_status(&app.startup.flow, &facts);
    let failed = app.startup.flow.error.is_some();
    label(
        ui,
        if status.is_empty() { " " } else { &status },
        sk.font(sk.n("font_body")),
        sk.c(if failed { "red" } else { "muted" }),
    );
    ui.add_space(sk.n("gap_s"));
    let downloading = matches!(app.updates.status, UpdateStatus::Downloading { .. });
    progress_bar(
        ui,
        sk,
        downloading.then_some(app.startup.flow.progress).flatten(),
        downloading,
    );
    let mut answer = None;
    ui.add_space(sk.n("gap_l"));
    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        if Button::new("Install and restart")
            .tone(Tone::Primary)
            .enabled(can_install(app))
            .tooltip("Close Macronaut, put the new version in place and start it again")
            .show(ui, sk)
            .clicked()
        {
            answer = Some(Answer::Install);
        }
        if Button::new("Later").show(ui, sk).clicked() {
            answer = Some(Answer::Later);
        }
        if Button::new("Skip this version").show(ui, sk).clicked() {
            answer = Some(Answer::SkipVersion);
        }
    });
    answer
}

/// The release notes: plain text in a sunken box, scrolling past 200 px.
fn notes_box(ui: &mut Ui, sk: Skin, notes: &str) {
    egui::Frame::new()
        .fill(sk.c("input_bg"))
        .stroke(egui::Stroke::new(1.0, sk.c("border")))
        .corner_radius(sk.n("radius_control"))
        .inner_margin(sk.n("gap_m"))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .max_height(sk.n("startup_notes_h") - 2.0 * sk.n("gap_m"))
                .show(ui, |ui| {
                    label(ui, notes.trim(), sk.font(sk.n("font_body")), sk.c("text"));
                });
        });
}

/// A thin bar: filled to `done / total`, or a sliding segment while the
/// total is unknown. Takes its height even when hidden, so the dialog does
/// not jump.
fn progress_bar(ui: &mut Ui, sk: Skin, progress: Option<(u64, u64)>, shown: bool) {
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), sk.n("gap_xs")),
        egui::Sense::hover(),
    );
    if !shown {
        return;
    }
    let p = ui.painter();
    p.rect_filled(r, 2.0, sk.c("input_bg"));
    match progress {
        Some((done, total)) if total > 0 => {
            let mut fill = r;
            fill.set_width(r.width() * (done as f32 / total as f32).clamp(0.0, 1.0));
            p.rect_filled(fill, 2.0, sk.c("accent"));
        }
        _ => {
            let t = ui.input(|i| i.time) as f32;
            let w = r.width() * 0.3;
            let x = r.min.x + (t * 0.6).fract() * (r.width() + w) - w;
            let seg = Rect::from_min_max(
                egui::pos2(x.max(r.min.x), r.min.y),
                egui::pos2((x + w).min(r.max.x), r.max.y),
            );
            p.rect_filled(seg, 2.0, sk.c("accent"));
            ui.ctx().request_repaint();
        }
    }
}

fn consent_size(ctx: &Context, sk: Skin) -> Vec2 {
    let w = sk.n("startup_consent_w");
    let inner = w - 2.0 * sk.n("gap_l");
    let body = sk.font(sk.n("font_control"));
    let mut h = text_h(ctx, consent::HEADING, sk.bold(sk.n("font_heading")), inner);
    for p in consent::BODY {
        h += sk.n("gap_m") + text_h(ctx, p, body.clone(), inner);
    }
    let small = sk.font(sk.n("font_body"));
    h += sk.n("gap_m") + text_h(ctx, &consent::waiting_note(2), small.clone(), inner);
    h += sk.n("gap_l") + sk.n("gap_s") + text_h(ctx, consent::FOOTER, small, inner);
    vec2(w, panel_h(sk, h))
}

fn consent_body(ui: &mut Ui, sk: Skin, waiting: usize) -> Option<Answer> {
    ui.spacing_mut().item_spacing.y = 0.0;
    label(
        ui,
        consent::HEADING,
        sk.bold(sk.n("font_heading")),
        sk.c("text"),
    );
    for p in consent::BODY {
        ui.add_space(sk.n("gap_m"));
        label(ui, p, sk.font(sk.n("font_control")), sk.c("text"));
    }
    ui.add_space(sk.n("gap_m"));
    label(
        ui,
        &consent::waiting_note(waiting),
        sk.font(sk.n("font_body")),
        sk.c("muted"),
    );
    ui.add_space(sk.n("gap_l"));
    let mut answer = None;
    let wide = sk.n("startup_answer_w");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        if Button::new("See what would be sent")
            .enabled(waiting > 0)
            .show(ui, sk)
            .clicked()
        {
            answer = Some(Answer::SeeReports);
        }
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            if Button::new("Yes, send reports")
                .tone(Tone::Primary)
                .width(wide)
                .show(ui, sk)
                .clicked()
            {
                answer = Some(Answer::SendYes);
            }
            if Button::new("No thanks").width(wide).show(ui, sk).clicked() {
                answer = Some(Answer::SendNo);
            }
        });
    });
    ui.add_space(sk.n("gap_s"));
    label(
        ui,
        consent::FOOTER,
        sk.font(sk.n("font_body")),
        sk.c("muted"),
    );
    answer
}

fn viewer_body(ui: &mut Ui, sk: Skin, text: &str, waiting: usize) -> Option<Answer> {
    let heading = if waiting == 0 {
        consent::NOTHING_WAITING.to_string()
    } else {
        consent::viewer_heading(waiting)
    };
    label(ui, &heading, sk.font(sk.n("font_control")), sk.c("text"));
    ui.add_space(sk.n("gap_s"));
    let list_h = ui.available_height() - sk.n("control_h") - sk.n("gap_l");
    egui::Frame::new()
        .fill(sk.c("input_bg"))
        .stroke(egui::Stroke::new(1.0, sk.c("border")))
        .corner_radius(sk.n("radius_control"))
        .inner_margin(sk.n("gap_s"))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(list_h - 2.0 * sk.n("gap_s"));
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                label(ui, text, FontId::monospace(sk.n("font_body")), sk.c("text"));
            });
        });
    let mut answer = None;
    ui.add_space(sk.n("gap_l"));
    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        if Button::new("Close").show(ui, sk).clicked() {
            answer = Some(Answer::Dismiss);
        }
        if Button::new("Delete these")
            .tone(Tone::Danger)
            .enabled(waiting > 0)
            .show(ui, sk)
            .clicked()
        {
            answer = Some(Answer::DeleteReports);
        }
    });
    answer
}

fn welcome_size(ctx: &Context, sk: Skin) -> Vec2 {
    let w = sk.n("startup_star_w");
    let inner = w - 2.0 * sk.n("gap_l");
    let h = text_h(ctx, welcome::TEXT, sk.font(sk.n("font_control")), inner);
    vec2(w, panel_h(sk, h + sk.n("gap_l")))
}

fn welcome_body(ui: &mut Ui, sk: Skin) -> Option<Answer> {
    ui.spacing_mut().item_spacing.y = 0.0;
    question::message(ui, sk, welcome::TEXT);
    let mut answer = None;
    ui.add_space(sk.n("gap_l"));
    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        if Button::new(welcome::RUN_LABEL)
            .tone(Tone::Primary)
            .icon(icons::star)
            .tooltip("Minimise Macronaut and run the example; Esc stops it")
            .show(ui, sk)
            .clicked()
        {
            answer = Some(Answer::RunShowcase);
        }
        if Button::new(welcome::LATER_LABEL).show(ui, sk).clicked() {
            answer = Some(Answer::WelcomeLater);
        }
    });
    answer
}

fn star_size(ctx: &Context, sk: Skin) -> Vec2 {
    let w = sk.n("startup_star_w");
    let inner = w - 2.0 * sk.n("gap_l");
    let h = text_h(ctx, star::TEXT, sk.font(sk.n("font_control")), inner);
    vec2(w, panel_h(sk, h + sk.n("gap_l")))
}

fn star_body(ui: &mut Ui, sk: Skin) -> Option<Answer> {
    ui.spacing_mut().item_spacing.y = 0.0;
    question::message(ui, sk, star::TEXT);
    let mut answer = None;
    ui.add_space(sk.n("gap_l"));
    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        // The star of 2.3.7's label is painted, as every icon is.
        let label = star::STAR_LABEL.trim_start_matches('★').trim_start();
        if Button::new(label)
            .tone(Tone::Primary)
            .icon(icons::star)
            .tooltip("Open the project page on GitHub")
            .show(ui, sk)
            .clicked()
        {
            answer = Some(Answer::Star);
        }
        if Button::new(star::FEEDBACK_LABEL)
            .tooltip("Open a new issue on GitHub")
            .show(ui, sk)
            .clicked()
        {
            answer = Some(Answer::Report);
        }
        if Button::new(star::LATER_LABEL).show(ui, sk).clicked() {
            answer = Some(Answer::Later);
        }
    });
    answer
}

/// The answers sit two to a row.
const USE_COLUMNS: usize = 2;

fn use_size(ctx: &Context, sk: Skin) -> Vec2 {
    let w = sk.n("startup_star_w");
    let inner = w - 2.0 * sk.n("gap_l");
    let h = text_h(
        ctx,
        use_question::QUESTION,
        sk.font(sk.n("font_control")),
        inner,
    );
    let rows = use_question::LABELS.len().div_ceil(USE_COLUMNS) as f32;
    let grid = rows * sk.n("control_h") + (rows - 1.0) * sk.n("gap_s");
    vec2(w, panel_h(sk, h + sk.n("gap_l") + grid + sk.n("gap_l")))
}

fn use_body(ui: &mut Ui, sk: Skin) -> Option<Answer> {
    ui.spacing_mut().item_spacing.y = 0.0;
    question::message(ui, sk, use_question::QUESTION);
    let mut answer = None;
    ui.add_space(sk.n("gap_l"));
    let gap = sk.n("gap_s");
    let cell = (ui.available_width() - gap * (USE_COLUMNS as f32 - 1.0)) / USE_COLUMNS as f32;
    for (r, row) in use_question::LABELS.chunks(USE_COLUMNS).enumerate() {
        if r > 0 {
            ui.add_space(gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (c, label) in row.iter().enumerate() {
                let i = r * USE_COLUMNS + c;
                if Button::new(label)
                    .tone(Tone::Ghost)
                    .width(cell)
                    .show(ui, sk)
                    .clicked()
                {
                    answer = Some(Answer::Use(i));
                }
            }
        });
    }
    ui.add_space(sk.n("gap_l"));
    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
        if Button::new(use_question::SKIP_LABEL).show(ui, sk).clicked() {
            answer = Some(Answer::UseSkip);
        }
    });
    answer
}
