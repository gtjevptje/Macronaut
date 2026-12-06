// SPDX-License-Identifier: GPL-3.0-or-later
//! Deciding whether there is an update.

use std::path::Path;
use std::time::Duration;

use super::UpdateError;
use super::http::{GetError, Http, HttpError, NETWORK_TIMEOUT, open_asset, read_limited};
use super::manifest::{MAX_MANIFEST_BYTES, UpdateInfo, manifest_object, parse_manifest};
use crate::platform::Sleeper;
use crate::settings::{Settings, SettingsStore};

/// Minimum time between two automatic checks.
pub const UPDATE_CHECK_INTERVAL_SECS: f64 = 21_600.0;
/// The automatic check runs this long after the main window is built.
pub const STARTUP_CHECK_DELAY: Duration = Duration::from_millis(4000);

/// The manifest URL: the `update_manifest_url` setting when not blank,
/// else the built-in one.
pub fn manifest_url(settings: &Settings) -> String {
    let o = settings.update_manifest_url.trim();
    if o.is_empty() {
        crate::version::UPDATE_MANIFEST_URL.to_string()
    } else {
        o.to_string()
    }
}

/// Download and parse the manifest at `url`, with user-facing errors.
pub fn fetch_manifest(
    http: &dyn Http,
    sleeper: &dyn Sleeper,
    url: &str,
    timeout: Duration,
) -> Result<serde_json::Map<String, serde_json::Value>, UpdateError> {
    let resp = open_asset(http, sleeper, url, timeout).map_err(|e| match e {
        GetError::Insecure(u) => u,
        GetError::Http(HttpError::Status(404)) => UpdateError::NoReleases,
        GetError::Http(HttpError::Status(code)) => UpdateError::HttpStatus(code),
        GetError::Http(t) => UpdateError::Unreachable(t.to_string()),
    })?;
    let raw = read_limited(resp.body, MAX_MANIFEST_BYTES as u64 + 1)
        .map_err(|e| UpdateError::Unreachable(e.to_string()))?;
    manifest_object(&raw)
}

/// The newer release, if any. A Store build answers `None` without any
/// network call. Errors are for a manual check to show; the automatic check
/// swallows them.
pub fn check(
    current: &str,
    store_managed: bool,
    http: &dyn Http,
    sleeper: &dyn Sleeper,
    url: &str,
) -> Result<Option<UpdateInfo>, UpdateError> {
    if store_managed {
        return Ok(None);
    }
    let info = parse_manifest(&fetch_manifest(http, sleeper, url, NETWORK_TIMEOUT)?)?;
    Ok(crate::version::is_newer(&info.version, current).then_some(info))
}

/// Whether the automatic check is due at `now`: it is switched on and the
/// last one was at least six hours ago.
pub fn auto_check_due(settings: &Settings, now: f64) -> bool {
    settings.auto_check_updates && now - settings.last_update_check >= UPDATE_CHECK_INTERVAL_SECS
}

/// Whether a found release should be offered: not the version the user
/// skipped (exact string match).
pub fn worth_offering(info: &UpdateInfo, settings: &Settings) -> bool {
    info.version != settings.skip_version
}

/// Whether a found release should be downloaded in the background.
pub fn should_auto_download(settings: &Settings, development: bool) -> bool {
    !development && settings.auto_download_updates
}

/// The automatic startup check. Writes `last_update_check = now` before
/// checking (so a crash during the check does not repeat it at every start),
/// stays silent on every error (an offline user is never nagged), and drops
/// a skipped version.
pub fn startup_check(
    store: &SettingsStore,
    now: f64,
    check: impl FnOnce(&str) -> Result<Option<UpdateInfo>, UpdateError>,
) -> Option<UpdateInfo> {
    if !store.read(|s| auto_check_due(s, now)) {
        return None;
    }
    store.update(|s| s.last_update_check = now);
    let url = store.read(manifest_url);
    match check(&url) {
        Ok(Some(info)) if store.read(|s| worth_offering(&info, s)) => Some(info),
        Ok(_) => None,
        Err(e) => {
            tracing::info!(error = %e, "startup update check failed (not shown)");
            None
        }
    }
}

/// "Check now" in Settings: forgets a skipped version first, then checks and
/// returns the error for the status line.
pub fn manual_check(
    store: &SettingsStore,
    check: impl FnOnce(&str) -> Result<Option<UpdateInfo>, UpdateError>,
) -> Result<Option<UpdateInfo>, UpdateError> {
    store.update(|s| s.skip_version.clear());
    let url = store.read(manifest_url);
    check(&url)
}

fn normalise_dir(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
    s.trim_end_matches('\\').to_string()
}

