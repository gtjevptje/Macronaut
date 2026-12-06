// SPDX-License-Identifier: GPL-3.0-or-later
//! How long a node should take, for the progress bar on the running node,
//! and how much that number is worth.
//!
//! Exact: the node's own settings decide it (a Wait of 1.5 s). Measured:
//! nothing in the settings says, but this machine has timed it. Ceiling:
//! the settings give an upper bound (a Detect with a time-out). Unknown: a
//! Detect with no time-out, a while-loop, a node never yet run; for these
//! the canvas shows that it does not know rather than a made-up bar.
//!
//! The estimate times what the engine does: the "Delay before" and an
//! Auto-click's interval are real time in the engine, so the run's speed
//! scales neither here.

use crate::motion::{DRAG_SETTLE_MS, MAX_SCROLL_NPS, drag_total_ms};
use crate::script::{KeyMode, Kind, Node};

/// How much an estimate is worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The settings decide the duration.
    Exact,
    /// Timed on this machine on an earlier run.
    Measured,
    /// An upper bound: it may end sooner.
    Ceiling,
    /// Nothing says; the duration is a guess.
    Unknown,
}

/// A node's expected duration and what that number is based on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Estimate {
    /// Milliseconds, rounded to whole.
    pub ms: i64,
    /// What the number is based on.
    pub source: Source,
}

/// The engine settings an estimate depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// How long the engine holds each key of a tap, and waits between keys.
    pub key_hold_ms: f64,
    /// The characters per second a Type step with no rate of its own types at.
    pub safe_type_cps: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            key_hold_ms: 60.0,
            safe_type_cps: 100.0 / 3.0,
        }
    }
}

/// How long `node` should take. `measured` is this machine's mean time for
/// it on earlier runs, in ms, if there is one.
pub fn estimate(node: &Node, settings: &Settings, measured: Option<f64>) -> Estimate {
    let pre = if node.kind.delay_applies() && node.delay_ms.is_finite() {
        node.delay_ms.max(0.0)
    } else {
        0.0
    };
    let make = |ms: f64, source| Estimate {
        ms: (pre + ms).round() as i64,
        source,
    };
    if matches!(
        node.kind,
        Kind::Start
            | Kind::End
            | Kind::Label
            | Kind::Note(_)
            | Kind::Goto(_)
            | Kind::SetVar(_)
            | Kind::Reroute
            | Kind::Frame(_)
    ) {
        return make(0.0, Source::Exact);
    }
    if let Some(ms) = exact_ms(&node.kind, settings) {
        return make(ms, Source::Exact);
    }
    if let Some(m) = measured.filter(|m| m.is_finite() && *m > 0.0) {
        return make(m, Source::Measured);
    }
    if let Some(ms) = ceiling_ms(&node.kind) {
        return make(ms, Source::Ceiling);
    }
    make(
        0.0,
        if pre > 0.0 {
            Source::Exact
        } else {
            Source::Unknown
        },
    )
}

fn exact_ms(kind: &Kind, settings: &Settings) -> Option<f64> {
    if kind.common().is_some_and(|c| !c.enabled) {
        return Some(0.0);
    }
    let kh = if settings.key_hold_ms.is_finite() {
        settings.key_hold_ms.max(0.0)
    } else {
        60.0
    };
    match kind {
        Kind::Wait(w) => Some(w.ms.max(0.0)),
        Kind::Key(k) => {
            if matches!(k.mode, KeyMode::Down | KeyMode::Up) {
                // A state change: over long before a bar could show it.
                return Some(0.0);
            }
            let n = k.keys.len().max(1) as f64;
            let rep = f64::from(k.repeat.max(1));
            let per = if k.mode == KeyMode::Hold {
                (n - 1.0) * kh + k.hold_ms.max(0.0)
            } else {
                n * kh
            };
            Some(per * rep + (rep - 1.0) * kh)
        }
        Kind::Type(t) => {
            let cps = if t.speed_cps > 0.0 {
                t.speed_cps
            } else {
                settings.safe_type_cps
            };
            (cps > 0.0).then(|| t.text.chars().count() as f64 / cps * 1000.0)
        }
        Kind::Click(c) => Some(if c.hold { c.hold_ms.max(0.0) } else { 0.0 }),
        Kind::Move(_) => Some(0.0),
        // All three settles: the two inside the gesture and the one on
        // arrival before the press.
        Kind::Drag(d) => Some(drag_total_ms(d.duration_ms) + DRAG_SETTLE_MS),
        Kind::Scroll(s) => {
            // The first notch goes at once, so n notches span n-1 periods.
            let n = f64::from(s.amount.max(1));
            let cps = if s.speed_nps.is_finite() {
                s.speed_nps.clamp(0.0, MAX_SCROLL_NPS)
            } else {
                0.0
            };
            Some(if cps > 0.0 {
                (n - 1.0) / cps * 1000.0
            } else {
                0.0
            })
        }
        Kind::AutoClick(a) => {
            // No limit runs until something stops it, which is not a duration.
            (a.click_limit > 0 && !a.max_speed)
                .then(|| a.click_limit as f64 * a.interval_ms.max(0.0))
        }
        _ => None,
    }
}

