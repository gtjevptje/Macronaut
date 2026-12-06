// SPDX-License-Identifier: GPL-3.0-or-later
//! The controls the editors share: number helpers, a point with its pick
//! button, the search-area pill (0.7), the modifier boxes (0.8), the name
//! list and the multi-line text box.

use super::{Ed, PointField, ScreenRequest};
use crate::ui::icons;
use crate::ui::kit::{self, Button, NumberField, Skin};
use egui::{Align2, Response, Sense, Stroke, StrokeKind, TextEdit, Ui, vec2};
use macronaut_core::script::{Modifier, Region};

/// The integer widths the script keeps, read and written through `f64` by
/// the number field.
pub trait Whole: Copy {
    /// The value as the field holds it.
    fn get(self) -> f64;
    /// The field's value back in this width, clamped to fit.
    fn put(v: f64) -> Self;
}
macro_rules! whole {
    ($($t:ty),*) => {$(
        impl Whole for $t {
            fn get(self) -> f64 {
                self as f64
            }
            fn put(v: f64) -> Self {
                // `as` from f64 saturates at the type's bounds.
                v.round() as $t
            }
        }
    )*};
}
whole!(i32, u32, i64, u64);

/// A whole-number field over any integer the editors keep; writes back only
/// when the user changed it, so an untouched node stays exactly as it was.
pub fn int<T: Whole>(
    ui: &mut Ui,
    sk: Skin,
    v: &mut T,
    min: f64,
    max: f64,
    w: f32,
    tip: &str,
) -> bool {
    let mut f = v.get();
    let mut field = NumberField::new(&mut f, min, max).width(w);
    if !tip.is_empty() {
        field = field.tooltip(tip);
    }
    let changed = field.show(ui, sk).changed();
    if changed {
        *v = T::put(f);
    }
    changed
}

/// A decimal field that writes back only when the user changed it.
#[allow(clippy::too_many_arguments)]
pub fn dec(
    ui: &mut Ui,
    sk: Skin,
    v: &mut f64,
    (min, max, step, decimals): (f64, f64, f64, usize),
    w: f32,
    suffix: &str,
    zero: Option<&str>,
    tip: &str,
) -> bool {
    let mut f = *v;
    let mut field = NumberField::new(&mut f, min, max)
        .step(step)
        .decimals(decimals)
        .width(w)
        .suffix(suffix);
    if let Some(z) = zero {
        field = field.zero_text(z);
    }
    if !tip.is_empty() {
        field = field.tooltip(tip);
    }
    let changed = field.show(ui, sk).changed();
    if changed {
        *v = f;
    }
    changed
}

/// X and Y with a pick button. The pick raises a
/// [`ScreenRequest::PickPoint`] for `field`.
#[allow(clippy::too_many_arguments)]
pub fn point(
    ui: &mut Ui,
    ed: &mut Ed,
    label: &str,
    x: &mut i32,
    y: &mut i32,
    field: PointField,
    lo: f64,
    pick_tip: &str,
) {
    let sk = ed.sk;
    let w = sk.n("editors_num_w");
    super::shell::row(ui, sk, label, |ui| {
        kit::unit(ui, sk, "X");
        int(
            ui,
            sk,
            x,
            lo,
            32_000.0,
            w,
            "Horizontal position, in desktop pixels",
        );
        kit::unit(ui, sk, "Y");
        int(
            ui,
            sk,
            y,
            lo,
            32_000.0,
            w,
            "Vertical position, in desktop pixels",
        );
        let req = ScreenRequest::PickPoint {
            node: ed.id.to_string(),
            field,
        };
        pick_button(ui, ed, "Pick position", req, pick_tip);
    });
}

/// A button that raises a screen request, showing "Picking…" while it is
/// the request that is out.
pub fn pick_button(ui: &mut Ui, ed: &mut Ed, text: &str, req: ScreenRequest, tip: &str) {
    let sk = ed.sk;
    let waiting = ed.waiting(&req);
    let label = if waiting { "Picking…" } else { text };
    let r = Button::new(label)
        .icon(icons::crosshair)
        .enabled(!ed.busy())
        .tooltip(tip)
        .show(ui, sk);
    if r.clicked() {
        ed.ask = Some(req);
    }
}

/// The search-area pill: Whole screen, or a region dragged
/// out on the screen. Picking raises a [`ScreenRequest::PickRegion`].
pub fn search_area(ui: &mut Ui, ed: &mut Ed, region: &mut Option<Region>) {
    let sk = ed.sk;
    let req = ScreenRequest::PickRegion {
        node: ed.id.to_string(),
    };
    let second = match region {
        _ if ed.waiting(&req) => "Selecting…".to_string(),
        Some(r) => format!("Region {}×{}", r[2], r[3]),
        None => "Select region…".to_string(),
    };
    let mut which = usize::from(region.is_some());
    let resp = kit::segmented(ui, sk, &mut which, &["Whole screen", &second], !ed.busy());
    // The chosen half of a segmented group ignores clicks, but a region
    // that is already set is re-picked by clicking it again.
    let first_w = ui
        .painter()
        .layout_no_wrap(
            "Whole screen".into(),
            sk.font(sk.n("font_control")),
            egui::Color32::PLACEHOLDER,
        )
        .size()
        .x
        + 2.0 * sk.n("gap_l");
    let again = region.is_some()
        && !ed.busy()
        && ui.input(|i| i.pointer.primary_clicked())
        && ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| resp.rect.contains(p) && p.x > resp.rect.min.x + first_w);
    if resp.changed() {
        if which == 0 {
            *region = None;
        } else {
            ed.ask = Some(req);
        }
    } else if again {
        ed.ask = Some(req);
    }
    let tip = match region {
        Some(r) => format!("{}×{} at ({}, {}) — click to re-select", r[2], r[3], r[0], r[1]),
        None => "Search the entire desktop (all monitors), or drag a box around just the area to use. Faster and more reliable than the whole desktop.".into(),
    };
    kit::tip(resp, &tip);
}

