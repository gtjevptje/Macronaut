// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads and clicks bound to one window: a read only counts in the window
//! in front when it is the window the script names, and a click goes out
//! only into the window the words were read in, at the point they were
//! read, with nobody having moved the pointer away.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;
use common::*;
use macronaut_core::exec::Executor;
use macronaut_core::script::{
    Button, Condition, DetectText, Kind, Test, TextTarget, ThenClick, WindowTarget,
};
use macronaut_engine::fakes::Call;
use macronaut_engine::{FoundText, Screen};

const PAGE: &str = "gtjevptje/Macronaut";
const TITLE: &str = "GitHub - gtjevptje/Macronaut: Free auto clicker - Google Chrome";

fn star(click: bool, timeout_s: f64) -> DetectText {
    DetectText {
        target: TextTarget {
            text: "Star".into(),
            case_sensitive: true,
            fuzzy: false,
            active_window: true,
            window_title: PAGE.into(),
            timeout_s,
            ..Default::default()
        },
        then: ThenClick {
            click,
            ..ThenClick::default()
        },
        ..Default::default()
    }
}

fn found(cx: i32, cy: i32) -> Result<Option<FoundText>, macronaut_engine::ScreenError> {
    Ok(Some(FoundText {
        cx,
        cy,
        text: "Star".into(),
    }))
}

fn on_the_page(r: &Rig) {
    r.scr.set_active_window(Some([0, 0, 60, 40]));
    r.scr.set_title(Some(TITLE));
    r.scr.set_foreground_id(Some(7));
}

fn clicked(r: &Rig) -> bool {
    r.calls().contains(&Call::Down(Button::Left))
}

#[test]
fn a_read_bound_to_a_title_misses_in_any_other_window_without_reading() {
    let mut r = rig();
    on_the_page(&r);
    // An old page of another repository is in front: not one read.
    r.scr
        .set_title(Some("GitHub - gtjevptje/Macronaut-fork - Google Chrome"));
    r.scr.push_text(found(5, 5));
    let c = Condition {
        test: Test::Text(star(false, 0.0).target),
        negate: false,
    };
    assert_eq!(r.e.sense(&c, &mut r.vars), Ok(false));
    assert!(r.scr.text_finds().is_empty(), "it read another window");
    r.scr.set_title(Some(TITLE));
    assert_eq!(r.e.sense(&c, &mut r.vars), Ok(true));
}

#[test]
fn a_read_whose_window_changed_while_reading_does_not_count() {
    let mut r = rig();
    on_the_page(&r);
    // In front when the read began, another window by the time it ended.
    r.scr.push_foreground_id(Some(7));
    r.scr.push_foreground_id(Some(9));
    r.scr.push_text(found(5, 5));
    let c = Condition {
        test: Test::Text(star(false, 0.0).target),
        negate: false,
    };
    assert_eq!(r.e.sense(&c, &mut r.vars), Ok(false));
}

#[test]
fn the_click_goes_out_only_into_the_window_the_words_were_read_in() {
    let mut r = rig();
    on_the_page(&r);
    r.scr.push_text(found(30, 20));
    // Read in window 7; by the click another window took the front.
    r.scr.push_foreground_id(Some(7));
    r.scr.push_foreground_id(Some(7));
    r.scr.push_foreground_id(Some(9));
    assert_eq!(r.run(Kind::DetectText(star(true, 1.0))), Ok(false));
    assert!(!clicked(&r), "{:?}", r.calls());
    assert!(
        r.warnings().iter().any(|w| w.contains("no click")),
        "{:?}",
        r.warnings()
    );
}

#[test]
fn the_click_goes_out_only_while_the_title_still_names_the_page() {
    let mut r = rig();
    on_the_page(&r);
    r.scr.push_text(found(30, 20));
    // Same window, but the tab changed under it (title read at the read
    // start, at the read end, and at the click).
    r.scr.push_title(Some(TITLE));
    r.scr.push_title(Some(TITLE));
    r.scr.push_title(Some("New Tab - Google Chrome"));
    assert_eq!(r.run(Kind::DetectText(star(true, 1.0))), Ok(false));
    assert!(!clicked(&r), "{:?}", r.calls());
}

