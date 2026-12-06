// SPDX-License-Identifier: GPL-3.0-or-later
//! The frame every editor shares: the
//! title with the step's icon in its family colour, the family choice, the
//! name, the step's own form, Delay before, the enabled switch, error
//! handling, and OK / Cancel pinned at the bottom. Also the form pieces all
//! editors are built from, so they line up: one label column, one row
//! height, one card style.

use super::kinds::{segments, switch_kind};
use super::{Ed, Session};
use crate::app::App;
use crate::ui::icons::{self, Icon};
use crate::ui::kit::{self, Button, Skin, Tone};
use crate::ui::overlay::Overlay;
use egui::{Align, Color32, Context, Id, Layout, Rect, Ui, pos2, vec2};
use macronaut_core::script::*;

/// The panel title, icon and family colour key of a node's editor.
pub fn head(kind: &Kind, is_new: bool) -> (String, Icon, &'static str) {
    let verb = if is_new { "Add" } else { "Edit" };
    let (title, icon, colour): (String, Icon, &str) = match kind.family() {
        Family::Click if matches!(kind, Kind::AutoClick(_)) => {
            ("Auto-Click".into(), icons::cursor, "click")
        }
        Family::Click => (format!("{verb} Click"), icons::mouse, "click"),
        Family::Type => (format!("{verb} Type"), icons::keyboard, "type"),
        Family::Wait => (format!("{verb} Wait"), icons::clock, "wait"),
        Family::Detect => (format!("{verb} Detect"), icons::lens, "detect"),
        Family::If => ("If / Else".into(), icons::branch, "if"),
        Family::Loop => ("Loop".into(), icons::loop_arrow, "loop"),
        Family::Goto => ("Go to node".into(), icons::goto_arrow, "goto"),
        Family::End => ("End".into(), icons::stop, "end"),
        Family::Start => ("Start".into(), icons::play, "start"),
        Family::SetVar => ("Set variable".into(), icons::variable, "set_var"),
        Family::Label => ("Label".into(), icons::tag, "label"),
        Family::Note | Family::Frame | Family::Reroute => {
            ("Comment".into(), icons::speech, "comment")
        }
    };
    (title, icon, colour)
}

/// Where the open editor's content starts, so nested rows can line up.
const COLUMN_KEY: &str = "editors_content_left";

/// The width of the label column at the cursor. Rows inside a card start
/// further in than rows outside one; the column absorbs that so every
/// control starts at one x.
fn label_w(ui: &Ui, sk: Skin) -> f32 {
    let left = ui.ctx().data(|d| d.get_temp::<f32>(Id::unique(COLUMN_KEY)));
    let inset = left.map_or(0.0, |l| (ui.cursor().left() - l).max(0.0));
    (sk.n("editors_label_w") - inset).max(0.0)
}

/// A labelled row: the label in the editors' one label column, then the
/// controls, 8 px apart, on a 32 px line.
pub fn row<R>(ui: &mut Ui, sk: Skin, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        let w = label_w(ui, sk);
        kit::field_label(ui, sk, label, w);
        add(ui)
    })
    .inner
}

/// A row with no label, its controls lined up with the labelled rows'. It
/// is only as tall as what it holds, so a line of help sits close.
pub fn indented<R>(ui: &mut Ui, sk: Skin, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        let w = label_w(ui, sk);
        // Space is not followed by item spacing, so add the gap a label gets.
        ui.add_space(w + sk.n("gap_s"));
        add(ui)
    })
    .inner
}

/// A muted, wrapped line of help.
pub fn hint(ui: &mut Ui, sk: Skin, text: &str) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(sk.font(sk.n("font_body")))
                .color(sk.c("muted")),
        )
        .wrap(),
    );
}

/// A titled card with an optional hint under its header: how the editors
/// group their rows.
pub fn card<R>(
    ui: &mut Ui,
    sk: Skin,
    title: &str,
    help: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    kit::card(ui, sk, |ui| {
        kit::section_header(ui, sk, title);
        if let Some(h) = help {
            hint(ui, sk, h);
        }
        add(ui)
    })
    .inner
}

