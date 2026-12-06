// SPDX-License-Identifier: GPL-3.0-or-later
//! 5.14 Statistics: the live counters of the run in progress as tiles and
//! the history of past runs as a list, with Export CSV and Clear history.

use crate::app::App;
use crate::ui::icons;
use crate::ui::kit::{self, Button, Skin, Tone};
use crate::ui::question;
use egui::{Align, Align2, Context, Id, Layout, Rect, Stroke, Ui, UiBuilder, pos2, vec2};
use macronaut_shell::clock::{NaiveLocal, now_naive, plain_naive};
use macronaut_shell::stats::{REFRESH_MS, Session};

/// The five counters of "This session", as last shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Live {
    /// Clicks per second over the last five seconds.
    pub cps: f64,
    /// Keys per second over the last five seconds.
    pub kps: f64,
    /// Seconds since the run started.
    pub elapsed: f64,
    /// Clicks this run.
    pub clicks: u64,
    /// Keys this run.
    pub keys: u64,
}

/// `mm:ss`, or `hh:mm:ss` from one hour.
pub fn elapsed_text(secs: f64) -> String {
    let s = secs.max(0.0).floor() as u64;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// The counters' values and labels, in 2.3.7's order and format; the
/// totals with thin spaces between the thousands, as the history has them.
pub fn counters(l: &Live) -> [(String, &'static str); 5] {
    [
        (format!("{:.2}", l.cps), "Clicks / sec"),
        (format!("{:.2}", l.kps), "Keys / sec"),
        (elapsed_text(l.elapsed), "Elapsed"),
        (grouped(l.clicks), "Total clicks"),
        (grouped(l.keys), "Total keys"),
    ]
}

/// Reads the live counters while a run is counted; keeps the last values
/// after it stops. Asks for the next refresh while a run is on.
fn refresh(app: &mut App, ui: &Ui) {
    let mono = crate::store::mono_now();
    let Some(cur) = app.stats.current().cloned() else {
        return;
    };
    app.ui.settings_page.live = Live {
        cps: app.stats.current_cps(mono),
        kps: app.stats.current_kps(mono),
        elapsed: app.stats.elapsed(mono),
        clicks: cur.clicks,
        keys: cur.keystrokes,
    };
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(REFRESH_MS));
}

/// A count with thin spaces between the thousands ("16 372").
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    out
}

/// A run's length the way people say it: "52 s", "8 m 38 s", "1 h 05 m".
pub fn duration_text(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 {
        format!("{h} h {m:02} m")
    } else if m > 0 {
        format!("{m} m {s:02} s")
    } else {
        format!("{s} s")
    }
}

/// "2026-12-04 09:12:03" as "4 Dec 09:12"; anything else unchanged.
pub fn short_date(plain: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let parsed = (|| {
        let (date, time) = plain.split_once(' ')?;
        let mut d = date.split('-');
        let (_, month, day) = (d.next()?, d.next()?, d.next()?);
        let month = MONTHS.get(month.parse::<usize>().ok()?.checked_sub(1)?)?;
        let day: u32 = day.parse().ok()?;
        let hm = time.get(..5)?;
        Some(format!("{day} {month} {hm}"))
    })();
    parsed.unwrap_or_else(|| plain.to_string())
}

/// One run as the history list shows it: when, how long, clicks, keys,
/// clicks and keys per second.
pub fn history_row(s: &Session, now: NaiveLocal) -> [String; 6] {
    [
        short_date(&plain_naive(s.start)),
        duration_text(s.duration_secs(now)),
        grouped(s.clicks),
        grouped(s.keystrokes),
        format!("{:.1}", s.cps(now)),
        format!("{:.1}", s.kps(now)),
    ]
}

/// The history's columns: heading, share of the width, right-aligned.
const COLUMNS: [(&str, f32, bool); 6] = [
    ("Start", 0.27, false),
    ("Duration", 0.21, false),
    ("Clicks", 0.15, true),
    ("Keys", 0.13, true),
    ("CPS", 0.12, true),
    ("KPS", 0.12, true),
];

