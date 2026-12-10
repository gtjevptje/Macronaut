// SPDX-License-Identifier: GPL-3.0-or-later
//! Painting one node: the card, its header with icon, title and name, the
//! summary or the image thumbnail, the badges and the ports. Zoomed out
//! below `lod_text` only the shapes and colours are drawn.

use super::draw::{Ink, pt, top_corners};
use super::geo::{Geo, NodeShape, header_text, shape_of, title_of};
use super::{Canvas, Hit};
use crate::theme::{Theme, darker, with_alpha};
use crate::ui::icons;
use egui::{Align2, Painter, Rect, Stroke, StrokeKind, pos2, vec2};
use macronaut_core::script::{ErrorMode, Kind, LoopMode, Node, Test};
use macronaut_core::summary;

/// The image a node matches against, if it shows one: an image Detect, or
/// an If or a while / until Loop asking about an image.
pub fn image_of(n: &Node) -> Option<&str> {
    let path = match &n.kind {
        Kind::DetectImage(k) => &k.target.image_path,
        Kind::If(k) => match &k.condition.test {
            Test::Image(t) => &t.image_path,
            _ => return None,
        },
        Kind::Loop(k) if matches!(k.mode, LoopMode::While | LoopMode::Until) => {
            match &k.condition.test {
                Test::Image(t) => &t.image_path,
                _ => return None,
            }
        }
        _ => return None,
    };
    // With no file picked yet the card says so in words instead.
    (!path.is_empty()).then_some(path.as_str())
}

/// The word under a thumbnail: whether the step also clicks what it finds.
fn thumb_caption(n: &Node) -> &'static str {
    match &n.kind {
        Kind::DetectImage(k) if k.then.click && k.then.clicks == 2 => "click \u{d7}2",
        Kind::DetectImage(k) if k.then.click => "click",
        _ => "",
    }
}

/// The body line of a card: the summary, without the "If " the header
/// already says, and nothing when it only repeats the title.
pub fn body_text(n: &Node) -> String {
    let mut body = summary::node(n);
    if matches!(n.kind, Kind::If(_))
        && let Some(rest) = body.strip_prefix("If ")
    {
        body = rest.to_string();
    }
    if body.trim().eq_ignore_ascii_case(title_of(&n.kind).1.trim()) {
        body.clear();
    }
    body
}

/// The error-handling badge: tries, and what happens after them when it
/// is not the default stop.
pub fn error_badge(n: &Node) -> String {
    let Some(e) = &n.on_error else {
        return String::new();
    };
    let mut parts = Vec::new();
    if e.retries > 0 {
        parts.push(format!("\u{21bb}{}", e.retries));
    }
    match e.mode {
        ErrorMode::Stop => {}
        ErrorMode::Skip => parts.push("skip".into()),
        ErrorMode::Goto => parts.push("goto".into()),
    }
    parts.join("  ")
}

/// The wait badge: how long the step pauses before it acts, or nothing.
/// A Click, AutoClick or Move keeps that pause in its own gap rather than
/// the node delay (issue #1). The raw value the editor shows, not scaled
/// by the run's speed.
pub fn delay_badge(n: &Node) -> String {
    let ms = match &n.kind {
        Kind::Click(_) | Kind::AutoClick(_) | Kind::Move(_) => {
            n.kind.common().map_or(0.0, |c| c.gap_ms)
        }
        k if k.delay_applies() => n.delay_ms,
        _ => 0.0,
    };
    if ms > 0.0 {
        summary::format_duration(ms)
    } else {
        String::new()
    }
}

/// Whether a step is switched off.
fn disabled(n: &Node) -> bool {
    n.kind.common().is_some_and(|c| !c.enabled)
}

