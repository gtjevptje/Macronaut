// SPDX-License-Identifier: GPL-3.0-or-later
//! Scroll, drag, glide, modifiers and buttons, engine timing and replay
//! fidelity.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;
use common::*;
use macronaut_core::motion::{self, MIN_TRAVEL_MS, drag_path, travel_duration_ms, travel_path};
use macronaut_core::script::{
    Button, Click, Common, Direction, Drag, Key, KeyMode, Kind, Modifier, Move, Scroll, Wait,
};
use macronaut_engine::Settings;
use macronaut_engine::fakes::Call;

fn click_at(x: i32, y: i32, gap_ms: f64) -> Kind {
    Kind::Click(Click {
        x,
        y,
        common: Common {
            gap_ms,
            enabled: true,
        },
        ..Default::default()
    })
}
fn moves_before_down(r: &Rig) -> Vec<(i32, i32)> {
    r.calls()
        .into_iter()
        .take_while(|c| !matches!(c, Call::Down(_)))
        .filter_map(|c| match c {
            Call::Move(x, y) => Some((x, y)),
            _ => None,
        })
        .collect()
}
fn downs(r: &Rig) -> Vec<f64> {
    r.timed()
        .into_iter()
        .filter(|(_, c)| matches!(c, Call::Down(_)))
        .map(|(t, _)| t)
        .collect()
}

// ── scroll ───────────────────────────────────────────────────────────

// T125
#[test]
fn scroll_directions_use_one_sign_convention_end_to_end() {
    let mut r = rig();
    for d in [
        Direction::Up,
        Direction::Down,
        Direction::Left,
        Direction::Right,
    ] {
        r.run(Kind::Scroll(Scroll {
            direction: d,
            amount: 1,
            ..Default::default()
        }))
        .unwrap();
    }
    assert_eq!(
        r.calls(),
        vec![
            Call::Wheel(0, 1),
            Call::Wheel(0, -1),
            Call::Wheel(-1, 0),
            Call::Wheel(1, 0)
        ]
    );
}

// T126, T127
#[test]
fn a_scroll_sends_one_event_per_notch_paced_over_n_minus_one_periods() {
    let mut r = rig();
    r.run(Kind::Scroll(Scroll {
        amount: 5,
        speed_nps: 10.0,
        ..Default::default()
    }))
    .unwrap();
    let t: Vec<f64> = r.timed().into_iter().map(|(t, _)| t).collect();
    assert_eq!(t.len(), 5);
    approx(*t.last().unwrap(), 0.4);
    approx(r.clk.t(), 0.4);

    let mut r = rig();
    r.run(Kind::Scroll(Scroll {
        amount: 5,
        speed_nps: 10_000.0,
        ..Default::default()
    }))
    .unwrap();
    approx(r.clk.t(), 4.0 / 200.0); // clamped to 200 notches a second
    let mut r = rig();
    r.run(Kind::Scroll(Scroll {
        amount: 5,
        speed_nps: -3.0,
        ..Default::default()
    }))
    .unwrap();
    approx(r.clk.t(), 0.0); // never negative: a burst
    assert_eq!(r.calls().len(), 5);
}

// T128, T161
#[test]
fn a_scroll_at_a_position_moves_there_first_and_only_then_pays_a_budget() {
    let mut r = rig();
    r.run(Kind::Scroll(Scroll {
        at_cursor: false,
        x: 600,
        y: 0,
        amount: 1,
        ..Default::default()
    }))
    .unwrap();
    let c = r.calls();
    assert_eq!(c[c.len() - 2], Call::Move(600, 0));
    assert_eq!(c.last(), Some(&Call::Wheel(0, -1)));

    let mut r = rig();
    let s = Scroll {
        amount: 1,
        x: 600,
        common: Common {
            gap_ms: 300.0,
            enabled: true,
        },
        ..Default::default()
    };
    r.run(Kind::Scroll(s)).unwrap();
    approx(r.t_of(|c| matches!(c, Call::Wheel(..))), 0.3);
    assert!(!r.calls().iter().any(|c| matches!(c, Call::Move(..))));
}