/// Whether this copy was installed by the installer: the registered
/// `InstallLocation` (read by the FFI crate from the AppId's uninstall key)
/// is the exe's own folder. Only then is the installer asset used; a wrong
/// answer here costs at most the version shown in Add/Remove Programs.
pub fn is_installed_copy(exe_dir: &Path, install_location: Option<&Path>) -> bool {
    install_location.is_some_and(|loc| {
        let a = normalise_dir(loc);
        !a.is_empty() && a == normalise_dir(exe_dir)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeHttp, FakeReply, FakeSleeper};
    use crate::testutil::TempDir;
    use crate::version::UPDATE_MANIFEST_URL;

    const SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn manifest(v: &str) -> String {
        format!(r#"{{"version":"{v}","url":"https://x/Macronaut.exe","sha256":"{SHA}"}}"#)
    }

    // Spec item 12.
    #[test]
    fn check_returns_none_when_current_is_newer_and_info_when_not() {
        let http = FakeHttp::new();
        http.on(UPDATE_MANIFEST_URL, FakeReply::ok(manifest("2.4.0")));
        let s = FakeSleeper::default();
        assert_eq!(
            check("2.5.0", false, &http, &s, UPDATE_MANIFEST_URL).unwrap(),
            None
        );
        let info = check("2.3.7", false, &http, &s, UPDATE_MANIFEST_URL)
            .unwrap()
            .unwrap();
        assert_eq!(info.version, "2.4.0");
    }

    #[test]
    fn check_propagates_manifest_errors() {
        let http = FakeHttp::new();
        http.on(UPDATE_MANIFEST_URL, FakeReply::ok(r#"{"version":"2.9.0"}"#));
        let s = FakeSleeper::default();
        assert_eq!(
            check("2.3.7", false, &http, &s, UPDATE_MANIFEST_URL).unwrap_err(),
            UpdateError::ManifestMissing("url".into())
        );
    }

    #[test]
    fn fetch_errors_read_as_the_spec_says() {
        let s = FakeSleeper::default();
        let http = FakeHttp::new();
        http.on(UPDATE_MANIFEST_URL, FakeReply::status(404));
        assert_eq!(
            check("1.0", false, &http, &s, UPDATE_MANIFEST_URL)
                .unwrap_err()
                .to_string(),
            "No releases published yet."
        );
        let http = FakeHttp::new();
        http.on(UPDATE_MANIFEST_URL, FakeReply::status(503));
        assert_eq!(
            check("1.0", false, &http, &s, UPDATE_MANIFEST_URL)
                .unwrap_err()
                .to_string(),
            "Update check failed (HTTP 503)."
        );
        let http = FakeHttp::new();
        let e = check("1.0", false, &http, &s, "https://example.com/u.json").unwrap_err();
        assert!(
            e.to_string()
                .starts_with("Could not reach the update server ("),
            "{e}"
        );
    }

    // Spec item 32.
    #[test]
    fn a_store_build_never_asks_github() {
        let http = FakeHttp::new();
        let s = FakeSleeper::default();
        assert_eq!(
            check("1.0", true, &http, &s, UPDATE_MANIFEST_URL).unwrap(),
            None
        );
        assert!(http.calls().is_empty());
    }

    #[test]
    fn the_manifest_url_can_be_overridden() {
        let mut st = Settings::default();
        assert_eq!(manifest_url(&st), UPDATE_MANIFEST_URL);
        st.update_manifest_url = "  https://mirror/u.json ".into();
        assert_eq!(manifest_url(&st), "https://mirror/u.json");
    }

    fn info(v: &str) -> UpdateInfo {
        parse_manifest(manifest_object(manifest(v).as_bytes()).as_ref().unwrap()).unwrap()
    }

    // Spec item 88.
    #[test]
    fn the_startup_check_is_throttled_and_stamps_first() {
        let d = TempDir::new("check-throttle");
        let store = SettingsStore::open(d.path().join("settings.json"));
        let now = 1_000_000.0;
        let mut seen_stamp = 0.0;
        let got = startup_check(&store, now, |_| {
            seen_stamp = Settings::load(&d.path().join("settings.json")).last_update_check;
            Ok(Some(info("9.0.0")))
        });
        assert_eq!(seen_stamp, now, "written to disk before the check ran");
        assert_eq!(got.map(|i| i.version), Some("9.0.0".into()));

        let mut ran = false;
        let got = startup_check(&store, now + 21_599.0, |_| {
            ran = true;
            Ok(None)
        });
        assert!(!ran && got.is_none(), "inside six hours nothing runs");
        let got = startup_check(&store, now + 21_600.0, |_| Err(UpdateError::NoReleases));
        assert!(got.is_none(), "errors are silent");

        store.update(|s| s.auto_check_updates = false);
        assert!(startup_check(&store, now * 2.0, |_| Ok(Some(info("9.0.0")))).is_none());
    }

    #[test]
    fn a_skipped_version_is_not_offered_until_check_now() {
        let d = TempDir::new("check-skip");
        let store = SettingsStore::open(d.path().join("settings.json"));
        store.update(|s| s.skip_version = "9.0.0".into());
        assert!(startup_check(&store, 1e9, |_| Ok(Some(info("9.0.0")))).is_none());
        assert!(startup_check(&store, 2e9, |_| Ok(Some(info("9.0.1")))).is_some());
        let got = manual_check(&store, |_| Ok(Some(info("9.0.0")))).unwrap();
        assert!(got.is_some());
        assert_eq!(store.read(|s| s.skip_version.clone()), "");
    }

    #[test]
    fn the_installed_copy_is_recognised_by_its_folder() {
        let dir = Path::new(r"C:\Users\u\AppData\Local\Programs\Macronaut");
        assert!(is_installed_copy(
            dir,
            Some(Path::new(r"c:\users\u\appdata\local\programs\macronaut\"))
        ));
        assert!(!is_installed_copy(dir, Some(Path::new(r"D:\Elsewhere"))));
        assert!(!is_installed_copy(dir, None));
        assert!(!is_installed_copy(dir, Some(Path::new(""))));
    }
}
