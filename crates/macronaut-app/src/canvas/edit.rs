// SPDX-License-Identifier: GPL-3.0-or-later
//! What the canvas does to a script, as plain functions on it: wiring,
//! deleting, bends, copy and paste, comment boxes, tints and where a new
//! node goes. The gestures and menus call these; tests call them directly.

use super::geo::{Geo, snap};
use egui::{Pos2, Rect, Vec2};
use macronaut_core::script::{Condition, Frame, If, Kind, Node, Port, Script, Test, Wire};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

/// Marks clipboard text as a block of nodes copied from a canvas, so paste
/// can tell it apart from any other text on the clipboard.
pub const CLIP_KEY: &str = "macronaut_flow_clip";

/// Where the Start node of a cleared canvas stands.
pub const CLEARED_START: [f64; 2] = [-280.0, -20.0];

/// A copied block: nodes and the wires between them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    /// The copied nodes, with their old ids and positions.
    pub nodes: Vec<Node>,
    /// The wires whose two ends are both in `nodes`.
    pub wires: Vec<Wire>,
}

impl Clip {
    /// The block as clipboard text, marked with [`CLIP_KEY`].
    pub fn to_text(&self) -> String {
        let value = serde_json::json!({
            CLIP_KEY: 1,
            "nodes": self.nodes,
            "wires": self.wires,
        });
        value.to_string()
    }

    /// The top-left corner of the block's steps (Start never pastes).
    pub fn origin(&self) -> Option<[f64; 2]> {
        let mut steps = self.nodes.iter().filter(|n| !matches!(n.kind, Kind::Start));
        let first = steps.next()?.pos;
        Some(steps.fold(first, |m, n| [m[0].min(n.pos[0]), m[1].min(n.pos[1])]))
    }

    /// A block read back from clipboard text; `None` for any other text.
    pub fn from_text(text: &str) -> Option<Clip> {
        let value: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
        value.get(CLIP_KEY)?;
        serde_json::from_value(value).ok()
    }
}

/// Wire `from`'s `port` to `to`, or take the wire away when the same
/// gesture is repeated onto the node it already leads to. A Detect step
/// whose two ports are both wired then becomes the If / Else it acts as.
/// Returns whether anything changed.
pub fn toggle_wire(script: &mut Script, from: &str, port: Port, to: &str) -> bool {
    if from == to || !script.node(to).is_some_and(|n| n.kind.has_input()) {
        return false;
    }
    if script.target(from, port) == Some(to) {
        script.wires.retain(|w| !(w.from == from && w.port == port));
    } else {
        script.connect(from, port, to);
        promote_detect(script, from);
    }
    true
}

/// Turn a Detect step with both `out` and `error` wired into an If / Else
/// with the same check: found leads `true`, not found leads `false`. A
/// Detect that also clicks what it finds stays as it is, since an If
/// cannot click. The node keeps its id, place, name, tint and delay.
pub fn promote_detect(script: &mut Script, id: &str) -> bool {
    let wired = |p: Port| script.target(id, p).is_some();
    if !(wired(Port::Out) && wired(Port::Error)) {
        return false;
    }
    let Some(node) = script.node_mut(id) else {
        return false;
    };
    let test = match &node.kind {
        Kind::DetectImage(k) if !k.then.click => Test::Image(k.target.clone()),
        Kind::DetectText(k) if !k.then.click => Test::Text(k.target.clone()),
        Kind::DetectPixel(k) if !k.then.click => Test::Pixel(k.target.clone()),
        _ => return false,
    };
    node.kind = Kind::If(If {
        condition: Condition {
            negate: false,
            test,
        },
    });
    node.on_error = None;
    for w in script.wires.iter_mut().filter(|w| w.from == id) {
        w.port = match w.port {
            Port::Out => Port::True,
            Port::Error => Port::False,
            p => p,
        };
    }
    true
}

