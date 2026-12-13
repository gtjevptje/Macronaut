// SPDX-License-Identifier: GPL-3.0-or-later
//! Vector icons painted with the egui painter. Emoji glyphs render
//! differently per machine and per font, so every icon in the shell is drawn
//! here from a few lines and shapes instead.
//!
//! Each icon is a plain function that takes the square it should fill and a
//! colour, so it can be stored as an [`Icon`] and handed to a button:
//!
//! ```ignore
//! icons::gear(ui.painter(), rect, sk.c("muted"));
//! kit::Button::new("Settings").icon(icons::gear).show(ui, sk);
//! ```
//!
//! Shapes are laid out on a 16-unit grid and scaled to the rect, and strokes
//! scale with it, so the icons stay crisp at both 16 and 20 px.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, epaint::PathShape, pos2, vec2};

/// An icon: paints itself into a square in one colour.
pub type Icon = fn(&Painter, Rect, Color32);

/// Maps 16-unit design coordinates into the icon's square.
struct Grid {
    origin: Pos2,
    unit: f32,
}

impl Grid {
    fn new(rect: Rect) -> Grid {
        let side = rect.width().min(rect.height());
        let origin = rect.center() - vec2(side, side) / 2.0;
        Grid {
            origin,
            unit: side / 16.0,
        }
    }
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.unit
    }
    fn len(&self, v: f32) -> f32 {
        v * self.unit
    }
    /// The standard line weight: 1.5 units, never thinner than one pixel.
    fn stroke(&self, c: Color32) -> Stroke {
        Stroke::new(self.len(1.5).max(1.0), c)
    }
    fn line(&self, p: &Painter, pts: &[(f32, f32)], c: Color32) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        p.add(Shape::line(pts, self.stroke(c)));
    }
    fn closed(&self, p: &Painter, pts: &[(f32, f32)], c: Color32) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        p.add(PathShape::closed_line(pts, self.stroke(c)));
    }
    /// A filled convex polygon.
    fn fill(&self, p: &Painter, pts: &[(f32, f32)], c: Color32) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.p(x, y)).collect();
        p.add(Shape::convex_polygon(pts, c, Stroke::NONE));
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), vec2(w, h) * self.unit)
    }
    /// An arc from angle `a0` to `a1` (radians, clockwise from +x on screen).
    fn arc(&self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
        let steps = 20;
        (0..=steps)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / steps as f32;
                self.p(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    }
}

/// The mouse pointer arrow (the auto-clicker).
pub fn cursor(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.fill(p, &[(3.5, 1.5), (3.5, 13.0), (12.0, 9.5)], c);
    g.fill(p, &[(6.4, 9.6), (8.6, 8.8), (11.0, 14.0), (8.8, 14.8)], c);
}

/// A mouse seen from above (the Click step).
pub fn mouse(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    let body = g.rect(4.0, 1.5, 8.0, 13.0);
    p.rect_stroke(body, g.len(4.0), g.stroke(c), egui::StrokeKind::Middle);
    g.line(p, &[(4.0, 7.0), (12.0, 7.0)], c);
    g.line(p, &[(8.0, 1.5), (8.0, 7.0)], c);
}

/// A keyboard (the Type step).
pub fn keyboard(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.rect_stroke(
        g.rect(1.0, 3.5, 14.0, 9.0),
        g.len(1.8),
        g.stroke(c),
        egui::StrokeKind::Middle,
    );
    for row in 0..2 {
        for col in 0..4 {
            let x = 3.6 + col as f32 * 2.9;
            let y = 5.8 + row as f32 * 2.3;
            p.rect_filled(g.rect(x - 0.6, y - 0.6, 1.3, 1.3), 0.0, c);
        }
    }
    g.line(p, &[(5.0, 10.4), (11.0, 10.4)], c);
}

/// A clock face (the Wait step).
pub fn clock(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.circle_stroke(g.p(8.0, 8.0), g.len(6.3), g.stroke(c));
    g.line(p, &[(8.0, 4.5), (8.0, 8.0), (10.6, 9.6)], c);
}

/// A magnifying lens (the Detect step).
pub fn lens(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.circle_stroke(g.p(6.8, 6.8), g.len(4.6), g.stroke(c));
    p.line_segment(
        [g.p(10.2, 10.2), g.p(14.2, 14.2)],
        Stroke::new(g.len(2.2).max(1.0), c),
    );
}

