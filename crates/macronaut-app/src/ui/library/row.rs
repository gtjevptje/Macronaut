// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of the Library: one 34 px row per script, the name on the left
//! and its steps and date on the right; selection with Ctrl and Shift, a
//! context menu, renaming in place, and the empty states.

use super::{Act, files, keys};
use crate::app::App;
use crate::ui::icons;
use crate::ui::kit::{self, Skin};
use egui::{Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};

/// Draws the list into `rect`.
pub fn list(app: &mut App, ui: &mut Ui, sk: Skin, rect: Rect, acts: &mut Vec<Act>) {
    ui.painter().rect(
        rect,
        sk.n("radius_control"),
        sk.c("input_bg"),
        Stroke::new(1.0, sk.c("border")),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(1.0);
    let mut ui = ui.new_child(UiBuilder::new().max_rect(inner));
    ui.set_clip_rect(inner);
    let st = &app.ui.library;
    if st.entries.is_empty() {
        kit::empty_state(
            &mut ui,
            sk,
            Some(icons::folder),
            "No saved scripts yet",
            "Save a script and it shows up here. Add examples puts the starter scripts in, ready to open.",
        );
        return;
    }
    let view = files::view(&st.entries, &st.query, st.sort);
    if view.is_empty() {
        let title = format!("No script matches “{}”", st.query.trim());
        kit::empty_state(
            &mut ui,
            sk,
            Some(icons::lens),
            &title,
            "Try fewer letters, or clear the search.",
        );
        return;
    }
    keys(app, &ui, acts);
    let row_h = sk.n("library_row_h");
    egui::ScrollArea::vertical()
        .id_salt("library-list")
        .auto_shrink([false, false])
        .show(&mut ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let order: Vec<String> = view
                .iter()
                .map(|&i| app.ui.library.entries[i].name.clone())
                .collect();
            for (k, &i) in view.iter().enumerate() {
                let entry = app.ui.library.entries[i].clone();
                row(app, ui, sk, row_h, &entry, k, &order, acts);
            }
        });
}

