// SPDX-License-Identifier: GPL-3.0-or-later
//! The apply swap on real files with real renames. Only the old process, the
//! message box, the clock and the relaunch are faked.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::TempDir;
use macronaut_shell::fakes::{
    FailingFs, FakeClock, FakeProbe, FakeSleeper, FsOp, RecordingLauncher, RecordingNotifier,
};
use macronaut_shell::platform::{RealFs, SwapFs};
use macronaut_shell::updater::apply::{
    ApplyArgs, ApplyEnv, EXIT_FAILED, EXIT_OK, MESSAGE_TITLE, parse_apply_args, run_apply_with,
};
use macronaut_shell::updater::log::UpdateLog;

struct Scene {
    _dir: TempDir,
    target: PathBuf,
    staged: PathBuf,
    log: PathBuf,
}

/// An install folder with `Macronaut.exe` = "OLD BUILD" (path with a space)
/// and a staged `updates\Macronaut-9.9.9.exe` = "NEW BUILD".
fn scene() -> Scene {
    let dir = TempDir::new("apply");
    let app = dir.path().join("My Apps");
    let upd = dir.path().join("updates");
    fs::create_dir_all(&app).unwrap();
    fs::create_dir_all(&upd).unwrap();
    let target = app.join("Macronaut.exe");
    let staged = upd.join("Macronaut-9.9.9.exe");
    fs::write(&target, b"OLD BUILD").unwrap();
    fs::write(&staged, b"NEW BUILD").unwrap();
    let log = dir.path().join("update.log");
    Scene {
        _dir: dir,
        target,
        staged,
        log,
    }
}

struct Fakes {
    probe: FakeProbe,
    notifier: RecordingNotifier,
    sleeper: FakeSleeper,
    launcher: RecordingLauncher,
    clock: FakeClock,
}

fn fakes(probe: FakeProbe) -> Fakes {
    Fakes {
        probe,
        notifier: RecordingNotifier::default(),
        sleeper: FakeSleeper::default(),
        launcher: RecordingLauncher::default(),
        clock: FakeClock::at(1_796_515_200.0),
    }
}

fn run(s: &Scene, f: &Fakes, fs_impl: &dyn SwapFs, argv: &[&str]) -> i32 {
    let mut full: Vec<OsString> = vec!["Macronaut-9.9.9.exe".into(), "--apply-update".into()];
    full.push("--target".into());
    full.push(s.target.clone().into_os_string());
    full.extend(argv.iter().map(OsString::from));
    let args: ApplyArgs = parse_apply_args(&full).unwrap().unwrap();
    let env = ApplyEnv {
        probe: &f.probe,
        notifier: &f.notifier,
        sleeper: &f.sleeper,
        fs: fs_impl,
        launcher: &f.launcher,
        clock: &f.clock,
        log: UpdateLog::new(&s.log),
        own_exe: Ok(s.staged.clone()),
        own_version: "9.9.9",
    };
    run_apply_with(&args, &env)
}

fn old_path(target: &Path) -> PathBuf {
    target.with_file_name("Macronaut.exe.old")
}

fn log_text(s: &Scene) -> String {
    fs::read_to_string(&s.log).unwrap_or_default()
}

// Spec item 22 and 86.
#[test]
fn a_dead_pid_swaps_the_exe_keeps_the_old_one_and_logs() {
    let s = scene();
    let f = fakes(FakeProbe::none_alive());
    let rc = run(&s, &f, &RealFs, &["--pid", "4242"]);
    assert_eq!(rc, EXIT_OK);
    assert_eq!(fs::read(&s.target).unwrap(), b"NEW BUILD");
    assert_eq!(fs::read(old_path(&s.target)).unwrap(), b"OLD BUILD");
    assert_eq!(
        fs::read(&s.staged).unwrap(),
        b"NEW BUILD",
        "copied, not moved"
    );
    let log = log_text(&s);
    assert!(
        log.trim_end()
            .ends_with(&format!("updated to 9.9.9 at {}", s.target.display())),
        "{log}"
    );
    assert!(f.notifier.shown().is_empty());
    assert!(
        f.launcher.spawned().is_empty(),
        "no --relaunch, nothing started"
    );
    assert!(
        f.sleeper.sleeps().is_empty(),
        "a dead pid is not waited for"
    );
}

// Spec item 86.
#[test]
fn relaunch_starts_the_target_with_no_arguments() {
    let s = scene();
    let f = fakes(FakeProbe::none_alive());
    let rc = run(&s, &f, &RealFs, &["--pid", "1", "--relaunch"]);
    assert_eq!(rc, EXIT_OK);
    let spawned = f.launcher.spawned();
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0].exe, s.target);
    assert!(spawned[0].args.is_empty());
}

#[test]
fn a_failed_relaunch_still_exits_0() {
    let s = scene();
    let mut f = fakes(FakeProbe::none_alive());
    f.launcher = RecordingLauncher::failing();
    assert_eq!(run(&s, &f, &RealFs, &["--pid", "1", "--relaunch"]), EXIT_OK);
}

