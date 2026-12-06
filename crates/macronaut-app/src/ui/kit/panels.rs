// SPDX-License-Identifier: GPL-3.0-or-later
//! Structure and surfaces: section headers, cards, labels, tooltips, empty
//! states, and the two things that open over the window, the centred panel
//! and the right-hand drawer.

use super::{Skin, icon_button};
use crate::ui::icons::{self, Icon};
use egui::{
    Align2, Color32, Context, Id, InnerResponse, Key, Order, Rect, Response, Sense, Shadow, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, pos2, text::LayoutJob, vec2,
};

/// What a panel or drawer reports back after a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// It was drawn this frame (open, or still sliding out).
    pub visible: bool,
    /// The user asked to close it: Escape, a click outside, Back or the cross.
    pub close: bool,
}

/// The soft shadow under cards and panels: 0/8/24 at 25 % black in the dark
/// themes, none in a light theme, where the border is enough.
pub fn shadow(sk: Skin) -> Shadow {
    if sk.light() {
        return Shadow::NONE;
    }
    Shadow {
        offset: [0, sk.n("shadow_y") as i8],
        blur: sk.n("shadow_blur") as u8,
        spread: 0,
        color: Color32::from_black_alpha((255.0 * sk.n("shadow_alpha")) as u8),
    }
}

/// An 11 px bold, letter-spaced capital header ("CLICK INTERVAL").
///
/// ```ignore
/// kit::section_header(ui, sk, "Click interval");
/// ```
pub fn section_header(ui: &mut Ui, sk: Skin, text: &str) -> Response {
    let job = spaced_caps(sk, text, sk.c("muted"));
    ui.label(job)
}

/// The letter-spaced capitals of a section header as a layout job, for
/// painting it where a label cannot go.
pub fn spaced_caps(sk: Skin, text: &str, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(
        &text.to_uppercase(),
        0.0,
        egui::TextFormat {
            font_id: sk.bold(sk.n("font_section")),
            color,
            extra_letter_spacing: sk.n("section_letter_spacing"),
            ..Default::default()
        },
    );
    job
}

/// A card: `card` fill, 1 px border, radius 10, 16 px inside. It takes the
/// full width it is given.
///
/// ```ignore
/// kit::card(ui, sk, |ui| {
///     kit::section_header(ui, sk, "Options");
///     kit::checkbox(ui, sk, &mut s.human_mode, "Human mode", true);
/// });
/// ```
pub fn card<R>(ui: &mut Ui, sk: Skin, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    egui::Frame::new()
        .fill(sk.c("panel"))
        .stroke(Stroke::new(1.0, sk.c("border")))
        .corner_radius(sk.n("radius_card"))
        .inner_margin(egui::Margin::symmetric(
            sk.n("gap_l") as i8,
            sk.n("gap_m") as i8,
        ))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(sk.n("gap_s"), sk.n("gap_s"));
            add(ui)
        })
}

/// A muted label in a fixed-width column, vertically centred on a 32 px
/// row ("Button", "Where").
///
/// ```ignore
/// kit::field_label(ui, sk, "Where", 64.0);
/// ```
pub fn field_label(ui: &mut Ui, sk: Skin, text: &str, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, sk.n("control_h")), Sense::hover());
    ui.painter().text(
        pos2(rect.min.x, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        sk.font(sk.n("font_control")),
        sk.c("muted"),
    );
    resp
}

/// A unit or small muted word beside a field ("h", "ms", "times").
///
/// ```ignore
/// kit::unit(ui, sk, "ms");
/// ```
pub fn unit(ui: &mut Ui, sk: Skin, text: &str) -> Response {
    let g = ui.painter().layout_no_wrap(
        text.to_string(),
        sk.font(sk.n("font_control")),
        sk.c("muted"),
    );
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x, sk.n("control_h")), Sense::hover());
    ui.painter().galley(
        pos2(rect.min.x, rect.center().y - g.size().y / 2.0),
        g,
        sk.c("muted"),
    );
    resp
}