/// A fork with two ends (the If / Else step).
pub fn branch(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(8.0, 15.0), (8.0, 9.0)], c);
    g.line(
        p,
        &[(3.5, 3.5), (3.5, 5.5), (8.0, 9.0), (12.5, 5.5), (12.5, 3.5)],
        c,
    );
    p.circle_filled(g.p(3.5, 2.6), g.len(1.7), c);
    p.circle_filled(g.p(12.5, 2.6), g.len(1.7), c);
}

/// A circle that comes back on itself (the Loop step).
pub fn loop_arrow(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    let tau = std::f32::consts::TAU;
    let pts = g.arc(8.0, 8.0, 5.5, -0.15 * tau, 0.72 * tau);
    p.add(Shape::line(pts, g.stroke(c)));
    // The head sits where the arc ends, pointing on round the circle.
    g.fill(p, &[(9.6, 0.6), (13.6, 3.2), (9.4, 5.4)], c);
}

/// An arrow that bends round to the right (the Go to step).
pub fn goto_arrow(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    let tau = std::f32::consts::TAU;
    let mut path = vec![g.p(3.0, 1.5), g.p(3.0, 7.5)];
    path.extend(g.arc(7.5, 7.5, 4.5, 0.5 * tau, 0.25 * tau));
    path.push(g.p(11.0, 12.0));
    p.add(Shape::line(path, g.stroke(c)));
    g.fill(p, &[(10.5, 9.0), (14.8, 12.0), (10.5, 15.0)], c);
}

/// A filled square (the End step, and Stop).
pub fn stop(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.rect_filled(g.rect(3.0, 3.0, 10.0, 10.0), g.len(1.8), c);
}

/// A speech bubble (the Comment box).
pub fn speech(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.rect_stroke(
        g.rect(1.5, 2.0, 13.0, 9.5),
        g.len(3.0),
        g.stroke(c),
        egui::StrokeKind::Middle,
    );
    g.line(p, &[(4.5, 11.3), (4.0, 14.5), (8.0, 11.3)], c);
}

/// A gear (Settings).
pub fn gear(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    let centre = g.p(8.0, 8.0);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let (s, co) = a.sin_cos();
        let along = vec2(co, s);
        let across = vec2(-s, co);
        let (inner, outer, half) = (g.len(4.5), g.len(7.2), g.len(1.35));
        let pts = vec![
            centre + along * inner - across * half,
            centre + along * outer - across * half * 0.8,
            centre + along * outer + across * half * 0.8,
            centre + along * inner + across * half,
        ];
        p.add(Shape::convex_polygon(pts, c, Stroke::NONE));
    }
    p.circle_stroke(centre, g.len(3.9), Stroke::new(g.len(2.6), c));
}

/// A filled dot (Record).
pub fn record(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.circle_filled(g.p(8.0, 8.0), g.len(5.0), c);
}

/// A triangle pointing right (Play).
pub fn play(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.fill(p, &[(4.0, 2.5), (13.5, 8.0), (4.0, 13.5)], c);
}

/// A flat line (minimise the window).
pub fn minimise(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(3.0, 8.0), (13.0, 8.0)], c);
}

/// A square outline (maximise the window).
pub fn maximise(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.rect_stroke(
        g.rect(3.0, 3.0, 10.0, 10.0),
        g.len(1.0),
        g.stroke(c),
        egui::StrokeKind::Middle,
    );
}

/// Two stacked squares (restore the window from maximised).
pub fn restore(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.rect_stroke(
        g.rect(2.5, 5.0, 8.5, 8.5),
        g.len(1.0),
        g.stroke(c),
        egui::StrokeKind::Middle,
    );
    g.line(
        p,
        &[
            (5.0, 5.0),
            (5.0, 2.5),
            (13.5, 2.5),
            (13.5, 11.0),
            (11.0, 11.0),
        ],
        c,
    );
}

/// A cross (close).
pub fn close(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(3.5, 3.5), (12.5, 12.5)], c);
    g.line(p, &[(12.5, 3.5), (3.5, 12.5)], c);
}

/// A chevron pointing left (Back).
pub fn chevron_left(p: &Painter, r: Rect, c: Color32) {
    Grid::new(r).line(p, &[(10.0, 3.0), (5.0, 8.0), (10.0, 13.0)], c);
}

/// A chevron pointing right.
pub fn chevron_right(p: &Painter, r: Rect, c: Color32) {
    Grid::new(r).line(p, &[(6.0, 3.0), (11.0, 8.0), (6.0, 13.0)], c);
}

