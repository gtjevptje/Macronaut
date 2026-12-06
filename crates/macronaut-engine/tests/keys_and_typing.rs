// SPDX-License-Identifier: GPL-3.0-or-later
//! Keys, holds, repeat, typing and the blacklist.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;
use common::*;
use macronaut_core::script::{Key, KeyMode, KeyPositions, Kind, SendAs, TypeText};
use macronaut_core::value::Value;
use macronaut_engine::Settings;
use macronaut_engine::fakes::Call;

fn key(keys: &[&str], mode: KeyMode, hold_ms: f64, repeat: u32) -> Kind {
    Kind::Key(Key {
        keys: keys.iter().map(|k| k.to_string()).collect(),
        mode,
        hold_ms,
        repeat,
        ..Default::default()
    })
}
fn text(t: &str) -> TypeText {
    TypeText {
        text: t.into(),
        ..Default::default()
    }
}
fn typed(r: &Rig) -> Vec<(String, macronaut_engine::TypeOpts)> {
    r.calls()
        .into_iter()
        .filter_map(|c| match c {
            Call::Type(t, o) => Some((t, o)),
            _ => None,
        })
        .collect()
}

// T94
#[test]
fn key_hold_ms_presses_sleeps_then_releases() {
    let mut r = rig();
    assert_eq!(r.run(key(&["w"], KeyMode::Hold, 500.0, 1)), Ok(true));
    assert_eq!(r.keys(), vec![kd("w"), ku("w")]);
    approx(r.t_of(|c| *c == ku("w")) - r.t_of(|c| *c == kd("w")), 0.5);
}

// T95
#[test]
fn a_tap_holds_the_key_for_key_hold_ms() {
    let mut r = rig_with(Settings {
        key_hold_ms: 20.0,
        ..Settings::default()
    });
    r.run(key(&["w"], KeyMode::Tap, 0.0, 1)).unwrap();
    approx(r.t_of(|c| *c == ku("w")), 0.020);
}

// T96
#[test]
fn combo_hold_releases_all_keys_in_reverse_order() {
    let mut r = rig();
    r.run(key(&["ctrl", "shift", "a"], KeyMode::Hold, 300.0, 1))
        .unwrap();
    assert_eq!(
        r.keys(),
        vec![
            kd("ctrl"),
            kd("shift"),
            kd("a"),
            ku("a"),
            ku("shift"),
            ku("ctrl")
        ]
    );
    approx(r.t_of(|c| *c == kd("shift")), 0.06);
    approx(r.t_of(|c| *c == kd("a")), 0.12);
    approx(r.t_of(|c| *c == ku("a")), 0.42);
}

// T97 (the Rust form: the backend failing mid-combo instead of sleep raising)
#[test]
fn a_combo_releases_what_it_pressed_when_the_backend_fails_mid_way() {
    let mut r = rig();
    r.inp.fail_on(|c| *c == kd("a"));
    assert!(
        r.run(key(&["ctrl", "shift", "a"], KeyMode::Hold, 300.0, 1))
            .is_err()
    );
    assert_eq!(
        r.keys(),
        vec![kd("ctrl"), kd("shift"), ku("shift"), ku("ctrl")]
    );
}

// T98
#[test]
fn key_hold_releases_when_stopped_mid_hold_and_stop_is_not_a_failure() {
    let mut r = rig();
    r.stop_at(1.0);
    assert_eq!(r.run(key(&["w"], KeyMode::Hold, 5000.0, 1)), Ok(true));
    assert_eq!(r.keys(), vec![kd("w"), ku("w")]);
    near(r.t_of(|c| *c == ku("w")), 1.0, 0.0100001);
}

// T99 (v3 form: mode Hold with hold_ms 0 is a tap; inference lives in convert)
#[test]
fn a_hold_without_a_hold_time_is_a_tap() {
    let mut r = rig();
    r.run(key(&["w"], KeyMode::Hold, 0.0, 1)).unwrap();
    approx(r.t_of(|c| *c == ku("w")), 0.06);
}

// T100
#[test]
fn hold_down_presses_and_does_not_release() {
    let mut r = rig();
    r.run(key(&["w"], KeyMode::Down, 0.0, 1)).unwrap();
    assert_eq!(r.keys(), vec![kd("w")]);
    assert_eq!(r.e.held(), &[("w".to_string(), "n2".to_string())]);
}