#[test]
fn a_stale_old_file_is_replaced() {
    let s = scene();
    fs::write(old_path(&s.target), b"ANCIENT").unwrap();
    let f = fakes(FakeProbe::none_alive());
    assert_eq!(run(&s, &f, &RealFs, &["--pid", "1"]), EXIT_OK);
    assert_eq!(fs::read(old_path(&s.target)).unwrap(), b"OLD BUILD");
}

#[test]
fn a_missing_target_is_simply_created() {
    let s = scene();
    fs::remove_file(&s.target).unwrap();
    let f = fakes(FakeProbe::none_alive());
    assert_eq!(run(&s, &f, &RealFs, &["--pid", "1"]), EXIT_OK);
    assert_eq!(fs::read(&s.target).unwrap(), b"NEW BUILD");
    assert!(!old_path(&s.target).exists());
}

#[test]
fn a_process_that_exits_while_waited_for_is_waited_for() {
    let s = scene();
    let f = fakes(FakeProbe::alive(&[77]).dies_after(5));
    assert_eq!(run(&s, &f, &RealFs, &["--pid", "77"]), EXIT_OK);
    assert_eq!(f.sleeper.sleeps().len(), 5);
    assert!(
        f.sleeper
            .sleeps()
            .iter()
            .all(|d| *d == Duration::from_millis(200))
    );
}

// Spec item 24.
#[test]
fn a_still_live_pid_after_30_seconds_exits_1_and_touches_nothing() {
    let s = scene();
    let f = fakes(FakeProbe::alive(&[77]));
    let rc = run(&s, &f, &RealFs, &["--pid", "77"]);
    assert_eq!(rc, EXIT_FAILED);
    assert_eq!(fs::read(&s.target).unwrap(), b"OLD BUILD");
    assert!(!old_path(&s.target).exists());
    assert_eq!(
        f.sleeper.slept(),
        Duration::from_secs(30),
        "polled for the full 30 s"
    );
    assert_eq!(f.sleeper.sleeps().len(), 150, "every 0.2 s");
    assert_eq!(
        f.probe.times_asked(),
        151,
        "and once more after the deadline"
    );
    let msg = "Macronaut is still running, so the update could not be applied. \
               Close it completely and try again.";
    assert_eq!(
        f.notifier.shown(),
        vec![(MESSAGE_TITLE.to_string(), msg.to_string())]
    );
    assert!(log_text(&s).contains(&format!("ERROR {msg}")));
}

// Spec item 23.
#[test]
fn a_failed_copy_rolls_the_rename_back() {
    let s = scene();
    let f = fakes(FakeProbe::none_alive());
    let fs_impl = FailingFs::default().fail(FsOp::Copy, 1);
    let rc = run(&s, &f, &fs_impl, &["--pid", "1"]);
    assert_eq!(rc, EXIT_FAILED);
    assert_eq!(fs::read(&s.target).unwrap(), b"OLD BUILD", "recovered");
    assert!(!old_path(&s.target).exists());
    let shown = f.notifier.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(
        shown[0].1,
        "The update could not be applied (disk full). Macronaut was left unchanged."
    );
}

#[test]
fn a_failed_first_rename_leaves_everything_as_it_was() {
    let s = scene();
    let f = fakes(FakeProbe::none_alive());
    let fs_impl = FailingFs::default().fail(FsOp::Rename, 1);
    assert_eq!(run(&s, &f, &fs_impl, &["--pid", "1"]), EXIT_FAILED);
    assert_eq!(fs::read(&s.target).unwrap(), b"OLD BUILD");
    assert!(
        f.notifier.shown()[0]
            .1
            .contains("Macronaut was left unchanged.")
    );
}

// Spec item 27.
#[test]
fn when_the_rollback_also_fails_the_message_can_be_acted_on() {
    let s = scene();
    let f = fakes(FakeProbe::none_alive());
    let fs_impl = FailingFs::default()
        .fail(FsOp::Copy, 1)
        .fail(FsOp::Rename, 2);
    let rc = run(&s, &f, &fs_impl, &["--pid", "1"]);
    assert_eq!(rc, EXIT_FAILED);
    let backup = old_path(&s.target);
    assert_eq!(
        fs::read(&backup).unwrap(),
        b"OLD BUILD",
        "the named file really holds the old build"
    );
    let shown = f.notifier.shown();
    assert_eq!(shown.len(), 1, "one message, not two");
    let msg = &shown[0].1;
    assert!(msg.contains(&backup.display().to_string()), "{msg}");
    assert!(msg.contains("Macronaut.exe"), "{msg}");
    assert_eq!(
        *msg,
        format!(
            "The update failed (disk full) AND the previous version could not be restored. \
             Your app is at:\n{}\nRename it back to Macronaut.exe to recover.",
            backup.display()
        )
    );
}