/// Attaches a tooltip. The tooltip's own look (panel fill, border, radius,
/// shadow) comes from the visuals `theme::apply_visuals` sets.
///
/// ```ignore
/// let r = kit::tip(ui.button("Fit"), "Fit the whole script in view");
/// ```
pub fn tip(resp: Response, text: &str) -> Response {
    resp.on_hover_text(text)
}

/// A quiet empty state, centred in the space it is given: an optional
/// icon, a title and one line of detail.
///
/// ```ignore
/// kit::empty_state(ui, sk, Some(icons::clock), "Nothing has run yet", "Press Play ...");
/// ```
pub fn empty_state(ui: &mut Ui, sk: Skin, icon: Option<Icon>, title: &str, detail: &str) {
    let rect = ui.available_rect_before_wrap();
    let icon_px = sk.n("icon_empty");
    let title_g = ui.painter().layout_no_wrap(
        title.to_string(),
        sk.bold(sk.n("font_primary")),
        sk.c("text"),
    );
    // Every wrapped line centred, not just the block.
    let mut job = LayoutJob::simple(
        detail.to_string(),
        sk.font(sk.n("font_body")),
        sk.c("muted"),
        (rect.width() - 2.0 * sk.n("gap_xl")).clamp(80.0, 420.0),
    );
    job.halign = egui::Align::Center;
    let detail_g = ui.painter().layout_job(job);
    let gap = sk.n("gap_s");
    let icon_h = if icon.is_some() {
        icon_px + sk.n("gap_m")
    } else {
        0.0
    };
    let total = icon_h + title_g.size().y + gap + detail_g.size().y;
    let mut y = rect.center().y - total / 2.0;
    if let Some(icon) = icon {
        let r = Rect::from_center_size(
            pos2(rect.center().x, y + icon_px / 2.0),
            Vec2::splat(icon_px),
        );
        icon(ui.painter(), r, super::fade(sk.c("muted"), 0.7));
        y += icon_h;
    }
    let tw = title_g.size().x;
    ui.painter().galley(
        pos2(rect.center().x - tw / 2.0, y),
        title_g.clone(),
        sk.c("text"),
    );
    y += title_g.size().y + gap;
    // A centred job is laid out around x = 0, so it is placed by its centre.
    ui.painter()
        .galley(pos2(rect.center().x, y), detail_g, sk.c("muted"));
}

/// The progress of an open/close animation: eases in over `slide_in_s` and
/// out over `slide_out_s`.
pub(super) fn slide(ctx: &Context, sk: Skin, id: Id, open: bool) -> f32 {
    let time = sk.n(if open { "slide_in_s" } else { "slide_out_s" });
    let t = ctx.animate_bool_with_time(id.with("slide"), open, time);
    // Ease out: fast at first, gentle at the end.
    1.0 - (1.0 - t).powi(3)
}

/// The title row shared by panels and drawers: an optional Back, the title,
/// and the close cross. Returns true when either was pressed.
pub(super) fn header(ui: &mut Ui, sk: Skin, title: &str, back: bool) -> bool {
    header_with_icon(ui, sk, title, back, None)
}

/// [`header`] with an optional painted icon in its own colour before the
/// title (a node editor shows its step's icon in the family colour).
fn header_with_icon(
    ui: &mut Ui,
    sk: Skin,
    title: &str,
    back: bool,
    icon: Option<(Icon, Color32)>,
) -> bool {
    let mut close = false;
    let h = sk.n("control_h");
    ui.horizontal(|ui| {
        ui.set_height(h);
        ui.spacing_mut().item_spacing.x = sk.n("gap_s");
        if let Some((icon, colour)) = icon {
            let (r, _) = ui.allocate_exact_size(vec2(sk.n("icon_big"), h), Sense::hover());
            icon(ui.painter(), icons::square_in(r, sk.n("icon_big")), colour);
        }
        if back {
            let r = super::Button::new("Back")
                .icon(icons::chevron_left)
                .tooltip("Back to the script")
                .show(ui, sk);
            close |= r.clicked();
        }
        ui.label(
            egui::RichText::new(title)
                .font(sk.bold(sk.n("font_heading")))
                .color(sk.c("text")),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = icon_button(ui, sk, icons::close, Vec2::splat(h), sk.c("hover"));
            close |= super::tip(r, "Close").clicked();
        });
    });
    close
}