// T101
#[test]
fn hold_down_of_two_keys_leaves_both_down() {
    let mut r = rig();
    r.run(key(&["w", "Shift"], KeyMode::Down, 0.0, 1)).unwrap();
    assert_eq!(r.keys(), vec![kd("w"), kd("shift")]);
    assert_eq!(r.e.held().len(), 2);
}

// T102
#[test]
fn holding_a_key_that_is_already_down_does_not_press_it_twice() {
    let mut r = rig();
    r.run(key(&["w"], KeyMode::Down, 0.0, 1)).unwrap();
    r.run(key(&["W"], KeyMode::Down, 0.0, 1)).unwrap();
    assert_eq!(r.keys(), vec![kd("w")]);
    assert_eq!(
        r.held_log.lock().unwrap().len(),
        1,
        "held_changed only when the set changes"
    );
}

// T103
#[test]
fn release_takes_only_the_named_key_back_up() {
    let mut r = rig();
    r.run(key(&["w", "a"], KeyMode::Down, 0.0, 1)).unwrap();
    r.inp.clear();
    r.run(key(&["w"], KeyMode::Up, 0.0, 1)).unwrap();
    assert_eq!(r.keys(), vec![ku("w")]);
    assert_eq!(r.e.held(), &[("a".to_string(), "n2".to_string())]);
}

#[test]
fn releasing_a_key_that_is_not_held_still_releases_it() {
    let mut r = rig();
    r.run(key(&["q"], KeyMode::Up, 0.0, 1)).unwrap();
    assert_eq!(r.keys(), vec![ku("q")]);
}

// T104
#[test]
fn release_with_no_keys_frees_everything_in_reverse_order() {
    let mut r = rig();
    r.run(key(&["w", "a", "shift"], KeyMode::Down, 0.0, 1))
        .unwrap();
    r.inp.clear();
    r.run(key(&[], KeyMode::Up, 0.0, 1)).unwrap();
    assert_eq!(r.keys(), vec![ku("shift"), ku("a"), ku("w")]);
    assert!(r.e.held().is_empty());
}

// T105
#[test]
fn a_run_that_ends_with_keys_still_down_releases_them_and_says_so() {
    let mut r = rig();
    r.run(key(&["w", "a"], KeyMode::Down, 0.0, 1)).unwrap();
    r.inp.clear();
    r.e.end_run();
    assert_eq!(r.keys(), vec![ku("a"), ku("w")]);
    assert_eq!(
        r.warnings(),
        vec!["run ended with keys still held — released: a, w".to_string()]
    );
    r.e.end_run();
    assert_eq!(r.warnings().len(), 1, "nothing held, nothing said");
}

// T106 (single-threaded form: the panic release frees keys in reverse order)
#[test]
fn the_panic_release_frees_keys_newest_first() {
    let mut r = rig();
    r.run(key(&["w", "a"], KeyMode::Down, 0.0, 1)).unwrap();
    r.inp.clear();
    assert_eq!(
        r.e.release_all_held(),
        vec!["a".to_string(), "w".to_string()]
    );
    assert_eq!(r.keys(), vec![ku("a"), ku("w")]);
}

#[test]
fn dropping_the_engine_mid_run_lets_go_of_the_keys() {
    let mut r = rig();
    r.run(key(&["w"], KeyMode::Down, 0.0, 1)).unwrap();
    let inp = r.inp.clone();
    drop(r);
    assert_eq!(inp.just_calls().last(), Some(&ku("w")));
}

// T107
#[test]
fn repeat_repeats_at_one_over_two_key_holds() {
    let mut r = rig_with(Settings {
        key_hold_ms: 20.0,
        ..Settings::default()
    });
    r.run(key(&["e"], KeyMode::Tap, 0.0, 5)).unwrap();
    let downs: Vec<f64> = r
        .timed()
        .into_iter()
        .filter(|(_, c)| *c == kd("e"))
        .map(|(t, _)| t)
        .collect();
    assert_eq!(downs.len(), 5);
    for w in downs.windows(2) {
        approx(w[1] - w[0], 0.040); // 25 presses a second at 20 ms
    }
    let ups = r.calls().iter().filter(|c| **c == ku("e")).count();
    assert_eq!(ups, 5);
}