/// The Statistics section: the five counters as tiles, then the history
/// filling what `view_h` leaves, with Export CSV and Clear history.
pub fn section(app: &mut App, ui: &mut Ui, sk: Skin, view_h: f32) {
    refresh(app, ui);
    let top = ui.cursor().top();
    tiles(ui, sk, &app.ui.settings_page.live);
    ui.add_space(sk.n("gap_s"));
    kit::section_header(ui, sk, "History");
    let footer = sk.n("control_h") + 2.0 * sk.n("gap_s");
    let used = ui.cursor().top() - top;
    let list_h = (view_h - used - footer - sk.n("gap_s")).max(sk.n("settings2_history_min_h"));
    history(app, ui, sk, list_h);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = sk.n("gap_s");
            if Button::new("Clear history")
                .tone(Tone::Danger)
                .tooltip("Delete all saved sessions")
                .enabled(!app.stats.sessions.is_empty())
                .show(ui, sk)
                .clicked()
            {
                app.ui.settings_page.confirm_clear = true;
            }
            if Button::new("Export CSV…")
                .tooltip("Save the history table to a .csv file")
                .show(ui, sk)
                .clicked()
            {
                let now = ui.input(|i| i.time);
                export(app, now);
            }
        });
    });
}

/// The five counters of "This session", each on its own tile; a narrow
/// section puts them on two rows.
fn tiles(ui: &mut Ui, sk: Skin, live: &Live) {
    kit::section_header(ui, sk, "This session");
    let cells = counters(live);
    let gap = sk.n("gap_s");
    let avail = ui.available_width();
    let per_row = if (avail - 4.0 * gap) / 5.0 >= sk.n("settings2_tile_min_w") {
        5
    } else {
        3
    };
    let w = ((avail - gap * (per_row as f32 - 1.0)) / per_row as f32).floor();
    let h = sk.n("settings2_tile_h");
    for chunk in cells.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (value, label) in chunk {
                let (r, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
                let p = ui.painter();
                p.rect(
                    r,
                    sk.n("radius_card"),
                    sk.c("panel2"),
                    Stroke::new(1.0, sk.c("border")),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    pos2(r.center().x, r.min.y + h * 0.42),
                    Align2::CENTER_CENTER,
                    value,
                    sk.bold(sk.n("settings2_tile_font")),
                    sk.c("accent"),
                );
                p.text(
                    pos2(r.center().x, r.max.y - sk.n("gap_m")),
                    Align2::CENTER_CENTER,
                    *label,
                    sk.font(sk.n("font_body")),
                    sk.c("muted"),
                );
            }
        });
    }
}

/// The history list, oldest run first, `h` tall; it scrolls by itself.
fn history(app: &App, ui: &mut Ui, sk: Skin, h: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let radius = sk.n("radius_control");
    let p = ui.painter();
    p.rect(
        rect,
        radius,
        sk.c("panel"),
        Stroke::new(1.0, sk.c("border")),
        egui::StrokeKind::Inside,
    );
    if app.stats.sessions.is_empty() {
        let mut inner = ui.new_child(UiBuilder::new().max_rect(rect));
        kit::empty_state(
            &mut inner,
            sk,
            Some(icons::chart),
            "No runs yet",
            "Each run is added here when it ends.",
        );
        return;
    }
    let row_h = sk.n("settings2_history_row_h");
    let pad = sk.n("gap_m");
    let head = Rect::from_min_size(rect.min, vec2(w, row_h));
    p.rect_filled(
        head.shrink(1.0),
        egui::CornerRadius {
            nw: (radius - 1.0) as u8,
            ne: (radius - 1.0) as u8,
            sw: 0,
            se: 0,
        },
        sk.c("panel2"),
    );
    p.hline(
        head.x_range(),
        head.max.y - 0.5,
        Stroke::new(1.0, sk.c("border")),
    );
    let inner_w = w - 2.0 * pad;
    let cells = |p: &egui::Painter, y: f32, texts: &[String], font: egui::FontId, colour| {
        let mut x = rect.min.x + pad;
        for ((_, share, right), text) in COLUMNS.iter().zip(texts) {
            let cw = inner_w * share;
            let (pos, align) = if *right {
                (pos2(x + cw, y), Align2::RIGHT_CENTER)
            } else {
                (pos2(x, y), Align2::LEFT_CENTER)
            };
            p.text(pos, align, text, font.clone(), colour);
            x += cw;
        }
    };
    let heads: Vec<String> = COLUMNS.iter().map(|c| c.0.to_string()).collect();
    cells(
        p,
        head.center().y,
        &heads,
        sk.bold(sk.n("font_body")),
        sk.c("muted"),
    );
    let body = Rect::from_min_max(
        pos2(rect.min.x + 1.0, head.max.y),
        rect.max - vec2(1.0, 1.0),
    );
    let mut list = ui.new_child(UiBuilder::new().max_rect(body));
    let now = now_naive();
    egui::ScrollArea::vertical()
        .id_salt("history")
        .auto_shrink([false, false])
        .show(&mut list, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, s) in app.stats.sessions.iter().enumerate() {
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), row_h), egui::Sense::hover());
                if resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, sk.c("hover"));
                }
                if i > 0 {
                    ui.painter().hline(
                        r.x_range(),
                        r.min.y + 0.5,
                        Stroke::new(1.0, kit::fade(sk.c("border"), 0.6)),
                    );
                }
                cells(
                    ui.painter(),
                    r.center().y,
                    &history_row(s, now),
                    sk.font(sk.n("font_control")),
                    sk.c("text"),
                );
            }
        });
}

