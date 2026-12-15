// SPDX-License-Identifier: GPL-3.0-or-later
//! The anonymous usage counter.
//!
//! Once per UTC day a copy sends the event `day`, once per ISO week `week`,
//! to a private counter endpoint that adds one to that event's total. One
//! plain GET each, `?e=<event>` and nothing else: no identifier, no version,
//! nothing about the machine. Off with `count_usage`, off when the update
//! check is off (a user who asked the app to stay off the network is not
//! counted either), and off in a development build. A Store build never
//! checks for updates, so there `count_usage` alone decides; a Store copy
//! also sends `week-store` once per ISO week, so the Store's share shows. A
//! failure (anything but a final 200) is silent and leaves the event
//! unmarked for the next launch; there is no retry loop.
//!
//! Since 2.5.5 the counter also tells (each one event, nothing else):
//! - whether new copies come back: `back-day1` once when a new copy opens on
//!   the UTC day right after its first start, `back-day7` once the first
//!   time it opens 7 or more days after it. Only a copy that counted its
//!   first start ([`FIRST_START_ASSET`]) has a first day; an updated copy
//!   never sends these.
//! - first real use, once per copy: `first-clicker` when the auto-clicker
//!   first runs, `first-script` when a script first runs.
//! - used, not just opened, once per UTC day: `ran`, plus `ran-clicker`
//!   and/or `ran-script`.
//! - the Give feedback box, once per UTC day: `feedback-opened`,
//!   `feedback-sent` (a send that went).
//!
//! Those activity events are sent when they happen, from a background job;
//! they wait in `usage_pending` until a final 200, and whatever is still
//! waiting goes out at the next start.
//!
//! The answer to "What do you use Macronaut for?" (asked on the third
//! launch) counts the same way, once per copy: one event, so the total is
//! the number of copies; nothing else is sent.
//!
//! A new copy counts its first start once ([`FIRST_START_ASSET`]), so the
//! number of new copies a day can be told apart from updates. It goes out
//! with the first `day` of a copy that never counted a day and has started
//! at most three times; an updated copy (any 2.x that counted before, the
//! Python app included) never sends it. The totals are private: only the maintainer can read them.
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
/// The first start of a new copy. It keeps the event name of the 2.5.0-2.5.2
/// welcome, which was shown once on a copy's first start: the server
/// already accepts it, and its daily column goes on meaning "new copies".
/// The welcome itself is gone (2.5.3); removing it took this count with it
/// until 2.5.5.
pub const FIRST_START_ASSET: &str = "welcome-shown.txt";
/// The first start counts only up to this launch (a first start without a
/// network tries again at the next starts).
pub const FIRST_START_LAUNCHES: i64 = 3;
/// A new copy opened on the UTC day right after its first start.
pub const BACK_DAY1: &str = "back-day1";
/// A new copy opened 7 or more days after its first start (once).
pub const BACK_DAY7: &str = "back-day7";
/// A Store copy, once per ISO week.
pub const WEEK_STORE: &str = "week-store";
/// The auto-clicker ran for the first time on this copy.
pub const FIRST_CLICKER: &str = "first-clicker";
/// A script ran for the first time on this copy.
pub const FIRST_SCRIPT: &str = "first-script";
/// Something ran today.
pub const RAN: &str = "ran";
/// The auto-clicker ran today.
pub const RAN_CLICKER: &str = "ran-clicker";
/// A script ran today.
pub const RAN_SCRIPT: &str = "ran-script";
/// The Give feedback box opened today.
pub const FEEDBACK_OPENED: &str = "feedback-opened";
/// A feedback send went today.
pub const FEEDBACK_SENT: &str = "feedback-sent";
/// Activity events counted once per copy.
pub const FIRST_USE_EVENTS: [&str; 2] = [FIRST_CLICKER, FIRST_SCRIPT];
/// Activity events counted once per UTC day.
pub const DAILY_EVENTS: [&str; 5] = [RAN, RAN_CLICKER, RAN_SCRIPT, FEEDBACK_OPENED, FEEDBACK_SENT];
/// Every asset fetched at most once per copy at a start.
pub const ONCE_ASSETS: [&str; 9] = [
    FIRST_START_ASSET,
    BACK_DAY1,
    BACK_DAY7,
    USE_ASSETS[0],
    USE_ASSETS[1],
    USE_ASSETS[2],
    USE_ASSETS[3],
    USE_ASSETS[4],
    USE_ASSETS[5],
];

