// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a wire runs. Pure geometry: node rects and a wire's two ends go
//! in, a polyline comes out.
//!
//! A wire leaves its node on the right and enters on the left. When the
//! straight line between the two ports is clear it is drawn as a bezier
//! with horizontal tangents. Otherwise it becomes an orthogonal route: out
//! a stub to the right, along a lane above or below what is in the way, in
//! a stub from the left, its corners rounded. The lane is tried, not
//! assumed: every candidate is checked against every obstacle, and the
//! shortest clear one wins.

use egui::{Pos2, Rect, pos2, vec2};

/// The numbers the router works with, from `[canvas]` in the design file.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// How far a wire leaves a port before it may turn.
    pub stub: f32,
    /// The clearance a lane keeps from the obstacle it passes.
    pub gap: f32,
    /// The radius every corner of a routed wire is rounded with.
    pub corner_r: f32,
    /// Extra distances past the blocking nodes at which lanes are tried.
    pub lane_extras: Vec<f32>,
    /// How many turn-out columns are tried at each end.
    pub max_cols: usize,
    /// A node further than this from both ends cannot change the route.
    pub reach: f32,
    /// How far an obstacle reaches past its node's rect.
    pub pad: f32,
    /// The lane of a quick (mid-drag) backward route, below both ends.
    pub quick_lane_below: f32,
    /// The least horizontal pull of a bezier wire's control points.
    pub bezier_min_dx: f32,
    /// The pull of a bezier wire as a share of its horizontal span.
    pub bezier_dx_frac: f32,
}

impl Params {
    /// The router's numbers from the design file.
    pub fn from_design(d: &crate::theme::Design) -> Params {
        Params {
            stub: d.n("route_stub"),
            gap: d.n("route_gap"),
            corner_r: d.n("route_corner_r"),
            lane_extras: d.route_lane_extras.clone(),
            max_cols: d.n("route_max_cols").max(1.0) as usize,
            reach: d.n("route_reach"),
            pad: d.n("route_obstacle_pad"),
            quick_lane_below: d.n("route_quick_lane_below"),
            bezier_min_dx: d.n("bezier_min_dx"),
            bezier_dx_frac: d.n("bezier_dx_frac"),
        }
    }
}

/// An obstacle as its four edges. Plain floats because this is the
/// innermost loop of the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    l: f32,
    t: f32,
    r: f32,
    b: f32,
}

impl Bounds {
    /// The edges of `r`.
    pub fn of(r: Rect) -> Bounds {
        Bounds {
            l: r.min.x,
            t: r.min.y,
            r: r.max.x,
            b: r.max.y,
        }
    }
}

/// True if any part of the segment (x0,y0)-(x1,y1) lies inside `o`, edges
/// included. Exact (slab clipping), not sampled: sampling lets a segment
/// clip a corner with no sample inside it. An axis-aligned segment, which
/// every lane segment is, is decided by its bounding box alone.
pub fn seg_hits(x0: f32, y0: f32, x1: f32, y1: f32, o: Bounds) -> bool {
    let (lo_x, hi_x) = if x0 < x1 { (x0, x1) } else { (x1, x0) };
    if hi_x < o.l || lo_x > o.r {
        return false;
    }
    let (lo_y, hi_y) = if y0 < y1 { (y0, y1) } else { (y1, y0) };
    if hi_y < o.t || lo_y > o.b {
        return false;
    }
    if x0 == x1 || y0 == y1 {
        return true;
    }
    let (dx, dy) = (x1 - x0, y1 - y0);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, x0 - o.l),
        (dx, o.r - x0),
        (-dy, y0 - o.t),
        (dy, o.b - y0),
    ] {
        if p.abs() < 1e-9 {
            if q < 0.0 {
                return false;
            }
            continue;
        }
        let tt = q / p;
        if p < 0.0 {
            if tt > t1 {
                return false;
            }
            t0 = t0.max(tt);
        } else {
            if tt < t0 {
                return false;
            }
            t1 = t1.min(tt);
        }
    }
    t0 <= t1
}

fn run_clear(x0: f32, y0: f32, x1: f32, y1: f32, boxes: &[Bounds]) -> bool {
    !boxes.iter().any(|o| seg_hits(x0, y0, x1, y1, *o))
}

/// True if no segment of the polyline passes through any obstacle.
pub fn polyline_clear(pts: &[Pos2], boxes: &[Bounds]) -> bool {
    pts.windows(2)
        .all(|w| run_clear(w[0].x, w[0].y, w[1].x, w[1].y, boxes))
}

/// Leave right, run along `lane`, come back in from the left.
fn lane_route(p1: Pos2, p2: Pos2, lane: f32, out_x: f32, in_x: f32) -> Vec<Pos2> {
    vec![
        p1,
        pos2(out_x, p1.y),
        pos2(out_x, lane),
        pos2(in_x, lane),
        pos2(in_x, p2.y),
        p2,
    ]
}

