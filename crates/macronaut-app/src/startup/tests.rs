// SPDX-License-Identifier: GPL-3.0-or-later
//! The start-up moments at window level: when each comes due, what stops
//! the star question, and what the answers of background jobs change.

use super::*;
use macronaut_shell::stats::Session;

fn app() -> App {
    let design = crate::theme::Design::load().unwrap();
    App::new(design, crate::demo::script(), "test")
}

/// An app on which the star question is due: third launch, one run.
fn star_due_app() -> App {
    let mut a = app();
    a.settings.launch_count = 3;
    let t = macronaut_shell::clock::naive_at(1.8e9);
    a.stats.sessions.push(Session {
        start: t,
        end: Some(t),
        clicks: 1,
        keystrokes: 0,
    });
    a
}

#[test]
fn the_moments_come_due_in_order_and_once() {
    let mut t = Timers::default();
    assert_eq!(t.take_due(0.0), (vec![], Some(STAR_AT)));
    assert_eq!(t.take_due(1.6), (vec![STAR_AT], Some(UPDATE_AT - 1.6)));
    assert_eq!(t.take_due(1.7).0, Vec::<f64>::new());
    // A long frame gap takes every overdue moment at once, in order.
    assert_eq!(t.take_due(9.0), (vec![UPDATE_AT, USAGE_AT, CRASH_AT], None));
    assert_eq!(t.take_due(99.0), (vec![], None));
}

#[test]
fn an_inert_start_asks_nothing_and_reaches_no_network() {
    let mut a = star_due_app();
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let r = ui.max_rect();
        let design = a.design.clone();
        let theme = design.theme(&a.theme).clone();
        frame(
            &mut a,
            ui.ctx(),
            crate::ui::kit::Skin::new(&design, &theme),
            r,
        );
    });
    out.textures_delta.clear();
    assert!(a.startup.moments.is_empty());
    assert_eq!(a.startup.timers, Timers::default());
    assert!(!a.startup.flow.busy);
}

#[test]
fn the_star_question_is_asked_once_and_marked_before_it_shows() {
    let mut a = star_due_app();
    let ctx = egui::Context::default();
    ask_star(&mut a, &ctx);
    assert_eq!(a.startup.moments, vec![Moment::Star]);
    assert!(a.settings.star_asked);
    ask_star(&mut a, &ctx);
    assert_eq!(a.startup.moments.len(), 1, "never asked twice");
}

#[test]
fn the_star_question_waits_for_its_turn_and_never_covers_another() {
    let ctx = egui::Context::default();

    let mut early = star_due_app();
    early.settings.launch_count = 2;
    ask_star(&mut early, &ctx);
    assert!(
        early.startup.moments.is_empty(),
        "not before the third launch"
    );

    let mut no_runs = star_due_app();
    no_runs.stats.sessions.clear();
    ask_star(&mut no_runs, &ctx);
    assert!(no_runs.startup.moments.is_empty(), "not before a run");

    let mut busy = star_due_app();
    busy.open(Overlay::Help);
    ask_star(&mut busy, &ctx);
    assert!(busy.startup.moments.is_empty());
    assert!(
        !busy.settings.star_asked,
        "a busy window does not spend the ask"
    );

    let mut behind = star_due_app();
    behind.startup.moments.push(Moment::Update);
    ask_star(&mut behind, &ctx);
    assert_eq!(behind.startup.moments, vec![Moment::Update]);
}

#[test]
fn a_counted_day_and_week_are_remembered() {
    let mut a = app();
    handle(
        &mut a,
        Msg::Counted(vec![
            macronaut_shell::usage::DAY_ASSET,
            macronaut_shell::usage::WEEK_ASSET,
        ]),
    );
    let now = macronaut_shell::platform::now_epoch();
    assert_eq!(a.settings.usage_day, macronaut_shell::clock::utc_day(now));
    assert_eq!(
        a.settings.usage_week,
        macronaut_shell::clock::iso_week_key(now)
    );
}