/// The panel every editor and prompt opens in: the header, a scrolling
/// body and a footer pinned under it. The panel is as tall as its body was
/// last frame, so each editor fits its own form without a fixed height.
#[allow(clippy::too_many_arguments)]
pub fn frame(
    ctx: &Context,
    sk: Skin,
    id: Id,
    open: bool,
    bounds: Rect,
    width: f32,
    title: &str,
    icon: Option<(Icon, Color32)>,
    body: impl FnOnce(&mut Ui),
    footer: impl FnOnce(&mut Ui),
) -> kit::Outcome {
    let key = id.with("content_h");
    let over_key = id.with("overhead");
    let footer_h = sk.n("control_h");
    // The header's height is the kit's business, so the space around the
    // body is measured on the first frame and reused after it.
    let guess = 2.0 * sk.n("gap_l") + sk.n("control_h") + sk.n("gap_s") + sk.n("gap_m") + footer_h;
    let overhead: f32 = ctx.data(|d| d.get_temp(over_key)).unwrap_or(guess);
    let content: f32 = ctx
        .data(|d| d.get_temp(key))
        .unwrap_or(sk.n("panel_h") - overhead);
    let size = vec2(width, content + overhead);
    let card_h = size.y.min(bounds.height() - 32.0);
    kit::panels::icon_panel(ctx, sk, id, open, bounds, size, title, icon, |ui| {
        let full = ui.available_rect_before_wrap();
        let foot = Rect::from_min_max(pos2(full.left(), full.bottom() - footer_h), full.max);
        let room = Rect::from_min_max(
            full.min,
            pos2(full.right(), (foot.top() - sk.n("gap_m")).max(full.top())),
        );
        ctx.data_mut(|d| d.insert_temp(over_key, card_h - room.height()));
        ctx.data_mut(|d| d.insert_temp(Id::unique(COLUMN_KEY), room.left()));
        let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(room));
        let out = egui::ScrollArea::vertical()
            .id_salt(id.with("scroll"))
            .max_height(room.height())
            .auto_shrink([false, true])
            .show(&mut body_ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(sk.n("gap_s"), sk.n("gap_m"));
                body(ui);
            });
        let measured = out.content_size.y;
        ctx.data_mut(|d| d.insert_temp(key, measured));
        if measured > room.height() + 1.0 {
            // The body scrolls: a hairline over the footer says the cut
            // card is meant, not a clipping fault.
            let y = (room.bottom() + foot.top()) / 2.0;
            ui.painter().hline(
                full.x_range(),
                y.round() + 0.5,
                egui::Stroke::new(1.0, sk.c("border")),
            );
        }
        let mut foot_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(foot)
                .layout(Layout::left_to_right(Align::Center)),
        );
        footer(&mut foot_ui);
        ui.advance_cursor_after_rect(full);
    })
}

/// What the footer's buttons asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// OK, or Enter in a single-line field.
    Ok,
    /// Cancel.
    Cancel,
}

/// The footer of an editor: a validation problem on the left (if any), then
/// Cancel and OK on the right, the same size in every editor.
pub fn footer(
    ui: &mut Ui,
    sk: Skin,
    problem: Option<&(String, String)>,
    ok_label: &str,
) -> Option<Choice> {
    let mut choice = None;
    let w = sk.n("editors_num_w");
    let buttons = 2.0 * w + sk.n("gap_s");
    if let Some((title, text)) = problem {
        let room = (ui.available_width() - buttons - sk.n("gap_m")).max(80.0);
        let (r, _) =
            ui.allocate_exact_size(vec2(sk.n("icon"), sk.n("control_h")), egui::Sense::hover());
        icons::warning(
            ui.painter(),
            icons::square_in(r, sk.n("icon")),
            sk.c("amber"),
        );
        ui.vertical(|ui| {
            ui.set_width(room - sk.n("icon") - sk.n("gap_s"));
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(
                egui::RichText::new(title)
                    .font(sk.bold(sk.n("font_body")))
                    .color(sk.c("amber")),
            );
            ui.label(
                egui::RichText::new(text)
                    .font(sk.font(sk.n("font_body")))
                    .color(sk.c("text")),
            );
        });
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        if Button::new(ok_label)
            .tone(Tone::Primary)
            .width(w)
            .show(ui, sk)
            .clicked()
        {
            choice = Some(Choice::Ok);
        }
        if Button::new("Cancel").width(w).show(ui, sk).clicked() {
            choice = Some(Choice::Cancel);
        }
    });
    choice
}

