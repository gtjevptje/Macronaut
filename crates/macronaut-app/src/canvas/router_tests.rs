// SPDX-License-Identifier: GPL-3.0-or-later
//! The router against the cases 2.3.7's suite measured, and the shapes
//! every script has: a loop's return, a block in the way, two returns side
//! by side, a self-loop, two ends on top of each other.

use super::*;
use crate::canvas::geo::Geo;
use crate::canvas::routes::Routes;
use crate::theme::Design;
use macronaut_core::script::{Kind, Port, Script};

fn prm() -> Params {
    Params::from_design(&Design::load().unwrap())
}

/// 2.3.7's node size, the size its router tests were written against.
const W: f32 = 184.0;
const H: f32 = 82.0;

fn card(x: f32, y: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(W, H))
}

fn padded(r: Rect, p: &Params) -> Bounds {
    Bounds::of(r.expand(p.pad))
}

/// The route of a wire from `a`'s right side to `b`'s left side, around
/// every rect in `rest`.
fn route(a: Rect, b: Rect, rest: &[Rect], p: &Params) -> Vec<Pos2> {
    let others: Vec<Bounds> = rest.iter().map(|r| padded(*r, p)).collect();
    let obs = Obstacles {
        others: &others,
        from: padded(a, p),
        to: padded(b, p),
    };
    route_points(
        pos2(a.right(), a.center().y),
        pos2(b.left(), b.center().y),
        &obs,
        p,
    )
}

/// The deepest point, in px, that a drawn path reaches inside `r`.
fn intrusion(path: &[Pos2], r: Rect) -> f32 {
    let mut worst = 0.0f32;
    for seg in path.windows(2) {
        for i in 0..=20 {
            let q = seg[0] + (seg[1] - seg[0]) * (i as f32 / 20.0);
            if r.contains(q) {
                let depth = (q.x - r.left())
                    .min(r.right() - q.x)
                    .min(q.y - r.top())
                    .min(r.bottom() - q.y);
                worst = worst.max(depth);
            }
        }
    }
    worst
}

#[test]
fn a_clear_forward_wire_is_a_bezier() {
    let p = prm();
    let pts = route(card(0.0, 0.0), card(400.0, 60.0), &[], &p);
    assert_eq!(pts.len(), 2);
    let drawn = smooth(&pts, &p);
    assert!(drawn.len() > 10, "a bezier is drawn in many pieces");
    // Horizontal tangents: the second point is level with the first.
    assert!((drawn[1].y - drawn[0].y).abs() < 1.0);
}

#[test]
fn a_wire_goes_round_one_node_in_its_way() {
    let p = prm();
    let (a, b, mid) = (card(0.0, 0.0), card(700.0, 0.0), card(330.0, 0.0));
    let pts = route(a, b, &[mid], &p);
    assert!(pts.len() > 2, "{pts:?}");
    assert!(polyline_clear(&pts, &[padded(mid, &p)]));
    assert!(intrusion(&smooth(&pts, &p), mid) <= 0.5);
}

#[test]
fn a_loop_back_wire_does_not_cross_the_node_it_loops_around() {
    // 2.3.7: measured at 36.8 px of intrusion before its router rewrite.
    let p = prm();
    let (a, b, mid) = (card(0.0, 0.0), card(700.0, 0.0), card(330.0, 0.0));
    let pts = route(b, a, &[mid], &p);
    assert!(intrusion(&smooth(&pts, &p), mid) <= 0.5, "{pts:?}");
}

#[test]
fn a_return_wire_keeps_off_its_own_two_nodes() {
    let p = prm();
    let (a, b) = (card(0.0, 0.0), card(300.0, 0.0));
    let pts = route(b, a, &[], &p);
    let drawn = smooth(&pts, &p);
    // The ends touch their nodes' edges; nothing in between goes inside.
    let inner = &drawn[2..drawn.len() - 2];
    assert!(intrusion(inner, a.shrink(1.0)) <= 0.5, "{pts:?}");
    assert!(intrusion(inner, b.shrink(1.0)) <= 0.5, "{pts:?}");
}

#[test]
fn a_wire_goes_round_a_block_of_nodes() {
    let p = prm();
    let (a, b) = (card(0.0, 200.0), card(1300.0, 200.0));
    let block: Vec<Rect> = (0..3)
        .flat_map(|c| (0..3).map(move |r| card(300.0 + c as f32 * 260.0, 80.0 + r as f32 * 110.0)))
        .collect();
    let pts = route(a, b, &block, &p);
    let boxes: Vec<Bounds> = block.iter().map(|r| padded(*r, &p)).collect();
    assert!(polyline_clear(&pts, &boxes), "{pts:?}");
    let drawn = smooth(&pts, &p);
    for r in &block {
        assert!(intrusion(&drawn, *r) <= 0.5);
    }
}

