// SPDX-License-Identifier: GPL-3.0-or-later
//! The anonymous usage counter.
//!
//! Once per UTC day a copy sends the event `day`, once per ISO week `week`,
//! to a private counter endpoint that adds one to that event's total. One
//! plain GET each, `?e=<event>` and nothing else: no identifier, no version,
//! nothing about the machine. Off with `count_usage`, off when the update
//! check is off (a user who asked the app to stay off the network is not
//! counted either), off in a Store build and in a development build. A
//! failure (anything but a final 200) is silent and leaves the day unmarked
//! for the next launch; there is no retry loop.
//!
//! The welcome and its showcase count the same way, once per copy each:
//! the welcome shown, Run or Not now, how the showcase ended, and the
//! answer to "What do you use Macronaut for?" (asked on the third launch).
//! One event each, so the total is the number of copies; nothing else is
//! sent. The totals are private: only the maintainer can read them.
//!
//! The names below keep their old `.txt` ending (they were GitHub release
//! assets until 2.5.1): settings store them in `usage_once`, and a copy that
//! already counted an event must not count it again after the update.

use std::time::Duration;

use crate::clock::{iso_week_key, utc_day};
use crate::platform::Sleeper;
use crate::settings::{Settings, SettingsStore};
use crate::updater::http::{Http, get_retrying, read_limited};

/// The private counter endpoint (an Apps Script web app on the Macronaut
/// account, counting into a private sheet). It answers 302 to
/// googleusercontent.com, then 200 `ok` (`no` for an unknown event).
pub const COUNTER_URL: &str = "https://script.google.com/macros/s/AKfycbzjxkCr44dQMsMyODRxjz_YJK3yVujxpzLBy8am-D6CkDBtB5zWM1hSuXmn9_mUmgEWQA/exec";
/// Fetched once per UTC day.
pub const DAY_ASSET: &str = "day.txt";
/// Fetched once per ISO week.
pub const WEEK_ASSET: &str = "week.txt";
/// The welcome was shown.
pub const WELCOME_SHOWN: &str = "welcome-shown.txt";
/// Run Star Macronaut was clicked.
pub const WELCOME_RUN: &str = "welcome-run.txt";
/// Not now (or the welcome was closed).
pub const WELCOME_LATER: &str = "welcome-later.txt";
/// The showcase ended starred (now or before).
pub const SHOWCASE_STARRED: &str = "showcase-starred.txt";
/// The showcase ended asking to sign in to GitHub.
pub const SHOWCASE_SIGNED_OUT: &str = "showcase-signed-out.txt";
/// The showcase ended thanking a user who had starred before.
pub const SHOWCASE_ALREADY: &str = "showcase-already.txt";
/// The showcase found no Star button.
pub const SHOWCASE_NO_BUTTON: &str = "showcase-no-button.txt";
/// The showcase clicked Star and the star did not show.
pub const SHOWCASE_NO_STAR: &str = "showcase-no-star.txt";
/// The Windows Run box did not open.
pub const SHOWCASE_NO_RUN_BOX: &str = "showcase-no-run-box.txt";
/// The Run box lost the front before Enter.
pub const SHOWCASE_RUN_BOX_LOST: &str = "showcase-run-box-lost.txt";
/// The browser never showed GitHub.
pub const SHOWCASE_NO_GITHUB: &str = "showcase-no-github.txt";
/// The browser opened GitHub behind another window.
pub const SHOWCASE_BEHIND: &str = "showcase-behind.txt";
/// The GitHub page's title showed, its buttons never did.
pub const SHOWCASE_NO_PAGE: &str = "showcase-no-page.txt";
/// The GitHub page lost the front before the star (no click went out).
pub const SHOWCASE_LOST_FRONT: &str = "showcase-lost-front.txt";
/// A step of the showcase failed (an error, not an ending of the script).
pub const SHOWCASE_ERROR: &str = "showcase-error.txt";
/// Esc stopped the showcase.
pub const SHOWCASE_STOPPED: &str = "showcase-stopped.txt";
/// The showcase ended in a way this version does not know.
pub const SHOWCASE_OOPS: &str = "showcase-oops.txt";
/// The answers to "What do you use Macronaut for?", in button order:
/// idle / clicker games, Roblox, other games, work / desktop automation,
/// testing software, other.
pub const USE_ASSETS: [&str; 6] = [
    "use-idle.txt",
    "use-roblox.txt",
    "use-games.txt",
    "use-work.txt",
    "use-testing.txt",
    "use-other.txt",
];
/// Every asset fetched at most once per copy.
pub const ONCE_ASSETS: [&str; 23] = [
    WELCOME_SHOWN,
    WELCOME_RUN,
    WELCOME_LATER,
    SHOWCASE_STARRED,
    SHOWCASE_SIGNED_OUT,
    SHOWCASE_OOPS,
    SHOWCASE_ALREADY,
    SHOWCASE_NO_BUTTON,
    SHOWCASE_NO_STAR,
    SHOWCASE_NO_RUN_BOX,
    SHOWCASE_RUN_BOX_LOST,
    SHOWCASE_NO_GITHUB,
    SHOWCASE_BEHIND,
    SHOWCASE_NO_PAGE,
    SHOWCASE_LOST_FRONT,
    SHOWCASE_ERROR,
    SHOWCASE_STOPPED,
    USE_ASSETS[0],
    USE_ASSETS[1],
    USE_ASSETS[2],
    USE_ASSETS[3],
    USE_ASSETS[4],
    USE_ASSETS[5],
];