#[test]
fn a_found_update_opens_the_dialog_once() {
    let mut a = app();
    let info = macronaut_shell::updater::manifest::UpdateInfo {
        version: "9.0.0".into(),
        url: "https://example.invalid/Macronaut.exe".into(),
        sha256: "0".repeat(64),
        size: 0,
        notes: String::new(),
        published: String::new(),
        installer: None,
        kind: macronaut_shell::updater::manifest::AssetKind::Portable,
    };
    for _ in 0..2 {
        a.startup.flow.busy = true;
        handle(
            &mut a,
            Msg::Checked {
                automatic: true,
                result: Ok(Some(info.clone())),
            },
        );
    }
    assert_eq!(a.startup.moments, vec![Moment::Update]);
}

#[test]
fn the_crash_moment_needs_a_data_folder() {
    let mut a = app();
    crash_moment(&mut a);
    assert!(a.startup.moments.is_empty());
}

#[test]
fn the_usage_counter_follows_its_setting_and_counts_each_asset_once() {
    use macronaut_shell::fakes::{FakeHttp, FakeReply};
    use macronaut_shell::usage;
    let http = std::sync::Arc::new(FakeHttp::new());
    for asset in [usage::DAY_ASSET, usage::WEEK_ASSET] {
        http.on(&usage::count_url(asset), FakeReply::ok("ok"));
    }
    let facts = Facts {
        exe: None,
        pid: 1,
        development: false,
        store_managed: false,
        installed_copy: false,
    };
    let ctx = egui::Context::default();
    let mut off = app();
    off.startup = Startup::live(facts.clone(), http.clone(), &ctx);
    off.settings.count_usage = false;
    count_usage(&mut off);
    let mut on = app();
    on.startup = Startup::live(facts, http.clone(), &ctx);
    count_usage(&mut on);
    let t0 = std::time::Instant::now();
    while http.calls().len() < 2 {
        assert!(t0.elapsed().as_secs() < 5, "the counter never asked");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    // Both jobs would have started before the loop; give a stray one time
    // to reach the fake before counting.
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(http.calls().len(), 2, "only the copy that counts asked");
}

#[test]
fn the_welcome_shows_once_and_holds_the_star_question_back() {
    let ctx = egui::Context::default();
    let mut a = star_due_app();
    assert!(welcome::offer(&mut a, &ctx));
    assert_eq!(a.startup.moments, vec![Moment::Welcome]);
    assert!(a.settings.welcome_shown, "marked before it shows");
    a.startup.moments.clear();
    assert!(!welcome::offer(&mut a, &ctx), "never twice");
}

#[test]
fn a_busy_window_does_not_spend_the_welcome() {
    let ctx = egui::Context::default();
    let mut busy = app();
    busy.open(Overlay::Help);
    assert!(
        welcome::offer(&mut busy, &ctx),
        "still this launch's moment"
    );
    assert!(busy.startup.moments.is_empty());
    assert!(!busy.settings.welcome_shown);
}

#[test]
fn running_the_showcase_opens_it_and_starts_it() {
    let ctx = egui::Context::default();
    let mut a = app();
    welcome::run_showcase(&mut a, &ctx);
    assert_eq!(a.name, macronaut_core::starters::STAR_MACRONAUT);
    assert!(!a.dirty);
    assert!(a.run.busy(), "the run is on its way");
}

/// The maintainer's trial, 10 Dec: coming back, the window showed the welcome for
/// a moment. It minimised in the frame that still drew it, and Windows
/// shows a window's last frame until it draws a new one. It minimises a
/// frame later now, after a frame without the welcome.
#[test]
fn the_showcase_minimises_only_after_a_frame_without_the_welcome() {
    let ctx = egui::Context::default();
    let mut a = app();
    welcome::run_showcase(&mut a, &ctx);
    assert!(
        a.startup.hide_next,
        "not in the frame that drew the welcome"
    );
    welcome::hide_for_showcase(&mut a, &ctx);
    assert!(!a.startup.hide_next, "the next frame minimises it");
}

/// The maintainer's trials, 9 and 10 Dec: Win+R went out only once he brought
/// Macronaut back. The run waited for the minimised window to start it,
/// and a minimised window runs nothing. Now it starts in the click's own
/// frame, while the window still draws, and its thread waits for the
/// minimise (Sentry 166509693: a minimise landing after Win+R took the
/// front from the Run box, so no key may go out before it has landed).
#[test]
fn the_showcase_starts_at_once_and_its_thread_waits_for_the_minimise() {
    let ctx = egui::Context::default();
    let mut a = app();
    welcome::run_showcase(&mut a, &ctx);
    assert!(a.run.busy(), "started by the click, not by a later wake-up");
    assert!(a.run.handle.is_some(), "launched in the click's own pass");
}

#[test]
fn the_showcase_ending_brings_the_window_back_and_says_how_it_went() {
    use macronaut_core::exec::Status;
    let ctx = egui::Context::default();
    let mut a = app();
    welcome::run_showcase(&mut a, &ctx);
    assert!(a.startup.showcase);
    welcome::after_showcase(&mut a, &ctx);
    assert!(a.startup.moments.is_empty(), "nothing to say mid-run");
    a.startup.showcase_result = Some(welcome::outcome(
        Status::Done,
        Some("thanks for becoming a stargazer"),
        None,
        "log",
    ));
    welcome::after_showcase(&mut a, &ctx);
    assert!(!a.startup.showcase);
    assert_eq!(
        a.startup.moments,
        [Moment::ShowcaseDone(
            welcome::DONE_TITLE.into(),
            "Thanks for becoming a stargazer".into()
        )]
    );
}

#[test]
fn every_good_ending_of_the_showcase_is_one_it_has() {
    let (_, s) = macronaut_core::starters::all()
        .into_iter()
        .find(|(n, _)| *n == macronaut_core::starters::STAR_MACRONAUT)
        .expect("showcase");
    for e in welcome::GOOD_ENDINGS {
        assert!(s.nodes.iter().any(|n| n.name == e), "{e}");
    }
}

#[test]
fn the_good_endings_read_as_a_sentence_and_send_nothing() {
    use macronaut_core::exec::Status;
    let o = welcome::outcome(
        Status::Done,
        Some("thanks for becoming a stargazer"),
        None,
        "log",
    );
    assert_eq!(o.title, welcome::DONE_TITLE);
    assert_eq!(o.text, "Thanks for becoming a stargazer");
    assert!(o.report.is_none());
    let esc = welcome::outcome(Status::Stopped, None, None, "log");
    assert!(esc.text.starts_with("Stopped.") && esc.report.is_none());
}

#[test]
fn anything_else_is_oops_and_carries_the_log() {
    use macronaut_core::exec::Status;
    let o = welcome::outcome(Status::Done, Some("GitHub did not open"), None, "the log");
    assert_eq!(o.title, welcome::OOPS_TITLE);
    assert!(o.text.contains("GitHub did not open."), "{}", o.text);
    assert_eq!(
        o.report,
        Some(("GitHub did not open".into(), "the log".into()))
    );
    let e = welcome::outcome(Status::Error, None, Some("no OCR"), "the log");
    assert_eq!(e.title, welcome::OOPS_TITLE);
    assert!(e.text.contains("No OCR."), "{}", e.text);
}

#[test]
fn with_crash_reports_off_the_oops_says_nothing_was_sent() {
    use macronaut_core::exec::Status;
    let ctx = egui::Context::default();
    let mut a = app();
    a.settings.crash_reports = "off".into();
    a.startup.showcase = true;
    a.startup.showcase_result = Some(welcome::outcome(
        Status::Done,
        Some("no Star button in sight"),
        None,
        "log",
    ));
    welcome::after_showcase(&mut a, &ctx);
    let Some(Moment::ShowcaseDone(title, text)) = a.startup.moments.first() else {
        panic!("no panel")
    };
    assert_eq!(title, welcome::OOPS_TITLE);
    assert!(text.contains("nothing was sent"), "{text}");
}

#[test]
fn a_starred_user_never_sees_a_star_pop_up_again() {
    use macronaut_core::exec::Status;
    let ctx = egui::Context::default();
    for (end, starred) in [
        ("thanks for becoming a stargazer", true),
        (
            "you are not signed in to GitHub: sign in, then run me again",
            false,
        ),
        ("the star did not show", false),
    ] {
        let mut a = star_due_app();
        a.startup.showcase_result = Some(welcome::outcome(Status::Done, Some(end), None, "log"));
        welcome::after_showcase(&mut a, &ctx);
        assert_eq!(a.settings.github_starred, starred, "{end}");
    }
    // Starred: no welcome and no star question, whatever the version says.
    let mut a = star_due_app();
    a.settings.github_starred = true;
    assert!(!welcome::offer(&mut a, &ctx));
    assert!(!macronaut_shell::star::due(&a.settings, 1));
    assert!(a.startup.moments.is_empty());
}

#[test]
fn a_copy_from_another_distributor_never_asks_for_a_github_star() {
    use macronaut_shell::distributor::Distributor;
    let ctx = egui::Context::default();
    for d in [
        Distributor::MicrosoftStore,
        Distributor::Other("softpedia".into()),
    ] {
        let mut a = star_due_app();
        a.distributor = d.clone();
        assert!(
            !welcome::offer(&mut a, &ctx),
            "{d:?}: no Star Macronaut welcome"
        );
        ask_star(&mut a, &ctx);
        assert!(a.startup.moments.is_empty(), "{d:?}: no star question");
        assert!(!a.settings.welcome_shown && !a.settings.star_asked);
        assert_eq!(
            crate::store::skipped_starters(&a),
            [macronaut_core::starters::STAR_MACRONAUT]
        );
    }
    let a = star_due_app();
    assert!(
        crate::store::skipped_starters(&a).is_empty(),
        "GitHub has it all"
    );
}

/// A live app whose counter assets all answer.
fn counting_app() -> (App, std::sync::Arc<macronaut_shell::fakes::FakeHttp>) {
    use macronaut_shell::fakes::{FakeHttp, FakeReply};
    use macronaut_shell::usage;
    let http = std::sync::Arc::new(FakeHttp::new());
    for asset in usage::ONCE_ASSETS {
        http.on(&usage::count_url(asset), FakeReply::ok("ok"));
    }
    let facts = Facts {
        exe: None,
        pid: 1,
        development: false,
        store_managed: false,
        installed_copy: false,
    };
    let mut a = star_due_app();
    a.startup = Startup::live(facts, http.clone(), &egui::Context::default());
    (a, http)
}

#[test]
fn a_welcome_event_is_fetched_once_per_copy_and_only_with_the_count_on() {
    use macronaut_shell::usage;
    let (mut a, http) = counting_app();
    assert!(count_once(&mut a, usage::WELCOME_SHOWN));
    assert!(
        !count_once(&mut a, usage::WELCOME_SHOWN),
        "already on its way"
    );
    let t0 = std::time::Instant::now();
    while http.calls().is_empty() {
        assert!(t0.elapsed().as_secs() < 5, "never asked");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(http.calls()[0].url, usage::count_url(usage::WELCOME_SHOWN));
    handle(&mut a, Msg::Counted(vec![usage::WELCOME_SHOWN]));
    assert_eq!(a.settings.usage_once, usage::WELCOME_SHOWN);
    assert!(a.startup.once_inflight.is_empty());
    assert!(!count_once(&mut a, usage::WELCOME_SHOWN), "never again");
    a.settings.count_usage = false;
    assert!(!count_once(&mut a, usage::WELCOME_RUN), "the count is off");
    // An inert start (tests, screenshots) counts nothing.
    let mut inert = app();
    assert!(!count_once(&mut inert, usage::WELCOME_RUN));
}

#[test]
fn the_welcome_counts_shown_and_not_now() {
    use macronaut_shell::usage;
    let ctx = egui::Context::default();
    let (mut a, _http) = counting_app();
    assert!(welcome::offer(&mut a, &ctx));
    assert_eq!(a.startup.once_inflight, [usage::WELCOME_SHOWN]);
    welcome::later(&mut a);
    assert_eq!(
        a.startup.once_inflight,
        [usage::WELCOME_SHOWN, usage::WELCOME_LATER]
    );
    assert!(a.startup.moments.is_empty(), "Not now closes the welcome");
}

#[test]
fn run_is_counted_and_starts_the_showcase() {
    use macronaut_shell::usage;
    let ctx = egui::Context::default();
    let (mut a, _http) = counting_app();
    welcome::run(&mut a, &ctx);
    assert_eq!(a.startup.once_inflight, [usage::WELCOME_RUN]);
    assert!(a.startup.showcase);
    assert!(a.run.busy());
}

#[test]
fn the_showcase_ending_is_counted_by_how_it_ended() {
    use macronaut_core::exec::Status;
    use macronaut_shell::usage;
    for (status, end, event) in [
        (
            Status::Done,
            Some("thanks for becoming a stargazer"),
            Some(usage::SHOWCASE_STARRED),
        ),
        (
            Status::Done,
            Some("you are not signed in to GitHub: sign in, then run me again"),
            Some(usage::SHOWCASE_SIGNED_OUT),
        ),
        (
            Status::Done,
            Some("the star did not show"),
            Some(usage::SHOWCASE_NO_STAR),
        ),
        (
            Status::Done,
            Some("an ending this version never had"),
            Some(usage::SHOWCASE_OOPS),
        ),
        (Status::Error, None, Some(usage::SHOWCASE_ERROR)),
        (Status::Stopped, None, Some(usage::SHOWCASE_STOPPED)),
    ] {
        assert_eq!(
            welcome::outcome(status, end, None, "log").event,
            event,
            "{end:?}"
        );
    }
    let ctx = egui::Context::default();
    let (mut a, _http) = counting_app();
    a.startup.showcase = true;
    a.startup.showcase_result = Some(welcome::outcome(
        Status::Done,
        Some("thanks for becoming a stargazer"),
        None,
        "log",
    ));
    welcome::after_showcase(&mut a, &ctx);
    assert_eq!(a.startup.once_inflight, [usage::SHOWCASE_STARRED]);
}

#[test]
fn the_use_question_has_his_six_answers_in_order() {
    use macronaut_shell::usage;
    assert_eq!(
        use_question::LABELS,
        [
            "Idle / clicker games",
            "Roblox",
            "Other games",
            "Work / desktop automation",
            "Testing software",
            "Other",
        ]
    );
    assert_eq!(usage::USE_ASSETS.len(), use_question::LABELS.len());
    assert!(!use_question::QUESTION.to_lowercase().contains("watch"));
    for name in usage::USE_ASSETS {
        assert!(usage::ONCE_ASSETS.contains(&name), "{name}");
        assert!(usage::EVENTS.contains(&usage::event(name)), "{name}");
    }
}

#[test]
fn the_use_question_comes_from_the_third_launch_once() {
    let ctx = egui::Context::default();
    let (mut early, _http) = counting_app();
    early.settings.launch_count = 2;
    assert!(
        !use_question::offer(&mut early, &ctx),
        "not before launch 3"
    );
    assert!(early.startup.moments.is_empty());

    let (mut a, _http) = counting_app();
    assert!(use_question::offer(&mut a, &ctx));
    assert_eq!(a.startup.moments, vec![Moment::UseQuestion]);
    assert!(a.settings.use_asked, "marked before it shows");
    a.startup.moments.clear();
    assert!(!use_question::offer(&mut a, &ctx), "never asked twice");
}

#[test]
fn the_use_question_needs_the_count_on_and_a_quiet_window() {
    let ctx = egui::Context::default();
    let (mut off, _http) = counting_app();
    off.settings.count_usage = false;
    assert!(
        !use_question::offer(&mut off, &ctx),
        "the answer would go nowhere"
    );
    assert!(!off.settings.use_asked, "the ask is not spent");

    let mut inert = star_due_app();
    assert!(
        !use_question::offer(&mut inert, &ctx),
        "an inert start asks nothing"
    );

    let (mut busy, _http) = counting_app();
    busy.startup.moments.push(Moment::Update);
    assert!(!use_question::offer(&mut busy, &ctx));
    assert!(!busy.settings.use_asked);
}

#[test]
fn on_the_third_launch_the_use_question_comes_and_the_star_waits() {
    let ctx = egui::Context::default();
    let (mut a, _http) = counting_app();
    a.settings.welcome_shown = true;
    on_timer(&mut a, &ctx, STAR_AT);
    assert_eq!(a.startup.moments, vec![Moment::UseQuestion]);
    assert!(!a.settings.star_asked, "one question per launch");
    // The next launch asks for the star.
    let (mut b, _http) = counting_app();
    b.settings.welcome_shown = true;
    b.settings.use_asked = true;
    on_timer(&mut b, &ctx, STAR_AT);
    assert_eq!(b.startup.moments, vec![Moment::Star]);
}

#[test]
fn an_answer_is_counted_once_and_closes_with_thanks() {
    use macronaut_shell::usage;
    let ctx = egui::Context::default();
    let (mut a, _http) = counting_app();
    assert!(use_question::offer(&mut a, &ctx));
    use_question::answer(&mut a, &ctx, 1);
    assert_eq!(a.startup.once_inflight, [usage::USE_ASSETS[1]]);
    assert_eq!(usage::USE_ASSETS[1], "use-roblox.txt");
    assert!(a.startup.moments.is_empty(), "the answer closes it");
    assert_eq!(a.ui.toasts.text(), Some(use_question::THANKS));
    use_question::answer(&mut a, &ctx, 0);
    assert_eq!(
        a.startup.once_inflight,
        [usage::USE_ASSETS[1]],
        "one answer"
    );
    // Out of range: nothing.
    let (mut b, _http) = counting_app();
    use_question::answer(&mut b, &ctx, 9);
    assert!(b.startup.once_inflight.is_empty());
}

#[test]
fn not_now_sends_nothing() {
    let ctx = egui::Context::default();
    let (mut a, http) = counting_app();
    assert!(use_question::offer(&mut a, &ctx));
    use_question::skip(&mut a);
    assert!(a.startup.moments.is_empty());
    assert!(a.startup.once_inflight.is_empty());
    assert!(http.calls().is_empty());
    assert!(a.settings.use_asked, "asked once, answered or not");
}

#[test]
fn the_welcome_no_longer_asks_the_use_question() {
    assert!(!welcome::TEXT.contains("use Macronaut for"));
}

#[test]
fn the_sign_in_note_is_said_once_while_the_showcase_waits() {
    use macronaut_core::starters::{SIGN_IN_BACK, SIGN_IN_NOTE, SIGN_IN_WAIT};
    let mut st = Startup::default();
    welcome::on_step(&mut st, SIGN_IN_WAIT);
    assert_eq!(welcome::take_note(&mut st), None, "not the showcase");
    st.showcase = true;
    welcome::on_step(&mut st, SIGN_IN_WAIT);
    welcome::on_step(&mut st, "a second");
    welcome::on_step(&mut st, SIGN_IN_WAIT);
    assert_eq!(welcome::take_note(&mut st), Some(SIGN_IN_NOTE));
    assert_eq!(welcome::take_note(&mut st), None, "said once");
    welcome::on_step(&mut st, SIGN_IN_BACK);
    welcome::on_step(&mut st, SIGN_IN_WAIT);
    assert_eq!(welcome::take_note(&mut st), None, "one note per run");
}

#[test]
fn every_end_of_star_macronaut_has_a_count_of_its_own() {
    use macronaut_core::exec::Status;
    use macronaut_core::script::Kind;
    use macronaut_shell::usage;
    let (_, s) = macronaut_core::starters::all()
        .into_iter()
        .find(|(n, _)| *n == macronaut_core::starters::STAR_MACRONAUT)
        .expect("showcase");
    let ends: Vec<&str> = s
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, Kind::End))
        .map(|n| n.name.as_str())
        .collect();
    assert!(ends.len() >= 7, "{ends:?}");
    for end in &ends {
        let e = welcome::ending_event(Status::Done, Some(end), None);
        assert!(e.is_some() && e != Some(usage::SHOWCASE_OOPS), "{end}");
    }
    // Every ending, Esc and a failed step included, is its own asset.
    let mut all: Vec<&str> = welcome::ENDINGS.iter().map(|(_, a)| *a).collect();
    all.extend([
        usage::SHOWCASE_STARRED,
        usage::SHOWCASE_ALREADY,
        usage::SHOWCASE_SIGNED_OUT,
        usage::SHOWCASE_ERROR,
        usage::SHOWCASE_STOPPED,
        usage::SHOWCASE_OOPS,
    ]);
    for a in &all {
        assert!(usage::ONCE_ASSETS.contains(a), "{a}");
        assert!(
            usage::EVENTS.contains(&usage::event(a)),
            "{a} not on the allow-list"
        );
    }
    let n = all.len();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), n, "one asset per ending");
}

