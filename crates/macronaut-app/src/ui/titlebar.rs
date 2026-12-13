// SPDX-License-Identifier: GPL-3.0-or-later
//! The custom title bar of the frameless window: logo, "Macronaut", the
//! script's name (click to rename; a dot while unsaved), then Help, the
//! Feedback button, the gear, minimise, maximise and close. Dragging the
//! bar moves the window and a double-click maximises it.

use crate::app::App;
use crate::ui::icons;
use crate::ui::kit::{self, Skin};
use crate::ui::overlay::Overlay;
use egui::{Align2, Key, Rect, Sense, Ui, UiBuilder, ViewportCommand, pos2, vec2};

/// The logo, decoded once into a texture.
fn logo(app: &mut App, ctx: &egui::Context) -> Option<egui::TextureHandle> {
    if app.logo.is_none() {
        let bytes = include_bytes!("../../assets/macronaut_logo_128.png");
        if let Ok(img) = image::load_from_memory(bytes) {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            app.logo =
                Some(ctx.load_texture("macronaut-logo", pixels, egui::TextureOptions::LINEAR));
        }
    }
    app.logo.clone()
}

/// Draws the title bar into `rect` and handles its buttons and gestures.
pub fn show(app: &mut App, ui: &mut Ui, sk: Skin, rect: Rect, maximised: bool) {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    // The bar wears the theme's button fill, as the chrome of 2.x did; it
    // stays inside the window's own 1 px border and rounded top corners.
    let (inset, top) = if maximised {
        (0.0, 0)
    } else {
        (1.0, (sk.n("window_radius") - 1.0).max(0.0) as u8)
    };
    p.rect_filled(
        Rect::from_min_max(
            rect.min + egui::vec2(inset, inset),
            rect.max - egui::vec2(inset, 0.0),
        ),
        egui::CornerRadius {
            nw: top,
            ne: top,
            sw: 0,
            se: 0,
        },
        sk.c("panel2"),
    );
    p.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        egui::Stroke::new(1.0, sk.c("border")),
    );

    // The bar itself: registered first so every button drawn on top of it
    // wins the pointer, and the empty rest of the bar drags the window.
    let bar = ui.interact(
        rect,
        ui.scope_id().with("titlebar"),
        Sense::click_and_drag(),
    );
    if bar.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximised));
    } else if bar.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }

    let pad = sk.n("gap_l");
    let logo_px = sk.n("logo");
    let mut x = rect.min.x + pad;
    if let Some(tex) = logo(app, &ctx) {
        let r = Rect::from_center_size(
            pos2(x + logo_px / 2.0, rect.center().y),
            vec2(logo_px, logo_px),
        );
        p.image(
            tex.id(),
            r,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        x += logo_px + sk.n("gap_s");
    }
    let brand = p.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        "Macronaut",
        sk.bold(sk.n("font_primary")),
        sk.c("text"),
    );
    x = brand.max.x + sk.n("gap_m");
    // A thin divider between the app and the open script.
    p.line_segment(
        [
            pos2(x, rect.center().y - 7.0),
            pos2(x, rect.center().y + 7.0),
        ],
        egui::Stroke::new(1.0, sk.c("border")),
    );
    x += sk.n("gap_m");
    script_name(app, ui, sk, rect, x);

    // Right side, from the right edge inwards.
    let bw = sk.n("title_btn_w");
    let size = vec2(bw, rect.height() - 1.0);
    let mut right = rect.max.x;
    let mut slot = |w: f32| {
        right -= w;
        Rect::from_min_size(pos2(right, rect.min.y), vec2(w, size.y))
    };
    let close_r = slot(bw);
    let max_r = slot(bw);
    let min_r = slot(bw);
    let gear_r = slot(sk.n("title_icon_btn_w"));
    let pill_r = slot(pill_width(ui, sk));
    feedback_pill(app, ui, sk, pill_r);
    let mut put = |r: Rect, icon: icons::Icon, hover: egui::Color32, tip: &str| {
        let mut child = ui.new_child(UiBuilder::new().max_rect(r));
        // Caption buttons fill the bar's full height, square, as Windows
        // draws its own.
        let b = kit::corner_icon_button(
            &mut child,
            sk,
            icon,
            r.size(),
            hover,
            egui::CornerRadius::ZERO,
        );
        kit::tip(b, tip).clicked()
    };
    if put(gear_r, icons::gear, sk.c("hover"), "Settings & Stats") {
        app.open(Overlay::Settings);
    }
    if put(min_r, icons::minimise, sk.c("hover"), "Minimize") {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
    let (icon, tip): (icons::Icon, &str) = if maximised {
        (icons::restore, "Restore")
    } else {
        (icons::maximise, "Maximize")
    };
    if put(max_r, icon, sk.c("hover"), tip) {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximised));
    }
    // The close button sits in the window's rounded corner: its red hover
    // follows that rounding (none when maximised, like the window).
    let corner = if maximised {
        egui::CornerRadius::ZERO
    } else {
        egui::CornerRadius {
            ne: sk.n("window_radius") as u8,
            ..Default::default()
        }
    };
    let mut child = ui.new_child(UiBuilder::new().max_rect(close_r));
    let close = kit::corner_icon_button(
        &mut child,
        sk,
        icons::close,
        close_r.size(),
        sk.c("red"),
        corner,
    );
    if kit::tip(close, "Quit Macronaut").clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