// T108
#[test]
fn repeat_stops_when_the_run_is_stopped() {
    let mut r = rig();
    r.stop_at(0.5);
    assert_eq!(r.run(key(&["e"], KeyMode::Tap, 0.0, 1_000_000)), Ok(true));
    let downs = r.calls().iter().filter(|c| **c == kd("e")).count();
    let ups = r.calls().iter().filter(|c| **c == ku("e")).count();
    assert!(downs > 0 && downs < 10, "{downs}");
    assert_eq!(downs, ups);
}

// T109
#[test]
fn the_engine_announces_which_node_is_holding_which_key() {
    let mut r = rig();
    r.run_id("n7", key(&["w"], KeyMode::Down, 0.0, 1)).unwrap();
    r.run_id("n8", key(&["w"], KeyMode::Up, 0.0, 1)).unwrap();
    let log = r.held_log.lock().unwrap().clone();
    assert_eq!(log, vec![vec![("w".to_string(), "n7".to_string())], vec![]]);
}

#[test]
fn an_unparseable_key_name_is_skipped_and_the_rest_still_runs() {
    let mut r = rig();
    r.inp.set_unknown("f13");
    assert_eq!(
        r.run(key(&["nonsense", "f13", "a"], KeyMode::Tap, 0.0, 1)),
        Ok(true)
    );
    assert_eq!(r.keys(), vec![kd("a"), ku("a")]);
    assert_eq!(r.run(key(&["", "zzz"], KeyMode::Down, 0.0, 1)), Ok(true));
    assert!(r.e.held().is_empty());
}

#[test]
fn a_key_step_with_no_keys_does_nothing_and_succeeds() {
    let mut r = rig();
    assert_eq!(r.run(key(&[], KeyMode::Tap, 0.0, 3)), Ok(true));
    assert!(r.keys().is_empty());
}

// ── typing (7.6) ─────────────────────────────────────────────────────

#[test]
fn typing_is_one_backend_call_per_step_never_per_character() {
    let mut r = rig();
    r.run(Kind::Type(text("hello, world"))).unwrap();
    let t = typed(&r);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].0, "hello, world");
    assert_eq!(r.calls().len(), 1, "no key events of its own");
}

#[test]
fn typing_substitutes_variables_first() {
    let mut r = rig();
    r.vars.insert("name".into(), Value::Text("Ada".into()));
    r.vars.insert("n".into(), Value::Int(3));
    r.run(Kind::Type(text("hi {name} x{n}"))).unwrap();
    assert_eq!(typed(&r)[0].0, "hi Ada x3");
}

// T114
#[test]
fn a_steps_key_positions_reach_the_backend_and_default_follows_the_setting() {
    let mut r = rig_with(Settings {
        type_key_positions: KeyPositions::Us,
        ..Settings::default()
    });
    r.run(Kind::Type(TypeText {
        key_positions: KeyPositions::Layout,
        ..text("a")
    }))
    .unwrap();
    r.run(Kind::Type(text("b"))).unwrap();
    let t = typed(&r);
    assert_eq!(t[0].1.key_positions, KeyPositions::Layout);
    assert_eq!(t[1].1.key_positions, KeyPositions::Us);
}

// T119, T121, T122
#[test]
fn send_as_is_carried_from_the_step_to_the_backend_at_every_speed() {
    for speed in [0.1, 1.0, 2.0, 50.0] {
        let mut r = rig_with(Settings {
            speed,
            ..Settings::default()
        });
        r.inp.set_default_send_as(SendAs::Keys);
        r.run(Kind::Type(TypeText {
            send_as: SendAs::Chars,
            ..text("a")
        }))
        .unwrap();
        r.run(Kind::Type(TypeText {
            send_as: SendAs::Keys,
            speed_cps: 20.0,
            ..text("a")
        }))
        .unwrap();
        r.run(Kind::Type(text("a"))).unwrap();
        let t = typed(&r);
        assert_eq!(t[0].1.send_as, SendAs::Chars, "speed {speed}");
        assert_eq!(t[1].1.send_as, SendAs::Keys, "speed {speed}");
        assert_eq!(
            t[2].1.send_as,
            SendAs::Keys,
            "auto is the backend's default"
        );
    }
}