// T129
#[test]
fn stop_cuts_a_long_scroll_within_one_notch() {
    let mut r = rig();
    r.stop_at(0.25);
    assert_eq!(
        r.run(Kind::Scroll(Scroll {
            amount: 1000,
            speed_nps: 10.0,
            ..Default::default()
        })),
        Ok(true)
    );
    assert_eq!(r.calls().len(), 3); // 0.0, 0.1, 0.2
}

// ── drag ─────────────────────────────────────────────────────────────

fn drag(to_x: i32, duration_ms: f64) -> Kind {
    Kind::Drag(Drag {
        to_x,
        duration_ms,
        ..Default::default()
    })
}

// T130, T131
#[test]
fn a_drag_presses_moves_through_every_point_and_releases() {
    let mut r = rig();
    r.run(drag(600, 400.0)).unwrap();
    let c = r.calls();
    let down = c
        .iter()
        .position(|c| *c == Call::Down(Button::Left))
        .unwrap();
    let up = c.iter().position(|c| *c == Call::Up(Button::Left)).unwrap();
    assert_eq!(up, c.len() - 1);
    let between: Vec<(i32, i32)> = c[down + 1..up]
        .iter()
        .map(|c| match c {
            Call::Move(x, y) => (*x, *y),
            other => panic!("{other:?} inside a drag"),
        })
        .collect();
    assert_eq!(
        between,
        drag_path((0, 0), (600, 0), 400.0),
        "every intermediate move, in order"
    );
}

// T132
#[test]
fn the_drag_move_count_is_derived_from_its_duration() {
    let mut r = rig();
    r.run(drag(600, 400.0)).unwrap();
    let n = r
        .calls()
        .iter()
        .skip_while(|c| !matches!(c, Call::Down(_)))
        .filter(|c| matches!(c, Call::Move(..)))
        .count();
    assert_eq!(n, 24);
}

// T313
#[test]
fn press_to_release_is_the_duration_plus_two_settles_in_real_time() {
    let mut r = rig_with(Settings {
        speed: 4.0,
        ..Settings::default()
    });
    r.run(drag(600, 340.0)).unwrap();
    let down = r.t_of(|c| matches!(c, Call::Down(_)));
    let up = r.t_of(|c| matches!(c, Call::Up(_)));
    approx(up - down, 0.5);
}

// T133
#[test]
fn stop_mid_drag_still_releases_the_button() {
    let mut r = rig();
    r.inp
        .stop_on(|c| *c == Call::Move(100, 0), r.e.stop_handle());
    assert_eq!(r.run(drag(600, 400.0)), Ok(true));
    assert_eq!(r.calls().last(), Some(&Call::Up(Button::Left)));
    assert!(r.e.held_button().is_none());
}

// T134
#[test]
fn a_backend_that_fails_mid_drag_still_releases_the_button() {
    let mut r = rig();
    r.inp.fail_on(|c| *c == Call::Move(100, 0));
    assert!(r.run(drag(600, 400.0)).is_err());
    assert_eq!(r.calls().last(), Some(&Call::Up(Button::Left)));
}

// T135 (single-threaded form: the panic release frees a held button first)
#[test]
fn the_panic_release_frees_the_mouse_before_the_keys() {
    let mut r = rig();
    r.run(Kind::Key(Key {
        keys: vec!["w".into()],
        mode: KeyMode::Down,
        ..Default::default()
    }))
    .unwrap();
    r.inp
        .stop_on(|c| *c == Call::Move(100, 0), r.e.stop_handle());
    r.inp.fail_on(|c| *c == Call::Up(Button::Left));
    let _ = r.run(drag(600, 400.0));
    assert!(
        r.e.held_button().is_none(),
        "a failed release is not retried forever"
    );
    r.inp.clear();
    r.e.release_all_held();
    assert_eq!(r.calls(), vec![ku("w")]);
}

