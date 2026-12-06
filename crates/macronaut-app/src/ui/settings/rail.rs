// SPDX-License-Identifier: GPL-3.0-or-later
//! The category rail down the left of the Settings & Stats drawer: one
//! entry per section, a painted icon and a short name, the chosen one
//! filled in accent like a chosen segment. Statistics stands apart at the
//! foot. A narrow drawer keeps the icons and drops the names.

use crate::ui::icons::{self, Icon};
use crate::ui::kit::{self, Skin};
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// The sections of the drawer, in rail order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    /// 5.1 Hotkeys and 5.2 Script launcher keys.
    #[default]
    Hotkeys,
    /// 5.3 Failsafe, 5.5 Auto-pause on focus loss, 5.6 Key blacklist.
    Safety,
    /// 5.4 Click region and 5.7 Pointer movement.
    Mouse,
    /// 5.8 Typing defaults.
    Typing,
    /// 5.9 Appearance.
    Appearance,
    /// 5.11 Updates.
    Updates,
    /// 5.12 Crash reports and the usage counter.
    Privacy,
    /// 5.13 About & legal.
    About,
    /// 5.14 the live counters and the run history.
    Statistics,
}

impl Section {
    /// Every section, in rail order; Statistics last.
    pub const ALL: [Section; 9] = [
        Section::Hotkeys,
        Section::Safety,
        Section::Mouse,
        Section::Typing,
        Section::Appearance,
        Section::Updates,
        Section::Privacy,
        Section::About,
        Section::Statistics,
    ];

    /// Its place in [`Section::ALL`], which is what `App.ui.settings_tab`
    /// keeps.
    pub fn index(self) -> usize {
        Section::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    /// The section at `i`; Hotkeys for anything out of range.
    pub fn from_index(i: usize) -> Section {
        Section::ALL.get(i).copied().unwrap_or_default()
    }

    /// The rail's name, which is also the section's title.
    pub fn name(self) -> &'static str {
        match self {
            Section::Hotkeys => "Hotkeys",
            Section::Safety => "Safety",
            Section::Mouse => "Mouse",
            Section::Typing => "Typing",
            Section::Appearance => "Appearance",
            Section::Updates => "Updates",
            Section::Privacy => "Privacy",
            Section::About => "About",
            Section::Statistics => "Statistics",
        }
    }

    /// The muted line under the section's title.
    pub fn subtitle(self) -> &'static str {
        match self {
            Section::Hotkeys => "Keys that start, stop and launch scripts, even in the background.",
            Section::Safety => "Ways to stop a script at once, and keys it may never send.",
            Section::Mouse => "Where clicks may land and how the cursor gets there.",
            Section::Typing => {
                "Defaults used by “Type Text” steps when they don’t set their own values."
            }
            Section::Appearance => "Pick a theme — the whole app restyles instantly.",
            Section::Updates => "Macronaut can check for new versions and install them for you.",
            Section::Privacy => {
                "Crash reports and the anonymous usage count; both are your choice."
            }
            Section::About => "Macronaut is free software, licensed under the GNU GPL.",
            Section::Statistics => "Live activity while running, plus a history of past sessions.",
        }
    }

    /// The painted icon beside its name.
    pub fn icon(self) -> Icon {
        match self {
            Section::Hotkeys => icons::keyboard,
            Section::Safety => icons::shield,
            Section::Mouse => icons::mouse,
            Section::Typing => icons::caret,
            Section::Appearance => icons::palette,
            Section::Updates => icons::refresh,
            Section::Privacy => icons::lock,
            Section::About => icons::info,
            Section::Statistics => icons::chart,
        }
    }
}

/// The rail's width for a drawer `drawer_w` wide, and whether it shows the
/// names (icons only below `settings2_rail_names_from`).
pub fn width(sk: Skin, drawer_w: f32) -> (f32, bool) {
    if drawer_w >= sk.n("settings2_rail_names_from") {
        (sk.n("settings2_rail_w"), true)
    } else {
        (sk.n("settings2_rail_icon_w"), false)
    }
}

/// The height of one entry and the step to the next for a rail whose
/// entries get `height`: full size when all nine fit with Statistics set
/// apart, else squeezed evenly so none is cut off in a short window.
pub fn rows(sk: Skin, height: f32) -> (f32, f32) {
    let gap = sk.n("gap_xs");
    let full = sk.n("settings2_rail_row_h");
    let n = Section::ALL.len() as f32;
    // The gap before Statistics is one more step than the others.
    let fit = (height - sk.n("gap_s")) / n - gap;
    let row_h = full.min(fit).max(sk.n("icon") + gap).floor();
    (row_h, row_h + gap)
}

