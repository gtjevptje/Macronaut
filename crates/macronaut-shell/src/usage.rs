// SPDX-License-Identifier: GPL-3.0-or-later
//! The anonymous usage counter.
//!
//! Once per UTC day a copy downloads `day.txt`, once per ISO week
//! `week.txt`, both assets of one permanent release; GitHub's download
//! counts are the number of copies used. One plain GET each: no identifier,
//! no query string, nothing about the machine. Off with `count_usage`, off
//! when the update check is off (a user who asked the app to stay off the
//! network is not counted either), off in a Store build and in a development
//! build. A failure is silent and leaves the day unmarked for the next
//! launch; there is no retry loop.

use std::time::Duration;

use crate::clock::{iso_week_key, utc_day};
use crate::platform::Sleeper;
use crate::settings::{Settings, SettingsStore};
use crate::updater::http::{Http, get_retrying, read_limited};

/// The repository holding the counter release.
pub const COUNTER_REPO: &str = "gtjevptje/macronaut-usage";
/// The counter release's tag.
pub const COUNTER_TAG: &str = "counter";
/// Fetched once per UTC day.
pub const DAY_ASSET: &str = "day.txt";
/// Fetched once per ISO week.
pub const WEEK_ASSET: &str = "week.txt";
/// Per-request timeout.
pub const TIMEOUT: Duration = Duration::from_secs(15);
/// The counter runs this long after start, on a background thread.
pub const START_DELAY: Duration = Duration::from_millis(6000);

/// The URL of one counter asset.
pub fn asset_url(name: &str) -> String {
    format!("https://github.com/{COUNTER_REPO}/releases/download/{COUNTER_TAG}/{name}")
}

/// Whether counting is on for this copy.
pub fn enabled(s: &Settings, development: bool, store_managed: bool) -> bool {
    !development && !store_managed && s.count_usage && s.auto_check_updates
}

/// The assets still to fetch for the day and week of `now`.
pub fn due(s: &Settings, now: f64, development: bool, store_managed: bool) -> Vec<&'static str> {
    if !enabled(s, development, store_managed) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if s.usage_day != utc_day(now) {
        out.push(DAY_ASSET);
    }
    if s.usage_week != iso_week_key(now) {
        out.push(WEEK_ASSET);
    }
    out
}

/// Fetch whatever is due and mark each success in the settings. Returns the
/// assets counted.
pub fn ping(
    store: &SettingsStore,
    http: &dyn Http,
    sleeper: &dyn Sleeper,
    now: f64,
    development: bool,
    store_managed: bool,
) -> Vec<&'static str> {
    let todo = store.read(|s| due(s, now, development, store_managed));
    let mut counted = Vec::new();
    for name in todo {
        let ok = get_retrying(http, sleeper, &asset_url(name), &[], TIMEOUT)
            .ok()
            .is_some_and(|r| read_limited(r.body, 256).is_ok());
        if !ok {
            continue;
        }
        if name == DAY_ASSET {
            store.update(|s| s.usage_day = utc_day(now));
        } else {
            store.update(|s| s.usage_week = iso_week_key(now));
        }
        counted.push(name);
    }
    counted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeHttp, FakeReply, FakeSleeper};
    use crate::testutil::TempDir;

    // Thursday 3 Dec 2026, Friday 4 Dec 2026, Monday 7 Dec 2026 (UTC noon).
    const THU: f64 = 1_796_256_000.0 + 43_200.0;
    const FRI: f64 = THU + 86_400.0;
    const MON: f64 = THU + 4.0 * 86_400.0;

    fn setup(tag: &str) -> (TempDir, SettingsStore, FakeHttp) {
        let d = TempDir::new(tag);
        let store = SettingsStore::open(d.path().join("settings.json"));
        let http = FakeHttp::new();
        http.on(&asset_url(DAY_ASSET), FakeReply::ok("1"));
        http.on(&asset_url(WEEK_ASSET), FakeReply::ok("1"));
        (d, store, http)
    }

    // Spec item 60.
    #[test]
    fn first_run_counts_day_and_week_once_and_the_next_day_only_the_day() {
        let (_d, store, http) = setup("usage-first");
        let s = FakeSleeper::default();
        assert_eq!(
            ping(&store, &http, &s, THU, false, false),
            vec![DAY_ASSET, WEEK_ASSET]
        );
        assert_eq!(store.read(|s| s.usage_day.clone()), "2026-12-03");
        assert_eq!(store.read(|s| s.usage_week.clone()), "2026-W49");
        assert!(ping(&store, &http, &s, THU + 60.0, false, false).is_empty());
        assert_eq!(ping(&store, &http, &s, FRI, false, false), vec![DAY_ASSET]);
        assert_eq!(
            ping(&store, &http, &s, MON, false, false),
            vec![DAY_ASSET, WEEK_ASSET]
        );
    }

    // Spec item 61.
    #[test]
    fn a_failure_leaves_it_unmarked() {
        let d = TempDir::new("usage-fail");
        let store = SettingsStore::open(d.path().join("settings.json"));
        let http = FakeHttp::new();
        http.on(&asset_url(DAY_ASSET), FakeReply::status(404));
        let s = FakeSleeper::default();
        assert!(ping(&store, &http, &s, THU, false, false).is_empty());
        assert_eq!(store.read(|s| s.usage_day.clone()), "");
        assert_eq!(
            http.count(&asset_url(DAY_ASSET)),
            1,
            "no retry loop on an answer"
        );
    }

    #[test]
    fn every_off_switch_sends_nothing() {
        for (count, check, dev, store_managed) in [
            (false, true, false, false),
            (true, false, false, false),
            (true, true, true, false),
            (true, true, false, true),
        ] {
            let (_d, store, http) = setup("usage-off");
            store.update(|s| {
                s.count_usage = count;
                s.auto_check_updates = check;
            });
            let s = FakeSleeper::default();
            assert!(ping(&store, &http, &s, THU, dev, store_managed).is_empty());
            assert!(http.calls().is_empty());
        }
    }

    #[test]
    fn the_url_carries_nothing_about_the_user() {
        let u = asset_url(DAY_ASSET);
        assert_eq!(
            u,
            "https://github.com/gtjevptje/macronaut-usage/releases/download/counter/day.txt"
        );
        assert!(!u.contains('?'));
        let (_d, store, http) = setup("usage-headers");
        ping(&store, &http, &FakeSleeper::default(), THU, false, false);
        assert!(http.calls().iter().all(|c| c.headers.is_empty()));
    }
}