/// Every event the endpoint accepts: its allow-list. The endpoint drops
/// any other `e`. Copy this list into the counter script when it changes.
pub const EVENTS: [&str; 19] = [
    "day",
    "week",
    "welcome-shown",
    "use-idle",
    "use-roblox",
    "use-games",
    "use-work",
    "use-testing",
    "use-other",
    BACK_DAY1,
    BACK_DAY7,
    WEEK_STORE,
    FIRST_CLICKER,
    FIRST_SCRIPT,
    RAN,
    RAN_CLICKER,
    RAN_SCRIPT,
    FEEDBACK_OPENED,
    FEEDBACK_SENT,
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

/// Whether counting is on for this copy. A Store build never checks for
/// updates (the Store does), so there `count_usage` alone decides.
pub fn enabled(s: &Settings, development: bool, store_managed: bool) -> bool {
    !development && s.count_usage && (store_managed || s.auto_check_updates)
}

/// The UTC day number (days since 1970-01-01) of `now`.
fn day_number(now: f64) -> i64 {
    (now / 86_400.0).floor() as i64
}

/// The day number of a `YYYY-MM-DD` day, the inverse of
/// [`crate::clock::utc_day`].
fn parse_day(day: &str) -> Option<i64> {
    let mut it = day.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Remembers the UTC day of a new copy's first start, once: only a copy
/// whose first start is still to count ([`FIRST_START_ASSET`]) gets one.
/// Returns whether it changed the settings.
pub fn note_first_day(s: &mut Settings, now: f64, development: bool, store_managed: bool) -> bool {
    if !s.usage_first_day.is_empty()
        || !first_start(s)
        || !once_due(s, FIRST_START_ASSET, development, store_managed)
    {
        return false;
    }
    s.usage_first_day = utc_day(now);
    true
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
    if first_start(s) && once_due(s, FIRST_START_ASSET, development, store_managed) {
        out.push(FIRST_START_ASSET);
    }
    if let Some(first) = parse_day(&s.usage_first_day) {
        let today = day_number(now);
        if today == first + 1 && once_due(s, BACK_DAY1, development, store_managed) {
            out.push(BACK_DAY1);
        }
        if today >= first + 7 && once_due(s, BACK_DAY7, development, store_managed) {
            out.push(BACK_DAY7);
        }
    }
    if store_managed && s.usage_store_week != iso_week_key(now) {
        out.push(WEEK_STORE);
    }
    out
}

/// Marks the start asset `name` as counted at `now`.
pub fn mark_asset(s: &mut Settings, name: &str, now: f64) {
    if name == DAY_ASSET {
        s.usage_day = utc_day(now);
    } else if name == WEEK_ASSET {
        s.usage_week = iso_week_key(now);
    } else if name == WEEK_STORE {
        s.usage_store_week = iso_week_key(now);
    } else {
        mark_once(s, name);
    }
}

/// Something worth one count happened in the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    /// The auto-clicker started running.
    Clicker,
    /// A script started running.
    Script,
    /// The Give feedback box opened.
    FeedbackOpened,
    /// A feedback send went.
    FeedbackSent,
}

impl Activity {
    fn events(self) -> &'static [&'static str] {
        match self {
            Activity::Clicker => &[FIRST_CLICKER, RAN, RAN_CLICKER],
            Activity::Script => &[FIRST_SCRIPT, RAN, RAN_SCRIPT],
            Activity::FeedbackOpened => &[FEEDBACK_OPENED],
            Activity::FeedbackSent => &[FEEDBACK_SENT],
        }
    }
}

