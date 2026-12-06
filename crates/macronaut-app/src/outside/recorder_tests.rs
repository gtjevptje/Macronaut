// SPDX-License-Identifier: GPL-3.0-or-later
//! One test per recording rule: scripted event sequences in, steps out.

use super::*;

/// Feeds `(seconds, event)` pairs and finishes long after the last one.
fn record(events: Vec<(f64, Input)>) -> Vec<Step> {
    let mut r = Recorder::new(0.0);
    let mut end = 0.0;
    for (t, e) in events {
        end = t;
        if r.feed(e, t) == Flow::Stop {
            break;
        }
    }
    r.finish(end + 5.0)
}

fn press(x: i32, y: i32) -> Input {
    Input::Press {
        button: Button::Left,
        x,
        y,
        own_window: false,
    }
}
fn release(x: i32, y: i32) -> Input {
    Input::Release {
        button: Button::Left,
        x,
        y,
    }
}
fn key(name: &str, down: bool) -> Input {
    Input::Key {
        name: name.into(),
        down,
    }
}
fn wheel(delta: i32) -> Input {
    Input::Wheel {
        horizontal: false,
        delta,
    }
}
fn mv(x: i32, y: i32) -> Input {
    Input::Move { x, y }
}

fn kinds(steps: &[Step]) -> Vec<&'static str> {
    steps
        .iter()
        .map(|s| match &s.kind {
            Kind::Click(_) => "click",
            Kind::Drag(_) => "drag",
            Kind::Move(_) => "move",
            Kind::Scroll(_) => "scroll",
            Kind::Key(_) => "key",
            Kind::Wait(_) => "wait",
            _ => "other",
        })
        .collect()
}

fn click(s: &Step) -> &Click {
    match &s.kind {
        Kind::Click(c) => c,
        k => unreachable!("not a click: {k:?}"),
    }
}
fn keyof(s: &Step) -> &Key {
    match &s.kind {
        Kind::Key(k) => k,
        k => unreachable!("not a key: {k:?}"),
    }
}

#[test]
fn a_press_and_release_in_place_is_a_click() {
    let s = record(vec![(0.1, press(100, -50)), (0.15, release(101, -50))]);
    assert_eq!(kinds(&s), ["click"]);
    let c = click(&s[0]);
    assert_eq!((c.x, c.y, c.clicks, c.hold), (100, -50, 1, false));
    assert!((s[0].delay_ms - 100.0).abs() < 1e-6);
}

#[test]
fn a_second_quick_press_on_the_spot_is_a_double_click() {
    let s = record(vec![
        (0.1, press(10, 10)),
        (0.15, release(10, 10)),
        (0.3, press(14, 12)),
        (0.35, release(14, 12)),
    ]);
    assert_eq!(kinds(&s), ["click"]);
    assert_eq!(click(&s[0]).clicks, 2);
    // Too slow for a double-click: two clicks.
    let s = record(vec![
        (0.1, press(10, 10)),
        (0.15, release(10, 10)),
        (0.6, press(10, 10)),
        (0.65, release(10, 10)),
    ]);
    assert_eq!(kinds(&s), ["click", "click"]);
}

#[test]
fn a_press_that_moved_is_a_drag_at_the_speed_it_was_made() {
    let s = record(vec![(0.1, press(10, 10)), (0.6, release(200, 15))]);
    assert_eq!(kinds(&s), ["drag"]);
    let Kind::Drag(d) = &s[0].kind else {
        unreachable!()
    };
    assert_eq!((d.x, d.y, d.to_x, d.to_y), (10, 10, 200, 15));
    // Held 500 ms, minus the two 80 ms settles.
    assert_eq!(d.duration_ms, 340.0);
    // A flick too short for its settles is floored at zero.
    let s = record(vec![(0.1, press(0, 0)), (0.15, release(50, 0))]);
    let Kind::Drag(d) = &s[0].kind else {
        unreachable!()
    };
    assert_eq!(d.duration_ms, 0.0);
}

#[test]
fn a_press_held_in_place_is_a_held_click() {
    let s = record(vec![(0.1, press(10, 10)), (0.6, release(12, 11))]);
    let c = click(&s[0]);
    assert!(c.hold);
    assert_eq!(c.hold_ms, 500.0);
    // A short press stays a plain click.
    let s = record(vec![(0.1, press(10, 10)), (0.2, release(10, 10))]);
    assert!(!click(&s[0]).hold);
}

#[test]
fn a_double_click_is_never_turned_into_a_drag() {
    let s = record(vec![
        (0.1, press(10, 10)),
        (0.15, release(10, 10)),
        (0.3, press(10, 10)),
        (0.4, release(90, 10)),
    ]);
    assert_eq!(kinds(&s), ["click"]);
    assert_eq!(click(&s[0]).clicks, 2);
}

#[test]
fn a_press_on_macronaut_itself_is_not_recorded_nor_its_release() {
    let own = Input::Press {
        button: Button::Left,
        x: 5,
        y: 5,
        own_window: true,
    };
    let s = record(vec![
        (0.1, own),
        (0.2, release(5, 5)),
        (0.3, press(400, 400)),
        (0.35, release(400, 400)),
    ]);
    assert_eq!(kinds(&s), ["click"]);
    assert_eq!(click(&s[0]).x, 400);
}