#[test]
fn starred_before_is_told_apart_from_starred_now() {
    use macronaut_core::exec::Status;
    use macronaut_shell::usage;
    let thanks = Some("thanks for becoming a stargazer");
    assert_eq!(
        welcome::ending_event(Status::Done, thanks, Some("already")),
        Some(usage::SHOWCASE_ALREADY)
    );
    assert_eq!(
        welcome::ending_event(Status::Done, thanks, Some("starred")),
        Some(usage::SHOWCASE_STARRED)
    );
    assert_eq!(
        welcome::ending_event(Status::Done, thanks, None),
        Some(usage::SHOWCASE_STARRED)
    );
}

#[test]
fn a_finished_showcase_run_counts_its_ending_from_the_run_itself() {
    use crate::runner::RunMsg;
    use macronaut_core::exec::Status;
    use macronaut_core::interp::Event;
    use macronaut_core::value::Value;
    use macronaut_shell::usage;
    let mut a = app();
    a.startup.showcase = true;
    crate::runner::glue::replay(
        &mut a,
        vec![
            RunMsg::Event {
                at: 0.1,
                event: Event::SetVar {
                    name: "ending".into(),
                    value: Value::Text("already".into()),
                },
            },
            RunMsg::Event {
                at: 0.2,
                event: Event::NodeEnter {
                    id: "e".into(),
                    desc: "End".into(),
                    name: "thanks for becoming a stargazer".into(),
                },
            },
            RunMsg::Finished {
                at: 0.3,
                status: Status::Done,
            },
        ],
        0.0,
    );
    let out = a.startup.showcase_result.expect("an outcome");
    assert_eq!(out.event, Some(usage::SHOWCASE_ALREADY));
    assert!(out.starred);
}

#[test]
fn the_end_of_the_showcase_arms_the_guide_to_clear() {
    use macronaut_core::exec::Status;
    let ctx = egui::Context::default();
    let mut a = app();
    assert!(!a.ui.clear_hint);
    a.startup.showcase = true;
    a.startup.showcase_result = Some(welcome::outcome(Status::Stopped, None, None, "log"));
    welcome::after_showcase(&mut a, &ctx);
    assert!(a.ui.clear_hint, "every ending, Esc too");
}

#[test]
fn the_new_endings_each_count_on_their_own() {
    use macronaut_core::exec::Status;
    use macronaut_shell::usage;
    for (end, asset) in [
        (
            "GitHub opened behind another window",
            usage::SHOWCASE_BEHIND,
        ),
        ("the GitHub page did not load", usage::SHOWCASE_NO_PAGE),
        ("the GitHub page lost the front", usage::SHOWCASE_LOST_FRONT),
    ] {
        assert_eq!(
            welcome::ending_event(Status::Done, Some(end), None),
            Some(asset)
        );
        let o = welcome::outcome(Status::Done, Some(end), None, "log");
        assert_eq!(o.title, welcome::OOPS_TITLE, "{end}");
    }
}