/// Delete nodes and wires. Start is never deleted; a bend is taken out
/// and its wire joined back up; a comment box goes but what stands in it
/// stays.
pub fn delete(script: &mut Script, ids: &BTreeSet<String>, wires: &[(String, Port)]) {
    for (from, port) in wires {
        script
            .wires
            .retain(|w| !(&w.from == from && w.port == *port));
    }
    for id in ids {
        match script.node(id).map(|n| &n.kind) {
            None | Some(Kind::Start) => {}
            Some(Kind::Reroute) => dissolve_reroute(script, id),
            Some(_) => script.remove_node(id),
        }
    }
}

/// Take a bend out and join the wire it sat on back together.
pub fn dissolve_reroute(script: &mut Script, id: &str) {
    let next = script.target(id, Port::Out).map(String::from);
    let incoming: Vec<(String, Port)> = script
        .wires
        .iter()
        .filter(|w| w.to == id)
        .map(|w| (w.from.clone(), w.port))
        .collect();
    script.remove_node(id);
    if let Some(next) = next {
        for (from, port) in incoming {
            script.connect(&from, port, &next);
        }
    }
}

/// Put a bend in the wire leaving `from` by `port`, centred on `at`.
/// Returns the bend's id.
pub fn insert_reroute(
    script: &mut Script,
    from: &str,
    port: Port,
    at: Pos2,
    geo: &Geo,
) -> Option<String> {
    let to = script.target(from, port)?.to_string();
    let d = geo.d;
    let grid = d.n("grid") as f64;
    let half = d.n("reroute_d") as f64 / 2.0;
    let id = script.add(
        Kind::Reroute,
        snap(at.x as f64 - half, grid),
        snap(at.y as f64 - half, grid),
    );
    script.connect(from, port, &id);
    script.connect(&id, Port::Out, &to);
    Some(id)
}

/// The nodes `ids` (Start left out: a script has one entry point) and the
/// wires between them; `None` when there is nothing to copy.
pub fn copy(script: &Script, ids: &BTreeSet<String>) -> Option<Clip> {
    let nodes: Vec<Node> = script
        .nodes
        .iter()
        .filter(|n| ids.contains(&n.id) && !matches!(n.kind, Kind::Start))
        .cloned()
        .collect();
    if nodes.is_empty() {
        return None;
    }
    let keep: BTreeSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let wires = script
        .wires
        .iter()
        .filter(|w| keep.contains(w.from.as_str()) && keep.contains(w.to.as_str()))
        .cloned()
        .collect();
    Some(Clip { nodes, wires })
}

/// `base` if no node carries it, else "base copy", "base copy 2", ...:
/// a Go to jumps by name, so names stay unique.
pub fn copy_name(script: &Script, base: &str) -> String {
    let taken = |s: &str| script.nodes.iter().any(|n| n.name == s);
    if !taken(base) {
        return base.to_string();
    }
    let stem = format!("{base} copy");
    if !taken(&stem) {
        return stem;
    }
    (2u32..)
        .map(|i| format!("{stem} {i}"))
        .find(|s| !taken(s))
        .unwrap_or(stem)
}

/// Add a copied block, moved by `offset`; returns the new ids in order. A
/// Go to inside the block that pointed at a renamed copy follows it.
pub fn paste(script: &mut Script, clip: &Clip, offset: f64) -> Vec<String> {
    paste_by(script, clip, [offset, offset])
}

/// Paste a block with its top-left corner on `at`, snapped to the grid, and
/// return the new ids. A block with no steps pastes nothing.
pub fn paste_at(script: &mut Script, clip: &Clip, at: Pos2, grid: f64) -> Vec<String> {
    let Some(min) = clip.origin() else {
        return Vec::new();
    };
    let by = [
        snap(at.x as f64, grid) - min[0],
        snap(at.y as f64, grid) - min[1],
    ];
    paste_by(script, clip, by)
}

