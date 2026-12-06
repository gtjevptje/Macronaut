// SPDX-License-Identifier: GPL-3.0-or-later
use std::cell::Cell;

use macronaut_engine::fakes::FakeClock;

use super::*;
use crate::platform::FakeOs;

fn backend(route: KeyRoute) -> (SendInputBackend<FakeOs, FakeClock>, FakeClock) {
    let clock = FakeClock::new();
    (
        SendInputBackend::new(FakeOs::us_layout(), clock.clone(), route),
        clock,
    )
}

fn opts(send_as: SendAs, cps: Option<f64>) -> TypeOpts {
    TypeOpts {
        cps,
        send_as,
        key_positions: KeyPositions::Layout,
        shift_for_capitals: false,
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn timing_matches_the_spec() {
    assert_eq!(key_timing(None), Timing::SAFE);
    assert_eq!(key_timing(Some(0.0)), Timing::SAFE);
    assert_eq!(key_timing(Some(10.0)), Timing::SAFE);
    let t = key_timing(Some(200.0));
    assert!(
        close(t.hold, 0.020 / 6.0) && close(t.gap, 0.010 / 6.0) && close(t.settle, 0.020 / 6.0)
    );
    // Above the cap, the cap.
    assert_eq!(key_timing(Some(1000.0)), key_timing(Some(200.0)));
    // A slow rate stretches the gap, not the hold.
    let slow = type_timing(Some(5.0));
    assert!(close(slow.hold, 0.020) && close(slow.gap, 0.180));
    assert_eq!(type_timing(None), Timing::SAFE);
}

#[test]
fn absolute_moves_span_the_virtual_desktop() {
    let vs = VirtualScreen {
        x: -1920,
        y: 0,
        w: 3840,
        h: 1080,
    };
    assert_eq!(normalise(-1920, 0, vs), (0, 0));
    assert_eq!(normalise(1919, 1079, vs), (65535, 65535));
    assert_eq!(normalise(0, 540, vs), (32776, 32798));
    // Clamped off the edges.
    assert_eq!(normalise(-5000, 5000, vs), (0, 65535));
    // A degenerate desktop maps everything to 0.
    let tiny = VirtualScreen {
        x: 0,
        y: 0,
        w: 1,
        h: 0,
    };
    assert_eq!(normalise(10, 10, tiny), (0, 0));
    assert_eq!(
        move_event(0, 0, vs),
        Event::Mouse {
            dx: 32776,
            dy: 0,
            data: 0,
            flags: 0x0001 | 0x8000 | 0x4000
        }
    );
}

#[test]
fn buttons_and_wheel_records() {
    assert_eq!(
        button_event(Button::X2, true),
        Event::Mouse {
            dx: 0,
            dy: 0,
            data: 2,
            flags: 0x80
        }
    );
    assert_eq!(
        button_event(Button::Right, false),
        Event::Mouse {
            dx: 0,
            dy: 0,
            data: 0,
            flags: 0x10
        }
    );
    let down = wheel_events(0, -2);
    assert_eq!(down.len(), 2);
    assert_eq!(
        down[0],
        Event::Mouse {
            dx: 0,
            dy: 0,
            data: 0xFFFF_FF88,
            flags: 0x800
        }
    );
    assert_eq!(
        wheel_events(1, 0),
        vec![Event::Mouse {
            dx: 0,
            dy: 0,
            data: 120,
            flags: 0x1000
        }]
    );
    assert!(wheel_events(0, 0).is_empty());
}

#[test]
fn wheel_sends_one_call_per_notch() {
    let (mut b, _) = backend(KeyRoute::Scancodes);
    b.wheel(0, 3).unwrap();
    assert_eq!(b.os().calls.len(), 3);
}

#[test]
fn scancode_route_presses_by_position() {
    let (mut b, _) = backend(KeyRoute::Scancodes);
    b.key_down("W").unwrap();
    b.key_up("w").unwrap();
    b.key_down("up").unwrap();
    assert_eq!(
        b.os().events(),
        vec![
            Event::Key {
                vk: 0,
                scan: 0x11,
                flags: KEY_SCANCODE
            },
            Event::Key {
                vk: 0,
                scan: 0x11,
                flags: KEY_SCANCODE | KEY_UP
            },
            Event::Key {
                vk: 0,
                scan: 0x48,
                flags: KEY_SCANCODE | KEY_EXTENDED
            },
        ]
    );
}

#[test]
fn layout_translation_sends_the_physical_key() {
    // AZERTY: the character z sits on the QWERTY w key.
    let (mut b, _) = backend(KeyRoute::Scancodes);
    let mut os = FakeOs::default();
    os.layout.push((
        'z',
        LayoutKey {
            vk: 0x5A,
            scan: 0x11,
            shift: false,
            ctrl: false,
            alt: false,
        },
    ));
    b.os = os;
    assert_eq!(b.translate_name("z"), "w");
    assert_eq!(b.translate_name("enter"), "enter");
    b.key_down("z").unwrap();
    assert_eq!(
        b.os().events(),
        vec![Event::Key {
            vk: 0,
            scan: 0x11,
            flags: KEY_SCANCODE
        }]
    );
}

#[test]
fn keys_outside_the_scancode_table_go_by_virtual_key() {
    let (mut b, _) = backend(KeyRoute::Scancodes);
    b.key_down("media_mute").unwrap();
    b.key_down("f13").unwrap();
    assert_eq!(
        b.os().events(),
        vec![
            Event::Key {
                vk: 0xAD,
                scan: 0,
                flags: KEY_EXTENDED
            },
            Event::Key {
                vk: 0x7C,
                scan: 0,
                flags: 0
            },
        ]
    );
}

#[test]
fn virtual_key_route_and_unknown_keys() {
    let (mut b, _) = backend(KeyRoute::VirtualKeys);
    b.key_down("a").unwrap();
    b.key_down("ctrl_r").unwrap();
    // A character no key types goes as a Unicode record, press and release alike.
    b.key_down("é").unwrap();
    b.key_up("é").unwrap();
    assert_eq!(
        b.os().events(),
        vec![
            Event::Key {
                vk: 0x41,
                scan: 0x1E,
                flags: 0
            },
            Event::Key {
                vk: 0xA3,
                scan: 0x1D,
                flags: KEY_EXTENDED
            },
            unicode_event(0xE9, false),
            unicode_event(0xE9, true),
        ]
    );
    assert_eq!(
        b.key_down("nonsense"),
        Err(InputError::UnknownKey("nonsense".into()))
    );
    assert_eq!(b.default_send_as(), SendAs::Chars);
    assert_eq!(
        backend(KeyRoute::Scancodes).0.default_send_as(),
        SendAs::Keys
    );
}

#[test]
fn characters_are_one_call_each_and_paced() {
    let (mut b, clock) = backend(KeyRoute::Scancodes);
    b.type_text("hi", &opts(SendAs::Chars, None), &|| true)
        .unwrap();
    let calls = &b.os().calls;
    assert_eq!(
        calls.len(),
        4,
        "one SendInput call per record, never batched"
    );
    assert!(calls.iter().all(|c| c.len() == 1));
    assert_eq!(calls[0][0], unicode_event(u16::from(b'h'), false));
    assert_eq!(calls[1][0], unicode_event(u16::from(b'h'), true));
    // Two characters at the safe pace: 2 * (20 + 10) ms.
    assert!(close(clock.t(), 0.060), "{}", clock.t());
}

#[test]
fn newline_is_a_real_enter_and_astral_characters_are_two_units() {
    let plan = plan_chars("a\r\n\u{1F600}", Timing::SAFE, false);
    assert_eq!(plan.len(), 3);
    assert_eq!(plan[1][0], Op::Send(enter_event(false)));
    let sends: Vec<_> = plan[2]
        .iter()
        .filter_map(|op| match op {
            Op::Send(e) => Some(*e),
            _ => None,
        })
        .collect();
    assert_eq!(
        sends,
        vec![
            unicode_event(0xD83D, false),
            unicode_event(0xD83D, true),
            unicode_event(0xDE00, false),
            unicode_event(0xDE00, true)
        ]
    );
}

#[test]
fn shift_for_capitals_wraps_runs_once() {
    let (mut b, _) = backend(KeyRoute::VirtualKeys);
    let mut o = opts(SendAs::Chars, None);
    o.shift_for_capitals = true;
    b.type_text("ABc", &o, &|| true).unwrap();
    let ev = b.os().events();
    let shift_downs = ev.iter().filter(|e| **e == shift_vk_event(false)).count();
    let shift_ups = ev.iter().filter(|e| **e == shift_vk_event(true)).count();
    assert_eq!((shift_downs, shift_ups), (1, 1));
    assert_eq!(ev[0], shift_vk_event(false));
    // Shift is released before the lowercase c.
    let up_at = ev
        .iter()
        .position(|e| *e == shift_vk_event(true))
        .unwrap_or(0);
    let c_at = ev
        .iter()
        .position(|e| *e == unicode_event(u16::from(b'c'), false))
        .unwrap_or(0);
    assert!(up_at < c_at);
    // Without the setting no Shift at all.
    let (mut plain, _) = backend(KeyRoute::VirtualKeys);
    plain
        .type_text("AB", &opts(SendAs::Chars, None), &|| true)
        .unwrap();
    assert!(!plain.os().events().contains(&shift_vk_event(false)));
}

#[test]
fn stop_is_asked_before_each_character_and_releases_held_shift() {
    let (mut b, _) = backend(KeyRoute::Scancodes);
    let asked = Cell::new(0);
    let keep_going = || {
        asked.set(asked.get() + 1);
        asked.get() <= 1
    };
    let mut o = opts(SendAs::Keys, None);
    o.key_positions = KeyPositions::Us;
    b.type_text("ABC", &o, &keep_going).unwrap();
    let ev = b.os().events();
    // Shift down, A down, A up, then stop: the held Shift is released.
    let shift = modifier_scan(Modifier::Shift);
    assert_eq!(
        ev,
        vec![
            scan_event(shift, false),
            scan_event(keys::scancode("a").unwrap_or(shift), false),
            scan_event(keys::scancode("a").unwrap_or(shift), true),
            scan_event(shift, true),
        ]
    );
    assert_eq!(asked.get(), 2);
}

#[test]
fn key_positions_hold_modifiers_across_a_run() {
    let plan = plan_keys("Hi!", Timing::SAFE, Positions::Us);
    let mod_ops: Vec<_> = plan
        .iter()
        .flatten()
        .filter(|op| matches!(op, Op::ModDown { .. } | Op::ModUp(_)))
        .collect();
    // Shift for H, released for i, pressed again for !.
    assert_eq!(mod_ops.len(), 3);
}

#[test]
fn unreachable_characters_fall_back_to_unicode_with_modifiers_released() {
    let plan = plan_keys("Aé", Timing::SAFE, Positions::Us);
    assert_eq!(plan.len(), 2);
    assert_eq!(plan[1][0], Op::ModUp(Modifier::Shift));
    assert!(plan[1].contains(&Op::Send(unicode_event(0xE9, false))));
}

#[test]
fn layout_positions_use_altgr_for_characters_that_need_it() {
    // A German layout types @ as AltGr+Q.
    let mut lookup = |ch: char| {
        (ch == '@').then_some(LayoutKey {
            vk: 0x51,
            scan: 0x10,
            shift: false,
            ctrl: true,
            alt: true,
        })
    };
    let plan = plan_keys("@", Timing::SAFE, Positions::Layout(&mut lookup));
    let downs: Vec<_> = plan[0]
        .iter()
        .filter_map(|op| match op {
            Op::ModDown { modifier, .. } => Some(*modifier),
            _ => None,
        })
        .collect();
    assert_eq!(downs, vec![Modifier::Ctrl, Modifier::Alt]);
    assert!(plan[0].contains(&Op::Send(scan_event(
        Scan {
            code: 0x10,
            extended: false
        },
        false
    ))));
}

#[test]
fn a_failed_send_still_releases_held_modifiers() {
    let mut sent = Vec::new();
    let mut n = 0;
    let plan = plan_keys("AB", Timing::SAFE, Positions::Us);
    let mut clock = FakeClock::new();
    let r = run_plan(
        &plan,
        &mut |ev| {
            n += 1;
            sent.push(*ev);
            if n == 3 {
                Err(InputError::Failed("blocked".into()))
            } else {
                Ok(())
            }
        },
        &mut clock,
        &|| true,
    );
    assert!(r.is_err());
    assert_eq!(
        sent.last(),
        Some(&scan_event(modifier_scan(Modifier::Shift), true))
    );
}

#[test]
fn an_overrun_slot_does_not_race_to_catch_up() {
    let clock = FakeClock::new();
    let mut run_clock = clock.clone();
    let outside = clock.clone();
    let plan = vec![vec![Op::Pace(0.010)], vec![Op::Pace(0.010)]];
    run_plan(&plan, &mut |_| Ok(()), &mut run_clock, &|| {
        // Something outside the plan takes 50 ms before each character.
        outside.clone().sleep(0.050);
        true
    })
    .unwrap();
    // No pacing sleep was owed: each slot had already overrun.
    assert_eq!(clock.sleeps(), vec![0.050, 0.050]);
}