/// A chevron pointing up.
pub fn chevron_up(p: &Painter, r: Rect, c: Color32) {
    Grid::new(r).line(p, &[(3.0, 10.0), (8.0, 5.0), (13.0, 10.0)], c);
}

/// A chevron pointing down.
pub fn chevron_down(p: &Painter, r: Rect, c: Color32) {
    Grid::new(r).line(p, &[(3.0, 6.0), (8.0, 11.0), (13.0, 6.0)], c);
}

/// Fold into the panel: an arrow from the top-right into a small panel
/// in the bottom-left corner (compact mode on).
pub fn fold_in(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.closed(p, &[(2.5, 8.5), (7.5, 8.5), (7.5, 13.5), (2.5, 13.5)], c);
    g.line(p, &[(13.5, 2.5), (9.5, 6.5)], c);
    g.line(p, &[(9.5, 3.0), (9.5, 6.5), (13.0, 6.5)], c);
}

/// Grow out of the panel: the same small panel with the arrow leaving it
/// toward the top-right (compact mode off).
pub fn fold_out(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.closed(p, &[(2.5, 8.5), (7.5, 8.5), (7.5, 13.5), (2.5, 13.5)], c);
    g.line(p, &[(9.5, 6.5), (13.5, 2.5)], c);
    g.line(p, &[(10.0, 2.5), (13.5, 2.5), (13.5, 6.0)], c);
}

/// A plus sign (add). For the settings rows that add a binding.
pub fn plus(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(8.0, 2.5), (8.0, 13.5)], c);
    g.line(p, &[(2.5, 8.0), (13.5, 8.0)], c);
}

/// A waste bin (delete).
pub fn trash(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(2.0, 4.0), (14.0, 4.0)], c);
    g.line(p, &[(6.0, 4.0), (6.5, 2.0), (9.5, 2.0), (10.0, 4.0)], c);
    g.closed(p, &[(3.5, 4.0), (4.5, 14.5), (11.5, 14.5), (12.5, 4.0)], c);
    g.line(p, &[(6.7, 7.0), (6.9, 12.0)], c);
    g.line(p, &[(9.3, 7.0), (9.1, 12.0)], c);
}

/// A folder (the Library).
pub fn folder(p: &Painter, r: Rect, c: Color32) {
    Grid::new(r).closed(
        p,
        &[
            (1.5, 3.0),
            (6.0, 3.0),
            (7.5, 4.8),
            (14.5, 4.8),
            (14.5, 13.5),
            (1.5, 13.5),
        ],
        c,
    );
}

/// A floppy disk (Save).
pub fn save(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.closed(
        p,
        &[
            (2.0, 2.0),
            (11.5, 2.0),
            (14.0, 4.5),
            (14.0, 14.0),
            (2.0, 14.0),
        ],
        c,
    );
    g.line(p, &[(5.0, 2.0), (5.0, 5.5), (10.5, 5.5), (10.5, 2.0)], c);
    p.rect_stroke(
        g.rect(4.5, 9.0, 7.0, 5.0),
        0.0,
        g.stroke(c),
        egui::StrokeKind::Middle,
    );
}

/// Four corner brackets (fit the script in view).
pub fn fit(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(2.0, 6.0), (2.0, 2.0), (6.0, 2.0)], c);
    g.line(p, &[(10.0, 2.0), (14.0, 2.0), (14.0, 6.0)], c);
    g.line(p, &[(14.0, 10.0), (14.0, 14.0), (10.0, 14.0)], c);
    g.line(p, &[(6.0, 14.0), (2.0, 14.0), (2.0, 10.0)], c);
}

/// Three sliders with their knobs (Node settings: tune the whole
/// script at once).
pub fn sliders(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    for (y, knob) in [(4.0, 10.0), (8.0, 5.0), (12.0, 9.0)] {
        g.line(p, &[(2.0, y), (knob - 1.75, y)], c);
        g.line(p, &[(knob + 1.75, y), (14.0, y)], c);
        p.circle_stroke(g.p(knob, y), g.len(1.75), g.stroke(c));
    }
}

/// A five-pointed star outline (Star on GitHub).
pub fn star(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    let pts: Vec<(f32, f32)> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let rad = if i % 2 == 0 { 6.6 } else { 2.8 };
            (8.0 + rad * a.cos(), 8.6 + rad * a.sin())
        })
        .collect();
    g.closed(p, &pts, c);
}