/// The four modifier boxes (Ctrl, Alt, Shift, Win). `mods` stays in canonical order
/// and is written only when a box is toggled.
pub fn modifiers(ui: &mut Ui, sk: Skin, mods: &mut Vec<Modifier>, what: &str) {
    for (m, label) in [
        (Modifier::Ctrl, "Ctrl"),
        (Modifier::Alt, "Alt"),
        (Modifier::Shift, "Shift"),
        (Modifier::Win, "Win"),
    ] {
        let mut on = mods.contains(&m);
        let r = kit::checkbox(ui, sk, &mut on, label, true);
        let tip = format!(
            "Hold {label} down for the whole {what}, the way you would with your other hand. It goes down before the {what} and comes back up after."
        );
        if kit::tip(r, &tip).changed() {
            mods.retain(|x| *x != m);
            if on {
                mods.push(m);
                mods.sort();
            }
        }
    }
}

/// A text field with a list of the script's node names under a chevron:
/// type a name, or pick one.
pub fn name_combo(
    ui: &mut Ui,
    sk: Skin,
    salt: &str,
    text: &mut String,
    names: &[String],
    width: f32,
) -> Response {
    let h = sk.n("control_h");
    let resp = kit::text_field(ui, sk, text, width - h - sk.n("gap_xs"), "Node name");
    let id = ui.make_persistent_id(salt);
    let chevron = kit::icon_button(ui, sk, icons::chevron_down, vec2(h, h), sk.c("hover"));
    let chevron = kit::tip(chevron, "Pick a named node");
    if chevron.clicked() && !names.is_empty() {
        egui::Popup::toggle_id(ui.ctx(), id);
    }
    let anchor = resp.rect.union(chevron.rect);
    let mut changed = false;
    let frame = egui::Frame::new()
        .fill(sk.c("panel"))
        .stroke(Stroke::new(1.0, sk.c("border")))
        .corner_radius(sk.n("radius_control"))
        .inner_margin(sk.n("gap_xs"))
        .shadow(kit::shadow(sk));
    egui::Popup::new(id, ui.ctx().clone(), anchor, ui.layer_id())
        .open_memory(None)
        .frame(frame)
        .width(anchor.width())
        .gap(sk.n("gap_xs"))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            for name in names {
                let (r, row) =
                    ui.allocate_exact_size(vec2(anchor.width() - 8.0, h - 4.0), Sense::click());
                let fill = if *name == *text {
                    sk.c("sel_bg")
                } else if row.hovered() {
                    sk.c("hover")
                } else {
                    egui::Color32::TRANSPARENT
                };
                ui.painter()
                    .rect_filled(r, sk.n("radius_control") - 2.0, fill);
                ui.painter().text(
                    r.left_center() + vec2(sk.n("gap_s"), 0.0),
                    Align2::LEFT_CENTER,
                    name,
                    sk.font(sk.n("font_control")),
                    sk.c("text"),
                );
                if row.clicked() {
                    *text = name.clone();
                    changed = true;
                    egui::Popup::close_id(ui.ctx(), id);
                }
            }
        });
    let mut resp = resp;
    if changed {
        resp.mark_changed();
    }
    resp
}

/// A multi-line text box in the field style, `rows` lines tall at least,
/// growing to `max_rows` before it scrolls.
pub fn multiline(
    ui: &mut Ui,
    sk: Skin,
    text: &mut String,
    width: f32,
    rows: usize,
    max_rows: usize,
) -> Response {
    let font = sk.font(sk.n("font_control"));
    let line = ui.fonts_mut(|f| f.row_height(&font));
    let pad = sk.n("gap_s");
    let mut out = None;
    let frame = egui::Frame::new()
        .fill(sk.c("input_bg"))
        .corner_radius(sk.n("radius_control"))
        .inner_margin(pad);
    let shown = frame.show(ui, |ui| {
        ui.set_width(width - 2.0 * pad);
        egui::ScrollArea::vertical()
            .max_height(line * max_rows as f32)
            .show(ui, |ui| {
                let te = TextEdit::multiline(text)
                    .frame(egui::Frame::NONE)
                    .font(font.clone())
                    .text_color(sk.c("text"))
                    .desired_rows(rows)
                    .lock_focus(true)
                    .desired_width(width - 2.0 * pad);
                out = Some(ui.add(te));
            });
    });
    let resp = out.unwrap_or_else(|| shown.response.clone());
    let border = if resp.has_focus() {
        sk.c("accent")
    } else if resp.hovered() {
        kit::mix(sk.c("border"), sk.c("accent"), 0.5)
    } else {
        sk.c("border")
    };
    ui.painter().rect_stroke(
        shown.response.rect,
        sk.n("radius_control"),
        Stroke::new(if resp.has_focus() { 1.5 } else { 1.0 }, border),
        StrokeKind::Inside,
    );
    resp
}