/// The waiting activity tokens.
fn waiting(s: &Settings) -> impl Iterator<Item = &str> {
    s.usage_pending.split_whitespace()
}

/// The UTC day the daily event `e` was last counted.
fn daily_day<'a>(s: &'a Settings, e: &str) -> Option<&'a str> {
    s.usage_daily
        .split_whitespace()
        .find_map(|kv| kv.strip_prefix(e)?.strip_prefix('='))
}

/// The event a waiting token counts (`ran@2026-12-15` → `ran`), when it is
/// one this version knows, and its day for a daily one.
pub fn token_event(token: &str) -> Option<(&'static str, Option<&str>)> {
    let (name, day) = match token.split_once('@') {
        Some((n, d)) => (n, Some(d)),
        None => (token, None),
    };
    if let Some(&e) = FIRST_USE_EVENTS.iter().find(|e| **e == name) {
        return day.is_none().then_some((e, None));
    }
    let &e = DAILY_EVENTS.iter().find(|e| **e == name)?;
    day.filter(|d| parse_day(d).is_some()).map(|d| (e, Some(d)))
}

/// Notes that `a` happened at `now`: each of its events still to count (a
/// first use never counted, a daily event not counted today) waits in
/// `usage_pending` until it is sent. Returns the tokens it added, to send
/// now; nothing with counting off. A daily event keeps one waiting day: a
/// newer day replaces an older unsent one.
pub fn happened(
    s: &mut Settings,
    a: Activity,
    now: f64,
    development: bool,
    store_managed: bool,
) -> Vec<String> {
    if !enabled(s, development, store_managed) {
        return Vec::new();
    }
    let today = utc_day(now);
    let mut added = Vec::new();
    for &e in a.events() {
        let token = if FIRST_USE_EVENTS.contains(&e) {
            if sent(s).any(|n| n == e) {
                continue;
            }
            e.to_string()
        } else {
            if daily_day(s, e) == Some(today.as_str()) {
                continue;
            }
            format!("{e}@{today}")
        };
        if waiting(s).any(|t| t == token) {
            continue;
        }
        let kept: Vec<String> = waiting(s)
            .filter(|t| t.split_once('@').is_none_or(|(n, _)| n != e))
            .map(str::to_string)
            .chain(std::iter::once(token.clone()))
            .collect();
        s.usage_pending = kept.join(" ");
        added.push(token);
    }
    added
}

/// The activity tokens still to send (none with counting off).
pub fn pending(s: &Settings, development: bool, store_managed: bool) -> Vec<String> {
    if !enabled(s, development, store_managed) {
        return Vec::new();
    }
    waiting(s)
        .filter(|t| token_event(t).is_some())
        .map(str::to_string)
        .collect()
}

/// The waiting token `token` was counted: it stops waiting, a first use is
/// marked for good, a daily event for its day.
pub fn mark_token(s: &mut Settings, token: &str) {
    let kept: Vec<&str> = waiting(s).filter(|t| *t != token).collect();
    s.usage_pending = kept.join(" ");
    match token_event(token) {
        Some((e, None)) => mark_once(s, e),
        Some((e, Some(day))) => {
            if daily_day(s, e).is_some_and(|d| d >= day) {
                return;
            }
            let mut days: Vec<String> = s
                .usage_daily
                .split_whitespace()
                .filter(|kv| kv.split_once('=').is_none_or(|(n, _)| n != e))
                .map(str::to_string)
                .collect();
            days.push(format!("{e}={day}"));
            s.usage_daily = days.join(" ");
        }
        None => {}
    }
}

