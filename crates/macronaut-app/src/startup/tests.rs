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
        http.on(&usage::asset_url(asset), FakeReply::ok("1"));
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
