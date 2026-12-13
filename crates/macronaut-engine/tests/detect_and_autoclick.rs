// SPDX-License-Identifier: GPL-3.0-or-later
//! Detect (a missing template too) and Auto-click, and T177: no field
//! value takes a run down.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;
use common::*;
use macronaut_core::exec::Executor;
use macronaut_core::script::{
    AutoClick, Button, Click, ClickType, Common, Condition, DetectImage, DetectPixel, DetectText,
    Drag, ImageTarget, Key, KeyMode, Kind, PixelTarget, Scroll, Test, TextTarget, ThenClick,
    TypeText, Wait, WindowTarget,
};
use macronaut_core::value::Value;
use macronaut_engine::engine::{NO_IMAGE_MATCHING, NO_TEXT_RECOGNITION};
use macronaut_engine::fakes::{Call, solid_frame};
use macronaut_engine::{Desktop, Found, FoundText, ScreenError, Settings};
use std::sync::{Arc, Mutex};

fn image(path: &str, timeout_s: f64) -> DetectImage {
    DetectImage {
        target: ImageTarget {
            image_path: path.into(),
            timeout_s,
            ..Default::default()
        },
        ..Default::default()
    }
}
fn hit(cx: i32, cy: i32) -> Result<Option<Found>, ScreenError> {
    Ok(Some(Found { cx, cy, score: 0.9 }))
}

#[test]
fn a_detect_that_times_out_fails_after_polling_every_300_ms() {
    let mut r = rig();
    assert_eq!(r.run(Kind::DetectImage(image("a.png", 1.0))), Ok(false));
    assert_eq!(r.scr.finds().len(), 5); // 0, .3, .6, .9, 1.2
    near(r.clk.t(), 1.2, 1e-6);
}

#[test]
fn a_detect_with_no_timeout_waits_until_found() {
    let mut r = rig();
    for _ in 0..3 {
        r.scr.push_image(Ok(None));
    }
    r.scr.push_image(hit(10, 10));
    assert_eq!(r.run(Kind::DetectImage(image("a.png", 0.0))), Ok(true));
    near(r.clk.t(), 0.9, 1e-6);
    assert!(r.calls().is_empty(), "found, no click asked for");
}

#[test]
fn a_detect_waiting_forever_ends_on_stop_without_failing() {
    let mut r = rig();
    r.stop_at(2.0);
    assert_eq!(r.run(Kind::DetectImage(image("a.png", 0.0))), Ok(true));
}

#[test]
fn a_poll_that_errors_is_a_miss_not_the_end_of_the_step() {
    let mut r = rig();
    r.scr
        .push_image(Err(ScreenError::Match("matcher choked".into())));
    r.scr.push_image(hit(1, 1));
    assert_eq!(r.run(Kind::DetectImage(image("a.png", 5.0))), Ok(true));
    let mut r = rig();
    r.scr
        .set_frame(Err(ScreenError::Grab("grab failed".into())));
    assert_eq!(r.run(Kind::DetectImage(image("a.png", 0.5))), Ok(false));
}

