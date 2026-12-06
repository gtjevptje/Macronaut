// SPDX-License-Identifier: GPL-3.0-or-later
//! The custom title bar of the frameless window: logo, "Macronaut", the
//! script's name (click to rename; a dot while unsaved), then Help, the
//! gear, minimise, maximise and close. Dragging the bar moves the window
//! and a double-click maximises it.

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
    let help_r = slot(sk.n("title_icon_btn_w"));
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
    if put(help_r, icons::question, sk.c("hover"), "Help") {
        app.open(Overlay::Help);
    }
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
