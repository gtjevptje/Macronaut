// SPDX-License-Identifier: GPL-3.0-or-later
//! The Settings & Stats drawer, sliding in from the right: a category rail
//! down its left side and one section at a time beside it, each section a
//! few groups of compact rows in 2.3.7's words. Longer explanations sit in
//! the tooltips of the controls they explain, or behind a painted info mark.
//! Every setting takes effect at once and lands in `App.settings`, which
//! the store writes to disk; the three groups with an Apply button
//! (hotkeys, launcher keys, failsafe) keep a draft until it is pressed, so
//! a half-typed key is never armed.

pub mod about;
pub mod capture;
pub mod hotkeys;
pub mod input;
pub mod look;
pub mod rail;
pub mod stats;
#[cfg(test)]
mod tests;
pub mod updates;

use crate::app::App;
use crate::ui::icons;
use crate::ui::kit::{self, Outcome, Skin};
use egui::{Context, Id, Rect, Response, RichText, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
pub use rail::Section;

/// What the drawer asks another part of the app to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsRequest {
    /// Drag a rectangle on screen for the click region; answer with
    /// [`set_click_region`].
    PickRegion,
}

/// Which field a hotkey capture fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureTarget {
    /// Start / Stop.
    Start,
    /// The extra trigger key.
    Trigger,
    /// The panic key.
    Panic,
    /// The key of this launcher row.
    Launcher(usize),
}

/// Facts about this machine the Typing card shows, filled in by the input
/// lane; the defaults describe a machine without the driver on QWERTY.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemFacts {
    /// The Interception driver is installed.
    pub interception_installed: bool,
    /// The keyboard layout's family ("AZERTY"); `None` when unknown.
    pub layout_family: Option<String>,
}

/// The drawer's own state while it is open.
#[derive(Debug, Default)]
pub struct SettingsPage {
    /// The drafts below were read from the settings for this opening.
    pub loaded: bool,
    /// Draft of Start / Stop.
    pub start: String,
    /// Draft of the extra trigger key.
    pub trigger: String,
    /// Draft launcher rows: key and script name (empty for none).
    pub launchers: Vec<(String, String)>,
    /// Why the launcher keys were not applied.
    pub launcher_problems: Vec<String>,
    /// Draft of the failsafe group.
    pub failsafe: hotkeys::FailsafeDraft,
    /// The key being typed into the blacklist.
    pub blacklist_input: String,
    /// The blacklisted key picked for Remove.
    pub blacklist_selected: Option<usize>,
    /// A hotkey capture in progress.
    pub capture: Option<capture::Capture>,
    /// A text window over the drawer (licence, notices, crash reports).
    pub viewer: Option<about::Viewer>,
    /// The library's script names, for the launcher rows.
    pub scripts: Vec<String>,
    /// Crash reports waiting to be sent.
    pub crash_pending: usize,
    /// Facts about this machine.
    pub facts: SystemFacts,
    /// The question before clearing the run history is up.
    pub confirm_clear: bool,
    /// The live counters as last shown, kept after a run stops.
    pub live: stats::Live,
}

/// Marks the hotkeys as changed, for the lane that registers them with
/// Windows to pick up.
pub fn hotkeys_changed(app: &mut App) {
    app.ui.hotkeys_changed = true;
}

/// The click region picked on screen: fills the four fields and ticks
/// "Keep clicks inside a region".
pub fn set_click_region(app: &mut App, r: [i32; 4]) {
    let s = &mut app.settings;
    s.use_region = true;
    s.region_x = i64::from(r[0]);
    s.region_y = i64::from(r[1]);
    s.region_w = i64::from(r[2].max(1));
    s.region_h = i64::from(r[3].max(1));
}

/// Reads the drafts from the settings when the drawer opens.
pub fn load(app: &mut App) {
    let s = &app.settings;
    let page = &mut app.ui.settings_page;
    page.start = s.start_stop_hotkey.clone();
    page.trigger = s.trigger_key.clone();
    page.launchers = s.script_hotkeys.0.clone();
    page.launcher_problems.clear();
    page.failsafe = hotkeys::FailsafeDraft::from_settings(s);
    if let Some(d) = &app.data {
        page.scripts = macronaut_core::library::list(&d.scripts_dir());
        page.crash_pending = macronaut_shell::crash::harvest::pending(&d.crashes_dir()).len();
    }
    page.loaded = true;
}