fn ceiling_ms(kind: &Kind) -> Option<f64> {
    let t = match kind {
        Kind::DetectImage(d) => d.target.timeout_s,
        Kind::DetectText(d) => d.target.timeout_s,
        Kind::DetectPixel(d) => d.target.timeout_s,
        _ => return None,
    };
    (t > 0.0).then_some(t * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::*;

    fn est(kind: Kind) -> Estimate {
        estimate(&Node::new("n9", kind, 0.0, 0.0), &Settings::default(), None)
    }
    fn exact(ms: i64) -> Estimate {
        Estimate {
            ms,
            source: Source::Exact,
        }
    }

    #[test]
    fn a_wait_knows_exactly_how_long_it_takes() {
        // T68
        assert_eq!(
            est(Kind::Wait(Wait {
                ms: 1500.0,
                ..Default::default()
            })),
            exact(1500)
        );
    }

    #[test]
    fn a_detect_reports_its_timeout_as_a_ceiling_not_a_duration() {
        // T69
        let d = |t: f64| {
            Kind::DetectImage(DetectImage {
                target: ImageTarget {
                    timeout_s: t,
                    ..Default::default()
                },
                ..Default::default()
            })
        };
        assert_eq!(
            est(d(10.0)),
            Estimate {
                ms: 10_000,
                source: Source::Ceiling
            }
        );
        assert_eq!(
            est(d(0.0)),
            Estimate {
                ms: 0,
                source: Source::Unknown
            }
        );
    }

    #[test]
    fn a_measurement_fills_in_where_the_settings_cannot_but_never_beats_them() {
        // T70 / T71
        let n = Node::new("a", Kind::DetectText(DetectText::default()), 0.0, 0.0);
        assert_eq!(
            estimate(&n, &Settings::default(), Some(420.0)),
            Estimate {
                ms: 420,
                source: Source::Measured
            }
        );
        let w = Node::new(
            "a",
            Kind::Wait(Wait {
                ms: 100.0,
                ..Default::default()
            }),
            0.0,
            0.0,
        );
        assert_eq!(estimate(&w, &Settings::default(), Some(420.0)), exact(100));
    }

    #[test]
    fn a_hold_down_is_instant_but_a_timed_hold_is_not() {
        // T72 / T91
        let k = |mode, hold_ms| {
            Kind::Key(Key {
                keys: vec!["w".into()],
                mode,
                hold_ms,
                ..Default::default()
            })
        };
        assert_eq!(est(k(KeyMode::Down, 0.0)), exact(0));
        assert_eq!(est(k(KeyMode::Hold, 2000.0)), exact(2000));
    }

    #[test]
    fn repeat_and_extra_keys_lengthen_the_estimate_using_the_live_hold() {
        // T73 / T88 / T89 / T90
        let k = Kind::Key(Key {
            keys: vec!["ctrl".into(), "c".into()],
            repeat: 3,
            ..Default::default()
        });
        assert_eq!(est(k.clone()), exact(2 * 60 * 3 + 2 * 60));
        let n = Node::new("a", k.clone(), 0.0, 0.0);
        let fast = Settings {
            key_hold_ms: 5.0,
            ..Default::default()
        };
        assert_eq!(estimate(&n, &fast, None), exact(2 * 5 * 3 + 2 * 5));
        let broken = Settings {
            key_hold_ms: f64::NAN,
            ..Default::default()
        };
        assert_eq!(estimate(&n, &broken, None), exact(480));
    }

    #[test]
    fn typing_is_estimated_from_its_own_rate() {
        // T74
        assert_eq!(
            est(Kind::Type(TypeText {
                text: "abcdefghij".into(),
                speed_cps: 20.0,
                ..Default::default()
            })),
            exact(500)
        );
        assert_eq!(
            est(Kind::Type(TypeText {
                text: "é".repeat(10),
                ..Default::default()
            })),
            exact(300)
        );
    }

    #[test]
    fn an_autoclick_with_no_limit_has_no_duration() {
        // T75
        assert_eq!(
            est(Kind::AutoClick(AutoClick::default())).source,
            Source::Unknown
        );
        let limited = AutoClick {
            click_limit: 100,
            interval_ms: 100.0,
            ..Default::default()
        };
        assert_eq!(est(Kind::AutoClick(limited)), exact(10_000));
    }

    #[test]
    fn the_pre_delay_counts_toward_the_estimate_in_real_time() {
        // T76, changed on purpose: the engine does not scale it by speed, so
        // the estimate does not either.
        let mut n = Node::new(
            "a",
            Kind::Wait(Wait {
                ms: 100.0,
                ..Default::default()
            }),
            0.0,
            0.0,
        );
        n.delay_ms = 400.0;
        assert_eq!(estimate(&n, &Settings::default(), None), exact(500));
        let mut c = Node::new("b", Kind::Click(Click::default()), 0.0, 0.0);
        c.delay_ms = 400.0;
        assert_eq!(estimate(&c, &Settings::default(), None), exact(0));
    }

    #[test]
    fn a_branching_node_has_no_duration_of_its_own_and_scaffolding_is_instant() {
        // T77 / T78 / T41
        assert_eq!(est(Kind::If(If::default())).source, Source::Unknown);
        for k in [Kind::Start, Kind::End, Kind::Reroute, Kind::Label] {
            assert_eq!(est(k), exact(0));
        }
    }

    #[test]
    fn drags_and_paced_scrolls_cost_what_the_engine_spends() {
        // T83 / T82 / T84 / T86 / T87
        assert_eq!(
            est(Kind::Drag(Drag {
                duration_ms: 400.0,
                ..Default::default()
            })),
            exact(400 + 3 * 80)
        );
        let sc = |amount, speed_nps| {
            Kind::Scroll(Scroll {
                amount,
                speed_nps,
                ..Default::default()
            })
        };
        assert_eq!(est(sc(12, 10.0)), exact(1100));
        assert_eq!(est(sc(12, 0.0)), exact(0));
        assert_eq!(est(sc(1, 10.0)), exact(0));
    }

    #[test]
    fn a_disabled_step_takes_no_time() {
        assert_eq!(
            est(Kind::Wait(Wait {
                ms: 900.0,
                common: Common {
                    enabled: false,
                    gap_ms: 0.0
                }
            })),
            exact(0)
        );
    }
}