/// Export CSV…: a save dialog, then the file; the result as a toast.
fn export(app: &mut App, now: f64) {
    if app.stats.sessions.is_empty() {
        app.ui.toasts.push("No session history to export.", now);
        return;
    }
    let Some(path) = rfd::FileDialog::new()
        .set_title("Export CSV")
        .add_filter("CSV Files", &["csv"])
        .set_file_name("macronaut-history.csv")
        .save_file()
    else {
        return;
    };
    let text = match app.stats.export_csv(&path, now_naive()) {
        Ok(()) => format!("Exported · Saved to: {}", path.display()),
        Err(e) => format!("Export Error · {e}"),
    };
    app.ui.toasts.push(&text, now);
}

/// The question before Clear history.
pub fn confirm_clear(
    app: &mut App,
    ctx: &Context,
    sk: Skin,
    parent: Id,
    bounds: Rect,
    escape: bool,
) {
    if !app.ui.settings_page.confirm_clear {
        return;
    }
    let id = question::child_id(parent, "clear-history");
    let (out, answer) = question::modal(
        ctx,
        sk,
        id,
        bounds,
        question::small(sk),
        "Clear History",
        escape,
        |ui| {
            question::message(ui, sk, "Delete all session history?");
            question::buttons(
                ui,
                sk,
                &[("Clear history", Tone::Danger), ("Cancel", Tone::Ghost)],
            )
        },
    );
    match answer.flatten() {
        Some(0) => {
            app.stats.clear();
            app.ui.settings_page.live = Live::default();
            app.ui.settings_page.confirm_clear = false;
        }
        Some(_) => app.ui.settings_page.confirm_clear = false,
        None if out.close => app.ui.settings_page.confirm_clear = false,
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counters_read_like_2_3_7() {
        let c = counters(&Live::default());
        assert_eq!(c[0], ("0.00".to_string(), "Clicks / sec"));
        assert_eq!(c[2], ("00:00".to_string(), "Elapsed"));
        assert_eq!(elapsed_text(75.9), "01:15");
        assert_eq!(elapsed_text(3725.0), "01:02:05");
    }

    #[test]
    fn the_history_reads_at_a_glance() {
        assert_eq!(short_date("2026-12-04 09:12:03"), "4 Dec 09:12");
        assert_eq!(short_date("2026-01-31 23:59:59"), "31 Jan 23:59");
        assert_eq!(short_date("not a date"), "not a date");
        assert_eq!(duration_text(518.0), "8 m 38 s");
        assert_eq!(duration_text(52.0), "52 s");
        assert_eq!(duration_text(3725.0), "1 h 02 m");
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(5120), "5\u{2009}120");
        assert_eq!(grouped(1_234_567), "1\u{2009}234\u{2009}567");
        let start = macronaut_shell::clock::parse_naive("2026-12-04T09:12:03").unwrap();
        let end = macronaut_shell::clock::parse_naive("2026-12-04T09:20:41").unwrap();
        let run = Session {
            start,
            end: Some(end),
            clicks: 5120,
            keystrokes: 0,
        };
        assert_eq!(
            history_row(&run, end),
            [
                "4 Dec 09:12".to_string(),
                "8 m 38 s".to_string(),
                "5\u{2009}120".to_string(),
                "0".to_string(),
                "9.9".to_string(),
                "0.0".to_string(),
            ]
        );
    }
}
