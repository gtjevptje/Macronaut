// SPDX-License-Identifier: GPL-3.0-or-later
//! The script edits behind the canvas gestures and menus.

use super::*;
use crate::theme::Design;
use egui::pos2;
use macronaut_core::script::{DetectImage, Goto};

fn ids(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn wait() -> Kind {
    Kind::Wait(Default::default())
}

/// Start → a → b, with a named "a".
fn chain() -> (Script, String, String) {
    let mut s = Script::blank();
    let a = s.add(wait(), 300.0, 0.0);
    let b = s.add(wait(), 600.0, 0.0);
    s.connect("n1", Port::Out, &a);
    s.connect(&a, Port::Out, &b);
    if let Some(n) = s.node_mut(&a) {
        n.name = "a".into();
    }
    (s, a, b)
}

#[test]
fn the_same_wire_twice_takes_it_away() {
    let (mut s, a, b) = chain();
    assert!(toggle_wire(&mut s, &a, Port::Out, &b));
    assert_eq!(s.target(&a, Port::Out), None);
    assert!(toggle_wire(&mut s, &a, Port::Out, &b));
    assert_eq!(s.target(&a, Port::Out), Some(b.as_str()));
}

#[test]
fn a_wire_never_enters_start_or_its_own_node() {
    let (mut s, a, _) = chain();
    assert!(!toggle_wire(&mut s, &a, Port::Out, "n1"));
    assert!(!toggle_wire(&mut s, &a, Port::Out, &a));
}

#[test]
fn a_detect_with_both_ports_wired_becomes_an_if() {
    let mut s = Script::blank();
    let d = s.add(Kind::DetectImage(DetectImage::default()), 300.0, 0.0);
    let (x, y) = (s.add(wait(), 600.0, 0.0), s.add(wait(), 600.0, 200.0));
    if let Some(n) = s.node_mut(&d) {
        n.name = "look".into();
        n.delay_ms = 250.0;
    }
    toggle_wire(&mut s, &d, Port::Out, &x);
    assert!(matches!(
        s.node(&d).map(|n| &n.kind),
        Some(Kind::DetectImage(_))
    ));
    toggle_wire(&mut s, &d, Port::Error, &y);
    let n = s.node(&d).unwrap();
    assert!(matches!(n.kind, Kind::If(_)));
    assert_eq!((n.name.as_str(), n.delay_ms), ("look", 250.0));
    assert_eq!(s.target(&d, Port::True), Some(x.as_str()));
    assert_eq!(s.target(&d, Port::False), Some(y.as_str()));
}

#[test]
fn a_detect_that_clicks_stays_a_detect() {
    let mut s = Script::blank();
    let mut k = DetectImage::default();
    k.then.click = true;
    let d = s.add(Kind::DetectImage(k), 300.0, 0.0);
    let (x, y) = (s.add(wait(), 600.0, 0.0), s.add(wait(), 600.0, 200.0));
    toggle_wire(&mut s, &d, Port::Out, &x);
    toggle_wire(&mut s, &d, Port::Error, &y);
    assert!(matches!(
        s.node(&d).map(|n| &n.kind),
        Some(Kind::DetectImage(_))
    ));
}

#[test]
fn delete_keeps_start_and_rejoins_a_bend() {
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let (mut s, a, b) = chain();
    let bend = insert_reroute(&mut s, &a, Port::Out, pos2(450.0, 40.0), &geo).unwrap();
    assert_eq!(s.target(&a, Port::Out), Some(bend.as_str()));
    assert_eq!(s.target(&bend, Port::Out), Some(b.as_str()));
    delete(&mut s, &ids(&["n1", &bend]), &[]);
    assert!(s.node("n1").is_some(), "Start is never deleted");
    assert!(s.node(&bend).is_none());
    assert_eq!(
        s.target(&a, Port::Out),
        Some(b.as_str()),
        "the wire is joined back"
    );
}

#[test]
fn deleting_a_comment_box_keeps_what_is_inside() {
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let (mut s, a, b) = chain();
    let f = wrap_in_frame(&mut s, &ids(&[&a, &b]), &geo).unwrap();
    let fr = geo.rect(s.node(&f).unwrap());
    assert!(fr.contains_rect(geo.rect(s.node(&a).unwrap())));
    assert!(fr.contains_rect(geo.rect(s.node(&b).unwrap())));
    delete(&mut s, &ids(&[&f]), &[]);
    assert!(s.node(&a).is_some() && s.node(&b).is_some() && s.node(&f).is_none());
}

#[test]
fn delete_takes_selected_wires() {
    let (mut s, a, b) = chain();
    delete(&mut s, &BTreeSet::new(), &[(a.clone(), Port::Out)]);
    assert_eq!(s.target(&a, Port::Out), None);
    assert!(s.node(&b).is_some());
}

#[test]
fn copy_leaves_start_out_and_keeps_inner_wires() {
    let (s, a, b) = chain();
    let clip = copy(&s, &ids(&["n1", &a, &b])).unwrap();
    assert_eq!(clip.nodes.len(), 2);
    assert_eq!(clip.wires.len(), 1, "only the wire between copied nodes");
    assert!(copy(&s, &ids(&["n1"])).is_none());
    let back = Clip::from_text(&clip.to_text()).unwrap();
    assert_eq!(back, clip);
    assert!(
        Clip::from_text("{\"nodes\": []}").is_none(),
        "unmarked text is not a block"
    );
    assert!(Clip::from_text("hello").is_none());
}

#[test]
fn paste_renames_copies_and_moves_go_to_with_them() {
    let (mut s, a, _) = chain();
    let g = s.add(Kind::Goto(Goto { target: "a".into() }), 900.0, 0.0);
    s.connect(&a, Port::Out, &g);
    let clip = copy(&s, &ids(&[&a, &g])).unwrap();
    let first = paste(&mut s, &clip, 52.0);
    let second = paste(&mut s, &clip, 52.0);
    let name = |id: &str| s.node(id).unwrap().name.clone();
    assert_eq!(name(&first[0]), "a copy");
    assert_eq!(name(&second[0]), "a copy 2");
    let target = |id: &str| match &s.node(id).unwrap().kind {
        Kind::Goto(g) => g.target.clone(),
        _ => String::new(),
    };
    assert_eq!(target(&first[1]), "a copy");
    assert_eq!(target(&second[1]), "a copy 2");
    assert_eq!(s.target(&first[0], Port::Out), Some(first[1].as_str()));
    let (old, new) = (s.node(&a).unwrap().pos, s.node(&first[0]).unwrap().pos);
    assert_eq!([new[0] - old[0], new[1] - old[1]], [52.0, 52.0]);
}

#[test]
fn tint_and_back_to_the_type_colour() {
    let (mut s, a, b) = chain();
    set_tint(&mut s, &ids(&[&a, &b]), Some("#ff6b6b"));
    assert_eq!(s.node(&b).unwrap().color.as_deref(), Some("#ff6b6b"));
    set_tint(&mut s, &ids(&[&a]), None);
    assert_eq!(s.node(&a).unwrap().color, None);
    assert!(s.node(&b).unwrap().color.is_some());
}

#[test]
fn a_new_step_follows_a_free_start_then_the_last_added() {
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let mut s = Script::blank();
    let at = pos2(1000.0, 1000.0);
    let a = add_chained(&mut s, wait(), at, None, &geo);
    assert_eq!(s.target("n1", Port::Out), Some(a.as_str()));
    let (start, na) = (
        geo.rect(s.node("n1").unwrap()),
        geo.rect(s.node(&a).unwrap()),
    );
    let dx = d.n("node_w") + d.n("auto_place_dx");
    assert!((na.left() - snap((start.left() + dx) as f64, d.n("grid") as f64) as f32).abs() < 0.5);
    assert!((na.center().y - start.center().y).abs() <= d.n("grid"));
    let b = add_chained(&mut s, wait(), at, Some(&a), &geo);
    assert_eq!(s.target(&a, Port::Out), Some(b.as_str()));
    // Start leads somewhere now: with nothing added last, the node stays
    // at the point and is not wired.
    let c = add_chained(&mut s, wait(), at, None, &geo);
    let nc = geo.rect(s.node(&c).unwrap());
    assert!(nc.center().distance(at) <= d.n("grid"));
    assert!(!s.wires.iter().any(|w| w.to == c));
}

#[test]
fn chaining_inserts_between_a_step_and_what_it_led_to() {
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let (mut s, a, b) = chain();
    let c = add_chained(&mut s, wait(), pos2(0.0, 0.0), Some(&a), &geo);
    assert_eq!(s.target(&a, Port::Out), Some(c.as_str()));
    assert_eq!(s.target(&c, Port::Out), Some(b.as_str()));
    assert_eq!(s.wires.iter().filter(|w| w.to == b).count(), 1);
    // A loop leads on from Done; an End just takes the port.
    let l = add_after(&mut s, Kind::Loop(Default::default()), Some(&a), None, &geo);
    assert_eq!(s.target(&l, Port::Done), Some(c.as_str()));
    let e = add_after(&mut s, Kind::End, Some(&a), None, &geo);
    assert_eq!(s.target(&a, Port::Out), Some(e.as_str()));
    assert!(!s.wires.iter().any(|w| w.to == l));
}

#[test]
fn clear_leaves_start_where_2_3_7_put_it() {
    let s = cleared();
    assert_eq!(s.nodes.len(), 1);
    assert!(matches!(s.nodes[0].kind, Kind::Start));
    assert_eq!(s.nodes[0].pos, [-280.0, -20.0]);
}

#[test]
fn a_selected_box_carries_what_stands_in_it() {
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let (mut s, a, b) = chain();
    let f = wrap_in_frame(&mut s, &ids(&[&a]), &geo).unwrap();
    let m = movers(&s, &ids(&[&f]), &geo);
    assert!(m.contains(&a) && m.contains(&f) && !m.contains(&b));
}

#[test]
fn a_marquee_picks_what_it_touches_and_boxes_it_holds() {
    let d = Design::load().unwrap();
    let geo = Geo { d: &d };
    let (mut s, a, b) = chain();
    let f = wrap_in_frame(&mut s, &ids(&[&b]), &geo).unwrap();
    let ra = geo.rect(s.node(&a).unwrap());
    let rb = geo.rect(s.node(&b).unwrap());
    // Touch a and b with a thin strip: both nodes, not the box round b.
    let strip = Rect::from_min_max(
        pos2(ra.center().x, ra.top()),
        pos2(rb.center().x, ra.top() + 4.0),
    );
    let (nodes, wires) = marquee_pick(&s, strip, &geo, |_| None);
    assert!(nodes.contains(&a) && nodes.contains(&b) && !nodes.contains(&f));
    assert_eq!(wires, vec![(a.clone(), Port::Out)], "both ends picked");
    let all = bounds(&s, &geo).unwrap().expand(10.0);
    let (nodes, _) = marquee_pick(&s, all, &geo, |_| None);
    assert!(nodes.contains(&f));
}