/// Every name in the script, in file order, once each.
pub fn names(script: &Script) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in &script.nodes {
        let name = n.name.trim();
        if !name.is_empty() && !out.iter().any(|o| o == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// The problem that keeps OK from closing the editor:
/// a title and a line of help.
pub fn problem(node: &Node) -> Option<(String, String)> {
    let (t, d) = match &node.kind {
        Kind::Key(k) if k.keys.is_empty() && k.mode != KeyMode::Up => (
            "No key captured",
            "Click the button and press the key you want first.",
        ),
        Kind::DetectText(t) if t.target.text.trim().is_empty() => (
            "No text entered",
            "Type the text you want to wait for first.",
        ),
        _ => return None,
    };
    Some((t.into(), d.into()))
}

/// Tidies the working copy the way OK saves it: names, paths and texts
/// trimmed, an empty pixel colour read as white.
pub fn finish(node: &mut Node) {
    let trim = |s: &mut String| {
        let t = s.trim();
        if t.len() != s.len() {
            *s = t.to_string();
        }
    };
    trim(&mut node.name);
    match &mut node.kind {
        Kind::DetectImage(d) => trim(&mut d.target.image_path),
        Kind::DetectText(d) => trim(&mut d.target.text),
        Kind::DetectPixel(d) if d.target.color.trim().is_empty() => {
            d.target.color = "#ffffff".into();
        }
        Kind::Goto(g) => trim(&mut g.target),
        Kind::AutoClick(a) => trim(&mut a.focus_window),
        _ => {}
    }
    if let Some(e) = node.on_error.as_mut() {
        trim(&mut e.goto);
    }
}

/// The editor of one node: see [`super::node_editor`].
pub fn node_editor(
    app: &mut App,
    ctx: &Context,
    sk: Skin,
    id: Id,
    open: bool,
    bounds: Rect,
    node_id: &str,
) {
    let stale = app
        .ui
        .editor
        .session
        .as_ref()
        .is_none_or(|s| s.id != node_id || s.closed);
    if open && stale {
        app.ui.editor.session = Session::open(&app.script, node_id);
        app.ui.screen_request = None;
    }
    let names = names(&app.script);
    let pending = app
        .ui
        .screen_request
        .clone()
        .filter(|r| r.node() == node_id);
    let Some(session) = app.ui.editor.session.as_mut() else {
        if open {
            app.ui.overlay = Overlay::None;
        }
        return;
    };
    let live = open && !session.closed;
    // Escape and a click outside belong to the capture or the picker while
    // either is going, not to the panel.
    let busy = pending.is_some() || session.state.capture.armed();
    let (title, icon, colour) = head(&session.work.kind, session.is_new);
    let head_icon = Some((icon, sk.d.family(colour)));
    let mut choice = None;
    let mut ask = None;
    let width = sk.n("editors_panel_w");
    let is_new = session.is_new;
    let problem_now = session.state.problem.clone();
    let Session { work, state, .. } = session;
    let out = frame(
        ctx,
        sk,
        id,
        live,
        bounds,
        width,
        &title,
        head_icon,
        |ui| {
            let mut ed = Ed {
                sk,
                id: node_id,
                names: &names,
                pending: pending.as_ref(),
                ask: None,
                st: state,
            };
            form(ui, &mut ed, work);
            ask = ed.ask;
        },
        |ui| choice = footer(ui, sk, problem_now.as_ref(), "OK"),
    );
    if !live {
        return;
    }
    let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
    if enter && !busy && !state.multiline_focus && choice.is_none() {
        choice = Some(Choice::Ok);
    }
    if out.close && !busy && choice.is_none() {
        choice = Some(Choice::Cancel);
    }
    let saved = match choice {
        Some(Choice::Ok) => match problem(work) {
            Some(p) => {
                state.problem = Some(p);
                None
            }
            None => {
                finish(work);
                Some(work.clone())
            }
        },
        _ => None,
    };
    if let Some(req) = ask {
        app.ui.screen_request = Some(req);
    }
    match (choice, saved) {
        (Some(Choice::Ok), Some(node)) => {
            if let Some(n) = app.script.node_mut(node_id) {
                *n = node;
            }
            app.dirty = true;
            close(app);
        }
        (Some(Choice::Cancel), _) => {
            if is_new {
                app.script.remove_node(node_id);
                app.canvas.selected.remove(node_id);
            }
            close(app);
        }
        _ => {}
    }
}

/// Ends the session and lets the panel slide out.
fn close(app: &mut App) {
    if let Some(s) = app.ui.editor.session.as_mut() {
        s.closed = true;
    }
    app.ui.screen_request = None;
    app.ui.overlay = Overlay::None;
}

/// The form inside the frame: family choice, name, the kind's own fields,
/// then the delay, enabled switch and error handling the kind has.
fn form(ui: &mut Ui, ed: &mut Ed, node: &mut Node) {
    let sk = ed.sk;
    if let Some((options, mut index)) = segments(&node.kind)
        && kit::segmented(ui, sk, &mut index, options, !ed.busy()).changed()
    {
        switch_kind(node, ed.st, index);
    }
    if !matches!(node.kind, Kind::Frame(_) | Kind::Note(_) | Kind::Reroute) {
        name_row(ui, sk, node);
    }
    match &node.kind {
        Kind::Click(_) | Kind::Move(_) | Kind::Drag(_) | Kind::Scroll(_) => {
            super::pointer::form(ui, ed, &mut node.kind)
        }
        Kind::AutoClick(_) => super::autoclick::form(ui, ed, &mut node.kind),
        Kind::Key(_) | Kind::Type(_) => super::keyboard::form(ui, ed, &mut node.kind),
        Kind::DetectImage(_) | Kind::DetectText(_) | Kind::DetectPixel(_) => {
            super::detect::form(ui, ed, &mut node.kind)
        }
        _ => super::flow::form(ui, ed, node),
    }
    timing(ui, sk, node);
    if node.kind.common().is_some() {
        super::on_error::block(ui, ed, node);
    }
}

/// Name, and the enabled switch for the steps that have one.
fn name_row(ui: &mut Ui, sk: Skin, node: &mut Node) {
    let wide = sk.n("editors_combo_w");
    row(ui, sk, "Name", |ui| {
        let r = kit::text_field(
            ui,
            sk,
            &mut node.name,
            wide,
            "Optional: lets a Go to jump here",
        );
        kit::tip(r, "Node name (lets a Go to / error-recovery jump here)");
        if let Some(c) = node.kind.common_mut() {
            ui.add_space(sk.n("gap_s"));
            let r = kit::checkbox(ui, sk, &mut c.enabled, "Enabled", true);
            kit::tip(r, "A disabled step is skipped and counts as done.");
        }
    });
}

/// Delay before: a Click's and a Move's own pause before they act, every
/// other node's pause before it runs.
fn timing(ui: &mut Ui, sk: Skin, node: &mut Node) {
    let w = sk.n("editors_dur_w");
    let tip = match node.kind {
        Kind::Click(_) => Some("Pause before this click."),
        Kind::Move(_) => Some("Pause before this move."),
        _ => None,
    };
    if let Some(tip) = tip {
        if let Some(c) = node.kind.common_mut() {
            row(ui, sk, "Delay before", |ui| {
                super::duration::DurationField::new(&mut c.gap_ms, 0.0, 60_000.0)
                    .width(w)
                    .tooltip(tip)
                    .show(ui, sk);
            });
        }
        return;
    }
    let no_delay = matches!(
        node.kind,
        Kind::Start | Kind::Frame(_) | Kind::Reroute | Kind::AutoClick(_)
    );
    if !no_delay && node.kind.delay_applies() {
        row(ui, sk, "Delay before", |ui| {
            super::duration::DurationField::new(&mut node.delay_ms, 0.0, 600_000.0)
                .width(w)
                .tooltip("Pause before this node runs.")
                .show(ui, sk);
        });
    }
}
