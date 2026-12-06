// SPDX-License-Identifier: GPL-3.0-or-later
//! A panic on a worker thread lands in the session's `.fatal` file and the
//! next start harvests it as a grouped report.
//! Its own test binary, because the panic hook is process-wide.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::sync::Arc;

use common::TempDir;
use macronaut_shell::crash::harvest::{Harvest, load};
use macronaut_shell::crash::scrub::Scrubber;
use macronaut_shell::crash::send::to_event;
use macronaut_shell::crash::session::{CrashReporter, SessionEnv, install_panic_hook};
use macronaut_shell::fakes::{FakeClock, FakeProbe};

static TEST_REPORTER: CrashReporter = CrashReporter::new();

#[test]
fn a_worker_panic_becomes_a_grouped_report() {
    let d = TempDir::new("panic");
    let clock = Arc::new(FakeClock::at(1_796_515_200.0));
    assert!(TEST_REPORTER.install(
        d.path(),
        &["Macronaut.exe".to_string()],
        &SessionEnv::current("11"),
        4321,
        clock,
        Scrubber::default(),
    ));
    install_panic_hook(&TEST_REPORTER);

    let joined = std::thread::Builder::new()
        .name("script-runner".into())
        .spawn(|| panic!("the engine fell over"))
        .unwrap()
        .join();
    assert!(joined.is_err());

    // The process "dies" here: no disarm. The next start harvests it.
    let probe = FakeProbe::none_alive();
    let reports = Harvest {
        dir: d.path(),
        own_pid: 1,
        probe: &probe,
        now: 1_796_515_300.0,
        update_log: None,
        scrubber: &Scrubber::default(),
    }
    .run();
    assert_eq!(reports.len(), 1);
    let r = load(&reports[0]).unwrap();
    assert_eq!(r["silent"], false);
    let fatal = &r["fatal"][0];
    assert_eq!(fatal["kind"], "panic");
    assert_eq!(fatal["thread"], "script-runner");
    assert_eq!(fatal["message"], "the engine fell over");
    assert!(fatal["text"].as_str().unwrap().contains("stack backtrace:"));
    assert_eq!(
        r["breadcrumbs"].as_array().unwrap().last().unwrap()["kind"],
        "fatal"
    );

    let ev = to_event(&r, "0123", 0.0);
    assert_eq!(ev["exception"]["values"][0]["type"], "panic");
    assert_eq!(
        ev["exception"]["values"][0]["value"],
        "the engine fell over"
    );
    assert_eq!(ev["release"], macronaut_shell::version::APP_VERSION);
}