#[test]
fn two_returns_side_by_side_both_stay_clear() {
    let p = prm();
    // Two loops one above the other, each with a step between its ends.
    let rows = [0.0, 140.0];
    let mut all = Vec::new();
    for y in rows {
        all.extend([card(0.0, y), card(300.0, y), card(600.0, y)]);
    }
    for (i, y) in rows.iter().enumerate() {
        let (a, mid, b) = (card(0.0, *y), card(300.0, *y), card(600.0, *y));
        let rest: Vec<Rect> = all.iter().copied().filter(|r| *r != a && *r != b).collect();
        let pts = route(b, a, &rest, &p);
        let drawn = smooth(&pts, &p);
        for r in &rest {
            assert!(
                intrusion(&drawn, *r) <= 0.5,
                "return {i} crosses {r:?}: {pts:?}"
            );
        }
        assert!(intrusion(&drawn, mid) <= 0.5);
    }
}

#[test]
fn a_self_loop_goes_round_its_node() {
    let p = prm();
    let a = card(0.0, 0.0);
    let pts = route(a, a, &[], &p);
    assert!(pts.len() >= 4, "{pts:?}");
    let drawn = smooth(&pts, &p);
    let inner = &drawn[2..drawn.len() - 2];
    assert!(intrusion(inner, a.shrink(1.0)) <= 0.5, "{pts:?}");
    let lane = pts[2].y;
    assert!(
        lane < a.top() || lane > a.bottom(),
        "lane {lane} runs through the node"
    );
}

#[test]
fn ends_on_top_of_each_other_still_give_a_finite_path() {
    let p = prm();
    let a = card(100.0, 100.0);
    for pts in [
        route(a, a.translate(vec2(0.0, 0.0)), &[], &p),
        route(a, card(100.0, 100.0), &[card(100.0, 100.0)], &p),
        quick_route(pos2(5.0, 5.0), pos2(5.0, 5.0), &p),
    ] {
        assert!(pts.len() >= 2);
        let drawn = smooth(&pts, &p);
        assert!(drawn.iter().all(|q| q.x.is_finite() && q.y.is_finite()));
    }
}

#[test]
fn a_wire_takes_the_short_way_round_not_a_loop() {
    // 2.3.7's measured layout where its router once reached the lane
    // through a column 390 px past the far node.
    let p = prm();
    let nodes = [
        (208.0, 234.0),
        (858.0, 546.0),
        (650.0, 624.0),
        (1014.0, 390.0),
        (858.0, 234.0),
        (494.0, 0.0),
    ];
    let rects: Vec<Rect> = nodes.iter().map(|(x, y)| card(*x, *y)).collect();
    let (s, d) = (2, 5);
    let p1 = pos2(rects[s].right(), rects[s].top() + 40.0);
    let p2 = pos2(rects[d].left(), rects[d].top() + 40.0);
    let others: Vec<Bounds> = rects
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != s && *i != d)
        .map(|(_, r)| padded(*r, &p))
        .collect();
    let obs = Obstacles {
        others: &others,
        from: padded(rects[s], &p),
        to: padded(rects[d], &p),
    };
    let pts = route_points(p1, p2, &obs, &p);
    let xs: Vec<f32> = pts.iter().map(|q| q.x).collect();
    let max = xs.iter().copied().fold(f32::MIN, f32::max);
    let min = xs.iter().copied().fold(f32::MAX, f32::min);
    assert!(max <= p1.x.max(p2.x) + 2.0 * p.stub, "{pts:?}");
    assert!(min >= p1.x.min(p2.x) - 2.0 * p.stub, "{pts:?}");
    assert!(polyline_clear(&pts, &others));
}

#[test]
fn close_nodes_get_one_s_bend_not_a_zigzag() {
    let p = prm();
    let none = Bounds::of(Rect::NOTHING);
    for gap in [10.0, 38.0, 51.0] {
        let (p1, p2) = (pos2(350.0, 258.0), pos2(350.0 + gap, 243.0));
        let obs = Obstacles {
            others: &[],
            from: none,
            to: none,
        };
        for pts in [route_points(p1, p2, &obs, &p), quick_route(p1, p2, &p)] {
            let xs: Vec<f32> = pts.iter().map(|q| q.x).collect();
            assert!(xs.windows(2).all(|w| w[0] <= w[1]), "gap {gap}: {pts:?}");
            assert!(pts.len() <= 4, "gap {gap}: {pts:?}");
        }
    }
}

/// A small deterministic generator, so the layouts are the same on every run.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
}

fn wait() -> Kind {
    Kind::Wait(Default::default())
}