/// Paste a block moved by `by`, returning the new ids.
pub fn paste_by(script: &mut Script, clip: &Clip, by: [f64; 2]) -> Vec<String> {
    let mut remap: HashMap<String, String> = HashMap::new();
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut new_ids = Vec::new();
    for n in &clip.nodes {
        if matches!(n.kind, Kind::Start) {
            continue;
        }
        let mut n = n.clone();
        let id = script.new_id();
        remap.insert(n.id.clone(), id.clone());
        if !n.name.is_empty() {
            let name = copy_name(script, &n.name);
            renamed.insert(n.name.clone(), name.clone());
            n.name = name;
        }
        n.id = id.clone();
        n.pos = [n.pos[0] + by[0], n.pos[1] + by[1]];
        script.nodes.push(n);
        new_ids.push(id);
    }
    for w in &clip.wires {
        if let (Some(a), Some(b)) = (remap.get(&w.from), remap.get(&w.to)) {
            script.connect(a, w.port, b);
        }
    }
    for id in &new_ids {
        if let Some(Node {
            kind: Kind::Goto(g),
            ..
        }) = script.node_mut(id)
            && let Some(name) = renamed.get(&g.target)
        {
            g.target = name.clone();
        }
    }
    new_ids
}

/// A comment box round the nodes `ids`, sized to hold them with room for
/// its title; `None` when none of them is a step. Returns its id.
pub fn wrap_in_frame(script: &mut Script, ids: &BTreeSet<String>, geo: &Geo) -> Option<String> {
    let d = geo.d;
    let b = script
        .nodes
        .iter()
        .filter(|n| ids.contains(&n.id) && !matches!(n.kind, Kind::Frame(_)))
        .map(|n| geo.rect(n))
        .reduce(|a, r| a.union(r))?;
    let pad = d.n("frame_wrap_pad");
    let top = pad + d.n("frame_title_h");
    let frame = Frame {
        text: String::new(),
        w: (b.width() + 2.0 * pad) as f64,
        h: (b.height() + pad + top) as f64,
    };
    Some(script.add(
        Kind::Frame(frame),
        (b.left() - pad) as f64,
        (b.top() - top) as f64,
    ))
}

/// Tint the nodes and boxes `ids`; `None` puts back their type's colour.
pub fn set_tint(script: &mut Script, ids: &BTreeSet<String>, hex: Option<&str>) {
    for n in script.nodes.iter_mut().filter(|n| ids.contains(&n.id)) {
        n.color = hex.map(String::from);
    }
}

/// Add a node the way a palette click does: after the node added last
/// (else after Start while Start leads nowhere), see [`add_after`]; with
/// nothing to follow, centred on `at`. Returns the new id.
pub fn add_chained(
    script: &mut Script,
    kind: Kind,
    at: Pos2,
    last_added: Option<&str>,
    geo: &Geo,
) -> String {
    let prev = last_added
        .and_then(|id| script.node(id))
        .or_else(|| {
            script
                .nodes
                .iter()
                .find(|n| matches!(n.kind, Kind::Start))
                .filter(|s| script.target(&s.id, Port::Out).is_none())
        })
        .map(|n| n.id.clone());
    match prev {
        Some(prev) => add_after(script, kind, Some(&prev), None, geo),
        None => add_after(script, kind, None, Some(at), geo),
    }
}

/// Add a node after `after`, wired from its first port. When that port
/// already led somewhere, the new node goes in between: it leads on to
/// the old next step (from Done for a loop, else its first port; a node
/// that cannot lead on just takes the port). With `at` the node is
/// centred on that scene point; without, it goes one column right of
/// `after`, centred on it, moved down past any node already there.
/// Returns the new id.
pub fn add_after(
    script: &mut Script,
    kind: Kind,
    after: Option<&str>,
    at: Option<Pos2>,
    geo: &Geo,
) -> String {
    let d = geo.d;
    let grid = d.n("grid") as f64;
    let prev = after
        .and_then(|id| script.node(id))
        .map(|n| (n.id.clone(), geo.rect(n), n.kind.ports().first().copied()));
    let size = geo.size(&Node::new("", kind.clone(), 0.0, 0.0));
    let min = match (at, &prev) {
        (Some(p), _) => p - size / 2.0,
        (None, Some((_, r, _))) => free_slot(
            script,
            Pos2::new(
                r.left() + d.n("node_w") + d.n("auto_place_dx"),
                r.center().y - size.y / 2.0,
            ),
            size,
            geo,
        ),
        (None, None) => Pos2::ZERO,
    };
    let onward = if kind.ports().contains(&Port::Done) {
        Some(Port::Done)
    } else {
        kind.ports().first().copied()
    };
    let id = script.add(kind, snap(min.x as f64, grid), snap(min.y as f64, grid));
    if let Some((prev, _, Some(port))) = prev {
        let old = script.target(&prev, port).map(String::from);
        script.connect(&prev, port, &id);
        if let (Some(old), Some(onward)) = (old, onward) {
            script.connect(&id, onward, &old);
        }
    }
    id
}

