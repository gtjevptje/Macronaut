// SPDX-License-Identifier: GPL-3.0-or-later
//! The update state machine driven by the real worker over canned HTTP
//! answers, and the hand-over command line checked against
//! what the 2.x updater passes.

use super::*;
use crate::startup::worker::run_job;
use macronaut_shell::fakes::FakeSignature;
use macronaut_shell::fakes::{FakeClock, FakeHttp, FakeReply, FakeSleeper, RecordingLauncher};
use macronaut_shell::updater::download::sha256_file;
use macronaut_shell::version::UPDATE_MANIFEST_URL;
use std::ffi::OsString;
use std::sync::atomic::AtomicBool;

const ASSET: &str =
    "https://github.com/gtjevptje/macronaut-releases/releases/download/v9.0.0/Macronaut.exe";

struct Temp(PathBuf);
impl Temp {
    fn new(tag: &str) -> Temp {
        // Tests run side by side and several ask for the same tag: each gets
        // its own folder, or one test's clean-up removes another's files.
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("mn-upd {tag} {} {n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Temp(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn facts(exe: &Path) -> Facts {
    Facts {
        exe: Some(exe.to_path_buf()),
        pid: 4242,
        development: false,
        store_managed: false,
        installed_copy: false,
    }
}

/// The asset body and its manifest; `extra` keys are merged in.
fn release(
    version: &str,
    sha_override: Option<&str>,
    extra: serde_json::Value,
) -> (FakeHttp, Vec<u8>) {
    let body = b"MZ new exe bytes".repeat(1000);
    let dir = Temp::new("hash");
    let f = dir.0.join("b");
    std::fs::write(&f, &body).unwrap();
    let sha = sha256_file(&f).unwrap();
    let mut m = serde_json::json!({
        "version": version, "url": ASSET,
        "sha256": sha_override.unwrap_or(&sha), "size": body.len(),
        "notes": "Faster canvas.", "published": "2026-12-20",
    });
    if let (Some(m), Some(extra)) = (m.as_object_mut(), extra.as_object()) {
        for (k, v) in extra {
            m.insert(k.clone(), v.clone());
        }
    }
    let http = FakeHttp::new();
    http.on(UPDATE_MANIFEST_URL, FakeReply::ok(m.to_string()));
    http.on(ASSET, FakeReply::ok(body.clone()));
    (http, body)
}

struct Run {
    flow: UpdateFlow,
    state: UpdateState,
    settings: Settings,
    effects: Vec<Effect>,
}

/// Starts the automatic check as the 4 s timer does and plays every
/// message the worker sends into the state machine.
fn auto(http: &FakeHttp, updates: &Path, settings: Settings) -> Run {
    let mut r = Run {
        flow: UpdateFlow::default(),
        state: UpdateState::default(),
        settings,
        effects: Vec::new(),
    };
    let exe = updates.join("Macronaut.exe");
    let Some(job) = start_auto(&mut r.flow, &mut r.settings, &facts(&exe), updates, 1e9) else {
        return r;
    };
    let mut msgs = Vec::new();
    run_job(
        &job,
        http,
        &FakeSleeper::default(),
        &AtomicBool::new(false),
        &mut |m| msgs.push(m),
    );
    for m in msgs {
        let e = on_msg(&mut r.flow, &mut r.state, &mut r.settings, m);
        r.effects.push(e);
    }
    r
}

#[test]
fn a_newer_release_with_unknown_keys_is_offered_downloaded_and_staged() {
    let t = Temp::new("newer");
    let (http, _) = release(
        "9.0.0",
        None,
        serde_json::json!({"urgent": true, "channel": {"x": 1}, "mandatory": false}),
    );
    let r = auto(&http, &t.0, Settings::default());
    assert_eq!(
        r.settings.last_update_check, 1e9,
        "stamped before the check"
    );
    assert_eq!(r.effects.first(), Some(&Effect::OpenDialog));
    assert_eq!(r.state.status, UpdateStatus::Ready);
    assert_eq!(r.effects.last(), Some(&Effect::SaveSettings));
    assert_eq!(r.settings.pending_update, "9.0.0");
    let staged = r.flow.staged.clone().unwrap();
    assert_eq!(staged, t.0.join("Macronaut-9.0.0.exe"));
    assert!(staged.is_file());
    assert!(!r.flow.busy);
}

#[test]
fn a_bad_hash_fails_the_download_and_keeps_no_file() {
    let t = Temp::new("badhash");
    let (http, _) = release("9.0.0", Some(&"a".repeat(64)), serde_json::json!({}));
    let r = auto(&http, &t.0, Settings::default());
    assert_eq!(r.effects.first(), Some(&Effect::OpenDialog));
    let UpdateStatus::Failed { message } = &r.state.status else {
        panic!("{:?}", r.state.status)
    };
    assert!(message.contains("integrity check"), "{message}");
    assert_eq!(r.flow.staged, None);
    assert_eq!(r.settings.pending_update, "");
    assert!(!t.0.join("Macronaut-9.0.0.exe").exists());
    assert!(!t.0.join("Macronaut-9.0.0.exe.part").exists());
}

#[test]
fn an_older_or_equal_release_is_silence() {
    for v in ["2.4.9", APP_VERSION] {
        let t = Temp::new("older");
        let (http, _) = release(v, None, serde_json::json!({}));
        let r = auto(&http, &t.0, Settings::default());
        assert_eq!(r.state.status, UpdateStatus::Idle, "{v}");
        assert!(!r.effects.contains(&Effect::OpenDialog));
        assert_eq!(http.count(ASSET), 0, "nothing downloaded for {v}");
    }
}

#[test]
fn a_skipped_version_is_neither_offered_nor_downloaded() {
    let t = Temp::new("skip");
    let (http, _) = release("9.0.0", None, serde_json::json!({}));
    let s = Settings {
        skip_version: "9.0.0".into(),
        ..Settings::default()
    };
    let r = auto(&http, &t.0, s);
    assert_eq!(r.state.status, UpdateStatus::Idle);
    assert_eq!(http.count(ASSET), 0);
}

#[test]
fn the_automatic_check_waits_six_hours_and_stays_off_when_switched_off() {
    let t = Temp::new("throttle");
    let (http, _) = release("9.0.0", None, serde_json::json!({}));
    let recent = Settings {
        last_update_check: 1e9 - 3600.0,
        ..Settings::default()
    };
    auto(&http, &t.0, recent);
    let off = Settings {
        auto_check_updates: false,
        ..Settings::default()
    };
    auto(&http, &t.0, off);
    assert!(http.calls().is_empty(), "no request at all");
}

#[test]
fn startup_errors_are_silent_but_check_now_shows_them() {
    let t = Temp::new("errors");
    let http = FakeHttp::new();
    http.on(UPDATE_MANIFEST_URL, FakeReply::status(503));
    let r = auto(&http, &t.0, Settings::default());
    assert_eq!(r.state.status, UpdateStatus::Idle);

    let mut flow = UpdateFlow::default();
    let mut state = UpdateState::default();
    let mut s = Settings::default();
    let exe = t.0.join("Macronaut.exe");
    let job = start_manual(&mut flow, &s, &facts(&exe), &t.0).unwrap();
    assert!(
        start_manual(&mut flow, &s, &facts(&exe), &t.0).is_none(),
        "one at a time"
    );
    run_job(
        &job,
        &http,
        &FakeSleeper::default(),
        &AtomicBool::new(false),
        &mut |m| {
            on_msg(&mut flow, &mut state, &mut s, m);
        },
    );
    assert_eq!(
        state.status,
        UpdateStatus::Failed {
            message: "Update check failed (HTTP 503).".into()
        }
    );
}

#[test]
fn a_store_copy_never_checks_and_a_development_build_never_downloads() {
    let t = Temp::new("store");
    let exe = t.0.join("Macronaut.exe");
    let mut f = facts(&exe);
    f.store_managed = true;
    let mut s = Settings::default();
    assert!(start_auto(&mut UpdateFlow::default(), &mut s, &f, &t.0, 1e9).is_none());
    assert!(start_manual(&mut UpdateFlow::default(), &s, &f, &t.0).is_none());
    assert_eq!(channel(&f), UpdateChannel::Store);

    let mut f = facts(&exe);
    f.development = true;
    let Some(Job::Update { download, .. }) = start_manual(&mut UpdateFlow::default(), &s, &f, &t.0)
    else {
        panic!("a development build may look")
    };
    assert_eq!(download, None, "but never downloads");
    assert_eq!(channel(&f), UpdateChannel::Source);
    let flow = UpdateFlow {
        staged: Some(exe.clone()),
        ..Default::default()
    };
    let launcher = RecordingLauncher::default();
    let log = UpdateLog::new(t.0.join("update.log"));
    let env = InstallEnv {
        launcher: &launcher,
        signature: &FakeSignature::unsigned(),
        log: &log,
        clock: &FakeClock::at(1e9),
    };
    std::fs::write(&exe, "x").unwrap();
    assert_eq!(install(&flow, &f, &env), Err(UpdateError::Development));
    assert!(launcher.spawned().is_empty(), "and never replaces anything");
}

/// The hand-over: what 2.3.7 started, and what this build starts.
#[test]
fn restart_to_update_starts_the_staged_exe_with_the_exact_2_3_7_command_line() {
    let t = Temp::new("handover");
    let install_dir = t.0.join("Program Files with spaces");
    std::fs::create_dir_all(&install_dir).unwrap();
    let exe = install_dir.join("Macronaut.exe");
    std::fs::write(&exe, "old").unwrap();
    let staged = t.0.join("updates").join("Macronaut-9.0.0.exe");
    std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
    std::fs::write(&staged, "new").unwrap();
    let flow = UpdateFlow {
        staged: Some(staged.clone()),
        ..Default::default()
    };
    let launcher = RecordingLauncher::default();
    let log = UpdateLog::new(t.0.join("update.log"));
    let env = InstallEnv {
        launcher: &launcher,
        signature: &FakeSignature::unsigned(),
        log: &log,
        clock: &FakeClock::at(1e9),
    };
    install(&flow, &facts(&exe), &env).unwrap();
    let spawned = launcher.spawned();
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0].exe, staged);
    let want: Vec<OsString> = [
        "--apply-update",
        "--target",
        exe.to_str().unwrap(),
        "--pid",
        "4242",
        "--relaunch",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    assert_eq!(spawned[0].args, want);
    assert!(
        spawned[0].new_group,
        "DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP"
    );
    // The same line, as the new exe's own parser reads it back.
    let mut argv = vec![staged.clone().into_os_string()];
    argv.extend(want);
    let back = macronaut_shell::cli::parse_apply_args(&argv)
        .unwrap()
        .unwrap();
    assert_eq!((back.target, back.pid, back.relaunch), (exe, 4242, true));
    assert!(
        std::fs::read_to_string(t.0.join("update.log"))
            .unwrap()
            .contains("signature not verified for Macronaut-9.0.0.exe")
    );
}

#[test]
fn an_installed_copy_runs_the_installer_with_its_silent_flags() {
    let t = Temp::new("installer");
    let exe = t.0.join("Macronaut.exe");
    let staged = t.0.join("Macronaut-Setup-9.0.0.exe");
    std::fs::write(&staged, "setup").unwrap();
    let flow = UpdateFlow {
        staged: Some(staged.clone()),
        ..Default::default()
    };
    let launcher = RecordingLauncher::default();
    let log = UpdateLog::new(t.0.join("update.log"));
    let env = InstallEnv {
        launcher: &launcher,
        signature: &FakeSignature::unsigned(),
        log: &log,
        clock: &FakeClock::at(1e9),
    };
    install(&flow, &facts(&exe), &env).unwrap();
    let args: Vec<String> = launcher.spawned()[0]
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        [
            "/SILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CLOSEAPPLICATIONS",
            "/RESTARTAPPLICATIONS"
        ]
    );
}

#[test]
fn progress_reads_as_a_percentage_and_an_unknown_total_as_zero() {
    let mut flow = UpdateFlow::default();
    let mut state = UpdateState::default();
    let mut s = Settings::default();
    on_msg(&mut flow, &mut state, &mut s, Msg::Progress(50, 200));
    assert_eq!(state.status, UpdateStatus::Downloading { percent: 25 });
    on_msg(&mut flow, &mut state, &mut s, Msg::Progress(50, 0));
    assert_eq!(state.status, UpdateStatus::Downloading { percent: 0 });
}
