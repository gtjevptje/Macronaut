// SPDX-License-Identifier: GPL-3.0-or-later
//! Check, download and verify end to end with a fake HTTP client and a real
//! `updates` folder.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::fs;

use common::{TempDir, sha_hex};
use macronaut_shell::fakes::{
    FakeClock, FakeHttp, FakeReply, FakeSignature, FakeSleeper, RecordingLauncher,
};
use macronaut_shell::paths::DataDir;
use macronaut_shell::settings::SettingsStore;
use macronaut_shell::updater::UpdateError;
use macronaut_shell::updater::apply::{StartUpdate, start_update};
use macronaut_shell::updater::check::{check, manifest_url, startup_check};
use macronaut_shell::updater::cleanup::cleanup;
use macronaut_shell::updater::download::Downloader;
use macronaut_shell::updater::log::UpdateLog;
use macronaut_shell::version::{UPDATE_MANIFEST_URL, UPDATE_REPO};

const ASSET: &str =
    "https://github.com/gtjevptje/macronaut-releases/releases/download/v9.9.9/Macronaut.exe";
const NEW: &[u8] = b"NEW BUILD, the rust exe";

/// The manifest `tools/release.py` writes, with the keys old copies ignore.
fn manifest(sha: &str, size: usize) -> String {
    format!(
        r#"{{
  "version": "9.9.9",
  "url": "{ASSET}",
  "sha256": "{sha}",
  "size": {size},
  "notes": "Rewritten in Rust.",
  "published": "2026-12-06",
  "mandatory": false,
  "urgent": false
}}"#
    )
}

fn run(http: &FakeHttp, dir: &TempDir) -> Result<std::path::PathBuf, UpdateError> {
    let s = FakeSleeper::default();
    let info = check("2.5.0", false, http, &s, UPDATE_MANIFEST_URL)?.expect("newer");
    let dl = Downloader {
        http,
        sleeper: &s,
        dest_dir: DataDir::at(dir.path()).updates_dir(),
        store_managed: false,
        installed_copy: false,
    };
    dl.download(&info, &mut |_, _| {}, &|| false)
}

// Spec item 28: the manifest points at UPDATE_REPO and the updater accepts
// what the release tool writes.
#[test]
fn a_published_release_is_found_downloaded_and_verified() {
    assert!(ASSET.contains(UPDATE_REPO));
    let dir = TempDir::new("flow-ok");
    let http = FakeHttp::new();
    http.on(
        UPDATE_MANIFEST_URL,
        FakeReply::ok(manifest(&sha_hex(NEW), NEW.len())),
    );
    http.on(ASSET, FakeReply::ok(NEW));
    let staged = run(&http, &dir).unwrap();
    assert_eq!(
        staged,
        dir.path().join("updates").join("Macronaut-9.9.9.exe")
    );
    assert_eq!(fs::read(&staged).unwrap(), NEW);
    let names: Vec<_> = fs::read_dir(dir.path().join("updates"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1, "no .part left behind");
}

#[test]
fn a_wrong_hash_is_refused_and_nothing_is_kept() {
    let dir = TempDir::new("flow-hash");
    let http = FakeHttp::new();
    http.on(
        UPDATE_MANIFEST_URL,
        FakeReply::ok(manifest(&sha_hex(b"something else"), NEW.len())),
    );
    http.on(ASSET, FakeReply::ok(NEW));
    assert_eq!(run(&http, &dir).unwrap_err(), UpdateError::Integrity);
    assert_eq!(fs::read_dir(dir.path().join("updates")).unwrap().count(), 0);
}

#[test]
fn a_wrong_size_is_refused_and_nothing_is_kept() {
    let dir = TempDir::new("flow-size");
    let http = FakeHttp::new();
    http.on(
        UPDATE_MANIFEST_URL,
        FakeReply::ok(manifest(&sha_hex(NEW), NEW.len() + 1)),
    );
    http.on(ASSET, FakeReply::ok(NEW));
    let e = run(&http, &dir).unwrap_err();
    assert_eq!(
        e.to_string(),
        format!(
            "Downloaded file is {} bytes, expected {}.",
            NEW.len(),
            NEW.len() + 1
        )
    );
    assert_eq!(fs::read_dir(dir.path().join("updates")).unwrap().count(), 0);
}

// Spec item 17: both the manifest and the asset come over the API when the
// web host drops the connection.
#[test]
fn the_api_route_serves_a_whole_update_when_the_web_host_refuses() {
    let dir = TempDir::new("flow-api");
    let http = FakeHttp::new();
    let api = "https://api.github.com/repos/gtjevptje/macronaut-releases/releases/latest";
    http.on(UPDATE_MANIFEST_URL, FakeReply::reset());
    http.on(ASSET, FakeReply::reset());
    http.on(
        api,
        FakeReply::ok(
            r#"{"assets":[{"name":"update.json","url":"https://api.github.com/a/1"},
                          {"name":"Macronaut.exe","url":"https://api.github.com/a/2"}]}"#,
        ),
    );
    http.on(
        "https://api.github.com/a/1",
        FakeReply::ok(manifest(&sha_hex(NEW), NEW.len())),
    );
    http.on("https://api.github.com/a/2", FakeReply::ok(NEW));
    let staged = run(&http, &dir).unwrap();
    assert_eq!(fs::read(staged).unwrap(), NEW);
    assert_eq!(
        http.count(UPDATE_MANIFEST_URL),
        3,
        "retried before falling back"
    );
}