/// A centred panel over a dimmed window, for the Library, node editors and
/// questions. `bounds` is the area it dims (the window below the title
/// bar); `size` is the card's size. Escape and a click outside close it.
///
/// ```ignore
/// let out = kit::panel(ctx, sk, Id::unique("library"), open, body, vec2(560.0, 440.0), "Library", |ui| {
///     kit::empty_state(ui, sk, Some(icons::folder), "No saved scripts yet", "...");
/// });
/// if out.close { app.overlay = Overlay::None }
/// ```
#[allow(clippy::too_many_arguments)]
pub fn panel(
    ctx: &Context,
    sk: Skin,
    id: Id,
    open: bool,
    bounds: Rect,
    size: Vec2,
    title: &str,
    add: impl FnOnce(&mut Ui),
) -> Outcome {
    icon_panel(ctx, sk, id, open, bounds, size, title, None, add)
}

/// A [`panel`] whose title carries a painted icon in its own colour, as the
/// node editors show their step's icon in the family colour.
///
/// ```ignore
/// let head = Some((icons::mouse as Icon, sk.d.family("click")));
/// kit::icon_panel(ctx, sk, id, open, body, size, "Edit Click", head, |ui| { /* form */ });
/// ```
#[allow(clippy::too_many_arguments)]
pub fn icon_panel(
    ctx: &Context,
    sk: Skin,
    id: Id,
    open: bool,
    bounds: Rect,
    size: Vec2,
    title: &str,
    icon: Option<(Icon, Color32)>,
    add: impl FnOnce(&mut Ui),
) -> Outcome {
    let t = slide(ctx, sk, id, open);
    if t <= 0.0 && !open {
        return Outcome::default();
    }
    let mut close = open && ctx.input(|i| i.key_pressed(Key::Escape));
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(bounds.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_min_size(bounds.size());
            let bg = ui.interact(bounds, id.with("backdrop"), Sense::click());
            ui.painter().rect_filled(
                bounds,
                0.0,
                Color32::from_black_alpha((255.0 * sk.n("backdrop_alpha") * t) as u8),
            );
            close |= open && bg.clicked();
            let size = vec2(
                size.x.min(bounds.width() - 32.0),
                size.y.min(bounds.height() - 32.0),
            );
            let card = Rect::from_center_size(
                bounds.center() + vec2(0.0, (1.0 - t) * sk.n("slide_offset")),
                size,
            );
            ui.interact(card, id.with("card"), Sense::click());
            let mut child = ui.new_child(UiBuilder::new().max_rect(card));
            child.multiply_opacity(t);
            surface(&mut child, sk, card);
            let inner = card.shrink(sk.n("gap_l"));
            let mut body = child.new_child(UiBuilder::new().max_rect(inner));
            body.set_clip_rect(inner.expand(2.0));
            close |= header_with_icon(&mut body, sk, title, false, icon);
            body.add_space(sk.n("gap_s"));
            add(&mut body);
        });
    Outcome {
        visible: true,
        close,
    }
}

/// Paints a raised surface: shadow, `panel` fill, 1 px border, radius 10.
pub fn surface(ui: &mut Ui, sk: Skin, rect: Rect) {
    let radius = sk.n("radius_card");
    ui.painter().add(shadow(sk).as_shape(rect, radius));
    ui.painter().rect(
        rect,
        radius,
        sk.c("panel"),
        Stroke::new(1.0, sk.c("border")),
        StrokeKind::Inside,
    );
}