/// The Feedback button's label and tooltip.
pub const PILL_LABEL: &str = "Feedback";
/// Its tooltip.
pub const PILL_TIP: &str = "Give feedback";
/// How long the pointer must rest on the button before the dot counts as
/// seen: a mouse passing by does not.
pub const SEEN_AFTER_S: f64 = 0.4;

/// The slot the Feedback button takes: icon, gap, word and padding.
fn pill_width(ui: &Ui, sk: Skin) -> f32 {
    let g = ui.painter().layout_no_wrap(
        PILL_LABEL.to_string(),
        sk.font(sk.n("font_title")),
        egui::Color32::PLACEHOLDER,
    );
    sk.n("icon") + sk.n("gap_s") + g.size().x + 2.0 * sk.n("gap_m") + sk.n("gap_s")
}

/// The one-time dot shows: the button was never noticed.
pub fn dot_shows(app: &App) -> bool {
    !app.settings.feedback_seen
}

/// Counts a hover that lasted [`SEEN_AFTER_S`], or a click, as having seen
/// the button: the dot goes for good (saved at once, an atomic write).
/// Returns `true` while it still waits on a hover, so the caller repaints.
pub fn notice(app: &mut App, hovered: bool, clicked: bool, now: f64) -> bool {
    if app.settings.feedback_seen {
        app.ui.feedback_hover_since = None;
        return false;
    }
    let since = if hovered {
        *app.ui.feedback_hover_since.get_or_insert(now)
    } else {
        app.ui.feedback_hover_since = None;
        now
    };
    if clicked || (hovered && now - since >= SEEN_AFTER_S) {
        app.settings.feedback_seen = true;
        app.ui.feedback_hover_since = None;
        if let Some(d) = app.data.clone() {
            crate::store::flush_settings(app, &d);
        }
        return false;
    }
    hovered
}