#[test]
fn the_typing_rate_is_scaled_by_the_run_speed_and_zero_is_the_safe_pace() {
    let mut r = rig_with(Settings {
        speed: 2.0,
        ..Settings::default()
    });
    r.run(Kind::Type(TypeText {
        speed_cps: 20.0,
        ..text("a")
    }))
    .unwrap();
    r.run(Kind::Type(TypeText {
        speed_cps: 0.0,
        ..text("a")
    }))
    .unwrap();
    r.run(Kind::Type(TypeText {
        speed_cps: f64::NAN,
        ..text("a")
    }))
    .unwrap();
    let t = typed(&r);
    approx(t[0].1.cps.unwrap(), 40.0);
    assert_eq!(t[1].1.cps, None);
    assert_eq!(t[2].1.cps, None);
}

#[test]
fn the_shift_for_capitals_setting_reaches_the_backend() {
    let mut r = rig_with(Settings {
        type_shift_for_capitals: true,
        ..Settings::default()
    });
    r.run(Kind::Type(text("A"))).unwrap();
    assert!(typed(&r)[0].1.shift_for_capitals);
}

// ── blacklist (7.12) ─────────────────────────────────────────────────

fn bl(list: &[&str]) -> Rig {
    rig_with(Settings {
        blacklist: list.iter().map(|s| s.to_string()).collect(),
        ..Settings::default()
    })
}

// T199
#[test]
fn a_blacklisted_key_is_never_pressed() {
    let mut r = bl(&["f4"]);
    assert_eq!(r.run(key(&["f4"], KeyMode::Tap, 0.0, 1)), Ok(true));
    assert!(r.keys().is_empty());
}

// T200
#[test]
fn blocking_is_case_insensitive() {
    let mut r = bl(&["F4"]);
    r.run(key(&["f4"], KeyMode::Tap, 0.0, 1)).unwrap();
    let mut r2 = bl(&["f4"]);
    r2.run(key(&["F4"], KeyMode::Tap, 0.0, 1)).unwrap();
    assert!(r.keys().is_empty() && r2.keys().is_empty());
}

// T201
#[test]
fn one_blocked_key_stops_the_whole_combo() {
    let mut r = bl(&["f4"]);
    r.run(key(&["alt", "f4"], KeyMode::Tap, 0.0, 1)).unwrap();
    assert!(r.keys().is_empty(), "alt must never go down for alt+f4");
}

// T202, T203
#[test]
fn keys_not_on_the_list_and_an_empty_list_still_work() {
    let mut r = bl(&["f4"]);
    r.run(key(&["a"], KeyMode::Tap, 0.0, 1)).unwrap();
    assert_eq!(r.keys(), vec![kd("a"), ku("a")]);
    let mut r = bl(&[]);
    r.run(key(&["f4"], KeyMode::Tap, 0.0, 1)).unwrap();
    assert_eq!(r.keys(), vec![kd("f4"), ku("f4")]);
}

// T204
#[test]
fn a_held_key_cannot_be_blacklisted_into_staying_down() {
    let mut r = bl(&["w"]);
    r.run(key(&["w"], KeyMode::Down, 0.0, 1)).unwrap();
    assert!(r.keys().is_empty() && r.e.held().is_empty());
}

// T205
#[test]
fn a_blocked_character_is_filtered_out_of_typed_text() {
    let mut r = bl(&["a"]);
    r.run(Kind::Type(text("BAnana"))).unwrap();
    assert_eq!(typed(&r)[0].0, "Bnn");
}

// T206
#[test]
fn text_with_nothing_blocked_is_untouched() {
    let mut r = bl(&["q"]);
    r.run(Kind::Type(text("Hello!"))).unwrap();
    assert_eq!(typed(&r)[0].0, "Hello!");
}

#[test]
fn blacklisting_does_not_touch_pointer_modifiers() {
    use macronaut_core::script::{Click, Modifier};
    let mut r = rig_with(Settings {
        blacklist: vec!["ctrl".into()],
        smooth_mouse: false,
        ..Settings::default()
    });
    r.run(Kind::Click(Click {
        mods: vec![Modifier::Ctrl],
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(r.keys(), vec![kd("ctrl"), ku("ctrl")]);
}