/// A forward wire between two nodes too close for two stubs: one S-bend
/// in the middle of the gap rather than a double bend back across it.
fn close_forward(p1: Pos2, p2: Pos2) -> Vec<Pos2> {
    if (p2.y - p1.y).abs() < 1.0 {
        return vec![p1, p2];
    }
    let xm = (p1.x + p2.x) / 2.0;
    vec![p1, pos2(xm, p1.y), pos2(xm, p2.y), p2]
}

/// A route that costs nothing, for while a node is dragged: forward wires
/// go straight, backward ones take a fixed lane under both ends. The real
/// route is found when the drag ends.
pub fn quick_route(p1: Pos2, p2: Pos2, prm: &Params) -> Vec<Pos2> {
    let stub = prm.stub;
    if p2.x >= p1.x + 2.0 * stub {
        return vec![p1, p2];
    }
    if p2.x > p1.x {
        return close_forward(p1, p2);
    }
    let lane = p1.y.max(p2.y) + prm.quick_lane_below;
    lane_route(p1, p2, lane, p1.x + stub, p2.x - stub)
}

/// The obstacles one wire is routed around.
pub struct Obstacles<'a> {
    /// Every other node that can change the route, padded.
    pub others: &'a [Bounds],
    /// The node the wire leaves, padded.
    pub from: Bounds,
    /// The node the wire enters, padded.
    pub to: Bounds,
}

/// Waypoints from `p1` to `p2` that clear every obstacle. Two points mean
/// the direct line is clear (drawn as a bezier by [`smooth`]).
///
/// A backward wire also keeps clear of its own two nodes: its lane may not
/// run back through the node it leaves or the node it enters, which is
/// where a loop's return wire would otherwise go when nothing stands
/// between them.
pub fn route_points(p1: Pos2, p2: Pos2, obs: &Obstacles, prm: &Params) -> Vec<Pos2> {
    let (ax, ay, bx, by) = (p1.x, p1.y, p2.x, p2.y);
    let (stub, gap) = (prm.stub, prm.gap);
    let backward = bx < ax + 2.0 * stub;
    let hits: Vec<Bounds> = obs
        .others
        .iter()
        .copied()
        .filter(|o| seg_hits(ax, ay, bx, by, *o))
        .collect();
    if !backward && hits.is_empty() {
        return vec![p1, p2];
    }
    if backward && bx > ax {
        let s = close_forward(p1, p2);
        if polyline_clear(&s, obs.others) {
            return s;
        }
    }

    // The lane search sees the wire's own nodes only when it doubles back;
    // a forward lane never reaches them.
    let mut boxes: Vec<Bounds> = obs.others.to_vec();
    if backward && bx <= ax {
        boxes.push(obs.from);
        boxes.push(obs.to);
    }
    let (s_l, s_t, s_r, s_b) = if hits.is_empty() {
        (ax.min(bx), ay.min(by), ax.max(bx), ay.max(by))
    } else {
        hits.iter().fold(
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
            |(l, t, r, b), o| (l.min(o.l), t.min(o.t), r.max(o.r), b.max(o.b)),
        )
    };
    let mut out_x = ax + stub;
    let mut in_x = bx - stub;
    if backward && !hits.is_empty() {
        // The turn-outs sit clear of what is between, not inside it.
        out_x = out_x.max(s_r + gap);
        in_x = in_x.min(s_l - gap);
    }
    let midy = (ay + by) / 2.0;

    // Lanes come from the obstacles: just above or below each is where a
    // free corridor is. Nearest the midline first.
    let mut lanes: Vec<f32> = Vec::with_capacity(boxes.len() * 2 + 1 + 2 * prm.lane_extras.len());
    lanes.push(midy);
    for o in &boxes {
        lanes.push(o.t - gap);
        lanes.push(o.b + gap);
    }
    for extra in &prm.lane_extras {
        lanes.push(s_t - gap - extra);
        lanes.push(s_b + gap + extra);
    }
    lanes.sort_by(|a, b| {
        (a - midy)
            .abs()
            .total_cmp(&(b - midy).abs())
            .then(a.total_cmp(b))
    });
    lanes.dedup();

    // The turn-out columns can be blocked too; give them somewhere to go.
    let mut out_cols: Vec<f32> = std::iter::once(out_x)
        .chain(boxes.iter().map(|o| o.r + gap).filter(|x| *x > out_x))
        .collect();
    out_cols.sort_by(f32::total_cmp);
    out_cols.dedup();
    out_cols.truncate(prm.max_cols);
    let mut in_cols: Vec<f32> = std::iter::once(in_x)
        .chain(boxes.iter().map(|o| o.l - gap).filter(|x| *x < in_x))
        .collect();
    in_cols.sort_by(|a, b| b.total_cmp(a));
    in_cols.dedup();
    in_cols.truncate(prm.max_cols);

    // A column whose stub is blocked can win in no lane: drop it once. The
    // stub leaving a node is not blocked by that node itself.
    let own_from = [obs.from];
    let own_to = [obs.to];
    let not_own = |own: &[Bounds; 1]| -> Vec<Bounds> {
        boxes.iter().copied().filter(|o| *o != own[0]).collect()
    };
    let (out_boxes, in_boxes) = (not_own(&own_from), not_own(&own_to));
    out_cols.retain(|ox| run_clear(ax, ay, *ox, ay, &out_boxes));
    in_cols.retain(|ix| run_clear(*ix, by, bx, by, &in_boxes));

    // The shortest clear candidate wins. A lane's vertical cost only grows
    // with its distance from the midline, so once even the best columns
    // cannot beat what is in hand, no later lane can and the search stops.
    let (lo_y, hi_y) = (ay.min(by), ay.max(by));
    let h0 = if !out_cols.is_empty() && !in_cols.is_empty() {
        (out_x - ax).abs() + (in_x - out_x).abs() + (bx - in_x).abs()
    } else {
        0.0
    };
    let mut best: Option<(f32, f32, f32)> = None;
    let mut best_cost = f32::INFINITY;
    for &lane in &lanes {
        let vert = (hi_y - lo_y) + 2.0 * (lane - hi_y).max(lo_y - lane).max(0.0);
        if h0 + vert >= best_cost {
            break;
        }
        for &ox in &out_cols {
            for &ix in &in_cols {
                let cost = vert + (ox - ax) + (ix - ox).abs() + (bx - ix);
                if cost >= best_cost {
                    continue;
                }
                if run_clear(ox, lane, ix, lane, &boxes)
                    && run_clear(ox, ay, ox, lane, &out_boxes)
                    && run_clear(ix, lane, ix, by, &in_boxes)
                {
                    best = Some((lane, ox, ix));
                    best_cost = cost;
                }
            }
        }
    }
    if let Some((lane, ox, ix)) = best {
        return lane_route(p1, p2, lane, ox, ix);
    }
    // Nothing clean exists: take the widest bow rather than the straight
    // line, so the wire is at least followable.
    let deepest = prm.lane_extras.iter().copied().fold(0.0, f32::max);
    lane_route(p1, p2, s_b + gap + deepest, out_x, in_x)
}