/// A tick (a match was found, the true branch).
pub fn check(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.add(Shape::line(
        vec![g.p(2.5, 8.5), g.p(6.5, 12.5), g.p(13.5, 3.5)],
        Stroke::new(g.len(2.0).max(1.0), c),
    ));
}

/// A cross (no match, the false branch).
pub fn cross(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    let s = Stroke::new(g.len(2.0).max(1.0), c);
    p.line_segment([g.p(3.5, 3.5), g.p(12.5, 12.5)], s);
    p.line_segment([g.p(12.5, 3.5), g.p(3.5, 12.5)], s);
}

/// A warning triangle (something needs attention, error handling).
pub fn warning(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.closed(p, &[(8.0, 1.8), (14.8, 14.0), (1.2, 14.0)], c);
    g.line(p, &[(8.0, 6.0), (8.0, 9.6)], c);
    p.circle_filled(g.p(8.0, 11.8), g.len(1.0), c);
}

/// A crosshair (pick a point on the screen).
pub fn crosshair(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.circle_stroke(g.p(8.0, 8.0), g.len(4.8), g.stroke(c));
    g.line(p, &[(8.0, 1.0), (8.0, 5.0)], c);
    g.line(p, &[(8.0, 11.0), (8.0, 15.0)], c);
    g.line(p, &[(1.0, 8.0), (5.0, 8.0)], c);
    g.line(p, &[(11.0, 8.0), (15.0, 8.0)], c);
}

/// A dashed frame (pick a region, capture a crop).
pub fn region(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(1.5, 5.5), (1.5, 1.5), (5.5, 1.5)], c);
    g.line(p, &[(10.5, 1.5), (14.5, 1.5), (14.5, 5.5)], c);
    g.line(p, &[(14.5, 10.5), (14.5, 14.5), (10.5, 14.5)], c);
    g.line(p, &[(5.5, 14.5), (1.5, 14.5), (1.5, 10.5)], c);
    p.circle_filled(g.p(8.0, 8.0), g.len(1.6), c);
}

/// A luggage tag (Label, a node's name).
pub fn tag(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.closed(
        p,
        &[(1.5, 2.5), (8.5, 2.5), (14.5, 8.5), (8.5, 14.5), (1.5, 7.5)],
        c,
    );
    p.circle_filled(g.p(5.0, 6.0), g.len(1.2), c);
}

/// An "x =" mark (Set variable).
pub fn variable(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(1.5, 4.0), (7.0, 12.0)], c);
    g.line(p, &[(7.0, 4.0), (1.5, 12.0)], c);
    g.line(p, &[(9.5, 6.5), (14.5, 6.5)], c);
    g.line(p, &[(9.5, 9.5), (14.5, 9.5)], c);
}

/// A shield (Safety: the failsafe, the guard and the key blacklist).
pub fn shield(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.closed(
        p,
        &[
            (8.0, 1.5),
            (13.5, 3.5),
            (13.0, 8.5),
            (8.0, 14.5),
            (3.0, 8.5),
            (2.5, 3.5),
        ],
        c,
    );
    g.line(p, &[(5.6, 8.0), (7.4, 9.8), (10.6, 6.0)], c);
}

/// A text caret over a baseline, "A|" (Typing defaults).
pub fn caret(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(1.5, 12.0), (5.0, 3.0), (8.5, 12.0)], c);
    g.line(p, &[(2.9, 8.8), (7.1, 8.8)], c);
    g.line(p, &[(12.5, 2.0), (12.5, 14.0)], c);
    g.line(p, &[(10.8, 2.0), (14.2, 2.0)], c);
    g.line(p, &[(10.8, 14.0), (14.2, 14.0)], c);
}

/// A painter's palette with three paint dots (Appearance).
pub fn palette(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    let tau = std::f32::consts::TAU;
    let mut rim = g.arc(8.0, 8.0, 6.5, 0.18 * tau, 1.08 * tau);
    rim.push(g.p(10.6, 10.4));
    rim.push(g.p(9.6, 13.0));
    p.add(Shape::line(rim, g.stroke(c)));
    for (x, y) in [(5.0, 6.2), (8.4, 4.6), (11.4, 6.6)] {
        p.circle_filled(g.p(x, y), g.len(1.2), c);
    }
}

