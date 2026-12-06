// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings 2.3.7 stored and never read (click region, auto-pause on
//! focus loss, typing speed, gap between keys) and the speed box turned
//! while a run is going.
#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use macronaut_core::script::{AutoClick, Button, Click, Drag, Kind, TypeText, Wait};
use macronaut_engine::Settings;
use macronaut_engine::fakes::Call;

fn click_at(x: i32, y: i32) -> Kind {
    Kind::Click(Click {
        x,
        y,
        ..Default::default()
    })
}

#[test]
fn a_click_outside_the_region_lands_on_its_edge() {
    let mut r = rig_with(Settings {
        click_region: Some([100, 100, 50, 50]),
        ..no_smooth()
    });
    r.run(click_at(10, 400)).unwrap();
    assert_eq!(r.calls()[0], Call::Move(100, 149));
    r.inp.clear();
    r.run(click_at(120, 130)).unwrap();
    assert_eq!(r.calls()[0], Call::Move(120, 130));
}

#[test]
fn without_a_region_a_click_goes_where_it_says() {
    let mut r = rig_with(no_smooth());
    r.run(click_at(10, 400)).unwrap();
    assert_eq!(r.calls()[0], Call::Move(10, 400));
}

#[test]
fn a_drag_is_pressed_and_released_inside_the_region() {
    let mut r = rig_with(Settings {
        click_region: Some([0, 0, 100, 100]),
        ..no_smooth()
    });
    r.run(Kind::Drag(Drag {
        x: -50,
        y: 10,
        to_x: 500,
        to_y: 20,
        ..Default::default()
    }))
    .unwrap();
    let moves: Vec<(i32, i32)> = r
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Move(x, y) => Some((x, y)),
            _ => None,
        })
        .collect();
    assert_eq!(moves.first(), Some(&(0, 10)));
    assert_eq!(moves.last(), Some(&(99, 20)));
}

#[test]
fn an_auto_click_at_the_cursor_is_brought_into_the_region() {
    let mut r = rig_with(Settings {
        click_region: Some([0, 0, 10, 10]),
        ..no_smooth()
    });
    r.inp.set_pos(Some((300, 5)));
    r.run(Kind::AutoClick(AutoClick {
        click_limit: 1,
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(
        r.calls()[..3],
        [
            Call::Move(9, 5),
            Call::Down(Button::Left),
            Call::Up(Button::Left)
        ]
    );
}

#[test]
fn a_step_waits_while_the_named_window_is_not_in_front() {
    let mut r = rig_with(Settings {
        focus_title: "Notepad".into(),
        ..no_smooth()
    });
    r.scr.set_title(Some("Desktop"));
    r.stop_at(1.0);
    r.run(click_at(5, 5)).unwrap();
    assert!(
        r.calls().is_empty(),
        "nothing is clicked on the wrong window"
    );
    approx(r.clk.t(), 1.0);

    let mut r = rig_with(Settings {
        focus_title: "notepad".into(),
        ..no_smooth()
    });
    r.scr.set_title(Some("Untitled - Notepad"));
    r.run(click_at(5, 5)).unwrap();
    assert_eq!(r.calls()[0], Call::Move(5, 5));
    approx(r.clk.t(), 0.0);
}

#[test]
fn an_auto_click_pauses_on_the_wrong_window_too() {
    let mut r = rig_with(Settings {
        focus_title: "Game".into(),
        ..no_smooth()
    });
    r.scr.set_title(Some("Browser"));
    r.stop_at(2.0);
    r.run(Kind::AutoClick(AutoClick::default())).unwrap();
    assert!(r.calls().iter().all(|c| !matches!(c, Call::Down(_))));
}

fn typed_cps(r: &Rig) -> Option<f64> {
    r.calls().into_iter().find_map(|c| match c {
        Call::Type(_, o) => Some(o.cps),
        _ => None,
    })?
}

#[test]
fn typing_takes_the_default_rate_and_the_gap_between_keys() {
    let typ = |cps: f64| {
        Kind::Type(TypeText {
            text: "abc".into(),
            speed_cps: cps,
            ..Default::default()
        })
    };
    let mut r = rig_with(Settings {
        type_default_cps: Some(12.0),
        ..no_smooth()
    });
    r.run(typ(0.0)).unwrap();
    assert_eq!(typed_cps(&r), Some(12.0));

    let mut r = rig_with(Settings {
        type_default_cps: Some(12.0),
        type_min_gap_ms: 250.0,
        speed: 2.0,
        ..no_smooth()
    });
    r.run(typ(30.0)).unwrap();
    // Capped at 4 a second by the gap, then doubled by the speed box.
    assert_eq!(typed_cps(&r), Some(8.0));

    let mut r = rig_with(no_smooth());
    r.run(typ(0.0)).unwrap();
    assert_eq!(typed_cps(&r), None, "no setting keeps the safe pace");
}

#[test]
fn turning_the_speed_mid_run_changes_the_next_gap() {
    let mut r = rig_with(no_smooth());
    let speed = r.e.speed_handle();
    let gapped = || {
        let mut c = Click {
            x: 1,
            y: 1,
            ..Default::default()
        };
        c.common.gap_ms = 1000.0;
        Kind::Click(c)
    };
    r.run(gapped()).unwrap();
    approx(r.clk.t(), 1.0);
    speed.set(4.0);
    r.run(gapped()).unwrap();
    approx(r.clk.t(), 1.25);
    // A Wait is real time: the speed box never touches it.
    r.run(Kind::Wait(Wait {
        ms: 500.0,
        ..Default::default()
    }))
    .unwrap();
    approx(r.clk.t(), 1.75);
}

#[test]
fn a_shared_stop_flag_stops_the_engine() {
    let mut r = rig_with(no_smooth());
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    r.e.share_stop(flag.clone());
    assert!(r.e.is_running());
    flag.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(!r.e.is_running());
}