/// Draws the rail into `rect` and moves `chosen` when an entry is clicked.
pub fn show(ui: &mut Ui, sk: Skin, rect: Rect, chosen: &mut Section, names: bool) {
    let pad = sk.n("gap_s");
    let inner = rect.shrink(pad);
    let (row_h, step) = rows(sk, inner.height());
    let mut y = inner.min.y;
    for s in Section::ALL {
        let top = if s == Section::Statistics {
            // At the foot, under a hairline, when there is room for it.
            let foot = (inner.max.y - row_h).max(y + pad);
            let line_y = foot - pad;
            ui.painter().hline(
                inner.x_range(),
                line_y.round() + 0.5,
                Stroke::new(1.0, sk.c("border")),
            );
            foot
        } else {
            y
        };
        let r = Rect::from_min_size(pos2(inner.min.x, top), vec2(inner.width(), row_h));
        if entry(ui, sk, r, s, *chosen == s, names).clicked() {
            *chosen = s;
        }
        y += step;
    }
}

/// One rail entry: hover lifts it, the chosen one is filled in accent.
fn entry(ui: &mut Ui, sk: Skin, r: Rect, s: Section, chosen: bool, names: bool) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(("rail", s.index())), Sense::click());
    let (hov, press) = kit::hover_press(ui, sk, &resp);
    let on = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("on"), chosen, sk.n("hover_s"));
    let fill = kit::mix(
        kit::fade(sk.c("hover"), hov),
        kit::shade(sk, sk.c("accent"), hov, press),
        on,
    );
    let radius = sk.n("radius_control");
    ui.painter().rect_filled(r, radius, fill);
    let ink = kit::mix(sk.c("muted"), sk.c("accent_text"), on);
    let ink = kit::mix(ink, sk.c("text"), hov * (1.0 - on));
    let icon_px = sk.n("icon");
    let icon_x = if names {
        r.min.x + sk.n("gap_m")
    } else {
        r.center().x - icon_px / 2.0
    };
    let icon_r = icons::square_in(
        Rect::from_min_size(pos2(icon_x, r.min.y), vec2(icon_px, r.height())),
        icon_px,
    );
    (s.icon())(ui.painter(), icon_r, ink);
    if names {
        let font = if chosen {
            sk.bold(sk.n("font_control"))
        } else {
            sk.font(sk.n("font_control"))
        };
        let ink = kit::mix(sk.c("text"), sk.c("accent_text"), on);
        ui.painter().text(
            pos2(icon_r.max.x + sk.n("gap_s"), r.center().y),
            Align2::LEFT_CENTER,
            s.name(),
            font,
            ink,
        );
    }
    kit::focus_ring(ui, sk, &resp, radius);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if names {
        resp
    } else {
        kit::tip(resp, s.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_round_trips_through_its_index() {
        for (i, s) in Section::ALL.iter().enumerate() {
            assert_eq!(s.index(), i);
            assert_eq!(Section::from_index(i), *s);
        }
        assert_eq!(Section::from_index(99), Section::Hotkeys);
        assert_eq!(Section::ALL.last(), Some(&Section::Statistics));
    }

    #[test]
    fn a_narrow_drawer_keeps_only_the_icons() {
        let design = crate::theme::Design::load().unwrap();
        let sk = Skin::new(&design, design.theme("cosmic"));
        let wide = width(sk, sk.n("settings2_drawer_w"));
        assert!(wide.1);
        // The smallest window: the drawer takes all 560 px of it.
        let narrow = width(sk, sk.n("min_w"));
        assert!(!narrow.1);
        assert!(narrow.0 < wide.0);
    }

    #[test]
    fn a_short_rail_squeezes_its_entries_so_none_is_cut_off() {
        let design = crate::theme::Design::load().unwrap();
        let sk = Skin::new(&design, design.theme("cosmic"));
        let full = sk.n("settings2_rail_row_h");
        assert_eq!(rows(sk, 700.0).0, full);
        // The smallest window leaves the rail about 268 px.
        let (h, step) = rows(sk, 268.0);
        assert!(h < full);
        assert!(step * Section::ALL.len() as f32 + sk.n("gap_s") <= 268.0 + sk.n("gap_xs"));
    }
}