/// Draws the drawer and applies what changed in it.
pub fn show(app: &mut App, ctx: &Context, sk: Skin, id: Id, open: bool, bounds: Rect) -> Outcome {
    if open && !app.ui.settings_page.loaded {
        load(app);
    }
    let page = &mut app.ui.settings_page;
    let nested = page.viewer.is_some() || page.confirm_clear || page.capture.is_some();
    let captured = if open {
        capture::listen(ctx, page)
    } else {
        None
    };
    let escape = open && nested && crate::ui::question::take_escape(ctx);
    let width = sk.n("settings2_drawer_w");
    let out = kit::banded_drawer(ctx, sk, id, open, bounds, width, "Settings & Stats", |ui| {
        body(app, ui, sk);
    });
    if !open {
        let page = &mut app.ui.settings_page;
        page.loaded = false;
        page.capture = None;
        page.viewer = None;
        page.confirm_clear = false;
        return out;
    }
    if let Some(keep) = captured {
        hotkeys::finish_capture(app, keep);
    }
    if let Some(cap) = app.ui.settings_page.capture.clone()
        && let Some(keep) = capture::dialog(ctx, sk, id, bounds, &cap.keys)
    {
        hotkeys::finish_capture(app, keep);
    }
    about::viewer(app, ctx, sk, id, bounds, escape);
    stats::confirm_clear(app, ctx, sk, id, bounds, escape);
    if escape {
        let page = &mut app.ui.settings_page;
        page.capture = None;
    }
    out
}

/// The drawer's body: the rail, a hairline, and the chosen section with
/// its title and one muted line; the section scrolls when the window is
/// too short for it.
fn body(app: &mut App, ui: &mut Ui, sk: Skin) {
    let area = ui.max_rect();
    let (rail_w, names) = rail::width(sk, area.width());
    let rail_rect = Rect::from_min_size(area.min, vec2(rail_w, area.height()));
    let mut section = Section::from_index(app.ui.settings_tab);
    rail::show(ui, sk, rail_rect, &mut section, names);
    app.ui.settings_tab = section.index();
    ui.painter().vline(
        rail_rect.max.x.round() + 0.5,
        area.y_range(),
        Stroke::new(1.0, sk.c("border")),
    );
    let content = Rect::from_min_max(pos2(rail_rect.max.x + 1.0, area.min.y), area.max)
        .shrink2(vec2(sk.n("gap_l"), sk.n("gap_m")));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(content));
    ui.spacing_mut().item_spacing.y = sk.n("gap_xs");
    ui.label(
        RichText::new(section.name())
            .font(sk.bold(sk.n("library_heading_font")))
            .color(sk.c("text")),
    );
    hint(&mut ui, sk, section.subtitle());
    ui.add_space(sk.n("gap_m"));
    let view_h = ui.available_height();
    egui::ScrollArea::vertical()
        .id_salt(("settings-section", section.index()))
        .auto_shrink([false, false])
        .show(&mut ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(sk.n("gap_s"), sk.n("gap_s"));
            section_body(app, ui, sk, section, view_h);
            ui.add_space(sk.n("gap_s"));
        });
}

/// The groups of one section, in 2.3.7's order.
fn section_body(app: &mut App, ui: &mut Ui, sk: Skin, section: Section, view_h: f32) {
    match section {
        Section::Hotkeys => {
            hotkeys::hotkeys(app, ui, sk);
            divider(ui, sk);
            hotkeys::launchers(app, ui, sk);
        }
        Section::Safety => {
            hotkeys::failsafe(app, ui, sk);
            divider(ui, sk);
            input::pause(app, ui, sk);
            divider(ui, sk);
            input::blacklist(app, ui, sk);
        }
        Section::Mouse => {
            input::region(app, ui, sk);
            divider(ui, sk);
            input::pointer(app, ui, sk);
        }
        Section::Typing => input::typing(app, ui, sk),
        Section::Appearance => look::appearance(app, ui, sk),
        Section::Updates => updates::card(app, ui, sk),
        Section::Privacy => {
            about::crash(app, ui, sk);
            divider(ui, sk);
            updates::usage(app, ui, sk);
        }
        Section::About => about::about(app, ui, sk),
        Section::Statistics => stats::section(app, ui, sk, view_h),
    }
}

