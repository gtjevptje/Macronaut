// SPDX-License-Identifier: GPL-3.0-or-later
//! Pointer motion: the points a drag or a glide visits, and how long it takes.
//!
//! Real time throughout: a gesture's duration is a statement about what the
//! receiving program has to see, so the run's speed multiplier never touches it.

/// One move per frame: the most a receiver reads.
pub const DRAG_HZ: f64 = 60.0;
/// The fewest moves a drag is cut into: a start and an end is the least that is still a path.
pub const MIN_DRAG_MOVES: usize = 2;
/// The most moves a drag is cut into: a bound, not a budget.
pub const MAX_DRAG_MOVES: usize = 900;
/// A drag's travel time when none is given.
pub const DEFAULT_DRAG_MS: f64 = 400.0;
/// The longest a drag may travel.
pub const MAX_DRAG_MS: f64 = 60_000.0;
/// The pause before press, after press and before release.
pub const DRAG_SETTLE_MS: f64 = 80.0;

/// Moves per second of a glide.
pub const TRAVEL_HZ: f64 = 120.0;
/// The fewest moves a glide is cut into.
pub const MIN_TRAVEL_MOVES: usize = 2;
/// The most moves a glide is cut into.
pub const MAX_TRAVEL_MOVES: usize = 400;
/// A glide's speed when none is set: brisk but visible.
pub const DEFAULT_TRAVEL_PPS: f64 = 3000.0;
/// The slowest glide speed allowed.
pub const MIN_TRAVEL_PPS: f64 = 200.0;
/// The fastest glide speed allowed.
pub const MAX_TRAVEL_PPS: f64 = 40_000.0;
/// The shortest glide: a short hop is still a movement, not a jump.
pub const MIN_TRAVEL_MS: f64 = 40.0;
/// The longest glide: crossing a large desktop must not become a pause.
pub const MAX_TRAVEL_MS: f64 = 1500.0;
/// Closer than this, the pointer just goes there.
pub const TRAVEL_SNAP_PX: f64 = 4.0;
/// How far a glide bows off the straight line, as a fraction of its length.
pub const TRAVEL_BOW_FRAC: f64 = 0.015;
/// The most a glide bows, in pixels.
pub const TRAVEL_BOW_MAX_PX: f64 = 6.0;
/// The bow in human mode, as a fraction of the glide's length.
pub const HUMAN_BOW_FRAC: f64 = 0.06;
/// The most a glide bows in human mode, in pixels.
pub const HUMAN_BOW_MAX_PX: f64 = 28.0;
/// The tremor of a glide, in pixels either side of the path.
pub const TRAVEL_TREMOR_PX: f64 = 0.8;
/// The tremor in human mode, in pixels.
pub const HUMAN_TREMOR_PX: f64 = 2.0;

/// The fastest a paced scroll may send notches, per second.
pub const MAX_SCROLL_NPS: f64 = 200.0;

/// A screen position in pixels: x, y.
pub type Point = (i32, i32);

fn round_i(v: f64) -> i32 {
    v.round_ties_even() as i32
}

/// A drag's travel time in ms, clamped to what is sane.
pub fn drag_duration_ms(duration_ms: f64) -> f64 {
    if duration_ms.is_nan() {
        return DEFAULT_DRAG_MS;
    }
    duration_ms.clamp(0.0, MAX_DRAG_MS)
}

/// How many move events a drag is cut into. Derived, never a setting: a drag
/// of one move is a teleport, and the intermediate moves are the feature.
pub fn drag_moves(duration_ms: f64) -> usize {
    let n = (drag_duration_ms(duration_ms) / 1000.0 * DRAG_HZ).round_ties_even() as usize;
    n.clamp(MIN_DRAG_MOVES, MAX_DRAG_MOVES)
}

/// Press to release: the travel plus the two settles inside the gesture.
pub fn drag_total_ms(duration_ms: f64) -> f64 {
    drag_duration_ms(duration_ms) + 2.0 * DRAG_SETTLE_MS
}

/// The points a drag visits: start excluded, end included, evenly spaced on a
/// straight line.
pub fn drag_path(from: Point, to: Point, duration_ms: f64) -> Vec<Point> {
    let n = drag_moves(duration_ms);
    let (x0, y0) = (from.0 as f64, from.1 as f64);
    let (x1, y1) = (to.0 as f64, to.1 as f64);
    (1..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            (round_i(x0 + (x1 - x0) * t), round_i(y0 + (y1 - y0) * t))
        })
        .collect()
}

/// The glide speed to use. None, zero or nonsense is the default.
pub fn travel_pps(pps: Option<f64>) -> f64 {
    match pps {
        Some(v) if v > 0.0 && v.is_finite() => v.clamp(MIN_TRAVEL_PPS, MAX_TRAVEL_PPS),
        _ => DEFAULT_TRAVEL_PPS,
    }
}

/// How long a glide of `distance_px` takes at `pps` pixels per second (the default when `None`), within the allowed range.
pub fn travel_duration_ms(distance_px: f64, pps: Option<f64>) -> f64 {
    let dist = if distance_px.is_finite() {
        distance_px.abs()
    } else {
        0.0
    };
    (dist / travel_pps(pps) * 1000.0).clamp(MIN_TRAVEL_MS, MAX_TRAVEL_MS)
}

/// A glide that naturally takes `natural_ms` but has only `gap_ms`: it speeds
/// up to fit, never below `MIN_TRAVEL_MS`. A gap of zero means no gap was
/// recorded, so the natural speed stands.
pub fn travel_within(natural_ms: f64, gap_ms: f64) -> f64 {
    if natural_ms.is_nan() || gap_ms.is_nan() {
        return MIN_TRAVEL_MS;
    }
    if gap_ms <= 0.0 || gap_ms >= natural_ms {
        return natural_ms;
    }
    gap_ms.max(MIN_TRAVEL_MS)
}

