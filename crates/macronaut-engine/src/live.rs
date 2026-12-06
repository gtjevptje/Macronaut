// SPDX-License-Identifier: GPL-3.0-or-later
//! What a run may change while it is going, and the small pure rules the
//! engine applies from the app settings: the speed box, the click region and
//! the typing defaults.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::engine::{MAX_SPEED, MIN_SPEED};

/// The run's playback speed, shared between the engine and whoever turns
/// the speed box while the run is going. Cheap to clone: every copy reads
/// and writes the same value.
#[derive(Clone, Debug)]
pub struct LiveSpeed(Arc<AtomicU64>);

impl LiveSpeed {
    /// A speed starting at `speed`.
    pub fn new(speed: f64) -> Self {
        LiveSpeed(Arc::new(AtomicU64::new(speed.to_bits())))
    }

    /// The speed as last set (not clamped).
    pub fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }

    /// Change the speed; the next gap the engine waits uses it.
    pub fn set(&self, speed: f64) {
        self.0.store(speed.to_bits(), Ordering::Relaxed);
    }

    /// What every recorded gap is multiplied by: `1 / speed`, the speed
    /// clamped to 0.1..50 and a NaN read as 1.
    pub fn factor(&self) -> f64 {
        speed_factor(self.get())
    }
}

/// `1 / speed`, with the speed clamped to the speed box's range.
pub fn speed_factor(speed: f64) -> f64 {
    let s = if speed.is_nan() {
        1.0
    } else {
        speed.clamp(MIN_SPEED, MAX_SPEED)
    };
    1.0 / s
}

/// A point moved to the nearest pixel inside `region` (x, y, w, h). A
/// region with no area keeps nothing out, so the point stays.
pub fn clamp_to_region(x: i32, y: i32, region: [i32; 4]) -> (i32, i32) {
    let [rx, ry, rw, rh] = region.map(i64::from);
    if rw <= 0 || rh <= 0 {
        return (x, y);
    }
    let cx = i64::from(x).clamp(rx, rx + rw - 1);
    let cy = i64::from(y).clamp(ry, ry + rh - 1);
    (
        cx.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        cy.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    )
}

/// The pace a backend types at when a Type step asks for none (every
/// key still held, about 33 characters a second).
pub const BACKEND_SAFE_CPS: f64 = 100.0 / 3.0;

/// The characters per second a Type step types at, before the run's speed:
/// the step's own rate, else the setting's default, then slowed so no two
/// keys are closer than `min_gap_ms`. `None` is the backend's safe pace.
pub fn type_rate(step_cps: f64, default_cps: Option<f64>, min_gap_ms: f64) -> Option<f64> {
    let positive = |v: f64| (v.is_finite() && v > 0.0).then_some(v);
    let base = positive(step_cps).or(default_cps.and_then(positive));
    let Some(cap) = positive(min_gap_ms).map(|g| 1000.0 / g) else {
        return base;
    };
    match base {
        Some(c) => Some(c.min(cap)),
        // The safe pace already leaves this gap: keep the backend's own pace.
        None if cap >= BACKEND_SAFE_CPS => None,
        None => Some(cap),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_speed_is_shared_and_clamped() {
        let s = LiveSpeed::new(2.0);
        let other = s.clone();
        assert_eq!(s.factor(), 0.5);
        other.set(4.0);
        assert_eq!(s.factor(), 0.25);
        other.set(500.0);
        assert_eq!(s.factor(), 1.0 / MAX_SPEED);
        other.set(f64::NAN);
        assert_eq!(s.factor(), 1.0);
    }

    #[test]
    fn a_point_is_kept_inside_the_region() {
        let r = [100, 50, 200, 100];
        assert_eq!(clamp_to_region(10, 10, r), (100, 50));
        assert_eq!(clamp_to_region(500, 500, r), (299, 149));
        assert_eq!(clamp_to_region(150, 60, r), (150, 60));
        assert_eq!(clamp_to_region(-5, -5, [-100, -100, 50, 50]), (-51, -51));
        assert_eq!(clamp_to_region(7, 8, [0, 0, 0, 10]), (7, 8));
    }

    #[test]
    fn the_typing_rate_follows_step_setting_and_gap() {
        // The step's own rate wins over the default.
        assert_eq!(type_rate(20.0, Some(10.0), 0.0), Some(20.0));
        // No rate of its own: the setting's.
        assert_eq!(type_rate(0.0, Some(10.0), 0.0), Some(10.0));
        // Nothing anywhere: the backend's safe pace.
        assert_eq!(type_rate(0.0, None, 0.0), None);
        // A gap of 200 ms allows at most 5 a second.
        assert_eq!(type_rate(20.0, Some(10.0), 200.0), Some(5.0));
        assert_eq!(type_rate(0.0, None, 200.0), Some(5.0));
        // A gap the safe pace already keeps changes nothing.
        assert_eq!(type_rate(0.0, None, 10.0), None);
        assert_eq!(type_rate(f64::NAN, Some(-3.0), f64::INFINITY), None);
    }
}
