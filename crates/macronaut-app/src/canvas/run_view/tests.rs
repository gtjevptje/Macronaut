// SPDX-License-Identifier: GPL-3.0-or-later
//! What the canvas shows of a run, fed with events.
use super::*;
use macronaut_core::script::{If, Kind, Wait};
use macronaut_core::vars::Vars;

fn script() -> (Script, String, String) {
    let mut s = Script::blank();
    let w = s.add(
        Kind::Wait(Wait {
            ms: 1000.0,
            ..Default::default()
        }),
        0.0,
        0.0,
    );
    let i = s.add(Kind::If(If::default()), 0.0, 0.0);
    s.connect("n1", Port::Out, &w);
    s.connect(&w, Port::Out, &i);
    s.connect(&i, Port::True, &w);
    (s, w, i)
}

fn enter(id: &str) -> Event {
    Event::NodeEnter {
        id: id.into(),
        desc: String::new(),
        name: String::new(),
    }
}

#[test]
fn a_scripted_run_lights_marks_and_flashes() {
    let (s, w, i) = script();
    let mut v = RunView::default();
    v.begin(&s, &estimate::Settings::default(), &BTreeMap::new(), 10.0);
    assert!(v.is_active());
    v.apply(&enter("n1"), &s, 10.0);
    v.apply(&enter(&w), &s, 10.1);
    assert_eq!(v.current(), Some(w.as_str()));
    assert!(v.is_done("n1"));
    assert_eq!(v.flash().map(|f| (f.0, f.1)), Some(("n1", Port::Out)));
    // Half the Wait's second: the bar is half full; it never passes the cap.
    assert_eq!(v.progress(10.6, 0.96, 0.9), Some(Progress::Fill(0.5)));
    assert_eq!(v.progress(14.0, 0.96, 0.9), Some(Progress::Fill(0.96)));
    v.apply(
        &Event::Action {
            id: w.clone(),
            ok: true,
            attempt: 1,
            name: String::new(),
            desc: String::new(),
        },
        &s,
        11.1,
    );
    v.apply(&enter(&i), &s, 11.1);
    v.apply(
        &Event::Branch {
            id: i.clone(),
            result: true,
            port: Port::True,
        },
        &s,
        11.1,
    );
    v.apply(&enter(&w), &s, 11.2);
    assert_eq!(
        v.flash().map(|f| (f.0, f.1)),
        Some((i.as_str(), Port::True))
    );
    assert!(v.flash_strength(11.2, 0.4) > 0.99);
    assert_eq!(v.flash_strength(12.0, 0.4), 0.0);
    v.set_held(&[("w".into(), w.clone())], 11.3);
    assert_eq!(v.held()[0].node, w);
    v.apply(
        &Event::Action {
            id: w.clone(),
            ok: false,
            attempt: 1,
            name: String::new(),
            desc: String::new(),
        },
        &s,
        11.4,
    );
    v.apply(
        &Event::Abort {
            id: Some(w.clone()),
            reason: "step failed".into(),
        },
        &s,
        11.4,
    );
    v.apply(
        &Event::RunEnd {
            status: Status::Error,
            steps: 5,
            vars: Vars::new(),
        },
        &s,
        11.5,
    );
    assert!(!v.is_active());
    assert_eq!(v.status(), Some(Status::Error));
    assert!(v.is_failed(&w) && !v.is_done(&w));
    assert!(v.is_done(&i));
    assert!(v.held().is_empty(), "nothing is held after the run");
    assert_eq!(v.current(), None);
    assert!(!v.animating(13.0, 0.4), "an ended run asks for no frames");
}

#[test]
fn a_node_of_unknown_length_shimmers() {
    let mut s = Script::blank();
    let d = s.add(
        Kind::DetectText(macronaut_core::script::DetectText::default()),
        0.0,
        0.0,
    );
    let mut v = RunView::default();
    v.begin(&s, &estimate::Settings::default(), &BTreeMap::new(), 0.0);
    v.apply(&enter(&d), &s, 0.0);
    assert!(
        matches!(v.progress(0.5, 0.96, 1.0), Some(Progress::Shimmer(p)) if (p - 0.5).abs() < 1e-6)
    );
    // Measured on this machine: a bar after all.
    let measured = BTreeMap::from([(d.clone(), 2000)]);
    v.begin(&s, &estimate::Settings::default(), &measured, 0.0);
    v.apply(&enter(&d), &s, 0.0);
    assert_eq!(v.progress(1.0, 0.96, 1.0), Some(Progress::Fill(0.5)));
}

#[test]
fn every_number_the_run_view_reads_is_declared() {
    let source = include_str!("../run_view.rs");
    let mut rest = source;
    let mut seen = 0;
    while let Some(at) = rest.find("d.n(\"") {
        let tail = &rest[at + 5..];
        let key = &tail[..tail.find('"').unwrap()];
        assert!(
            crate::theme::CANVAS_NUMBERS.contains(&key),
            "run_view.rs reads '{key}' but CANVAS_NUMBERS does not list it"
        );
        seen += 1;
        rest = tail;
    }
    assert!(seen > 5);
}