// T311
#[test]
fn the_gap_before_a_drag_covers_its_arrival_settle() {
    let mut r = rig();
    r.inp.set_pos(Some((-600, 0)));
    let d = Drag {
        to_x: 600,
        duration_ms: 90.0,
        common: Common {
            gap_ms: 400.0,
            enabled: true,
        },
        ..Default::default()
    };
    r.run(Kind::Drag(d)).unwrap();
    approx(r.t_of(|c| matches!(c, Call::Down(_))), 0.4);
}

// T312, T314
#[test]
fn a_recorded_drag_replays_in_the_time_it_was_drawn() {
    let mut r = rig();
    r.inp.set_pos(Some((200, 200)));
    let d = Drag {
        x: 400,
        y: 400,
        to_x: 900,
        to_y: 700,
        duration_ms: 250.0 - 2.0 * motion::DRAG_SETTLE_MS,
        common: Common {
            gap_ms: 150.0,
            enabled: true,
        },
        ..Default::default()
    };
    r.run(Kind::Drag(d)).unwrap();
    approx(r.clk.t(), 0.4);
}

// ── glide ────────────────────────────────────────────────────────────

// T149, T150
#[test]
fn a_click_travels_to_its_target_and_wobbles_without_being_asked() {
    let mut r = rig();
    r.run(click_at(900, 300, 0.0)).unwrap();
    let path = moves_before_down(&r);
    assert!(path.len() > 2, "a glide, not a jump");
    assert_eq!(*path.last().unwrap(), (900, 300));
    let clean = travel_path((0.0, 0.0), (900.0, 300.0), None, None, false);
    assert_eq!(path.len(), clean.len());
    assert_ne!(path, clean, "the live engine always passes a wobble");
}

// T151
#[test]
fn a_move_step_travels_too() {
    let mut r = rig();
    r.run(Kind::Move(Move {
        x: 900,
        y: 0,
        ..Default::default()
    }))
    .unwrap();
    assert!(r.calls().len() > 2);
    assert_eq!(r.inp.pos(), Some((900, 0)));
}

// T152
#[test]
fn turning_smooth_movement_off_restores_the_single_jump() {
    let mut r = rig_with(no_smooth());
    r.run(click_at(900, 300, 0.0)).unwrap();
    assert_eq!(
        r.calls(),
        vec![
            Call::Move(900, 300),
            Call::Down(Button::Left),
            Call::Up(Button::Left)
        ]
    );
}

// T153
#[test]
fn stop_lands_mid_glide_and_nothing_is_clicked_at_the_far_end() {
    let mut r = rig();
    r.stop_at(0.1);
    assert_eq!(r.run(click_at(1500, 0, 0.0)), Ok(true));
    assert!(!r.calls().iter().any(|c| matches!(c, Call::Down(_))));
    assert_ne!(r.inp.pos(), Some((1500, 0)));
}