impl Canvas {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_node(
        &mut self,
        ui: &egui::Ui,
        painter: &Painter,
        view: egui::Rect,
        n: &Node,
        geo: &Geo,
        t: &Theme,
        hover: Option<&Hit>,
    ) {
        let d = geo.d;
        let z = self.zoom;
        let r = geo.rect(n);
        let sr = self.rect_to_screen(view, r);
        if !view.intersects(sr.expand(12.0)) {
            return;
        }
        let sel = self.selected.contains(&n.id);
        let mut head = self.header_color(d, t, n);
        let off = disabled(n);
        if off {
            // A switched-off step keeps its colour but recedes, so it reads
            // as present and skipped.
            head = with_alpha(head, (255.0 * d.s("router_disabled_alpha")) as u8);
        }
        let ink = d.fixed("header_ink");
        let detail = z >= d.n("lod_text");
        let accent = t.c("node_selected");
        let rad = d.n("node_radius") * z;
        let (icon, _) = title_of(&n.kind);

        match shape_of(&n.kind) {
            NodeShape::Dot => {
                let c = sr.center();
                let rr = (r.width() / 2.0 - 2.0) * z;
                painter.circle_filled(c, rr, darker(head, d.n("reroute_fill_darker")));
                let ring = if sel {
                    Stroke::new(3.0 * z.max(0.5), accent)
                } else {
                    Stroke::new(2.0 * z.max(0.5), head)
                };
                painter.circle_stroke(c, rr, ring);
                return;
            }
            NodeShape::Terminal => {
                painter.rect_filled(sr, rad, head);
                let border = if sel {
                    Stroke::new(d.n("node_border_w_selected"), accent)
                } else {
                    Stroke::new(
                        d.n("node_border_w"),
                        darker(head, d.n("terminal_border_darker")),
                    )
                };
                painter.rect_stroke(sr, rad, border, StrokeKind::Inside);
                if detail {
                    let text = header_text(n);
                    let font = Ink::new(pt(9.0), true, ink);
                    let g = self.text(painter, &text, font, r.width() - 16.0 - 16.0, 1);
                    let icon_w = d.s("router_node_icon") * z;
                    let gap = 6.0 * z;
                    let total = icon_w + gap + g.size().x;
                    let x0 = sr.center().x - total / 2.0;
                    let ic = Rect::from_center_size(
                        pos2(x0 + icon_w / 2.0, sr.center().y),
                        vec2(icon_w, icon_w),
                    );
                    icon(painter, ic, ink);
                    if g.elided {
                        self.elided.insert(n.id.clone());
                    }
                    let y = sr.center().y - g.size().y / 2.0;
                    painter.galley(pos2(x0 + icon_w + gap, y), g, ink);
                }
            }
            _ => self.draw_card(ui, painter, view, n, geo, t, head, sel, detail),
        }
        if off && detail {
            let tag = Rect::from_min_size(
                pos2(r.right() - 70.0, r.top() + d.n("header_h") + 4.0),
                vec2(60.0, 16.0),
            );
            self.label(
                painter,
                view,
                tag,
                Align2::RIGHT_CENTER,
                "disabled",
                Ink::new(pt(8.0), true, t.c("node_subtext")),
            );
        }
        self.draw_ports(painter, view, n, geo, t, hover, detail);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_card(
        &mut self,
        ui: &egui::Ui,
        painter: &Painter,
        view: egui::Rect,
        n: &Node,
        geo: &Geo,
        t: &Theme,
        head: egui::Color32,
        sel: bool,
        detail: bool,
    ) {
        let d = geo.d;
        let z = self.zoom;
        let r = geo.rect(n);
        let sr = self.rect_to_screen(view, r);
        let rad = d.n("node_radius") * z;
        let ink = d.fixed("header_ink");
        let unset = matches!(n.kind, Kind::Unset(_));
        painter.rect_filled(sr, rad, t.c("node_bg"));
        let hh = d.n("header_h");
        let band = Rect::from_min_size(sr.min, vec2(sr.width(), hh * z));
        painter.rect_filled(band, top_corners(rad), head);
        let border = if sel {
            Stroke::new(d.n("node_border_w_selected"), t.c("node_selected"))
        } else if unset {
            Stroke::new(d.n("node_border_w"), with_alpha(head, 200))
        } else {
            Stroke::new(d.n("node_border_w"), t.c("node_border"))
        };
        painter.rect_stroke(sr, rad, border, StrokeKind::Inside);
        if !detail {
            return;
        }
        let tx = d.n("title_x");
        let icon_w = d.s("router_node_icon");
        let (icon, _) = title_of(&n.kind);
        let ic = Rect::from_min_size(
            self.to_screen(view, r.min + vec2(tx, (hh - icon_w) / 2.0)),
            vec2(icon_w * z, icon_w * z),
        );
        icon(painter, ic, ink);
        let text_x = tx + icon_w + 6.0;
        let mut cut = self.label(
            painter,
            view,
            Rect::from_min_size(
                r.min + vec2(text_x, 0.0),
                vec2(r.width() - d.n("title_pad_total") - icon_w - 6.0, hh),
            ),
            Align2::LEFT_CENTER,
            &header_text(n),
            Ink::new(pt(9.0), true, ink),
        );

        let image = image_of(n);
        match image {
            Some(path) => self.draw_thumb(ui, painter, view, n, path, geo, t),
            None => {
                let body = body_text(n);
                let color = if unset {
                    t.c("node_subtext")
                } else {
                    t.c("node_text")
                };
                cut |= self.label(
                    painter,
                    view,
                    Rect::from_min_size(r.min + vec2(10.0, hh + 4.0), vec2(r.width() - 20.0, 22.0)),
                    Align2::LEFT_CENTER,
                    &body,
                    Ink::new(pt(9.0), false, color),
                );
            }
        }
        if cut {
            self.elided.insert(n.id.clone());
        }

        let badge = Rect::from_min_size(
            pos2(
                r.left() + 10.0,
                r.bottom() - d.n("badge_rect_y_from_bottom"),
            ),
            vec2(r.width() - 20.0, 16.0),
        );
        let text = delay_badge(n);
        if !text.is_empty() {
            let color = d.fixed("delay_badge");
            let g = self.text(
                painter,
                &text,
                Ink::new(pt(8.0), false, color),
                badge.width(),
                1,
            );
            let sb = self.rect_to_screen(view, badge);
            let at = pos2(sb.max.x - g.size().x, sb.center().y - g.size().y / 2.0);
            let s = g.size().y * 0.85;
            icons::clock(
                painter,
                Rect::from_center_size(pos2(at.x - s * 0.5 - 3.0 * z, sb.center().y), vec2(s, s)),
                color,
            );
            painter.galley(at, g, color);
        }
        let err = error_badge(n);
        if !err.is_empty() {
            self.label(
                painter,
                view,
                badge,
                Align2::LEFT_CENTER,
                &err,
                Ink::new(pt(8.0), true, d.fixed("retry_badge")),
            );
        }
    }

    /// The image the node looks for, in a sunken well where its file name
    /// would be; "missing" in amber when the file cannot be read.
    #[allow(clippy::too_many_arguments)]
    fn draw_thumb(
        &mut self,
        ui: &egui::Ui,
        painter: &Painter,
        view: egui::Rect,
        n: &Node,
        path: &str,
        geo: &Geo,
        t: &Theme,
    ) {
        let d = geo.d;
        let z = self.zoom;
        let r = geo.rect(n);
        let well = Rect::from_min_size(
            r.min + vec2(d.n("thumb_left"), d.n("thumb_top")),
            vec2(d.n("thumb_w"), d.n("thumb_h")),
        );
        let sw = self.rect_to_screen(view, well);
        let rad = d.n("thumb_radius") * z;
        painter.rect(
            sw,
            rad,
            t.c("thumb_well_bg"),
            Stroke::new(1.0, t.c("node_border")),
            StrokeKind::Inside,
        );
        let now = ui.input(|i| i.time);
        match self.thumbs.get(ui.ctx(), path, now) {
            Some((tex, size)) => {
                let fit = (sw.width() / size.x).min(sw.height() / size.y);
                let img = Rect::from_center_size(sw.center(), size * fit);
                painter.image(
                    tex,
                    img,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
            None => {
                self.label(
                    painter,
                    view,
                    well,
                    Align2::CENTER_CENTER,
                    "missing",
                    Ink::new(pt(8.0), false, d.fixed("thumb_missing")),
                );
            }
        }
        let cap = thumb_caption(n);
        if !cap.is_empty() {
            let left = d.n("caption_left");
            self.label(
                painter,
                view,
                Rect::from_min_size(
                    pos2(r.left() + left, well.top()),
                    vec2(r.width() - left - 10.0, d.n("caption_h")),
                ),
                Align2::LEFT_CENTER,
                cap,
                Ink::new(pt(7.0), false, t.c("node_subtext")),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_ports(
        &self,
        painter: &Painter,
        view: egui::Rect,
        n: &Node,
        geo: &Geo,
        t: &Theme,
        hover: Option<&Hit>,
        detail: bool,
    ) {
        let d = geo.d;
        let z = self.zoom;
        let r = geo.rect(n);
        let accent = t.c("node_selected");
        let pr = d.n("port_r") * z;
        let ring_w = d.n("port_ring_w") * z.max(0.5);
        if n.kind.has_input() {
            let c = self.to_screen(view, geo.in_port(n));
            painter.circle_filled(c, pr, t.c("port_in"));
            painter.circle_stroke(c, pr, Stroke::new(ring_w, t.c("node_bg")));
        }
        for port in n.kind.ports() {
            let p = geo.out_port(n, *port);
            let c = self.to_screen(view, p);
            let col = self.port_color(d, t, *port);
            let hot = hover == Some(&Hit::OutPort(n.id.clone(), *port));
            painter.circle_filled(c, pr, col);
            painter.circle_stroke(
                c,
                pr,
                Stroke::new(ring_w, if hot { accent } else { t.c("node_bg") }),
            );
            // "out" needs no word; every other port says what it is.
            if detail
                && shape_of(&n.kind) == NodeShape::Card
                && port.as_str() != "out"
                && let Some(text) = d.port_labels.get(port.as_str())
            {
                let rect = Rect::from_min_size(
                    pos2(r.left() + d.n("port_label_rect_x"), p.y - 9.0),
                    vec2(d.n("port_label_rect_w"), 18.0),
                );
                self.label(
                    painter,
                    view,
                    rect,
                    Align2::RIGHT_CENTER,
                    text,
                    Ink::new(pt(8.0), true, col),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_core::script::{DetectImage, ErrorMode, Node, OnError};

    fn detect(path: &str) -> Node {
        let mut k = DetectImage::default();
        k.target.image_path = path.into();
        Node::new("n2", Kind::DetectImage(k), 0.0, 0.0)
    }

    #[test]
    fn a_long_image_path_shows_as_its_file_name() {
        let n = detect(r"C:\Users\someone\AppData\Roaming\Macronaut\captures\play-button.png");
        let body = body_text(&n);
        assert!(body.contains("play-button.png"), "{body}");
        assert!(!body.contains("AppData"), "{body}");
        // The thumbnail takes the summary's place when there is a file.
        assert!(image_of(&n).is_some());
        assert!(image_of(&detect("")).is_none());
    }

    #[test]
    fn the_error_badge_says_tries_and_what_follows() {
        let mut n = detect("a.png");
        assert_eq!(error_badge(&n), "");
        n.on_error = Some(OnError {
            retries: 3,
            retry_delay_s: 1.0,
            mode: ErrorMode::Skip,
            goto: String::new(),
        });
        assert_eq!(error_badge(&n), "\u{21bb}3  skip");
    }
}