// T464: a step that cannot look fails with a reason instead of passing unseen.
#[test]
fn a_detect_with_the_matcher_or_ocr_unavailable_fails_with_a_reason() {
    let mut r = rig();
    r.scr.set_available(false, false);
    assert_eq!(
        r.run(Kind::DetectImage(image("a.png", 1.0))),
        Err(NO_IMAGE_MATCHING.to_string())
    );
    let t = DetectText {
        target: TextTarget {
            text: "OK".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(
        r.run(Kind::DetectText(t)),
        Err(NO_TEXT_RECOGNITION.to_string())
    );
    assert_eq!(r.scr.grabs(), 0);
    let c = Condition {
        test: Test::Image(ImageTarget::default()),
        negate: false,
    };
    assert_eq!(
        r.e.sense(&c, &mut r.vars),
        Ok(false),
        "a sensor that cannot look says no"
    );
}

// T165
#[test]
fn a_missing_template_image_says_so_once_before_polling() {
    let mut r = rig();
    r.scr.set_existing(&[]);
    r.run(Kind::DetectImage(image("gone.png", 1.0))).unwrap();
    assert_eq!(
        r.warnings(),
        vec!["image file not found: gone.png — this step cannot match anything until it is back"]
    );
}

// T166
#[test]
fn both_image_paths_warn_about_a_missing_template() {
    let mut r = rig();
    r.scr.set_existing(&["here.png"]);
    let c = Condition {
        test: Test::Image(ImageTarget {
            image_path: "gone.png".into(),
            ..Default::default()
        }),
        negate: false,
    };
    assert_eq!(r.e.sense(&c, &mut r.vars), Ok(false));
    assert_eq!(r.warnings().len(), 1);
    r.run(Kind::DetectImage(image("here.png", 0.3))).unwrap();
    assert_eq!(
        r.warnings().len(),
        1,
        "a template that is there is not reported"
    );
}

#[test]
fn an_image_sensor_with_a_timeout_polls_and_without_one_looks_once() {
    let mut r = rig();
    let c = |t| Condition {
        test: Test::Image(ImageTarget {
            image_path: "a".into(),
            timeout_s: t,
            ..Default::default()
        }),
        negate: false,
    };
    assert_eq!(r.e.sense(&c(0.0), &mut r.vars), Ok(false));
    assert_eq!(r.scr.finds().len(), 1);
    r.scr.push_image(Ok(None));
    r.scr.push_image(hit(1, 1));
    assert_eq!(r.e.sense(&c(2.0), &mut r.vars), Ok(true));
    assert_eq!(r.scr.finds().len(), 3);
}

#[test]
fn a_stored_region_is_handed_to_the_matcher_in_frame_pixels() {
    let mut r = rig();
    let mut f = solid_frame(200, 100, [0, 0, 0]);
    f.desktop = Desktop {
        x: -50,
        y: 0,
        w: 100,
        h: 50,
    }; // 200% scale, left monitor
    r.scr.set_frame(Ok(f));
    let mut d = image("a.png", 0.0);
    d.target.region = Some([-40, 10, 20, 5]);
    r.scr.push_image(hit(1, 1));
    r.run(Kind::DetectImage(d)).unwrap();
    assert_eq!(r.scr.finds()[0].1, Some([20, 20, 40, 10]));
}

// T155, T197, T198: the found point goes through Input, glides, settles, clicks
#[test]
fn clicking_what_was_detected_travels_there_through_the_backend() {
    let mut r = rig();
    let mut f = solid_frame(2000, 1000, [0, 0, 0]);
    f.desktop = Desktop {
        x: 0,
        y: 0,
        w: 1000,
        h: 500,
    }; // 2x scale
    r.scr.set_frame(Ok(f));
    r.scr.push_image(hit(1000, 400));
    let mut d = image("a.png", 0.0);
    d.then = ThenClick {
        click: true,
        button: Button::X1,
        clicks: 2,
        offset_x: 20,
        offset_y: -10,
    };
    assert_eq!(r.run(Kind::DetectImage(d)), Ok(true));
    let c = r.calls();
    let moves: Vec<&Call> = c.iter().filter(|c| matches!(c, Call::Move(..))).collect();
    assert!(moves.len() > 2, "a glide, not a teleport");
    assert_eq!(*moves[moves.len() - 1], Call::Move(510, 195));
    assert_eq!(
        c[c.len() - 4..],
        [
            Call::Down(Button::X1),
            Call::Up(Button::X1),
            Call::Down(Button::X1),
            Call::Up(Button::X1)
        ]
    );
    let last_move = r
        .timed()
        .into_iter()
        .rfind(|(_, c)| matches!(c, Call::Move(..)))
        .unwrap()
        .0;
    approx(r.t_of(|c| matches!(c, Call::Down(_))) - last_move, 0.05);
}

// T156
#[test]
fn a_detected_click_still_lands_when_smooth_movement_is_off() {
    let mut r = rig_with(no_smooth());
    r.scr.push_image(hit(30, 20));
    let mut d = image("a.png", 0.0);
    d.then.click = true;
    r.run(Kind::DetectImage(d)).unwrap();
    assert_eq!(
        r.calls(),
        vec![
            Call::Move(30, 20),
            Call::Down(Button::Left),
            Call::Up(Button::Left)
        ]
    );
}

#[test]
fn a_stop_during_the_detect_settle_clicks_nothing() {
    let mut r = rig_with(no_smooth());
    r.scr.push_image(hit(30, 20));
    r.stop_at(0.02);
    let mut d = image("a.png", 0.0);
    d.then.click = true;
    assert_eq!(r.run(Kind::DetectImage(d)), Ok(true));
    assert!(!r.calls().iter().any(|c| matches!(c, Call::Down(_))));
}

#[test]
fn detect_text_substitutes_stores_the_match_and_polls_every_half_second() {
    let mut r = rig();
    r.vars.insert("who".into(), Value::Text("Ada".into()));
    r.scr.push_text(Ok(None));
    r.scr.push_text(Ok(Some(FoundText {
        cx: 5,
        cy: 5,
        text: "Hello Ada!".into(),
    })));
    let t = DetectText {
        target: TextTarget {
            text: "Hello {who}".into(),
            store_var: "seen".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(r.run(Kind::DetectText(t)), Ok(true));
    assert_eq!(r.scr.text_finds()[0].0, "Hello Ada");
    assert_eq!(r.vars.get("seen"), Some(&Value::Text("Hello Ada!".into())));
    approx(r.clk.t(), 0.5);
}

#[test]
fn detect_text_with_an_empty_target_fails_at_once() {
    let mut r = rig();
    let t = DetectText {
        target: TextTarget {
            text: "{nothing}".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    r.vars.insert("nothing".into(), Value::Text(String::new()));
    assert_eq!(r.run(Kind::DetectText(t)), Ok(false));
    assert_eq!(r.scr.grabs(), 0);
}

#[test]
fn detect_pixel_matches_within_the_tolerance_and_clicks_the_point() {
    let mut r = rig_with(no_smooth());
    r.scr.set_frame(Ok(solid_frame(64, 48, [100, 150, 200])));
    let p = |color: &str, tol| PixelTarget {
        x: 3,
        y: 4,
        color: color.into(),
        tolerance: tol,
        timeout_s: 0.5,
    };
    assert_eq!(
        r.run(Kind::DetectPixel(DetectPixel {
            target: p("#6f96c8", 10),
            ..Default::default()
        })),
        Ok(false)
    );
    let d = DetectPixel {
        target: p("#6496c8", 0),
        then: ThenClick {
            click: true,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(r.run(Kind::DetectPixel(d)), Ok(true));
    assert_eq!(
        r.calls(),
        vec![
            Call::Move(3, 4),
            Call::Down(Button::Left),
            Call::Up(Button::Left)
        ]
    );
    assert_eq!(
        r.run(Kind::DetectPixel(DetectPixel {
            target: p("6E8CBE", 10),
            ..Default::default()
        })),
        Ok(true)
    );
}

// T465 (kept from Macronaut 2.x)
#[test]
fn a_pixel_condition_ignores_its_timeout_and_looks_once() {
    let mut r = rig();
    let c = Condition {
        test: Test::Pixel(PixelTarget {
            color: "#ffffff".into(),
            timeout_s: 5.0,
            ..Default::default()
        }),
        negate: false,
    };
    assert_eq!(r.e.sense(&c, &mut r.vars), Ok(false));
    assert_eq!(r.scr.grabs(), 1);
    approx(r.clk.t(), 0.0);
    let bad = Condition {
        test: Test::Pixel(PixelTarget {
            color: "red".into(),
            x: -5,
            ..Default::default()
        }),
        negate: false,
    };
    assert_eq!(r.e.sense(&bad, &mut r.vars), Ok(false));
}

#[test]
fn a_text_condition_stores_what_it_read() {
    let mut r = rig();
    r.scr.push_text(Ok(Some(FoundText {
        cx: 0,
        cy: 0,
        text: "42".into(),
    })));
    let c = Condition {
        test: Test::Text(TextTarget {
            text: "4".into(),
            store_var: "n".into(),
            ..Default::default()
        }),
        negate: true,
    };
    assert_eq!(
        r.e.sense(&c, &mut r.vars),
        Ok(true),
        "negate is the interpreter's job"
    );
    assert_eq!(r.vars.get("n"), Some(&Value::Text("42".into())));
}

#[test]
fn text_under_another_window_does_not_count_as_the_window_in_front() {
    let mut r = rig();
    let found = || {
        Ok(Some(FoundText {
            cx: 5,
            cy: 5,
            text: "Star".into(),
        }))
    };
    r.scr.set_active_window(Some([0, 0, 20, 20]));
    let c = Condition {
        test: Test::Text(TextTarget {
            text: "Star".into(),
            active_window: true,
            ..Default::default()
        }),
        negate: false,
    };
    r.scr.set_covered(true);
    r.scr.push_text(found());
    assert_eq!(r.e.sense(&c, &mut r.vars), Ok(false));
    r.scr.set_covered(false);
    r.scr.push_text(found());
    assert_eq!(r.e.sense(&c, &mut r.vars), Ok(true));
}

#[test]
fn a_window_condition_knows_the_program_and_kind_in_front() {
    let mut r = rig();
    let run_box = |timeout_s: f64| Condition {
        test: Test::Window(WindowTarget {
            program: "Explorer.EXE".into(),
            class: "#32770".into(),
            timeout_s,
            maximized: None,
            ..WindowTarget::default()
        }),
        negate: false,
    };
    assert_eq!(
        r.e.sense(&run_box(0.0), &mut r.vars),
        Ok(false),
        "nothing in front"
    );
    r.scr
        .set_foreground(Some(("explorer.exe", "CabinetWClass")));
    assert_eq!(
        r.e.sense(&run_box(0.0), &mut r.vars),
        Ok(false),
        "a folder is not the Run box"
    );
    // With a time-out it keeps looking, then gives up.
    assert_eq!(r.e.sense(&run_box(1.0), &mut r.vars), Ok(false));
    assert!(r.clk.t() >= 1.0);
    r.scr.set_foreground(Some(("explorer.exe", "#32770")));
    assert_eq!(
        r.e.sense(&run_box(0.0), &mut r.vars),
        Ok(true),
        "case is ignored"
    );
}

#[test]
fn a_window_condition_can_ask_whether_it_is_maximised() {
    let mut r = rig();
    let sized = |maximized: Option<bool>| Condition {
        test: Test::Window(WindowTarget {
            maximized,
            ..WindowTarget::default()
        }),
        negate: false,
    };
    assert_eq!(
        r.e.sense(&sized(Some(false)), &mut r.vars),
        Ok(false),
        "nothing in front"
    );
    r.scr
        .set_foreground(Some(("opera.exe", "Chrome_WidgetWin_1")));
    assert_eq!(r.e.sense(&sized(Some(false)), &mut r.vars), Ok(true));
    assert_eq!(r.e.sense(&sized(Some(true)), &mut r.vars), Ok(false));
    assert_eq!(r.e.sense(&sized(None), &mut r.vars), Ok(true));
    r.scr.set_maximized(true);
    assert_eq!(r.e.sense(&sized(Some(true)), &mut r.vars), Ok(true));
    assert_eq!(r.e.sense(&sized(Some(false)), &mut r.vars), Ok(false));
}

// ── auto-click (2.10) ────────────────────────────────────────────────

fn auto(f: impl FnOnce(&mut AutoClick)) -> Kind {
    let mut a = AutoClick {
        interval_ms: 100.0,
        ..Default::default()
    };
    f(&mut a);
    Kind::AutoClick(a)
}

// T93
#[test]
fn autoclick_clicks_at_its_interval_until_the_limit() {
    let mut r = rig();
    let progress = Arc::new(Mutex::new(Vec::new()));
    let p = progress.clone();
    r.e.on_progress(move |n| p.lock().unwrap().push(n));
    r.inp.set_pos(Some((7, 8)));
    assert_eq!(r.run(auto(|a| a.click_limit = 5)), Ok(true));
    let d = downs_at(&r);
    assert_eq!(d.len(), 5);
    for (i, t) in d.iter().enumerate() {
        approx(*t, 0.1 * i as f64);
    }
    assert!(
        !r.calls().iter().any(|c| matches!(c, Call::Move(..))),
        "clicks where the pointer is"
    );
    assert_eq!(progress.lock().unwrap().last(), Some(&5));
}

fn downs_at(r: &Rig) -> Vec<f64> {
    r.timed()
        .into_iter()
        .filter(|(_, c)| matches!(c, Call::Down(_)))
        .map(|(t, _)| t)
        .collect()
}

#[test]
fn autoclick_interval_is_not_scaled_by_speed_and_stops_after_its_time() {
    let mut r = rig_with(Settings {
        speed: 10.0,
        ..Settings::default()
    });
    r.run(auto(|a| a.stop_after_secs = 0.95)).unwrap();
    assert_eq!(downs_at(&r).len(), 11); // 0.0 .. 1.0; the 1.0 click sees elapsed >= 0.95
}

#[test]
fn autoclick_max_speed_waits_the_one_ms_floor() {
    let mut r = rig();
    r.run(auto(|a| {
        a.max_speed = true;
        a.click_limit = 3;
    }))
    .unwrap();
    approx(downs_at(&r)[2], 0.002);
}

#[test]
fn autoclick_runs_until_stop_and_stop_is_not_a_failure() {
    let mut r = rig();
    r.stop_at(0.35);
    assert_eq!(r.run(auto(|_| {})), Ok(true));
    assert_eq!(downs_at(&r).len(), 4);
}

// T154
#[test]
fn autoclick_glides_to_its_fixed_point_once_and_not_on_every_jitter_hop() {
    let mut r = rig();
    r.run(auto(|a| {
        a.use_fixed = true;
        a.fixed_x = 900;
        a.fixed_y = 500;
        a.human_mode = true;
        a.jitter_px = 5.0;
        a.click_limit = 6;
    }))
    .unwrap();
    let c = r.calls();
    let first_down = c.iter().position(|c| matches!(c, Call::Down(_))).unwrap();
    assert!(first_down > 2, "the first trip is a glide");
    let later_moves = c[first_down..]
        .iter()
        .filter(|c| matches!(c, Call::Move(..)))
        .count();
    assert!(
        later_moves <= 5,
        "each later hop is at most one move: {later_moves}"
    );
    for call in &c[first_down..] {
        if let Call::Move(x, y) = call {
            assert!((x - 900).abs() <= 5 && (y - 500).abs() <= 5);
        }
    }
}

#[test]
fn autoclick_clamps_a_fixed_point_to_its_region() {
    let mut r = rig_with(no_smooth());
    r.run(auto(|a| {
        a.use_fixed = true;
        a.fixed_x = 5000;
        a.fixed_y = -20;
        a.use_region = true;
        a.region = [100, 100, 50, 50];
        a.click_limit = 1;
    }))
    .unwrap();
    assert_eq!(r.calls()[0], Call::Move(149, 100));
}

#[test]
fn autoclick_click_types() {
    let mut r = rig();
    r.run(auto(|a| {
        a.click_type = ClickType::Double;
        a.click_limit = 1;
    }))
    .unwrap();
    assert_eq!(r.calls().len(), 4);
    let mut r = rig();
    r.run(auto(|a| {
        a.click_type = ClickType::Hold;
        a.hold_duration_ms = 250.0;
        a.button = Button::Right;
        a.click_limit = 1;
    }))
    .unwrap();
    assert_eq!(
        r.calls(),
        vec![Call::Down(Button::Right), Call::Up(Button::Right)]
    );
    approx(r.timed()[1].0, 0.25);
}

#[test]
fn autoclick_randomized_intervals_stay_in_range_and_are_reproducible() {
    let run = || {
        let mut r = rig();
        r.run(auto(|a| {
            a.randomize = true;
            a.random_range_ms = 40.0;
            a.click_limit = 20;
        }))
        .unwrap();
        downs_at(&r)
    };
    let a = run();
    assert_eq!(a, run(), "seeded");
    let gaps: Vec<f64> = a.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        gaps.iter().all(|g| *g >= 0.06 - 1e-9 && *g <= 0.14 + 1e-9),
        "{gaps:?}"
    );
    assert!(gaps.iter().any(|g| (g - 0.1).abs() > 0.005), "it does vary");
}

#[test]
fn autoclick_pauses_while_the_wrong_window_has_focus() {
    let mut r = rig();
    r.scr.set_title(Some("Notepad"));
    r.stop_at(1.0);
    r.run(auto(|a| {
        a.pause_on_focus = true;
        a.focus_window = "game".into();
    }))
    .unwrap();
    assert!(r.calls().is_empty());
    let mut r = rig();
    r.scr.set_title(Some("My GAME window"));
    r.run(auto(|a| {
        a.pause_on_focus = true;
        a.focus_window = "game".into();
        a.click_limit = 2;
    }))
    .unwrap();
    assert_eq!(downs_at(&r).len(), 2);
}

#[test]
fn autoclick_waits_for_its_image_gate() {
    let mut r = rig();
    r.scr.push_image(Ok(None));
    r.scr.push_image(hit(0, 0));
    r.run(auto(|a| {
        a.wait_for_image = true;
        a.image_path = "go.png".into();
        a.click_limit = 1;
    }))
    .unwrap();
    approx(downs_at(&r)[0], 0.3);
    // A missing template opens the gate (Macronaut 2.x).
    let mut r = rig();
    r.scr.set_existing(&[]);
    r.run(auto(|a| {
        a.wait_for_image = true;
        a.image_path = "gone.png".into();
        a.click_limit = 1;
    }))
    .unwrap();
    approx(downs_at(&r)[0], 0.0);
}

// ── malformed fields (T169, T170, T177) ──────────────────────────────

/// Every kind with nonsense in its numbers: each step ends (stopped at the
/// latest by the 5 s stop), none panics, none waits forever.
#[test]
fn no_field_value_takes_the_run_down() {
    let junk = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -99999.0,
        1e300,
        0.0,
    ];
    for v in junk {
        let common = Common {
            gap_ms: v,
            enabled: true,
        };
        let kinds = vec![
            Kind::Click(Click {
                hold: true,
                hold_ms: v,
                common: common.clone(),
                ..Default::default()
            }),
            Kind::Drag(Drag {
                to_x: 50,
                duration_ms: v,
                common: common.clone(),
                ..Default::default()
            }),
            Kind::Scroll(Scroll {
                speed_nps: v,
                amount: 3,
                common: common.clone(),
                ..Default::default()
            }),
            Kind::Key(Key {
                keys: vec!["a".into()],
                mode: KeyMode::Hold,
                hold_ms: v,
                common: common.clone(),
                ..Default::default()
            }),
            Kind::Type(TypeText {
                text: "x".into(),
                speed_cps: v,
                common: common.clone(),
                ..Default::default()
            }),
            Kind::Wait(Wait {
                ms: v,
                common: common.clone(),
            }),
            Kind::DetectImage(DetectImage {
                target: ImageTarget {
                    confidence: v,
                    timeout_s: v,
                    region: Some([i32::MIN, i32::MAX, -1, 0]),
                    ..Default::default()
                },
                common: common.clone(),
                ..Default::default()
            }),
            Kind::DetectPixel(DetectPixel {
                target: PixelTarget {
                    x: i32::MAX,
                    y: i32::MIN,
                    color: "#zzz".into(),
                    tolerance: u32::MAX,
                    timeout_s: v,
                },
                common: common.clone(),
                ..Default::default()
            }),
            Kind::AutoClick(AutoClick {
                interval_ms: v,
                hold_duration_ms: v,
                random_range_ms: v,
                stop_after_secs: v,
                jitter_px: v,
                human_mode: true,
                randomize: true,
                use_fixed: true,
                fixed_x: i32::MAX,
                use_region: true,
                region: [i32::MAX, i32::MIN, i32::MAX, -5],
                click_type: ClickType::Hold,
                common: common.clone(),
                ..Default::default()
            }),
        ];
        for k in kinds {
            let mut r = rig();
            r.stop_at(5.0);
            let name = format!("{k:?}");
            let res = r.run(k);
            assert!(res.is_ok(), "{name}: {res:?}");
            assert!(r.clk.t() <= 5.0 + 1.6, "{name} ran {}", r.clk.t());
            assert!(
                r.e.held().is_empty() && r.e.held_button().is_none(),
                "{name} left something down"
            );
        }
    }
}

#[test]
fn a_string_delay_is_not_needed_but_a_real_one_still_works() {
    // T171: v3 stores gap_ms as a number; convert reads "250".
    let mut r = rig_with(no_smooth());
    r.run(Kind::Key(Key {
        keys: vec!["a".into()],
        common: Common {
            gap_ms: 250.0,
            enabled: true,
        },
        ..Default::default()
    }))
    .unwrap();
    approx(r.t_of(|c| *c == kd("a")), 0.25);
}

#[test]
fn detect_text_in_the_window_in_front_looks_only_there_and_misses_without_one() {
    let mut r = rig();
    let t = DetectText {
        target: TextTarget {
            text: "Star".into(),
            active_window: true,
            region: Some([0, 0, 5, 5]),
            timeout_s: 1.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // No window in front: a miss, and the screen is never searched whole.
    assert_eq!(r.run(Kind::DetectText(t.clone())), Ok(false));
    assert!(r.scr.text_finds().is_empty());
    r.scr.set_active_window(Some([10, 20, 300, 200]));
    r.scr.push_text(Ok(Some(FoundText {
        cx: 50,
        cy: 60,
        text: "Star".into(),
    })));
    assert_eq!(r.run(Kind::DetectText(t)), Ok(true));
    assert_eq!(r.scr.text_finds()[0].1, Some([10, 20, 300, 200]));
}

#[test]
fn autoclick_skips_clicks_over_macronaut_and_goes_on_when_the_point_leaves() {
    let mut r = rig();
    let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
    r.e.share_over_self(over.clone());
    let progress = Arc::new(Mutex::new(Vec::new()));
    let p = progress.clone();
    r.e.on_progress(move |n| p.lock().unwrap().push(n));
    r.inp.set_pos(Some((7, 8)));
    // The cursor sits on Macronaut for the first two looks, then leaves.
    r.scr.push_own_window(true);
    r.scr.push_own_window(true);
    assert_eq!(r.run(auto(|a| a.click_limit = 2)), Ok(true));
    let d = downs_at(&r);
    assert_eq!(d.len(), 2, "two clicks, none on Macronaut");
    approx(d[0], 0.2);
    approx(d[1], 0.3);
    assert_eq!(r.scr.own_asks()[0], (7, 8), "the cursor's point is checked");
    assert_eq!(
        progress.lock().unwrap().last(),
        Some(&2),
        "skips are not counted"
    );
    assert!(
        !over.load(std::sync::atomic::Ordering::Relaxed),
        "cleared at the end"
    );
}

#[test]
fn autoclick_checks_the_picked_spot_and_never_travels_onto_macronaut() {
    let mut r = rig();
    r.inp.set_pos(Some((0, 0)));
    r.scr.push_own_window(true);
    assert_eq!(
        r.run(auto(|a| {
            a.click_limit = 1;
            a.use_fixed = true;
            a.fixed_x = 30;
            a.fixed_y = 20;
        })),
        Ok(true)
    );
    assert_eq!(r.scr.own_asks()[0], (30, 20));
    let first_move = r
        .timed()
        .into_iter()
        .find(|(_, c)| matches!(c, Call::Move(..)))
        .map(|(t, _)| t)
        .expect("it travels once the spot is free");
    assert!(first_move >= 0.1 - 1e-9, "no glide while the spot was ours");
    assert_eq!(downs_at(&r).len(), 1);
}

#[test]
fn a_run_stopped_while_over_macronaut_ends_without_clicking() {
    let mut r = rig();
    r.inp.set_pos(Some((7, 8)));
    for _ in 0..100 {
        r.scr.push_own_window(true);
    }
    r.stop_at(0.35);
    assert_eq!(r.run(auto(|_| {})), Ok(true));
    assert!(downs_at(&r).is_empty());
}
