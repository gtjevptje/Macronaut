// SPDX-License-Identifier: GPL-3.0-or-later
//! The drawn path of every wire, kept between frames. A wire is routed
//! again only when something its route depends on changed: its two ends,
//! or a node near enough to stand in its way. An unchanged script costs
//! one pass over the node rects per frame. While nodes are dragged, the
//! wires touching them take the free quick route and every other wire
//! keeps the path it had; the real routes are found when the drag ends.

use super::geo::{Geo, NodeShape, shape_of};
use super::router::{self, Bounds, Obstacles, Params};
use egui::{Pos2, Rect};
use macronaut_core::script::{Port, Script};
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

/// One wire's path and what it was routed from.
struct Entry {
    /// What the route depends on; another value means route again.
    key: u64,
    /// A mid-drag quick route, to be replaced once the drag ends.
    quick: bool,
    /// The drawn path, scene coordinates.
    path: Vec<Pos2>,
}

/// The paths of the wires of one script.
#[derive(Default)]
pub struct Routes {
    entries: HashMap<(String, Port), Entry>,
    /// The whole geometry the routes were made from.
    signature: u64,
    /// Whether the last update left quick routes behind.
    dirty: bool,
}

/// What a wire's route is built from, ready to hash.
fn hash_rect(h: &mut impl Hasher, r: Rect) {
    for v in [r.min.x, r.min.y, r.max.x, r.max.y] {
        v.to_bits().hash(h);
    }
}

impl Routes {
    /// The drawn path of the wire leaving `from` by `port`.
    pub fn path(&self, from: &str, port: Port) -> Option<&[Pos2]> {
        self.entries
            .get(&(from.to_string(), port))
            .map(|e| e.path.as_slice())
    }

    /// Forget every path, so the next update routes them all.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.signature = 0;
        self.dirty = false;
    }

    /// Bring the paths up to date with `script`. `moving` holds the nodes
    /// being dragged, if a drag is going. Returns how many wires were
    /// routed for real.
    pub fn update(
        &mut self,
        script: &Script,
        geo: &Geo,
        prm: &Params,
        moving: Option<&BTreeSet<String>>,
    ) -> usize {
        let mut sig = std::collections::hash_map::DefaultHasher::new();
        for n in &script.nodes {
            n.id.hash(&mut sig);
            hash_rect(&mut sig, geo.rect(n));
        }
        for w in &script.wires {
            (&w.from, w.port, &w.to).hash(&mut sig);
        }
        let sig = sig.finish();
        if sig == self.signature && !self.dirty && moving.is_none() {
            return 0;
        }
        self.signature = sig;
        self.dirty = false;

        // Frames are not obstacles: a frame is a region of the graph, and
        // wires inside it must stay inside it.
        let pad = prm.pad;
        let obstacles: Vec<(&str, Rect, Bounds)> = script
            .nodes
            .iter()
            .filter(|n| shape_of(&n.kind) != NodeShape::Frame)
            .map(|n| {
                let r = geo.rect(n);
                (n.id.as_str(), r, Bounds::of(r.expand(pad)))
            })
            .collect();
        let mut kept: HashMap<(String, Port), Entry> = HashMap::with_capacity(script.wires.len());
        let mut routed = 0;
        let mut others: Vec<Bounds> = Vec::new();
        for w in &script.wires {
            let (Some(a), Some(b)) = (script.node(&w.from), script.node(&w.to)) else {
                continue;
            };
            let id = (w.from.clone(), w.port);
            let old = self.entries.remove(&id);
            let (p1, p2) = (geo.out_port(a, w.port), geo.in_port(b));
            if let Some(moving) = moving {
                if moving.contains(&w.from) || moving.contains(&w.to) {
                    let path = router::smooth(&router::quick_route(p1, p2, prm), prm);
                    self.dirty = true;
                    kept.insert(
                        id,
                        Entry {
                            key: 0,
                            quick: true,
                            path,
                        },
                    );
                    continue;
                }
                if let Some(old) = old {
                    // Mid-drag, a wire the drag does not touch keeps its
                    // path; it is checked again when the drag ends.
                    self.dirty = true;
                    kept.insert(id, old);
                    continue;
                }
            }
            let near = Rect::from_two_pos(p1, p2).expand(prm.reach);
            others.clear();
            let mut key = std::collections::hash_map::DefaultHasher::new();
            for v in [p1.x, p1.y, p2.x, p2.y] {
                v.to_bits().hash(&mut key);
            }
            let (ra, rb) = (geo.rect(a), geo.rect(b));
            hash_rect(&mut key, ra);
            hash_rect(&mut key, rb);
            for (oid, r, bounds) in &obstacles {
                if *oid == w.from || *oid == w.to || !r.expand(pad).intersects(near) {
                    continue;
                }
                hash_rect(&mut key, *r);
                others.push(*bounds);
            }
            let key = key.finish();
            if let Some(old) = old
                && old.key == key
                && !old.quick
            {
                kept.insert(id, old);
                continue;
            }
            let obs = Obstacles {
                others: &others,
                from: Bounds::of(ra.expand(pad)),
                to: Bounds::of(rb.expand(pad)),
            };
            let path = router::smooth(&router::route_points(p1, p2, &obs, prm), prm);
            routed += 1;
            kept.insert(
                id,
                Entry {
                    key,
                    quick: false,
                    path,
                },
            );
        }
        self.entries = kept;
        routed
    }
}