#[test]
fn the_click_goes_out_only_where_nothing_lies_over_the_window() {
    let mut r = rig();
    on_the_page(&r);
    r.scr.push_text(found(30, 20));
    // Clear at the read; a pop-up of another program over the spot by the
    // click.
    r.scr.push_front_shows(true);
    r.scr.push_front_shows(false);
    assert_eq!(r.run(Kind::DetectText(star(true, 1.0))), Ok(false));
    assert!(!clicked(&r), "{:?}", r.calls());
}

#[test]
fn the_click_goes_out_only_where_the_pointer_was_taken() {
    let mut r = rig();
    on_the_page(&r);
    r.scr.push_text(found(30, 20));
    // The user grabs the mouse: the pointer is not where the glide put it.
    r.inp.set_user_moves_to(Some((500, 500)));
    assert_eq!(r.run(Kind::DetectText(star(true, 1.0))), Ok(false));
    assert!(!clicked(&r), "{:?}", r.calls());
}

#[test]
fn with_everything_in_place_it_clicks_once() {
    let mut r = rig();
    on_the_page(&r);
    r.scr.push_text(found(30, 20));
    assert_eq!(r.run(Kind::DetectText(star(true, 1.0))), Ok(true));
    let downs = r
        .calls()
        .iter()
        .filter(|c| **c == Call::Down(Button::Left))
        .count();
    assert_eq!(downs, 1);
    assert_eq!(r.inp.pos(), Some((30, 20)));
}

#[test]
fn a_click_on_a_left_monitor_lands_in_its_negative_coordinates() {
    // The incident's setup: a monitor at x = -1920, at 150 % scale, left
    // of the main one. The window in front sits on it.
    let mut r = rig();
    let mut f = macronaut_engine::fakes::solid_frame(4800, 1350, [0, 0, 0]);
    f.desktop = macronaut_engine::Desktop {
        x: -1920,
        y: 0,
        w: 3840,
        h: 1080,
    };
    r.scr.set_frame(Ok(f));
    r.scr.set_active_window(Some([0, 0, 1500, 900]));
    r.scr.set_title(Some(TITLE));
    r.scr.set_foreground_id(Some(7));
    r.inp.set_pos(Some((-1900, 10)));
    // Frame pixel (300, 125) is logical (-1920 + 300 / 1.25, 125 / 1.25).
    r.scr.push_text(found(300, 125));
    assert_eq!(r.run(Kind::DetectText(star(true, 1.0))), Ok(true));
    assert_eq!(r.inp.pos(), Some((-1680, 100)));
    assert!(clicked(&r));
}

fn page_window(anywhere: bool, timeout_s: f64) -> Condition {
    Condition {
        test: Test::Window(WindowTarget {
            title: PAGE.into(),
            anywhere,
            timeout_s,
            ..WindowTarget::default()
        }),
        negate: false,
    }
}

#[test]
fn a_window_condition_can_ask_for_the_title_in_front() {
    let mut r = rig();
    r.scr
        .set_foreground(Some(("chrome.exe", "Chrome_WidgetWin_1")));
    r.scr.set_title(Some("New Tab - Google Chrome"));
    assert_eq!(r.e.sense(&page_window(false, 0.0), &mut r.vars), Ok(false));
    r.scr.set_title(Some(TITLE));
    assert_eq!(r.e.sense(&page_window(false, 0.0), &mut r.vars), Ok(true));
}

#[test]
fn a_window_condition_can_look_at_every_window_not_only_the_one_in_front() {
    let mut r = rig();
    r.scr.set_foreground(Some(("notepad.exe", "Notepad")));
    r.scr.set_title(Some("notes - Notepad"));
    r.scr.set_windows(&["notes - Notepad", "Inbox - Outlook"]);
    assert_eq!(r.e.sense(&page_window(true, 0.0), &mut r.vars), Ok(false));
    // The incident: an old page on the left monitor, not in front.
    r.scr.set_windows(&["notes - Notepad", TITLE]);
    assert_eq!(r.e.sense(&page_window(true, 0.0), &mut r.vars), Ok(true));
    assert_eq!(r.e.sense(&page_window(false, 0.0), &mut r.vars), Ok(false));
}