/// How many moves a glide of `distance_px` is cut into.
pub fn travel_moves(distance_px: f64, pps: Option<f64>) -> usize {
    let n = (travel_duration_ms(distance_px, pps) / 1000.0 * TRAVEL_HZ).round_ties_even() as usize;
    n.clamp(MIN_TRAVEL_MOVES, MAX_TRAVEL_MOVES)
}

/// A source of randomness in [-1, 1] for the bow and tremor of a glide.
pub trait Jitter {
    /// A random number in [-1, 1].
    fn unit(&mut self) -> f64;
}

/// A small deterministic generator (xorshift), enough for a pointer wobble.
pub struct XorShift(pub u64);
impl Jitter for XorShift {
    fn unit(&mut self) -> f64 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

/// The points a glide visits: start excluded, end included. Without jitter it
/// is a clean eased line, the same every time. With jitter it bows a little
/// and trembles; `human` widens both. The last point is always exactly `end`.
pub fn travel_path(
    start: (f64, f64),
    end: (f64, f64),
    pps: Option<f64>,
    mut jitter: Option<&mut dyn Jitter>,
    human: bool,
) -> Vec<Point> {
    let (x0, y0) = start;
    let (x1, y1) = end;
    let (dx, dy) = (x1 - x0, y1 - y0);
    let dist = (dx * dx + dy * dy).sqrt();
    let last = (round_i(x1), round_i(y1));
    if dist <= TRAVEL_SNAP_PX {
        return vec![last];
    }
    let n = travel_moves(dist, pps);
    let (mut bow, mut tremor) = (0.0, 0.0);
    if let Some(j) = jitter.as_deref_mut() {
        let (frac, cap) = if human {
            (HUMAN_BOW_FRAC, HUMAN_BOW_MAX_PX)
        } else {
            (TRAVEL_BOW_FRAC, TRAVEL_BOW_MAX_PX)
        };
        bow = j.unit() * (dist * frac).min(cap);
        tremor = if human {
            HUMAN_TREMOR_PX
        } else {
            TRAVEL_TREMOR_PX
        };
    }
    let (nx, ny) = (-dy / dist, dx / dist);
    let mut pts = Vec::with_capacity(n);
    for i in 1..=n {
        let t = i as f64 / n as f64;
        let e = t * t * (3.0 - 2.0 * t);
        let (mut px, mut py) = (x0 + dx * e, y0 + dy * e);
        if i < n {
            let s = (std::f64::consts::PI * t).sin();
            let mut off = bow * s;
            if tremor != 0.0
                && let Some(j) = jitter.as_deref_mut()
            {
                off += j.unit() * tremor * s;
            }
            px += nx * off;
            py += ny * off;
        }
        pts.push((round_i(px), round_i(py)));
    }
    if let Some(p) = pts.last_mut() {
        *p = last;
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_has_intermediate_moves_and_ends_on_target() {
        let p = drag_path((0, 0), (600, 0), 400.0);
        assert_eq!(p.len(), 24);
        assert_eq!(*p.last().unwrap(), (600, 0));
        assert_eq!(p[0], (25, 0));
        // evenly spaced, strictly advancing
        assert!(p.windows(2).all(|w| w[1].0 > w[0].0));
    }

    #[test]
    fn drag_never_collapses_to_a_teleport() {
        assert_eq!(drag_moves(0.0), MIN_DRAG_MOVES);
        assert_eq!(drag_moves(1.0e9), MAX_DRAG_MOVES);
        assert_eq!(drag_duration_ms(-5.0), 0.0);
        assert_eq!(drag_duration_ms(f64::NAN), DEFAULT_DRAG_MS);
        assert_eq!(drag_total_ms(400.0), 560.0);
    }

    #[test]
    fn travel_duration_is_clamped() {
        assert_eq!(travel_duration_ms(30.0, None), MIN_TRAVEL_MS);
        assert_eq!(travel_duration_ms(1500.0, None), 500.0);
        assert_eq!(travel_duration_ms(100_000.0, None), MAX_TRAVEL_MS);
        assert_eq!(travel_pps(Some(0.0)), DEFAULT_TRAVEL_PPS);
        assert_eq!(travel_pps(Some(1.0)), MIN_TRAVEL_PPS);
    }

    #[test]
    fn travel_fits_a_recorded_gap_but_keeps_a_floor() {
        assert_eq!(travel_within(300.0, 0.0), 300.0);
        assert_eq!(travel_within(300.0, 180.0), 180.0);
        assert_eq!(travel_within(300.0, 4.0), MIN_TRAVEL_MS);
        assert_eq!(travel_within(300.0, 900.0), 300.0);
    }

    #[test]
    fn travel_path_is_deterministic_without_jitter_and_lands_exactly() {
        let a = travel_path((0.0, 0.0), (900.0, 300.0), None, None, false);
        let b = travel_path((0.0, 0.0), (900.0, 300.0), None, None, false);
        assert_eq!(a, b);
        assert_eq!(*a.last().unwrap(), (900, 300));
        assert!(a.len() >= MIN_TRAVEL_MOVES);
        let mut rng = XorShift(42);
        let c = travel_path((0.0, 0.0), (900.0, 300.0), None, Some(&mut rng), true);
        assert_eq!(*c.last().unwrap(), (900, 300));
        assert_eq!(c.len(), a.len());
    }

    #[test]
    fn a_tiny_hop_is_one_point() {
        assert_eq!(
            travel_path((10.0, 10.0), (12.0, 11.0), None, None, false),
            vec![(12, 11)]
        );
    }
}