/// 2.3.7's realistic-layout generator: a 5 by 4 grid, a few cells filled
/// with jitter, a few random wires.
fn grid_script(seed: u64) -> Script {
    let mut rng = Lcg(seed * 7919 + 1);
    let mut s = Script::blank();
    if let Some(start) = s.nodes.first_mut() {
        start.pos = [-400.0, 0.0];
    }
    let mut cells: Vec<(i64, i64)> = (0..5).flat_map(|c| (0..4).map(move |r| (c, r))).collect();
    for i in (1..cells.len()).rev() {
        let j = rng.range(0, i as i64) as usize;
        cells.swap(i, j);
    }
    let count = rng.range(3, 7) as usize;
    let ids: Vec<String> = cells[..count]
        .iter()
        .map(|(c, r)| {
            let x = (c * 300 + rng.range(-20, 20)) as f64;
            let y = (r * 170 + rng.range(-15, 15)) as f64;
            s.add(wait(), x, y)
        })
        .collect();
    for _ in 0..rng.range(1, 4) {
        let a = rng.range(0, count as i64 - 1) as usize;
        let mut b = rng.range(0, count as i64 - 2) as usize;
        if b >= a {
            b += 1;
        }
        s.connect(&ids[a], Port::Out, &ids[b]);
    }
    s
}

/// The deepest any drawn wire of `s` reaches into a node that is not one
/// of its own ends.
fn painted_intrusion(s: &Script, routes: &Routes, geo: &Geo) -> f32 {
    let mut worst = 0.0f32;
    for w in &s.wires {
        let Some(path) = routes.path(&w.from, w.port) else {
            continue;
        };
        for n in s.nodes.iter().filter(|n| n.id != w.from && n.id != w.to) {
            worst = worst.max(intrusion(path, geo.rect(n)));
        }
    }
    worst
}

#[test]
fn wires_clear_nodes_across_many_realistic_layouts() {
    // 2.3.7's regression floor on its own generator: at most 4 of 60.
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let p = prm();
    let bad = (0..60)
        .filter(|seed| {
            let s = grid_script(*seed);
            let mut r = Routes::default();
            r.update(&s, &geo, &p, None);
            painted_intrusion(&s, &r, &geo) > 0.5
        })
        .count();
    assert!(bad <= 4, "{bad}/60 layouts route a wire through a node");
}

/// The battery layout: 14 wide, wrapping, so every 14th wire runs back.
fn battery(n: usize) -> Script {
    let mut s = Script::blank();
    let mut prev = s.nodes[0].id.clone();
    for i in 0..n {
        let id = s.add(
            wait(),
            (i % 14) as f64 * 260.0,
            (i / 14) as f64 * 104.0 + 120.0,
        );
        s.connect(&prev, Port::Out, &id);
        prev = id;
    }
    s
}

#[test]
fn an_unchanged_300_node_script_is_not_routed_again() {
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let p = prm();
    let s = battery(300);
    let mut r = Routes::default();
    let t0 = std::time::Instant::now();
    let first = r.update(&s, &geo, &p, None);
    let full = t0.elapsed();
    assert_eq!(first, s.wires.len());
    let mut frames = Vec::new();
    for _ in 0..21 {
        let t = std::time::Instant::now();
        assert_eq!(r.update(&s, &geo, &p, None), 0);
        frames.push(t.elapsed());
    }
    frames.sort();
    let median = frames[frames.len() / 2];
    eprintln!("300 nodes: full route {full:?}, unchanged frame {median:?}");
    let limit = if cfg!(debug_assertions) { 20.0 } else { 2.0 };
    assert!(median.as_secs_f64() * 1000.0 < limit, "{median:?}");

    // Moving one node re-routes only the wires it can stand in the way of
    // (within route_reach), not all of them.
    let mut moved = s.clone();
    if let Some(n) = moved.node_mut("n40") {
        n.pos[1] += 26.0;
    }
    let again = r.update(&moved, &geo, &p, None);
    assert!(
        again > 0 && again < s.wires.len() / 3,
        "{again} wires routed again"
    );
}

#[test]
fn a_drag_takes_quick_routes_then_settles() {
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let p = prm();
    let s = battery(30);
    let mut r = Routes::default();
    r.update(&s, &geo, &p, None);
    let moving = std::collections::BTreeSet::from(["n5".to_string()]);
    assert_eq!(
        r.update(&s, &geo, &p, Some(&moving)),
        0,
        "a drag routes nothing for real"
    );
    assert!(
        r.update(&s, &geo, &p, None) >= 2,
        "the drag's end routes its wires"
    );
    assert_eq!(r.update(&s, &geo, &p, None), 0);
}

#[test]
fn every_wire_of_a_script_has_a_path() {
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let s = battery(20);
    let mut r = Routes::default();
    r.update(&s, &geo, &prm(), None);
    for w in &s.wires {
        assert!(r.path(&w.from, w.port).is_some_and(|p| p.len() >= 2));
    }
    // A self-loop on a real node, too.
    let mut s2 = s.clone();
    s2.connect("n3", Port::Out, "n3");
    r.update(&s2, &geo, &prm(), None);
    assert!(r.path("n3", Port::Out).is_some_and(|p| p.len() > 4));
}