/// Count a waiting token: one GET of its event. False for a token this
/// version does not know (nothing is sent).
pub fn send_token(http: &dyn Http, sleeper: &dyn Sleeper, token: &str) -> bool {
    token_event(token).is_some_and(|(e, _)| send(http, sleeper, e))
}

/// Whether this is a new copy's first start, still to count: it never
/// counted a day, and it has started at least once and at most
/// [`FIRST_START_LAUNCHES`] times.
fn first_start(s: &Settings) -> bool {
    s.usage_day.is_empty() && (1..=FIRST_START_LAUNCHES).contains(&s.launch_count)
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
    if store.read(|s| {
        let mut probe = s.clone();
        note_first_day(&mut probe, now, development, store_managed)
    }) {
        store.update(|s| {
            note_first_day(s, now, development, store_managed);
        });
    }
    let todo = store.read(|s| due(s, now, development, store_managed));
    let mut counted = Vec::new();
    for name in todo {
        if !send(http, sleeper, name) {
            continue;
        }
        store.update(|s| mark_asset(s, name, now));
        counted.push(name);
    }
    for token in store.read(|s| pending(s, development, store_managed)) {
        if send_token(http, sleeper, &token) {
            store.update(|s| mark_token(s, &token));
        }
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
            (false, true, false, true),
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
    fn each_once_event_is_due_once_per_copy() {
        let mut s = Settings::default();
        for name in ONCE_ASSETS {
            assert!(once_due(&s, name, false, false), "{name}");
        }
        mark_once(&mut s, USE_ASSETS[0]);
        mark_once(&mut s, USE_ASSETS[0]);
        assert_eq!(s.usage_once, USE_ASSETS[0]);
        assert!(!once_due(&s, USE_ASSETS[0], false, false));
        assert!(!once_due(&s, DAY_ASSET, false, false), "not a once asset");
        // Events of older versions stay in `usage_once` and are not sent.
        assert!(!once_due(&s, "welcome-run.txt", false, false));
    }

    #[test]
    fn a_new_copy_counts_its_first_start_once() {
        let mut s = Settings {
            launch_count: 1,
            ..Settings::default()
        };
        assert_eq!(
            due(&s, THU, false, false),
            vec![DAY_ASSET, WEEK_ASSET, FIRST_START_ASSET]
        );
        assert_eq!(event(FIRST_START_ASSET), "welcome-shown");
        mark_once(&mut s, FIRST_START_ASSET);
        assert!(!due(&s, THU, false, false).contains(&FIRST_START_ASSET));
    }

    #[test]
    fn a_first_start_without_network_counts_at_the_next_start() {
        let s = Settings {
            launch_count: 2,
            ..Settings::default()
        };
        assert!(due(&s, THU, false, false).contains(&FIRST_START_ASSET));
    }

    #[test]
    fn an_updated_copy_never_counts_as_a_first_start() {
        // A copy that counted a day before (any 2.x, the Python app too),
        // or one launched many times, is not new.
        for (day, launches) in [("2026-12-01", 1), ("2026-12-01", 40), ("", 4), ("", 0)] {
            let s = Settings {
                usage_day: day.into(),
                launch_count: launches,
                ..Settings::default()
            };
            assert!(
                !due(&s, THU, false, false).contains(&FIRST_START_ASSET),
                "{day:?} {launches}"
            );
        }
        // A 2.5.0-2.5.2 copy that sent the welcome event already.
        let mut s = Settings {
            launch_count: 1,
            ..Settings::default()
        };
        mark_once(&mut s, FIRST_START_ASSET);
        assert!(!due(&s, THU, false, false).contains(&FIRST_START_ASSET));
    }

    #[test]
    fn the_first_start_follows_every_off_switch() {
        for (count, check, dev, store_managed) in [
            (false, true, false, false),
            (true, false, false, false),
            (true, true, true, false),
            (false, true, false, true),
        ] {
            let s = Settings {
                launch_count: 1,
                count_usage: count,
                auto_check_updates: check,
                ..Settings::default()
            };
            assert!(due(&s, THU, dev, store_managed).is_empty());
        }
    }

    #[test]
    fn one_use_answer_per_copy() {
        let mut s = Settings::default();
        mark_once(&mut s, USE_ASSETS[1]);
        for name in USE_ASSETS {
            assert!(!once_due(&s, name, false, false), "{name}");
        }
    }

    #[test]
    fn once_events_follow_every_off_switch() {
        for (count, check, dev, store_managed) in [
            (false, true, false, false),
            (true, false, false, false),
            (true, true, true, false),
            (false, true, false, true),
        ] {
            let s = Settings {
                count_usage: count,
                auto_check_updates: check,
                ..Settings::default()
            };
            assert!(!once_due(&s, USE_ASSETS[0], dev, store_managed));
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
                value
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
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
            .chain(&[DAY_ASSET, WEEK_ASSET, WEEK_STORE])
            .chain(&FIRST_USE_EVENTS)
            .chain(&DAILY_EVENTS)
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
        // The counter script's list (lead, 10 Dec 2026), with the 2.5.5
        // events added in private/counter/Code.gs (deployed by the lead).
        let mut script = [
            "back-day1",
            "back-day7",
            "week-store",
            "first-clicker",
            "first-script",
            "ran",
            "ran-clicker",
            "ran-script",
            "feedback-opened",
            "feedback-sent",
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
        // The live script still accepts the welcome and showcase events of
        // 2.5.0-2.5.2; this version sends none of them but welcome-shown
        // (now a new copy's first start), and nothing the script would drop.
        script.sort_unstable();
        for e in EVENTS {
            assert!(script.contains(&e), "{e} is not on the live list");
        }
        assert!(
            EVENTS
                .iter()
                .filter(|e| **e != "welcome-shown")
                .all(|e| !e.starts_with("welcome-") && !e.starts_with("showcase-"))
        );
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

    // --- 2.5.5: return rate, first use, used days, feedback, Store ---

    fn fresh(tag: &str) -> (TempDir, SettingsStore, FakeHttp) {
        fresh_with(tag, "", &[])
    }

    /// Every event answers `ok`, but `odd` answers `replies` in turn (the
    /// last one repeats).
    fn fresh_with(
        tag: &str,
        odd: &str,
        replies: &[FakeReply],
    ) -> (TempDir, SettingsStore, FakeHttp) {
        let d = TempDir::new(tag);
        let store = SettingsStore::open(d.path().join("settings.json"));
        let http = FakeHttp::new();
        for e in EVENTS {
            if e == odd {
                for r in replies {
                    http.on(&count_url(e), r.clone());
                }
            } else {
                http.on(&count_url(e), FakeReply::ok("ok"));
            }
        }
        (d, store, http)
    }

    /// Every event a GET asked for, in order.
    fn asked(http: &FakeHttp) -> Vec<String> {
        http.calls()
            .iter()
            .map(|c| c.url.rsplit_once("?e=").unwrap().1.to_string())
            .collect()
    }

    /// Starts the copy at `now` the way main.rs does: one more launch, then
    /// the counter.
    fn start(store: &SettingsStore, http: &FakeHttp, now: f64, store_managed: bool) {
        store.update(|s| s.launch_count += 1);
        ping(
            store,
            http,
            &FakeSleeper::default(),
            now,
            false,
            store_managed,
        );
    }

    /// Changes the settings (saved at once) and hands back what `f` says.
    fn act<R>(store: &SettingsStore, f: impl FnOnce(&mut Settings) -> R) -> R {
        let mut out = None;
        store.update(|s| out = Some(f(s)));
        out.expect("ran")
    }

    fn sent_of(http: &FakeHttp, e: &str) -> usize {
        http.count(&count_url(e))
    }

    #[test]
    fn a_new_copy_counts_back_day1_on_the_next_day_once() {
        let (_d, store, http) = fresh("usage-back1");
        start(&store, &http, THU, false);
        assert_eq!(store.read(|s| s.usage_first_day.clone()), "2026-12-03");
        assert_eq!(sent_of(&http, "back-day1"), 0, "not on the first day");
        start(&store, &http, THU + 3_600.0, false);
        assert_eq!(sent_of(&http, "back-day1"), 0);
        start(&store, &http, FRI, false);
        assert_eq!(sent_of(&http, "back-day1"), 1);
        start(&store, &http, FRI + 3_600.0, false);
        assert_eq!(sent_of(&http, "back-day1"), 1, "never twice");
        assert_eq!(sent_of(&http, "back-day7"), 0);
    }

    #[test]
    fn back_day1_is_only_the_day_right_after() {
        let (_d, store, http) = fresh("usage-back1-late");
        start(&store, &http, THU, false);
        start(&store, &http, THU + 2.0 * 86_400.0, false);
        assert_eq!(sent_of(&http, "back-day1"), 0);
    }

    #[test]
    fn back_day7_comes_the_first_time_after_seven_days_once() {
        let (_d, store, http) = fresh("usage-back7");
        start(&store, &http, THU, false);
        start(&store, &http, THU + 6.0 * 86_400.0, false);
        assert_eq!(sent_of(&http, "back-day7"), 0, "day 6 is too early");
        start(&store, &http, THU + 9.0 * 86_400.0, false);
        assert_eq!(sent_of(&http, "back-day7"), 1);
        start(&store, &http, THU + 20.0 * 86_400.0, false);
        assert_eq!(sent_of(&http, "back-day7"), 1, "never twice");
    }

    #[test]
    fn a_failed_back_day1_is_retried_at_a_later_start_that_day() {
        let (_d, store, http) = fresh_with(
            "usage-back1-fail",
            "back-day1",
            &[FakeReply::status(500), FakeReply::ok("ok")],
        );
        start(&store, &http, THU, false);
        start(&store, &http, FRI, false);
        assert_eq!(sent_of(&http, "back-day1"), 1, "no retry loop");
        start(&store, &http, FRI + 60.0, false);
        assert_eq!(sent_of(&http, "back-day1"), 2);
        start(&store, &http, FRI + 120.0, false);
        assert_eq!(sent_of(&http, "back-day1"), 2);
    }

    #[test]
    fn an_updated_copy_never_sends_the_return_counts() {
        let (_d, store, http) = fresh("usage-back-updated");
        store.update(|s| {
            s.usage_day = "2026-11-20".into();
            s.launch_count = 40;
        });
        for n in 0..10 {
            start(&store, &http, THU + f64::from(n) * 86_400.0, false);
        }
        assert_eq!(store.read(|s| s.usage_first_day.clone()), "");
        let all = asked(&http);
        assert!(!all.iter().any(|e| e.starts_with("back-")), "{all:?}");
        // A 2.5.0-2.5.2 copy that sent the welcome already is not new either.
        let (_d, store, http) = fresh("usage-back-welcomed");
        store.update(|s| mark_once(s, FIRST_START_ASSET));
        start(&store, &http, THU, false);
        start(&store, &http, FRI, false);
        assert_eq!(store.read(|s| s.usage_first_day.clone()), "");
        assert_eq!(sent_of(&http, "back-day1"), 0);
    }

    #[test]
    fn first_use_is_counted_once_per_copy() {
        let mut s = Settings::default();
        assert_eq!(
            happened(&mut s, Activity::Clicker, THU, false, false),
            ["first-clicker", "ran@2026-12-03", "ran-clicker@2026-12-03"]
        );
        for t in happened_all(&mut s) {
            mark_token(&mut s, &t);
        }
        assert!(happened(&mut s, Activity::Clicker, THU + 60.0, false, false).is_empty());
        assert_eq!(
            happened(&mut s, Activity::Script, THU + 60.0, false, false),
            ["first-script", "ran-script@2026-12-03"]
        );
        for t in happened_all(&mut s) {
            mark_token(&mut s, &t);
        }
        // The next day: only the day's counts, never a first use again.
        assert_eq!(
            happened(&mut s, Activity::Clicker, FRI, false, false),
            ["ran@2026-12-04", "ran-clicker@2026-12-04"]
        );
        assert_eq!(
            happened(&mut s, Activity::Script, FRI, false, false),
            ["ran-script@2026-12-04"]
        );
    }

    fn happened_all(s: &mut Settings) -> Vec<String> {
        pending(s, false, false)
    }

    #[test]
    fn feedback_counts_once_a_day() {
        let mut s = Settings::default();
        assert_eq!(
            happened(&mut s, Activity::FeedbackOpened, THU, false, false),
            ["feedback-opened@2026-12-03"]
        );
        assert!(
            happened(&mut s, Activity::FeedbackOpened, THU + 5.0, false, false).is_empty(),
            "already waiting"
        );
        mark_token(&mut s, "feedback-opened@2026-12-03");
        assert!(happened(&mut s, Activity::FeedbackOpened, THU + 9.0, false, false).is_empty());
        assert_eq!(
            happened(&mut s, Activity::FeedbackSent, THU, false, false),
            ["feedback-sent@2026-12-03"]
        );
        mark_token(&mut s, "feedback-sent@2026-12-03");
        assert_eq!(
            happened(&mut s, Activity::FeedbackOpened, FRI, false, false),
            ["feedback-opened@2026-12-04"]
        );
        assert!(s.usage_pending.contains("feedback-opened@2026-12-04"));
        assert!(!s.usage_pending.contains("2026-12-03"));
    }

    #[test]
    fn an_activity_sends_one_get_per_event_and_marks_only_a_200() {
        let (_d, store, http) = fresh_with(
            "usage-activity",
            "ran-clicker",
            &[FakeReply::status(500), FakeReply::ok("ok")],
        );
        let tokens = act(&store, |s| {
            happened(s, Activity::Clicker, THU, false, false)
        });
        let s = FakeSleeper::default();
        let counted: Vec<String> = tokens
            .iter()
            .filter(|t| send_token(&http, &s, t))
            .cloned()
            .collect();
        store.update(|st| counted.iter().for_each(|t| mark_token(st, t)));
        assert_eq!(asked(&http), ["first-clicker", "ran", "ran-clicker"]);
        assert_eq!(
            store.read(|s| s.usage_pending.clone()),
            "ran-clicker@2026-12-03"
        );
        // The failed one goes out at the next start, then never again.
        ping(&store, &http, &s, THU + 600.0, false, false);
        assert_eq!(sent_of(&http, "ran-clicker"), 2);
        assert_eq!(store.read(|s| s.usage_pending.clone()), "");
        ping(&store, &http, &s, THU + 900.0, false, false);
        assert_eq!(sent_of(&http, "ran-clicker"), 2);
        assert!(
            act(&store, |s| happened(
                s,
                Activity::Clicker,
                THU + 999.0,
                false,
                false
            ))
            .is_empty()
        );
    }

    #[test]
    fn an_unsent_day_still_counts_at_the_next_start_on_a_later_day() {
        let (_d, store, http) = fresh("usage-activity-late");
        act(&store, |s| happened(s, Activity::Script, THU, false, false));
        ping(&store, &http, &FakeSleeper::default(), FRI, false, false);
        assert_eq!(sent_of(&http, "ran-script"), 1);
        assert_eq!(sent_of(&http, "first-script"), 1);
        // The day it happened is marked, so a run today counts today.
        assert_eq!(
            act(&store, |s| happened(s, Activity::Script, FRI, false, false)),
            ["ran@2026-12-04", "ran-script@2026-12-04"]
        );
    }

    #[test]
    fn nothing_is_counted_or_kept_with_the_count_off() {
        for (count, dev) in [(false, false), (true, true)] {
            let (_d, store, http) = fresh("usage-activity-off");
            store.update(|s| s.count_usage = count);
            for a in [
                Activity::Clicker,
                Activity::Script,
                Activity::FeedbackOpened,
                Activity::FeedbackSent,
            ] {
                assert!(act(&store, |s| happened(s, a, THU, dev, false)).is_empty());
            }
            assert_eq!(store.read(|s| s.usage_pending.clone()), "");
            for n in 0..9 {
                store.update(|s| s.launch_count += 1);
                ping(
                    &store,
                    &http,
                    &FakeSleeper::default(),
                    THU + f64::from(n) * 86_400.0,
                    dev,
                    false,
                );
            }
            assert!(http.calls().is_empty(), "{count} {dev}");
        }
        // Waiting events stay unsent once the count is turned off.
        let (_d, store, http) = fresh("usage-activity-off-later");
        act(&store, |s| {
            happened(s, Activity::Clicker, THU, false, false)
        });
        store.update(|s| s.count_usage = false);
        ping(&store, &http, &FakeSleeper::default(), THU, false, false);
        assert!(http.calls().is_empty());
    }

    #[test]
    fn a_store_copy_counts_with_the_update_check_off() {
        let (_d, store, http) = fresh("usage-store");
        store.update(|s| s.auto_check_updates = false);
        start(&store, &http, THU, true);
        assert_eq!(asked(&http), ["day", "week", "welcome-shown", "week-store"]);
        assert!(!act(&store, |s| happened(s, Activity::Clicker, THU, false, true)).is_empty());
        start(&store, &http, FRI, true);
        assert_eq!(sent_of(&http, "week-store"), 1, "once per week");
        assert_eq!(sent_of(&http, "back-day1"), 1);
        assert_eq!(sent_of(&http, "first-clicker"), 1);
        start(&store, &http, MON, true);
        assert_eq!(sent_of(&http, "week-store"), 2);
        // Off with count_usage, as anywhere.
        let (_d, store, http) = fresh("usage-store-off");
        store.update(|s| s.count_usage = false);
        start(&store, &http, THU, true);
        assert!(http.calls().is_empty());
        // A copy outside the Store still needs the update check.
        let (_d, store, http) = fresh("usage-not-store");
        store.update(|s| s.auto_check_updates = false);
        start(&store, &http, THU, false);
        assert!(http.calls().is_empty());
    }

    #[test]
    fn only_a_store_copy_sends_week_store() {
        let (_d, store, http) = fresh("usage-week-store");
        start(&store, &http, THU, false);
        assert_eq!(sent_of(&http, "week-store"), 0);
    }

    #[test]
    fn the_new_events_are_on_the_allow_list_and_carry_only_their_name() {
        for e in [
            "back-day1",
            "back-day7",
            "first-clicker",
            "first-script",
            "ran",
            "ran-clicker",
            "ran-script",
            "feedback-opened",
            "feedback-sent",
            "week-store",
        ] {
            assert!(EVENTS.contains(&e), "{e}");
            assert_eq!(count_url(e), format!("{COUNTER_URL}?e={e}"));
        }
        assert!(!send_token(
            &FakeHttp::new(),
            &FakeSleeper::default(),
            "nope@2026-12-03"
        ));
    }

    #[test]
    fn the_counter_script_accepts_every_event() {
        // The private repo keeps the script beside the code; a public
        // source copy has no `private/` and skips this.
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../private/counter/Code.gs");
        let Ok(script) = std::fs::read_to_string(&path) else {
            return;
        };
        let list = script
            .split_once("const EVENTS = [")
            .and_then(|(_, rest)| rest.split_once("];"))
            .expect("EVENTS in Code.gs")
            .0;
        for e in EVENTS {
            assert!(list.contains(&format!("'{e}'")), "{e} missing in Code.gs");
        }
    }
}