#[test]
fn a_truncated_transfer_is_caught_by_the_size() {
    let dir = TempDir::new("flow-short");
    let http = FakeHttp::new();
    http.on(
        UPDATE_MANIFEST_URL,
        FakeReply::ok(manifest(&sha_hex(NEW), NEW.len())),
    );
    http.on(
        ASSET,
        FakeReply::Body {
            body: NEW[..10].to_vec(),
            content_length: Some(NEW.len() as u64),
        },
    );
    assert!(matches!(
        run(&http, &dir).unwrap_err(),
        UpdateError::WrongSize { .. }
    ));
}

// Spec item 88 with item 32: the startup check of a Store build is silent
// and never touches the network.
#[test]
fn startup_check_of_a_store_build_reports_nothing() {
    let dir = TempDir::new("flow-store");
    let store = SettingsStore::open(dir.path().join("settings.json"));
    let http = FakeHttp::new();
    let s = FakeSleeper::default();
    let got = startup_check(&store, 1e9, |url| check("2.5.0", true, &http, &s, url));
    assert!(got.is_none());
    assert!(http.calls().is_empty());
    assert_eq!(store.read(manifest_url), UPDATE_MANIFEST_URL);
}

// Spec items 19, 36, 38 and 87: the old-process side hands over with the
// exact command line, an installer is run and never swapped, and the next
// start cleans up.
#[test]
fn the_running_copy_hands_over_and_the_next_start_cleans_up() {
    let dir = TempDir::new("flow-handover");
    let app = dir.path().join("Program Folder");
    fs::create_dir_all(&app).unwrap();
    let own = app.join("Macronaut.exe");
    fs::write(&own, b"OLD").unwrap();
    let updates = dir.path().join("updates");
    fs::create_dir_all(&updates).unwrap();
    let staged = updates.join("Macronaut-9.9.9.exe");
    fs::write(&staged, NEW).unwrap();
    let log = UpdateLog::new(dir.path().join("update.log"));
    let clock = FakeClock::at(1_796_515_200.0);
    let launcher = RecordingLauncher::default();
    let sig = FakeSignature::unsigned();
    macro_rules! req {
        ($staged:expr, $store:expr, $dev:expr) => {
            StartUpdate {
                staged: $staged,
                own_exe: &own,
                own_pid: 4321,
                relaunch: true,
                store_managed: $store,
                development: $dev,
                launcher: &launcher,
                signature: &sig,
                require_signature: false,
                log: &log,
                clock: &clock,
            }
        };
    }

    start_update(&req!(&staged, false, false)).unwrap();
    let call = launcher.spawned().pop().unwrap();
    assert_eq!(call.exe, staged);
    let args: Vec<String> = call
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        vec![
            "--apply-update".to_string(),
            "--target".into(),
            own.to_string_lossy().into_owned(),
            "--pid".into(),
            "4321".into(),
            "--relaunch".into()
        ]
    );
    assert!(call.new_group);
    let text = fs::read_to_string(log.path()).unwrap();
    assert!(text.contains(
        "signature not verified for Macronaut-9.9.9.exe: not signed (allowed - REQUIRE_SIGNATURE is off)"
    ));

    // Refusals.
    assert_eq!(
        start_update(&req!(&staged, true, false)).unwrap_err(),
        UpdateError::StoreApply
    );
    assert_eq!(
        start_update(&req!(&staged, false, true)).unwrap_err(),
        UpdateError::Development
    );
    let gone = updates.join("Macronaut-0.0.0.exe");
    assert_eq!(
        start_update(&req!(&gone, false, false)).unwrap_err(),
        UpdateError::StagedMissing
    );
    let mut strict = req!(&staged, false, false);
    strict.require_signature = true;
    assert_eq!(start_update(&strict).unwrap_err(), UpdateError::NotSigned);

    // An installer is run, never swapped.
    let setup = updates.join("Macronaut-Setup-9.9.9.exe");
    fs::write(&setup, b"SETUP").unwrap();
    start_update(&req!(&setup, false, true)).unwrap();
    let call = launcher.spawned().pop().unwrap();
    assert_eq!(call.exe, setup);
    let args: Vec<String> = call
        .args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args,
        vec![
            "/SILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CLOSEAPPLICATIONS",
            "/RESTARTAPPLICATIONS"
        ]
    );
    assert!(!args.iter().any(|a| a == "--apply-update"));

    // The swap happened (simulated); the new version starts and cleans up.
    fs::write(app.join("Macronaut.exe.old"), b"OLD").unwrap();
    fs::write(updates.join("Macronaut-9.9.9.exe.part"), b"x").unwrap();
    let c = cleanup(Some(&own), &updates, "9.9.9");
    assert!(!app.join("Macronaut.exe.old").exists());
    assert!(staged.exists(), "the running version's own file stays");
    assert!(!setup.exists());
    assert_eq!(c.removed.len(), 3);
}