#[test]
fn a_hold_click_keeps_the_button_down_for_hold_ms_and_releases_on_stop() {
    let mut r = rig_with(no_smooth());
    r.run(Kind::Click(Click {
        hold: true,
        hold_ms: 250.0,
        ..Default::default()
    }))
    .unwrap();
    approx(
        r.t_of(|c| matches!(c, Call::Up(_))) - r.t_of(|c| matches!(c, Call::Down(_))),
        0.25,
    );
    let mut r = rig_with(no_smooth());
    r.stop_at(0.1);
    r.run(Kind::Click(Click {
        hold: true,
        hold_ms: 60_000.0,
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(r.calls().last(), Some(&Call::Up(Button::Left)));
}

#[test]
fn a_double_click_is_two_back_to_back_pairs() {
    let mut r = rig_with(no_smooth());
    r.run(Kind::Click(Click {
        clicks: 2,
        button: Button::Right,
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(
        r.calls()[1..],
        [
            Call::Down(Button::Right),
            Call::Up(Button::Right),
            Call::Down(Button::Right),
            Call::Up(Button::Right)
        ]
    );
}

// T157, T306
#[test]
fn the_travel_budget_is_what_the_glide_actually_costs() {
    let mut r = rig();
    r.run(click_at(600, 0, 1000.0)).unwrap();
    let glide = travel_duration_ms(600.0, None) / 1000.0;
    let first_move = r.t_of(|c| matches!(c, Call::Move(..)));
    let down = r.t_of(|c| matches!(c, Call::Down(_)));
    approx(down, 1.0);
    // The pause is spent first; the glide fills the end of the gap.
    let per = glide / moves_before_down(&r).len() as f64;
    approx(first_move, 1.0 - glide + per);
}

// T159, T302, T305
#[test]
fn a_glide_longer_than_the_gap_is_compressed_into_it() {
    let mut r = rig();
    r.run(click_at(1500, 0, 180.0)).unwrap();
    approx(r.t_of(|c| matches!(c, Call::Down(_))), 0.18);
}

// T301
#[test]
fn a_glide_is_not_slowed_down_by_a_gap_it_already_fits_in() {
    let mut r = rig();
    r.run(click_at(300, 0, 0.0)).unwrap();
    approx(r.clk.t(), travel_duration_ms(300.0, None) / 1000.0);
}

// T303, T320
#[test]
fn a_gap_too_short_to_move_in_still_gets_the_floor_glide() {
    let mut r = rig();
    r.run(click_at(1500, 0, 5.0)).unwrap();
    approx(r.clk.t(), MIN_TRAVEL_MS / 1000.0);
    assert!(
        moves_before_down(&r).len() > 2,
        "same journey, walked faster"
    );
}

// T160
#[test]
fn only_the_steps_that_move_the_pointer_pay_a_budget() {
    let mut r = rig();
    r.inp.set_pos(Some((-1500, 0)));
    let k = Key {
        keys: vec!["a".into()],
        common: Common {
            gap_ms: 100.0,
            enabled: true,
        },
        ..Default::default()
    };
    r.run(Kind::Key(k)).unwrap();
    approx(r.t_of(|c| *c == kd("a")), 0.1);
}

// T162, T310
#[test]
fn a_hop_inside_the_snap_distance_costs_nothing_and_is_one_move() {
    let mut r = rig();
    r.inp.set_pos(Some((2, 2)));
    r.run(click_at(4, 4, 200.0)).unwrap();
    assert_eq!(moves_before_down(&r), vec![(4, 4)]);
    approx(r.t_of(|c| matches!(c, Call::Down(_))), 0.2);
}

// T163
#[test]
fn with_smooth_movement_off_the_recorded_gap_is_the_whole_gap() {
    let mut r = rig_with(no_smooth());
    r.run(click_at(1500, 0, 200.0)).unwrap();
    approx(r.t_of(|c| matches!(c, Call::Down(_))), 0.2);
}

// T164
#[test]
fn the_budget_survives_a_backend_that_cannot_say_where_the_pointer_is() {
    let mut r = rig();
    r.inp.set_pos(None);
    r.run(click_at(1500, 0, 200.0)).unwrap();
    assert_eq!(moves_before_down(&r), vec![(1500, 0)]);
    approx(r.t_of(|c| matches!(c, Call::Down(_))), 0.2);
}

// T307, T308
#[test]
fn a_recording_replays_in_the_time_it_took_with_its_rhythm() {
    let mut r = rig();
    let spots = [
        (200, 200),
        (900, 700),
        (300, 250),
        (1200, 500),
        (400, 800),
        (1000, 300),
        (0, 0),
        (1500, 900),
        (5, 5),
        (700, 40),
    ];
    for (x, y) in spots {
        r.run(click_at(x, y, 180.0)).unwrap();
    }
    let d = downs(&r);
    assert_eq!(d.len(), 10);
    for (i, t) in d.iter().enumerate() {
        near(*t, 0.18 * (i + 1) as f64, 0.010);
    }
    near(r.clk.t(), 1.8, 0.010);
}

// T319
#[test]
fn playing_a_recording_faster_actually_plays_it_faster() {
    for speed in [2.0, 4.0] {
        let mut r = rig_with(Settings {
            speed,
            ..Settings::default()
        });
        for (x, y) in [(200, 200), (900, 700), (300, 250), (1200, 500)] {
            r.run(click_at(x, y, 180.0)).unwrap();
        }
        let ideal = 4.0 * 0.18 / speed;
        let floor = 4.0 * MIN_TRAVEL_MS / 1000.0;
        near(r.clk.t(), ideal.max(floor), 0.010);
    }
}

// ── modifiers (7.11, 7.15) ───────────────────────────────────────────

fn ctrl_click(mods: Vec<Modifier>, gap_ms: f64) -> Kind {
    Kind::Click(Click {
        mods,
        common: Common {
            gap_ms,
            enabled: true,
        },
        ..Default::default()
    })
}

// T186
#[test]
fn the_modifier_is_down_before_the_button_and_up_after() {
    let mut r = rig();
    r.run(ctrl_click(vec![Modifier::Ctrl], 0.0)).unwrap();
    let c: Vec<Call> = r
        .calls()
        .into_iter()
        .filter(|c| !matches!(c, Call::Move(..)))
        .collect();
    assert_eq!(
        c,
        vec![
            kd("ctrl"),
            Call::Down(Button::Left),
            Call::Up(Button::Left),
            ku("ctrl")
        ]
    );
}

// T179, T185
#[test]
fn two_modifiers_go_down_in_canonical_order() {
    let mut r = rig_with(no_smooth());
    r.run(ctrl_click(
        vec![Modifier::Shift, Modifier::Ctrl, Modifier::Shift],
        0.0,
    ))
    .unwrap();
    assert_eq!(
        r.keys(),
        vec![kd("ctrl"), kd("shift"), ku("shift"), ku("ctrl")]
    );
}

// T187
#[test]
fn a_plain_click_touches_no_keys() {
    let mut r = rig();
    r.run(click_at(10, 10, 0.0)).unwrap();
    assert!(r.keys().is_empty());
}

// T188
#[test]
fn the_modifier_comes_back_up_even_when_the_step_fails() {
    let mut r = rig_with(no_smooth());
    r.inp.fail_on(|c| matches!(c, Call::Down(_)));
    assert!(r.run(ctrl_click(vec![Modifier::Alt], 0.0)).is_err());
    assert_eq!(r.keys(), vec![kd("alt"), ku("alt")]);
    assert!(r.e.held().is_empty());
}

// T189, T316
#[test]
fn a_modifier_the_flow_was_already_holding_is_left_alone_and_costs_nothing() {
    let mut r = rig_with(no_smooth());
    r.run_id(
        "hold",
        Kind::Key(Key {
            keys: vec!["ctrl".into()],
            mode: KeyMode::Down,
            ..Default::default()
        }),
    )
    .unwrap();
    r.inp.clear();
    let t0 = r.clk.t();
    r.run(ctrl_click(vec![Modifier::Ctrl], 300.0)).unwrap();
    assert!(
        r.keys().is_empty(),
        "ctrl stays down for the node that holds it"
    );
    assert_eq!(r.e.held(), &[("ctrl".to_string(), "hold".to_string())]);
    approx(r.t_of(|c| matches!(c, Call::Down(_))) - t0, 0.3);
}

// T190
#[test]
fn a_scroll_and_a_drag_get_their_modifiers_too() {
    let mut r = rig_with(no_smooth());
    r.run(Kind::Scroll(Scroll {
        amount: 1,
        mods: vec![Modifier::Shift],
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(
        r.calls(),
        vec![kd("shift"), Call::Wheel(0, -1), ku("shift")]
    );
    let mut r = rig_with(no_smooth());
    r.run(Kind::Drag(Drag {
        to_x: 100,
        mods: vec![Modifier::Alt],
        ..Default::default()
    }))
    .unwrap();
    let c = r.calls();
    assert_eq!(c.first(), Some(&kd("alt")));
    assert_eq!(c.last(), Some(&ku("alt")));
}

// T195
#[test]
fn a_side_button_click_reaches_the_backend() {
    let mut r = rig_with(no_smooth());
    r.run(Kind::Click(Click {
        button: Button::X2,
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(
        r.calls()[1..],
        [Call::Down(Button::X2), Call::Up(Button::X2)]
    );
}

// T315
#[test]
fn a_recorded_modifier_click_does_not_land_late() {
    for mods in [vec![Modifier::Ctrl], vec![Modifier::Ctrl, Modifier::Shift]] {
        let mut r = rig();
        r.run(ctrl_click(mods, 300.0)).unwrap();
        approx(r.t_of(|c| matches!(c, Call::Down(_))), 0.3);
    }
}

// T318
#[test]
fn the_modifier_budget_is_charged_with_smooth_movement_off() {
    let mut r = rig_with(no_smooth());
    r.run(ctrl_click(vec![Modifier::Ctrl], 300.0)).unwrap();
    approx(r.t_of(|c| *c == kd("ctrl")), 0.24);
    approx(r.t_of(|c| matches!(c, Call::Down(_))), 0.3);
}

// ── engine timing (7.14) ─────────────────────────────────────────────

fn wait(ms: f64) -> Kind {
    Kind::Wait(Wait {
        ms,
        ..Default::default()
    })
}

// T297, T298
#[test]
fn a_wait_lands_where_it_was_asked_to_and_wakes_every_ten_ms() {
    for ms in [5.0, 20.0, 50.0, 100.0] {
        let mut r = rig();
        r.run(wait(ms)).unwrap();
        approx(r.clk.t(), ms / 1000.0);
        assert!(r.clk.sleeps().iter().all(|s| *s <= 0.010 + 1e-12));
    }
}

#[test]
fn a_wait_is_not_scaled_by_the_run_speed() {
    let mut r = rig_with(Settings {
        speed: 4.0,
        ..Settings::default()
    });
    r.run(wait(200.0)).unwrap();
    approx(r.clk.t(), 0.2);
}

// T299
#[test]
fn stop_still_cuts_a_long_wait_short() {
    let mut r = rig();
    r.stop_at(0.25);
    assert_eq!(r.run(wait(3_600_000.0)), Ok(true));
    near(r.clk.t(), 0.25, 0.010);
}

// T300
#[test]
fn a_negative_or_zero_wait_returns_at_once() {
    let mut r = rig();
    r.run(wait(0.0)).unwrap();
    r.run(wait(-50.0)).unwrap();
    assert!(r.clk.sleeps().is_empty());
}

#[test]
fn the_gap_is_scaled_by_speed() {
    let mut r = rig_with(Settings {
        speed: 2.0,
        ..no_smooth()
    });
    r.run(Kind::Key(Key {
        keys: vec!["a".into()],
        common: Common {
            gap_ms: 300.0,
            enabled: true,
        },
        ..Default::default()
    }))
    .unwrap();
    approx(r.t_of(|c| *c == kd("a")), 0.15);
}

#[test]
fn a_disabled_step_succeeds_at_once_and_does_nothing() {
    let mut r = rig();
    let k = Key {
        keys: vec!["a".into()],
        common: Common {
            gap_ms: 500.0,
            enabled: false,
        },
        ..Default::default()
    };
    assert_eq!(r.run(Kind::Key(k)), Ok(true));
    assert!(r.calls().is_empty());
    approx(r.clk.t(), 0.0);
}

#[test]
fn a_stop_during_the_gap_skips_the_step_and_is_not_a_failure() {
    let mut r = rig();
    r.stop_at(0.1);
    assert_eq!(r.run(click_at(0, 0, 500.0)), Ok(true));
    assert!(r.calls().is_empty());
}