/// `min`, moved down a row at a time until a node of `size` there touches
/// no other step.
fn free_slot(script: &Script, min: Pos2, size: Vec2, geo: &Geo) -> Pos2 {
    let step = size.y + 2.0 * geo.d.n("grid");
    let mut r = Rect::from_min_size(min, size);
    for _ in 0..50 {
        let taken = script
            .nodes
            .iter()
            .filter(|n| !matches!(n.kind, Kind::Frame(_)))
            .any(|n| geo.rect(n).intersects(r));
        if !taken {
            break;
        }
        r = r.translate(Vec2::new(0.0, step));
    }
    r.min
}

/// A new comment box with its top-left at `at`, snapped.
pub fn add_frame(script: &mut Script, at: Pos2, geo: &Geo) -> String {
    let grid = geo.d.n("grid") as f64;
    script.add(
        Kind::Frame(Frame::default()),
        snap(at.x as f64, grid),
        snap(at.y as f64, grid),
    )
}

/// Where a new comment box with its corner at `at` can go without lying
/// exactly on one already there: a grid step down and right per box in the
/// way, so every title stays in sight (issue #8: a second box from the
/// palette hid the first one).
pub fn free_frame_spot(script: &Script, at: Pos2, geo: &Geo) -> Pos2 {
    let grid = geo.d.n("grid") as f64;
    let mut p = [snap(at.x as f64, grid), snap(at.y as f64, grid)];
    while script
        .nodes
        .iter()
        .any(|n| matches!(n.kind, Kind::Frame(_)) && n.pos == p)
    {
        p = [p[0] + grid, p[1] + grid];
    }
    Pos2::new(p[0] as f32, p[1] as f32)
}

/// The script Clear leaves: a Start node and nothing else.
pub fn cleared() -> Script {
    let mut s = Script::blank();
    if let Some(start) = s.nodes.first_mut() {
        start.pos = CLEARED_START;
    }
    s
}

/// Everything a selection carries when it moves: the selection itself and
/// whatever stands wholly inside a selected comment box.
pub fn movers(script: &Script, selected: &BTreeSet<String>, geo: &Geo) -> BTreeSet<String> {
    let mut ids = selected.clone();
    for f in script
        .nodes
        .iter()
        .filter(|n| selected.contains(&n.id) && matches!(n.kind, Kind::Frame(_)))
    {
        let fr = geo.rect(f);
        for m in &script.nodes {
            if m.id != f.id && fr.contains_rect(geo.rect(m)) {
                ids.insert(m.id.clone());
            }
        }
    }
    ids
}

/// What a marquee over `area` picks: steps it touches, boxes it holds
/// whole, and wires it holds whole or whose two ends it picked.
pub fn marquee_pick(
    script: &Script,
    area: Rect,
    geo: &Geo,
    path: impl Fn(&Wire) -> Option<Rect>,
) -> (BTreeSet<String>, Vec<(String, Port)>) {
    let mut nodes = BTreeSet::new();
    for n in &script.nodes {
        let r = geo.rect(n);
        let hit = if matches!(n.kind, Kind::Frame(_)) {
            area.contains_rect(r)
        } else {
            area.intersects(r)
        };
        if hit {
            nodes.insert(n.id.clone());
        }
    }
    let wires = script
        .wires
        .iter()
        .filter(|w| {
            (nodes.contains(&w.from) && nodes.contains(&w.to))
                || path(w).is_some_and(|b| area.contains_rect(b))
        })
        .map(|w| (w.from.clone(), w.port))
        .collect();
    (nodes, wires)
}

/// The bounds of every node, comment boxes included.
pub fn bounds(script: &Script, geo: &Geo) -> Option<Rect> {
    script
        .nodes
        .iter()
        .map(|n| geo.rect(n))
        .reduce(|a, b| a.union(b))
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