/// The drawn shape of a route: a two-point route becomes a bezier with
/// horizontal tangents; any longer one keeps its waypoints and has each
/// corner rounded. A rounded corner stays inside the two segments that
/// meet at it, so a route checked clear is drawn clear.
pub fn smooth(pts: &[Pos2], prm: &Params) -> Vec<Pos2> {
    match pts {
        [p1, p2] => {
            let dx = prm
                .bezier_min_dx
                .max((p2.x - p1.x).abs() * prm.bezier_dx_frac);
            let mut out = Vec::with_capacity(BEZIER_STEPS + 1);
            bezier(*p1, *p1 + vec2(dx, 0.0), *p2 - vec2(dx, 0.0), *p2, &mut out);
            out
        }
        _ => rounded(pts, prm.corner_r),
    }
}

/// How many pieces a bezier wire is drawn with.
const BEZIER_STEPS: usize = 28;
/// How many pieces a rounded corner is drawn with.
const CORNER_STEPS: usize = 8;

/// A cubic bezier sampled into a polyline.
pub fn bezier(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, out: &mut Vec<Pos2>) {
    for i in 0..=BEZIER_STEPS {
        let t = i as f32 / BEZIER_STEPS as f32;
        let u = 1.0 - t;
        let p = p0.to_vec2() * (u * u * u)
            + p1.to_vec2() * (3.0 * u * u * t)
            + p2.to_vec2() * (3.0 * u * t * t)
            + p3.to_vec2() * (t * t * t);
        out.push(p.to_pos2());
    }
}

/// A polyline with its corners rounded by quadratic curves of radius `r`,
/// each radius at most half of either segment it joins.
fn rounded(points: &[Pos2], r: f32) -> Vec<Pos2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(points.len() * (CORNER_STEPS + 1));
    out.push(points[0]);
    for i in 1..points.len() - 1 {
        let (a, b, c) = (points[i - 1], points[i], points[i + 1]);
        let (ab, bc) = (b - a, c - b);
        let (la, lc) = (ab.length(), bc.length());
        let rr = r.min(la / 2.0).min(lc / 2.0);
        if rr <= 0.5 {
            out.push(b);
            continue;
        }
        let start = b - ab / la * rr;
        let end = b + bc / lc * rr;
        for k in 0..=CORNER_STEPS {
            let t = k as f32 / CORNER_STEPS as f32;
            let u = 1.0 - t;
            out.push(
                (start.to_vec2() * (u * u) + b.to_vec2() * (2.0 * u * t) + end.to_vec2() * (t * t))
                    .to_pos2(),
            );
        }
    }
    out.extend(points.last());
    out
}

/// The shortest distance from `p` to a polyline.
pub fn dist_to_polyline(p: Pos2, line: &[Pos2]) -> f32 {
    let mut best = f32::MAX;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ab = b - a;
        let t = if ab.length_sq() < 1e-6 {
            0.0
        } else {
            ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
        };
        best = best.min((a + ab * t - p).length());
    }
    best
}

#[cfg(test)]
#[path = "router_tests.rs"]
mod tests;