/// The Feedback button (3e, the maintainer, 13 Dec 2026): a speech bubble and the
/// word in muted ink, no box at rest; a rounded box and full ink on hover.
/// A small accent dot rides on it until the user has noticed it once.
fn feedback_pill(app: &mut App, ui: &mut Ui, sk: Skin, slot: Rect) {
    let h = sk.n("title_pill_h");
    let r = Rect::from_center_size(slot.center(), vec2(slot.width() - sk.n("gap_s"), h));
    let resp = ui
        .interact(r, ui.scope_id().with("feedback-pill"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let (hov, _) = kit::hover_press(ui, sk, &resp);
    let p = ui.painter();
    p.rect_filled(r, sk.n("title_pill_radius"), kit::fade(sk.c("hover"), hov));
    let ink = kit::mix(sk.c("muted"), sk.c("text"), hov);
    let s = sk.n("icon");
    let x = r.min.x + sk.n("gap_m");
    icons::speech(
        p,
        Rect::from_min_size(pos2(x, r.center().y - s / 2.0), vec2(s, s)),
        ink,
    );
    p.text(
        pos2(x + s + sk.n("gap_s"), r.center().y),
        Align2::LEFT_CENTER,
        PILL_LABEL,
        sk.font(sk.n("font_title")),
        ink,
    );
    if dot_shows(app) {
        let d = sk.n("title_pill_dot");
        let c = pos2(r.max.x - d / 2.0 - 1.0, r.min.y + d / 2.0 + 1.0);
        p.circle(
            c,
            d / 2.0,
            sk.c("accent"),
            egui::Stroke::new(2.0, sk.c("panel2")),
        );
    }
    let resp = kit::tip(resp, PILL_TIP);
    let clicked = resp.clicked();
    let now = ui.input(|i| i.time);
    if notice(app, resp.hovered(), clicked, now) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    if clicked {
        crate::ui::feedback::open(app);
    }
}

/// The script's name after the brand: a button that turns into a text
/// field to rename, with an accent dot while there are unsaved changes.
fn script_name(app: &mut App, ui: &mut Ui, sk: Skin, bar: Rect, x: f32) {
    let font = sk.font(sk.n("font_title"));
    let h = sk.n("control_h") - 4.0;
    if let Some(mut buf) = app.ui.renaming.take() {
        let r = Rect::from_min_size(
            pos2(x - 6.0, bar.center().y - h / 2.0),
            vec2(sk.n("rename_w"), h),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(r));
        let resp = kit::text_field(&mut child, sk, &mut buf, r.width(), "Script name");
        let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if !resp.has_focus() && !resp.lost_focus() && !enter {
            resp.request_focus();
        }
        if esc {
            return;
        }
        if enter || resp.lost_focus() {
            commit_rename(app, &buf);
            return;
        }
        app.ui.renaming = Some(buf);
        return;
    }
    let g = ui
        .painter()
        .layout_no_wrap(app.name.clone(), font, sk.c("muted"));
    let unsaved = unsaved(app);
    let w = g.size().x + 12.0 + if unsaved { 14.0 } else { 0.0 };
    let r = Rect::from_min_size(pos2(x - 6.0, bar.center().y - h / 2.0), vec2(w, h));
    let resp = ui.interact(r, ui.scope_id().with("script-name"), Sense::click());
    let (hov, _) = kit::hover_press(ui, sk, &resp);
    ui.painter().rect_filled(
        r,
        sk.n("radius_control") - 2.0,
        kit::fade(sk.c("hover"), hov),
    );
    let ink = kit::mix(sk.c("muted"), sk.c("text"), hov);
    ui.painter()
        .galley(pos2(x, bar.center().y - g.size().y / 2.0), g.clone(), ink);
    if unsaved {
        ui.painter().circle_filled(
            pos2(x + g.size().x + 9.0, bar.center().y + 0.5),
            3.5,
            sk.c("accent"),
        );
    }
    let tip = if unsaved {
        "Unsaved changes. Click to rename"
    } else {
        "Click to rename"
    };
    let resp = kit::tip(resp.on_hover_cursor(egui::CursorIcon::Text), tip);
    if resp.clicked() {
        app.ui.renaming = Some(app.name.clone());
    }
}

/// Takes a typed name: trimmed, and an empty one keeps the old name. The
/// file follows the name on the next save (`store::save_target`).
fn commit_rename(app: &mut App, typed: &str) {
    let name = typed.trim();
    if !name.is_empty() {
        app.name = name.to_string();
    }
}

/// The dot beside the name: the script changed since it was saved, or it
/// was renamed and its file still carries the old name.
fn unsaved(app: &App) -> bool {
    app.dirty
        || app.path.as_ref().is_some_and(|p| {
            p.file_stem()
                .is_none_or(|s| s.to_string_lossy() != crate::app::file_stem(&app.name))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let d = crate::theme::Design::load().unwrap();
        App::new(d, macronaut_core::script::Script::blank(), "Farm loop")
    }

    /// Draws the whole window once offscreen with the pointer at `pos`
    /// (and a click there when `click`), at window time `t`; returns the
    /// painted shapes.
    fn frame(
        a: &mut App,
        ctx: &egui::Context,
        pos: Option<egui::Pos2>,
        click: bool,
        t: f64,
    ) -> Vec<egui::epaint::ClippedShape> {
        let mut events = Vec::new();
        if let Some(p) = pos {
            events.push(egui::Event::PointerMoved(p));
            if click {
                for pressed in [true, false] {
                    events.push(egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
            }
        } else {
            events.push(egui::Event::PointerGone);
        }
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 780.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| crate::ui::draw(a, ui));
        out.textures_delta.clear();
        out.shapes
    }

    /// Where "Feedback" was painted, and where the gear sits.
    fn pill_and_gear(shapes: &[egui::epaint::ClippedShape]) -> (Rect, f32) {
        fn find(s: &egui::Shape, out: &mut Option<Rect>) {
            match s {
                egui::Shape::Text(t) if t.galley.job.text == PILL_LABEL => {
                    *out = Some(t.visual_bounding_rect());
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| find(s, out)),
                _ => {}
            }
        }
        let mut r = None;
        for s in shapes {
            find(&s.shape, &mut r);
        }
        let d = crate::theme::Design::load().unwrap();
        let gear_left = 1280.0 - 3.0 * d.s("title_btn_w") - d.s("title_icon_btn_w");
        (r.expect("the Feedback button is painted"), gear_left)
    }

    fn fresh() -> App {
        let mut a = app();
        a.settings = macronaut_shell::settings::Settings::default();
        a
    }

    #[test]
    fn the_feedback_button_sits_left_of_the_gear_and_opens_the_box() {
        let mut a = fresh();
        let ctx = egui::Context::default();
        let shapes = frame(&mut a, &ctx, None, false, 0.0);
        let (pill, gear_left) = pill_and_gear(&shapes);
        assert!(pill.max.x <= gear_left, "{pill:?} vs gear at {gear_left}");
        assert!(
            pill.max.x > gear_left - 120.0,
            "right beside the gear: {pill:?} vs {gear_left}"
        );
        let at = pill.center();
        frame(&mut a, &ctx, Some(at), false, 0.1);
        frame(&mut a, &ctx, Some(at), true, 0.15);
        assert!(a.ui.feedback.is_some(), "the click opened the box");
        assert!(a.settings.feedback_seen, "a click counts as seen");
    }

    #[test]
    fn the_dot_shows_on_a_fresh_profile_and_a_passing_mouse_leaves_it() {
        let mut a = fresh();
        assert!(dot_shows(&a));
        // Existing users' files lack the key: they see it once too.
        a.settings = macronaut_shell::settings::Settings::from_text(r#"{"theme":"graphite"}"#);
        assert!(dot_shows(&a));
        assert!(notice(&mut a, true, false, 10.0), "waiting on the hover");
        assert!(notice(&mut a, true, false, 10.2), "still waiting at 0.2 s");
        assert!(dot_shows(&a));
        // Off again before 0.4 s, twice: passes, not a look.
        let mut b = fresh();
        notice(&mut b, true, false, 1.0);
        notice(&mut b, true, false, 1.3);
        notice(&mut b, false, false, 1.35);
        notice(&mut b, true, false, 1.5);
        assert!(dot_shows(&b), "two short passes are not a look");
    }

    #[test]
    fn a_long_hover_or_a_click_takes_the_dot_away_for_good() {
        let mut a = fresh();
        notice(&mut a, true, false, 5.0);
        notice(&mut a, true, false, 5.0 + SEEN_AFTER_S);
        assert!(!dot_shows(&a), "a hover of 0.4 s is a look");
        let back = macronaut_shell::settings::Settings::from_text(&a.settings.to_text());
        assert!(back.feedback_seen, "still gone after a reload");

        let mut b = fresh();
        notice(&mut b, false, true, 0.0);
        assert!(!dot_shows(&b), "a click is a look");

        // Saved at once to the data folder.
        let dir = std::env::temp_dir().join(format!("mn-pill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let data = macronaut_shell::paths::DataDir::at(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = fresh();
        c.data = Some(data.clone());
        notice(&mut c, false, true, 0.0);
        let on_disk = macronaut_shell::settings::Settings::load(&data.settings_file());
        assert!(on_disk.feedback_seen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rename_is_trimmed_and_an_empty_one_is_ignored() {
        let mut a = app();
        commit_rename(&mut a, "  Night run  ");
        assert_eq!(a.name, "Night run");
        commit_rename(&mut a, "   ");
        assert_eq!(a.name, "Night run");
    }

    #[test]
    fn a_renamed_script_shows_the_unsaved_dot_until_saved_under_its_name() {
        let mut a = app();
        a.dirty = false;
        assert!(!unsaved(&a), "a new script with no file");
        a.path = Some(std::path::PathBuf::from("C:/x/Farm loop.json"));
        assert!(!unsaved(&a));
        commit_rename(&mut a, "Night run");
        assert!(unsaved(&a));
        a.path = Some(std::path::PathBuf::from("C:/x/Night run.json"));
        assert!(!unsaved(&a));
        a.dirty = true;
        assert!(unsaved(&a));
    }
}