/// One row.
#[allow(clippy::too_many_arguments)]
fn row(
    app: &mut App,
    ui: &mut Ui,
    sk: Skin,
    h: f32,
    entry: &files::Entry,
    k: usize,
    order: &[String],
    acts: &mut Vec<Act>,
) {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let st = &mut app.ui.library;
    let selected = st.selected.contains(&entry.name);
    let hover = kit::hover_press(ui, sk, &resp).0;
    let fill = if selected {
        sk.c("sel_bg")
    } else {
        kit::fade(sk.c("hover"), hover)
    };
    let p = ui.painter();
    p.rect_filled(
        r.shrink2(vec2(4.0, 1.0)),
        sk.n("radius_control") - 2.0,
        fill,
    );
    if selected {
        let bar = Rect::from_min_size(pos2(r.min.x + 4.0, r.min.y + 8.0), vec2(3.0, h - 16.0));
        p.rect_filled(bar, 1.5, sk.c("accent"));
    }
    let pad = sk.n("gap_m");
    let font = sk.font(sk.n("font_control"));
    let meta = entry.meta();
    let meta_colour = if entry.steps.is_none() {
        sk.c("amber")
    } else {
        sk.c("muted")
    };
    let meta_g = p.layout_no_wrap(meta, sk.font(sk.n("font_body")), meta_colour);
    let meta_x = r.max.x - pad - meta_g.size().x;
    p.galley(
        pos2(meta_x, r.center().y - meta_g.size().y / 2.0),
        meta_g,
        meta_colour,
    );
    let name_rect = Rect::from_min_max(
        pos2(r.min.x + pad, r.min.y),
        pos2(meta_x - sk.n("gap_l"), r.max.y),
    );

    let renaming_this = st.renaming.as_ref().is_some_and(|(o, _)| *o == entry.name);
    if renaming_this {
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(
            name_rect.center(),
            vec2(name_rect.width(), sk.n("control_h")),
        )));
        let mut buf = st
            .renaming
            .as_ref()
            .map(|(_, b)| b.clone())
            .unwrap_or_default();
        let field = kit::text_field(&mut child, sk, &mut buf, name_rect.width(), "Script name");
        if let Some((_, b)) = st.renaming.as_mut() {
            *b = buf;
        }
        if field.lost_focus() {
            acts.push(Act::CommitRename);
        } else if !field.has_focus() {
            field.request_focus();
        }
    } else {
        let text_colour = sk.c("text");
        let g = p.layout_no_wrap(entry.name.clone(), font.clone(), text_colour);
        let clipped = p.with_clip_rect(name_rect.intersect(p.clip_rect()));
        let y = r.center().y - g.size().y / 2.0;
        clipped.galley(pos2(name_rect.min.x, y), g.clone(), text_colour);
        if g.size().x > name_rect.width() {
            // Elided on the right: a fade into the row's fill says "more".
            let fade_w = sk.n("gap_xl");
            let fr = Rect::from_min_max(
                pos2(name_rect.max.x - fade_w, r.min.y + 2.0),
                pos2(name_rect.max.x, r.max.y - 2.0),
            );
            let base = if selected {
                sk.c("sel_bg")
            } else {
                sk.c("input_bg")
            };
            for s in 0..8 {
                let t = s as f32 / 8.0;
                let x0 = fr.min.x + fade_w * t;
                ui.painter().rect_filled(
                    Rect::from_min_max(pos2(x0, fr.min.y), pos2(x0 + fade_w / 8.0 + 0.5, fr.max.y)),
                    0.0,
                    kit::fade(base, t),
                );
            }
        }
    }
    if k > 0 && !selected {
        ui.painter().hline(
            (r.min.x + pad)..=(r.max.x - pad),
            r.min.y,
            Stroke::new(1.0, kit::fade(sk.c("border"), 0.5)),
        );
    }

    let name = entry.name.clone();
    let mods = ui.input(|i| i.modifiers);
    if resp.double_clicked() {
        st.selected = vec![name.clone()];
        st.anchor = Some(name.clone());
        acts.push(Act::Open);
    } else if resp.clicked() {
        st.message = None;
        if mods.command {
            if selected {
                st.selected.retain(|s| *s != name);
            } else {
                st.selected.push(name.clone());
            }
            st.anchor = Some(name.clone());
        } else if mods.shift {
            let from = st
                .anchor
                .as_ref()
                .and_then(|a| order.iter().position(|o| o == a))
                .unwrap_or(k);
            let (a, b) = if from <= k { (from, k) } else { (k, from) };
            st.selected = order[a..=b].to_vec();
        } else {
            st.selected = vec![name.clone()];
            st.anchor = Some(name.clone());
        }
    }
    if resp.secondary_clicked() && !selected {
        st.selected = vec![name.clone()];
        st.anchor = Some(name.clone());
    }
    let many = st.selected.len();
    let resp = if super::bound_keys(app, &name).is_empty() {
        resp
    } else {
        kit::tip(resp, "Bound to a launcher key")
    };
    resp.context_menu(|ui| {
        menu(ui, sk, &name, many, acts);
    });
}

/// The row's context menu.
fn menu(ui: &mut Ui, sk: Skin, name: &str, many: usize, acts: &mut Vec<Act>) {
    ui.set_min_width(sk.n("library_menu_w"));
    let item = |ui: &mut Ui, label: &str, on: bool| {
        ui.add_enabled(on, egui::Button::new(label).frame(false))
            .clicked()
    };
    if item(ui, "Open", many == 1) {
        acts.push(Act::Open);
        ui.close();
    }
    if item(ui, "Rename", many == 1) {
        acts.push(Act::BeginRename(name.to_string()));
        ui.close();
    }
    if item(ui, "Duplicate", many == 1) {
        acts.push(Act::Duplicate(name.to_string()));
        ui.close();
    }
    if item(ui, "Export…", many == 1) {
        acts.push(Act::Export);
        ui.close();
    }
    if item(ui, "Merge selected", many >= 2) {
        acts.push(Act::Merge);
        ui.close();
    }
    ui.separator();
    let del = egui::RichText::new("Delete").color(sk.c("red"));
    if ui.add(egui::Button::new(del).frame(false)).clicked() {
        acts.push(Act::AskDelete);
        ui.close();
    }
}