#[test]
fn modifiers_held_over_a_click_ride_on_it_and_make_no_step() {
    let s = record(vec![
        (0.1, key("shift_l", true)),
        (0.2, key("ctrl_r", true)),
        (0.3, press(1, 1)),
        (0.35, release(1, 1)),
        (1.5, key("ctrl_r", false)),
        (1.6, key("shift_l", false)),
    ]);
    assert_eq!(kinds(&s), ["click"]);
    assert_eq!(click(&s[0]).mods, vec![Modifier::Ctrl, Modifier::Shift]);
}

#[test]
fn a_spun_wheel_is_one_step_with_the_speed_it_was_spun_at() {
    let s = record(vec![
        (0.10, wheel(-120)),
        (0.15, wheel(-120)),
        (0.20, wheel(-120)),
        (0.30, wheel(-240)),
    ]);
    assert_eq!(kinds(&s), ["scroll"]);
    let Kind::Scroll(sc) = &s[0].kind else {
        unreachable!()
    };
    assert_eq!(
        (sc.direction, sc.amount, sc.at_cursor),
        (Direction::Down, 5, true)
    );
    // Four gaps over 0.2 s.
    assert!((sc.speed_nps - 20.0).abs() < 1e-9, "{}", sc.speed_nps);
}

#[test]
fn a_single_notch_has_no_speed_and_a_turn_starts_a_new_step() {
    let s = record(vec![(0.1, wheel(120)), (0.2, wheel(-120))]);
    assert_eq!(kinds(&s), ["scroll", "scroll"]);
    let dirs: Vec<(Direction, f64)> = s
        .iter()
        .map(|st| match &st.kind {
            Kind::Scroll(sc) => (sc.direction, sc.speed_nps),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(dirs, [(Direction::Up, 0.0), (Direction::Down, 0.0)]);
    let tilt = record(vec![(
        0.1,
        Input::Wheel {
            horizontal: true,
            delta: 120,
        },
    )]);
    assert!(matches!(&tilt[0].kind, Kind::Scroll(sc) if sc.direction == Direction::Right));
    assert!(record(vec![(0.1, wheel(0))]).is_empty());
}

#[test]
fn a_hover_on_the_way_to_a_click_elsewhere_becomes_a_move() {
    let s = record(vec![
        (0.10, mv(300, 300)),
        (0.80, mv(310, 305)),
        (0.90, press(600, 600)),
        (0.95, release(600, 600)),
    ]);
    assert_eq!(kinds(&s), ["move", "click"]);
    let Kind::Move(m) = &s[0].kind else {
        unreachable!()
    };
    assert_eq!((m.x, m.y), (300, 300));
    // The move carries the journey; the click carries the dwell and on.
    assert!((s[0].delay_ms - 100.0).abs() < 1e-6);
    assert!((s[1].delay_ms - 800.0).abs() < 1e-6);
}

#[test]
fn leaving_what_was_just_clicked_is_no_hover() {
    let s = record(vec![
        (0.10, press(300, 300)),
        (0.15, release(300, 300)),
        (0.20, mv(305, 302)),
        (0.90, mv(500, 500)),
        (1.00, key("a", true)),
        (1.05, key("a", false)),
    ]);
    assert_eq!(kinds(&s), ["click", "key"]);
}

#[test]
fn a_hover_with_nothing_after_it_is_not_a_step() {
    let s = record(vec![
        (0.1, press(1, 1)),
        (0.15, release(1, 1)),
        (0.2, mv(500, 500)),
        (0.9, mv(510, 510)),
    ]);
    assert_eq!(kinds(&s), ["click"]);
}

#[test]
fn pauses_inside_a_slow_drag_are_not_hovers() {
    let s = record(vec![
        (0.1, press(0, 0)),
        (0.2, mv(50, 0)),
        (0.9, mv(100, 0)),
        (1.6, mv(150, 0)),
        (1.7, release(150, 0)),
    ]);
    assert_eq!(kinds(&s), ["drag"]);
}

#[test]
fn a_short_key_press_is_a_tap_and_a_long_one_a_hold() {
    let s = record(vec![
        (0.1, key("a", true)),
        (0.15, key("a", false)),
        (0.2, key("w", true)),
        (0.8, key("w", false)),
    ]);
    assert_eq!(kinds(&s), ["key", "key"]);
    assert_eq!(keyof(&s[0]).mode, KeyMode::Tap);
    assert_eq!(keyof(&s[0]).keys, ["a"]);
    assert_eq!(keyof(&s[1]).mode, KeyMode::Hold);
    assert_eq!(keyof(&s[1]).hold_ms, 600.0);
}

#[test]
fn the_os_auto_repeat_is_one_step() {
    let s = record(vec![
        (0.1, key("d", true)),
        (0.4, key("d", true)),
        (0.45, key("d", true)),
        (0.9, key("d", false)),
    ]);
    assert_eq!(kinds(&s), ["key"]);
    assert_eq!(keyof(&s[0]).hold_ms, 800.0);
}

#[test]
fn a_modifier_held_alone_is_a_hold_and_a_short_tap_nothing() {
    let s = record(vec![
        (0.1, key("shift_l", true)),
        (0.6, key("shift_l", false)),
    ]);
    assert_eq!(kinds(&s), ["key"]);
    assert_eq!(keyof(&s[0]).keys, ["shift"]);
    assert_eq!(keyof(&s[0]).hold_ms, 500.0);
    let s = record(vec![(0.1, key("alt_l", true)), (0.2, key("alt_l", false))]);
    assert!(s.is_empty());
}

#[test]
fn a_modifier_with_a_key_is_one_combination() {
    let s = record(vec![
        (0.1, key("ctrl_l", true)),
        (0.2, key("c", true)),
        (0.25, key("c", false)),
        (0.9, key("ctrl_l", false)),
    ]);
    assert_eq!(kinds(&s), ["key"]);
    assert_eq!(keyof(&s[0]).keys, ["ctrl", "c"]);
}

#[test]
fn two_keys_held_together_are_one_step() {
    let s = record(vec![
        (0.10, key("w", true)),
        (0.12, key("a", true)),
        (1.00, key("w", false)),
        (1.02, key("a", false)),
    ]);
    assert_eq!(kinds(&s), ["key"]);
    assert_eq!(keyof(&s[0]).keys, ["w", "a"]);
    // The 20 ms sliver before the overlap joins the delay.
    assert!((s[0].delay_ms - 120.0).abs() < 1e-6, "{}", s[0].delay_ms);
}

#[test]
fn keys_held_one_after_the_other_stay_two_steps() {
    let s = record(vec![
        (0.1, key("w", true)),
        (0.6, key("w", false)),
        (0.7, key("a", true)),
        (1.2, key("a", false)),
    ]);
    assert_eq!(kinds(&s), ["key", "key"]);
    assert_eq!(keyof(&s[1]).keys, ["a"]);
}

#[test]
fn a_stop_key_ends_the_recording_and_is_not_recorded() {
    let mut r = Recorder::new(0.0);
    r.feed(key("a", true), 0.1);
    r.feed(key("a", false), 0.15);
    assert_eq!(r.feed(key("esc", true), 1.0), Flow::Stop);
    let s = r.finish(1.0);
    assert_eq!(kinds(&s), ["key"]);
    assert_eq!(keyof(&s[0]).keys, ["a"]);
    let mut r = Recorder::new(0.0);
    assert_eq!(r.feed(key("f8", true), 0.1), Flow::Stop);
    assert!(r.finish(0.1).is_empty());
}

#[test]
fn a_key_still_held_at_the_stop_keeps_its_hold() {
    let mut r = Recorder::new(0.0);
    r.feed(key("shift_l", true), 0.05);
    r.feed(key("w", true), 0.1);
    let s = r.finish(1.1);
    assert_eq!(kinds(&s), ["key"]);
    assert_eq!(keyof(&s[0]).keys, ["shift", "w"]);
    assert_eq!(keyof(&s[0]).hold_ms, 1000.0);
}

#[test]
fn the_click_on_stop_is_dropped() {
    let mut r = Recorder::new(0.0);
    r.feed(press(1, 1), 0.1);
    r.feed(release(1, 1), 0.15);
    r.feed(press(900, 900), 1.0);
    r.feed(release(900, 900), 1.05);
    let s = r.finish(1.1);
    assert_eq!(kinds(&s), ["click"]);
    assert_eq!(click(&s[0]).x, 1);
}

#[test]
fn a_long_pause_becomes_a_wait_and_the_time_is_kept() {
    let s = insert_gap_waits(record(vec![
        (0.2, key("a", true)),
        (0.25, key("a", false)),
        (0.75, key("b", true)),
        (0.8, key("b", false)),
        (1.2, key("c", true)),
        (1.25, key("c", false)),
    ]));
    // 500 ms exactly is a Wait; 400 ms stays the step's delay.
    assert_eq!(kinds(&s), ["key", "wait", "key", "key"]);
    let Kind::Wait(w) = &s[1].kind else {
        unreachable!()
    };
    assert_eq!(w.ms, 500.0);
    assert_eq!(s[2].delay_ms, 0.0);
    assert!((s[3].delay_ms - 400.0).abs() < 1e-6);
    let total: f64 = s
        .iter()
        .map(|st| match &st.kind {
            Kind::Wait(w) => w.ms + st.delay_ms,
            _ => st.delay_ms,
        })
        .sum();
    assert!((total - 1100.0).abs() < 1.0, "{total}");
}

#[test]
fn a_step_carries_its_pause_as_the_gap() {
    let s = Step {
        kind: Kind::Click(Click::default()),
        delay_ms: 123.0,
    };
    let Kind::Click(c) = s.into_kind() else {
        unreachable!()
    };
    assert_eq!(c.common.gap_ms, 123.0);
}