/// A group of rows: its title in spaced capitals, an optional muted tag
/// ("· safety") and an optional info mark whose tooltip carries the
/// longer explanation, then its contents.
pub fn group(
    app: &mut App,
    ui: &mut Ui,
    sk: Skin,
    title: &str,
    tag: Option<&str>,
    info: Option<&str>,
    add: impl FnOnce(&mut App, &mut Ui),
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        kit::section_header(ui, sk, title);
        if let Some(t) = tag {
            ui.label(
                RichText::new(format!("·  {t}"))
                    .font(sk.font(sk.n("font_section")))
                    .color(kit::fade(sk.c("muted"), 0.8)),
            );
        }
        if let Some(text) = info {
            info_mark(ui, sk, text);
        }
    });
    add(app, ui);
}

/// A hairline between two groups.
pub fn divider(ui: &mut Ui, sk: Skin) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, sk.n("gap_s")), Sense::hover());
    ui.painter().hline(
        r.x_range(),
        r.center().y.round() + 0.5,
        Stroke::new(1.0, sk.c("border")),
    );
}

/// A small painted "i" that shows `text` as its tooltip.
pub fn info_mark(ui: &mut Ui, sk: Skin, text: &str) -> Response {
    let px = sk.n("icon");
    let (r, resp) = ui.allocate_exact_size(vec2(px, px), Sense::hover());
    let hov = kit::hover_press(ui, sk, &resp).0;
    let ink = kit::mix(sk.c("muted"), sk.c("accent"), hov);
    icons::info(ui.painter(), icons::square_in(r, px - 2.0), ink);
    kit::tip(resp, text)
}

/// A muted hint line that wraps.
pub fn hint(ui: &mut Ui, sk: Skin, text: &str) {
    ui.label(
        RichText::new(text)
            .font(sk.font(sk.n("font_body")))
            .color(sk.c("muted")),
    );
}

/// A note that must stay in sight (a warning, the state of the machine):
/// a painted icon and the text that wraps beside it, on `panel2`.
pub fn note(ui: &mut Ui, sk: Skin, icon: icons::Icon, text: &str) {
    egui::Frame::new()
        .fill(sk.c("panel2"))
        .stroke(Stroke::new(1.0, sk.c("border")))
        .corner_radius(sk.n("radius_control"))
        .inner_margin(egui::Margin::symmetric(
            sk.n("gap_m") as i8,
            sk.n("gap_s") as i8,
        ))
        .show(ui, |ui| {
            let w = ui.available_width();
            let px = sk.n("icon");
            let gap = sk.n("gap_s");
            let job = egui::text::LayoutJob::simple(
                text.to_string(),
                sk.font(sk.n("font_body")),
                sk.c("muted"),
                w - px - gap,
            );
            let galley = ui.painter().layout_job(job);
            let h = galley.size().y.max(px);
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let line_h = galley.rows.first().map_or(px, |row| row.height());
            let icon_r =
                Rect::from_min_size(pos2(r.min.x, r.min.y + (line_h - px) / 2.0), vec2(px, px));
            icon(ui.painter(), icon_r, sk.c("muted"));
            ui.painter()
                .galley(pos2(r.min.x + px + gap, r.min.y), galley, sk.c("muted"));
        });
}

/// A line in red: a setting that was refused, and why.
pub fn problem(ui: &mut Ui, sk: Skin, text: &str) {
    ui.label(
        RichText::new(text)
            .font(sk.font(sk.n("font_body")))
            .color(sk.c("red")),
    );
}

/// The label column's width: fixed, but never more than its share of a
/// narrow section.
fn label_w(ui: &Ui, sk: Skin) -> f32 {
    sk.n("settings2_label_w")
        .min(ui.available_width() * sk.n("settings2_label_share"))
        .floor()
}

/// A form row: the label in a fixed column, then the controls.
pub fn row<R>(ui: &mut Ui, sk: Skin, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    row_tip(ui, sk, label, None, add)
}

/// A [`row`] whose label explains itself in a tooltip.
pub fn row_tip<R>(
    ui: &mut Ui,
    sk: Skin,
    label: &str,
    tip: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        let w = label_w(ui, sk);
        let r = kit::field_label(ui, sk, label, w);
        if let Some(t) = tip {
            kit::tip(r, t);
        }
        add(ui)
    })
    .inner
}

/// Draws `add` greyed out and inert when `enabled` is false.
pub fn enabled_if<R>(ui: &mut Ui, sk: Skin, enabled: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        if !enabled {
            ui.disable();
            ui.multiply_opacity(sk.n("disabled_alpha"));
        }
        add(ui)
    })
    .inner
}