#[test]
fn a_title_wait_looks_ten_times_a_second_and_gives_up_on_time() {
    let mut r = rig();
    r.scr
        .set_foreground(Some(("chrome.exe", "Chrome_WidgetWin_1")));
    r.scr.set_title(Some("New Tab - Google Chrome"));
    assert_eq!(r.e.sense(&page_window(false, 2.0), &mut r.vars), Ok(false));
    near(r.clk.t(), 2.0, 0.11);
    assert!(r.scr.grabs() == 0, "a title wait never reads the screen");
}

#[test]
fn a_bound_read_that_times_out_says_which_window_was_in_front() {
    let mut r = rig();
    on_the_page(&r);
    r.scr.set_title(Some("Kickoff.ini - Rainmeter"));
    let c = Condition {
        test: Test::Text(star(false, 1.0).target),
        negate: false,
    };
    assert_eq!(r.e.sense(&c, &mut r.vars), Ok(false));
    let w = r.warnings();
    assert_eq!(w.len(), 1, "once per step, not once per look: {w:?}");
    assert!(
        w[0].contains("Kickoff.ini - Rainmeter") && w[0].contains(PAGE),
        "{w:?}"
    );
    // Found in the end: nothing to say.
    r.scr.set_title(Some(TITLE));
    r.scr.push_text(found(5, 5));
    assert_eq!(r.e.sense(&c, &mut r.vars), Ok(true));
    assert_eq!(r.warnings().len(), 1);
}

fn bring_page(timeout_s: f64) -> Condition {
    Condition {
        test: Test::Window(WindowTarget {
            title: PAGE.into(),
            anywhere: true,
            bring_front: true,
            timeout_s,
            ..WindowTarget::default()
        }),
        negate: false,
    }
}

#[test]
fn a_window_condition_can_bring_the_window_it_names_to_the_front() {
    // The maintainer's trial, 9 Dec: the browser opened the page behind Macronaut
    // and came forward only once he clicked. The run brings it forward
    // itself, and says yes only once it is the window in front.
    let mut r = rig();
    r.scr.set_foreground(Some(("macronaut.exe", "Window")));
    r.scr.set_title(Some("Macronaut · 2.5.1"));
    r.scr.set_windows(&["notes - Notepad", TITLE]);
    assert_eq!(r.e.sense(&bring_page(0.0), &mut r.vars), Ok(true));
    assert_eq!(r.scr.raised(), [TITLE]);
    assert_eq!(r.scr.foreground_window_title().as_deref(), Some(TITLE));
}

#[test]
fn bringing_to_the_front_needs_the_window_to_be_there() {
    let mut r = rig();
    r.scr.set_title(Some("Macronaut · 2.5.1"));
    r.scr.set_windows(&["notes - Notepad"]);
    assert_eq!(r.e.sense(&bring_page(0.0), &mut r.vars), Ok(false));
    assert!(r.scr.raised().is_empty());
}

#[test]
fn a_window_that_will_not_come_forward_is_a_no() {
    // Windows may refuse; then it is not the window in front, and the
    // script must not read or type as if it were.
    let mut r = rig();
    r.scr.set_title(Some("Macronaut · 2.5.1"));
    r.scr.set_windows(&[TITLE]);
    r.scr.refuse_raise();
    assert_eq!(r.e.sense(&bring_page(0.0), &mut r.vars), Ok(false));
}

#[test]
fn a_window_in_front_already_is_not_raised_again() {
    let mut r = rig();
    r.scr.set_title(Some(TITLE));
    r.scr.set_windows(&[TITLE]);
    assert_eq!(r.e.sense(&bring_page(0.0), &mut r.vars), Ok(true));
    assert!(r.scr.raised().is_empty());
}