/// Every event the endpoint accepts: its allow-list. The endpoint drops
/// any other `e`. Copy this list into the counter script when it changes.
pub const EVENTS: [&str; 25] = [
    "day",
    "week",
    "welcome-shown",
    "welcome-run",
    "welcome-later",
    "showcase-starred",
    "showcase-signed-out",
    "showcase-oops",
    "showcase-already",
    "showcase-no-button",
    "showcase-no-star",
    "showcase-no-run-box",
    "showcase-run-box-lost",
    "showcase-no-github",
    "showcase-behind",
    "showcase-no-page",
    "showcase-lost-front",
    "showcase-error",
    "showcase-stopped",
    "use-idle",
    "use-roblox",
    "use-games",
    "use-work",
    "use-testing",
    "use-other",
];

/// The event a counter name sends: the name without its `.txt`.
pub fn event(name: &str) -> &str {
    name.strip_suffix(".txt").unwrap_or(name)
}

/// Per-request timeout.
pub const TIMEOUT: Duration = Duration::from_secs(15);
/// The counter runs this long after start, on a background thread.
pub const START_DELAY: Duration = Duration::from_millis(6000);

/// The URL that counts `name` once: the endpoint with `?e=<event>` only.
pub fn count_url(name: &str) -> String {
    format!("{COUNTER_URL}?e={}", event(name))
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

/// The once-per-copy assets this copy has fetched.
fn sent(s: &Settings) -> impl Iterator<Item = &str> {
    s.usage_once.split_whitespace()
}

/// Whether the once-per-copy asset `name` is still to fetch: counting is on,
/// it was never fetched, and for a use answer, no answer was.
pub fn once_due(s: &Settings, name: &str, development: bool, store_managed: bool) -> bool {
    if !enabled(s, development, store_managed) || !ONCE_ASSETS.contains(&name) {
        return false;
    }
    let answered = |n: &str| USE_ASSETS.contains(&name) && USE_ASSETS.contains(&n);
    !sent(s).any(|n| n == name || answered(n))
}

/// Marks the once-per-copy asset `name` as fetched.
pub fn mark_once(s: &mut Settings, name: &str) {
    if !sent(s).any(|n| n == name) {
        if !s.usage_once.is_empty() {
            s.usage_once.push(' ');
        }
        s.usage_once.push_str(name);
    }
}

/// Count `name` once: one GET of [`count_url`]. True only on a final 2xx
/// (the endpoint's redirect is followed) whose body is `ok`; the endpoint
/// answers `no` to an event it does not know. Anything else, or a lost
/// connection, is false, and the caller leaves it for the next launch.
pub fn send(http: &dyn Http, sleeper: &dyn Sleeper, name: &str) -> bool {
    get_retrying(http, sleeper, &count_url(name), &[], TIMEOUT)
        .ok()
        .and_then(|r| read_limited(r.body, 256).ok())
        .is_some_and(|body| body.trim_ascii() == b"ok")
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
        if !send(http, sleeper, name) {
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
        http.on(&count_url(DAY_ASSET), FakeReply::ok("ok"));
        http.on(&count_url(WEEK_ASSET), FakeReply::ok("ok"));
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
        http.on(&count_url(DAY_ASSET), FakeReply::status(404));
        let s = FakeSleeper::default();
        assert!(ping(&store, &http, &s, THU, false, false).is_empty());
        assert_eq!(store.read(|s| s.usage_day.clone()), "");
        assert_eq!(
            http.count(&count_url(DAY_ASSET)),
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
    fn each_welcome_event_is_due_once_per_copy() {
        let mut s = Settings::default();
        for name in ONCE_ASSETS {
            assert!(once_due(&s, name, false, false), "{name}");
        }
        mark_once(&mut s, WELCOME_SHOWN);
        mark_once(&mut s, WELCOME_SHOWN);
        assert_eq!(s.usage_once, WELCOME_SHOWN);
        assert!(!once_due(&s, WELCOME_SHOWN, false, false));
        assert!(once_due(&s, WELCOME_RUN, false, false));
        assert!(!once_due(&s, DAY_ASSET, false, false), "not a once asset");
    }

    #[test]
    fn one_use_answer_per_copy() {
        let mut s = Settings::default();
        mark_once(&mut s, USE_ASSETS[1]);
        for name in USE_ASSETS {
            assert!(!once_due(&s, name, false, false), "{name}");
        }
        assert!(once_due(&s, WELCOME_RUN, false, false));
    }

    #[test]
    fn welcome_events_follow_every_off_switch() {
        for (count, check, dev, store_managed) in [
            (false, true, false, false),
            (true, false, false, false),
            (true, true, true, false),
            (true, true, false, true),
        ] {
            let s = Settings {
                count_usage: count,
                auto_check_updates: check,
                ..Settings::default()
            };
            assert!(!once_due(&s, WELCOME_SHOWN, dev, store_managed));
        }
    }

    #[test]
    fn every_event_url_carries_only_the_event() {
        for name in ONCE_ASSETS.iter().chain(&[DAY_ASSET, WEEK_ASSET]) {
            let u = count_url(name);
            let (base, query) = u.split_once('?').expect("a query");
            assert_eq!(base, COUNTER_URL, "{u}");
            let (key, value) = query.split_once('=').expect("e=");
            assert_eq!(key, "e", "{u}");
            assert!(!value.contains(['&', '=', '?', '.']), "{u}");
            assert!(
                value.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
                "{u}"
            );
            assert!(EVENTS.contains(&value), "{value} not on the allow-list");
        }
    }

    #[test]
    fn the_url_carries_nothing_about_the_user() {
        assert_eq!(
            count_url(DAY_ASSET),
            "https://script.google.com/macros/s/AKfycbzjxkCr44dQMsMyODRxjz_YJK3yVujxpzLBy8am-D6CkDBtB5zWM1hSuXmn9_mUmgEWQA/exec?e=day"
        );
        assert_eq!(
            count_url(USE_ASSETS[1]),
            format!("{COUNTER_URL}?e=use-roblox")
        );
        let (_d, store, http) = setup("usage-headers");
        ping(&store, &http, &FakeSleeper::default(), THU, false, false);
        assert_eq!(http.calls().len(), 2);
        assert!(http.calls().iter().all(|c| c.headers.is_empty()));
        assert!(http.calls().iter().all(|c| !c.url.contains("github")));
    }

    #[test]
    fn the_endpoint_allow_list_is_every_event_once() {
        let mut want: Vec<&str> = ONCE_ASSETS
            .iter()
            .chain(&[DAY_ASSET, WEEK_ASSET])
            .map(|n| event(n))
            .collect();
        want.sort_unstable();
        let mut got = EVENTS.to_vec();
        got.sort_unstable();
        assert_eq!(got, want);
        got.dedup();
        assert_eq!(got.len(), EVENTS.len(), "no duplicates");
    }

    #[test]
    fn a_redirect_to_a_200_counts() {
        let d = TempDir::new("usage-redirect");
        let store = SettingsStore::open(d.path().join("settings.json"));
        let http = FakeHttp::new();
        let echo = "https://script.googleusercontent.com/macros/echo?user_content_key=k";
        http.on(&count_url(DAY_ASSET), FakeReply::redirect(echo));
        http.on(&count_url(WEEK_ASSET), FakeReply::redirect(echo));
        http.on(echo, FakeReply::ok("ok"));
        let s = FakeSleeper::default();
        assert_eq!(
            ping(&store, &http, &s, THU, false, false),
            vec![DAY_ASSET, WEEK_ASSET]
        );
        assert_eq!(store.read(|s| s.usage_day.clone()), "2026-12-03");
    }

    #[test]
    fn a_404_or_500_leaves_it_unmarked() {
        for code in [404, 500, 302] {
            let d = TempDir::new("usage-status");
            let store = SettingsStore::open(d.path().join("settings.json"));
            let http = FakeHttp::new();
            http.on(&count_url(DAY_ASSET), FakeReply::status(code));
            http.on(&count_url(WEEK_ASSET), FakeReply::status(code));
            let s = FakeSleeper::default();
            assert!(
                ping(&store, &http, &s, THU, false, false).is_empty(),
                "{code}"
            );
            assert_eq!(store.read(|s| s.usage_day.clone()), "");
            assert_eq!(store.read(|s| s.usage_week.clone()), "");
            assert_eq!(http.count(&count_url(DAY_ASSET)), 1, "no retry loop");
        }
    }

    #[test]
    fn events_are_exactly_the_endpoints_allow_list() {
        // The live counter script's list (lead, 10 Dec 2026).
        let mut script = [
            "day",
            "week",
            "welcome-shown",
            "welcome-run",
            "welcome-later",
            "showcase-starred",
            "showcase-signed-out",
            "showcase-oops",
            "showcase-already",
            "showcase-no-button",
            "showcase-no-star",
            "showcase-no-run-box",
            "showcase-run-box-lost",
            "showcase-no-github",
            "showcase-behind",
            "showcase-no-page",
            "showcase-lost-front",
            "showcase-error",
            "showcase-stopped",
            "use-games",
            "use-work",
            "use-testing",
            "use-other",
            "use-idle",
            "use-roblox",
        ];
        let mut ours = EVENTS;
        script.sort_unstable();
        ours.sort_unstable();
        assert_eq!(ours, script);
    }

    #[test]
    fn an_answer_other_than_ok_leaves_it_unmarked() {
        for body in ["no", "", "okay", "<html>sign in</html>"] {
            let d = TempDir::new("usage-body");
            let store = SettingsStore::open(d.path().join("settings.json"));
            let http = FakeHttp::new();
            http.on(&count_url(DAY_ASSET), FakeReply::ok(body));
            http.on(&count_url(WEEK_ASSET), FakeReply::ok(body));
            let s = FakeSleeper::default();
            assert!(
                ping(&store, &http, &s, THU, false, false).is_empty(),
                "{body}"
            );
            assert_eq!(store.read(|s| s.usage_day.clone()), "");
            assert_eq!(http.count(&count_url(DAY_ASSET)), 1, "no retry loop");
        }
    }
}