/// Two arrows chasing each other round a circle (Updates).
pub fn refresh(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    let tau = std::f32::consts::TAU;
    p.add(Shape::line(
        g.arc(8.0, 8.0, 5.8, 0.58 * tau, 0.98 * tau),
        g.stroke(c),
    ));
    p.add(Shape::line(
        g.arc(8.0, 8.0, 5.8, 0.08 * tau, 0.48 * tau),
        g.stroke(c),
    ));
    g.line(p, &[(13.8, 4.0), (13.8, 7.6), (10.4, 7.6)], c);
    g.line(p, &[(2.2, 12.0), (2.2, 8.4), (5.6, 8.4)], c);
}

/// A padlock (Privacy).
pub fn lock(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.rect_stroke(
        g.rect(3.0, 7.0, 10.0, 7.5),
        g.len(1.5),
        g.stroke(c),
        egui::StrokeKind::Middle,
    );
    let tau = std::f32::consts::TAU;
    let mut bow = vec![g.p(5.2, 7.0)];
    bow.extend(g.arc(8.0, 5.0, 2.8, 0.5 * tau, tau));
    bow.push(g.p(10.8, 7.0));
    p.add(Shape::line(bow, g.stroke(c)));
    p.circle_filled(g.p(8.0, 10.6), g.len(1.1), c);
}

/// An "i" in a circle (About, and the info mark whose tooltip explains).
pub fn info(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    p.circle_stroke(g.p(8.0, 8.0), g.len(6.5), g.stroke(c));
    p.circle_filled(g.p(8.0, 4.9), g.len(1.0), c);
    g.line(p, &[(8.0, 7.2), (8.0, 11.8)], c);
}

/// Three rising bars on a baseline (Statistics).
pub fn chart(p: &Painter, r: Rect, c: Color32) {
    let g = Grid::new(r);
    g.line(p, &[(1.5, 14.0), (14.5, 14.0)], c);
    for (x, top) in [(3.0, 9.0), (7.0, 4.0), (11.0, 6.5)] {
        p.rect_filled(g.rect(x, top, 2.6, 12.5 - top), g.len(0.6), c);
    }
}

/// Every icon with its name, for the icon test.
#[cfg(test)]
pub const ALL: &[(&str, Icon)] = &[
    ("cursor", cursor),
    ("mouse", mouse),
    ("keyboard", keyboard),
    ("clock", clock),
    ("lens", lens),
    ("branch", branch),
    ("loop", loop_arrow),
    ("goto", goto_arrow),
    ("stop", stop),
    ("speech", speech),
    ("gear", gear),
    ("record", record),
    ("play", play),
    ("minimise", minimise),
    ("maximise", maximise),
    ("restore", restore),
    ("close", close),
    ("chevron_left", chevron_left),
    ("chevron_right", chevron_right),
    ("chevron_up", chevron_up),
    ("chevron_down", chevron_down),
    ("plus", plus),
    ("trash", trash),
    ("check", check),
    ("cross", cross),
    ("folder", folder),
    ("save", save),
    ("fit", fit),
    ("sliders", sliders),
    ("star", star),
    ("warning", warning),
    ("crosshair", crosshair),
    ("region", region),
    ("tag", tag),
    ("variable", variable),
    ("shield", shield),
    ("caret", caret),
    ("palette", palette),
    ("refresh", refresh),
    ("lock", lock),
    ("info", info),
    ("chart", chart),
];

/// The square of `size` px centred in `rect`, snapped to whole pixels so
/// strokes land on the pixel grid.
pub fn square_in(rect: Rect, size: f32) -> Rect {
    let c = rect.center();
    Rect::from_min_size(
        pos2((c.x - size / 2.0).round(), (c.y - size / 2.0).round()),
        vec2(size, size),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paints every icon at 16 and 20 px in a headless context and checks
    /// it draws something and stays inside its square.
    #[test]
    fn every_icon_paints_inside_its_square() {
        for size in [16.0, 20.0] {
            for (name, icon) in ALL {
                let ctx = egui::Context::default();
                let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(size, size));
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    icon(ui.painter(), rect, Color32::WHITE);
                });
                out.textures_delta.clear();
                let bounds = out
                    .shapes
                    .iter()
                    .map(|s| s.shape.visual_bounding_rect())
                    .filter(|r| r.is_positive())
                    .fold(Rect::NOTHING, |a, b| a.union(b));
                assert!(bounds.is_positive(), "{name} painted nothing at {size}");
                assert!(
                    rect.expand(1.5).contains_rect(bounds),
                    "{name} spills out of its {size} px square: {bounds:?}"
                );
            }
        }
    }
}
