// SPDX-License-Identifier: GPL-3.0-or-later
//! The few date formats the shell writes, done by hand on top of `time`.
//!
//! Every function takes Unix seconds (`f64`, like Python's `time.time()`) so
//! callers can pass a fake clock's reading.

use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

/// A local date and time with no zone, as Python's naive `datetime.now()`
/// stored it in `sessions.json`.
pub type NaiveLocal = PrimitiveDateTime;

fn utc(epoch: f64) -> OffsetDateTime {
    let nanos = if epoch.is_finite() {
        (epoch * 1e9) as i128
    } else {
        0
    };
    OffsetDateTime::from_unix_timestamp_nanos(nanos).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn local(epoch: f64) -> OffsetDateTime {
    let t = utc(epoch);
    // Falls back to UTC when the zone cannot be read; a log line an hour off
    // beats no log line.
    t.to_offset(UtcOffset::local_offset_at(t).unwrap_or(UtcOffset::UTC))
}

fn month_abbr(m: Month) -> &'static str {
    match m {
        Month::January => "Jan",
        Month::February => "Feb",
        Month::March => "Mar",
        Month::April => "Apr",
        Month::May => "May",
        Month::June => "Jun",
        Month::July => "Jul",
        Month::August => "Aug",
        Month::September => "Sep",
        Month::October => "Oct",
        Month::November => "Nov",
        Month::December => "Dec",
    }
}

fn ymd(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}

fn hms(t: Time) -> String {
    format!("{:02}:{:02}:{:02}", t.hour(), t.minute(), t.second())
}

/// `YYYY-MM-DD HH:MM:SS` in local time: the `update.log` stamp.
pub fn log_stamp(epoch: f64) -> String {
    let t = local(epoch);
    format!("{} {}", ymd(t.date()), hms(t.time()))
}

/// Read a [`log_stamp`] back as Unix seconds, taking it as local time.
pub fn parse_log_stamp(s: &str) -> Option<f64> {
    let naive = parse_naive(s)?;
    let guess = naive.assume_utc();
    let offset = UtcOffset::local_offset_at(guess).unwrap_or(UtcOffset::UTC);
    Some(naive.assume_offset(offset).unix_timestamp() as f64)
}

/// `YYYY-MM-DDTHH:MM:SSZ` in UTC: the envelope's `sent_at`.
pub fn utc_z(epoch: f64) -> String {
    let t = utc(epoch);
    format!("{}T{}Z", ymd(t.date()), hms(t.time()))
}

/// The UTC calendar day `YYYY-MM-DD` (usage counter).
pub fn utc_day(epoch: f64) -> String {
    ymd(utc(epoch).date())
}

/// The ISO week `YYYY-Www` of the UTC date (usage counter); the year is the
/// ISO week-numbering year, so 31 Dec can belong to the next year's W01.
pub fn iso_week_key(epoch: f64) -> String {
    let (year, week, _) = utc(epoch).date().to_iso_week_date();
    format!("{year}-W{week:02}")
}

/// `DD Mon YYYY HH:MM` in local time (crash report summaries).
pub fn summary_stamp(epoch: f64) -> String {
    let t = local(epoch);
    format!(
        "{:02} {} {:04} {:02}:{:02}",
        t.day(),
        month_abbr(t.month()),
        t.year(),
        t.hour(),
        t.minute()
    )
}

/// The current local time without a zone.
pub fn now_naive() -> NaiveLocal {
    naive_at(crate::platform::now_epoch())
}

/// The local time at `epoch`, without a zone.
pub fn naive_at(epoch: f64) -> NaiveLocal {
    let t = local(epoch);
    PrimitiveDateTime::new(t.date(), t.time())
}

/// Python's `datetime.isoformat()`: `YYYY-MM-DDTHH:MM:SS`, plus `.ffffff`
/// when the microseconds are not zero.
pub fn iso_naive(t: NaiveLocal) -> String {
    let base = format!("{}T{}", ymd(t.date()), hms(t.time()));
    let micro = t.microsecond();
    if micro == 0 {
        base
    } else {
        format!("{base}.{micro:06}")
    }
}

/// `YYYY-MM-DD HH:MM:SS` (CSV export).
pub fn plain_naive(t: NaiveLocal) -> String {
    format!("{} {}", ymd(t.date()), hms(t.time()))
}

/// Seconds from `a` to `b`, naive (no zone), as Python subtracted them.
pub fn naive_diff_secs(a: NaiveLocal, b: NaiveLocal) -> f64 {
    (b - a).as_seconds_f64()
}

/// Parse `YYYY-MM-DD[T ]HH:MM[:SS[.fff…]]`, ignoring a trailing zone
/// (`Z`, `+hh:mm`). `None` for anything else.
pub fn parse_naive(s: &str) -> Option<NaiveLocal> {
    let s = s.trim();
    let date_part = s.get(..10)?;
    let rest = s.get(10..)?;
    let mut d = date_part.split('-');
    let year: i32 = d.next()?.parse().ok()?;
    let month: u8 = d.next()?.parse().ok()?;
    let day: u8 = d.next()?.parse().ok()?;
    if d.next().is_some() {
        return None;
    }
    let date = Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()?;
    let rest = match rest.chars().next() {
        None => return Some(PrimitiveDateTime::new(date, Time::MIDNIGHT)),
        Some('T') | Some(' ') => rest.get(1..)?,
        Some(_) => return None,
    };
    // Cut a zone suffix; a naive time never has one, an aware one is read as
    // its wall-clock part, which is what Python's naive arithmetic used.
    let clock = rest.split(['Z', '+', '-']).next().unwrap_or(rest);
    let (hms_part, frac) = match clock.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (clock, None),
    };
    let mut parts = hms_part.split(':');
    let hour: u8 = parts.next()?.parse().ok()?;
    let minute: u8 = parts.next()?.parse().ok()?;
    let second: u8 = match parts.next() {
        Some(x) => x.parse().ok()?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    let micro = match frac {
        None => 0,
        Some(f) => {
            if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let six: String = f.chars().chain(std::iter::repeat('0')).take(6).collect();
            six.parse::<u32>().ok()?
        }
    };
    let time = Time::from_hms_micro(hour, minute, second, micro).ok()?;
    Some(PrimitiveDateTime::new(date, time))
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-06 00:00:00 UTC
    const DEC6: f64 = 1_796_515_200.0;

    #[test]
    fn utc_formats() {
        assert_eq!(utc_day(DEC6), "2026-12-06");
        assert_eq!(utc_z(DEC6 + 3661.5), "2026-12-06T01:01:01Z");
    }

    #[test]
    fn iso_week_uses_the_iso_year() {
        assert_eq!(iso_week_key(DEC6), "2026-W49");
        // Thursday 1 January 2026 is in 2026-W01; Monday 29 Dec 2025 too.
        let dec29_2025 = 1_766_966_400.0;
        assert_eq!(utc_day(dec29_2025), "2025-12-29");
        assert_eq!(iso_week_key(dec29_2025), "2026-W01");
    }

    #[test]
    fn log_stamp_round_trips_through_local_time() {
        let s = log_stamp(DEC6 + 37.0);
        assert_eq!(s.len(), 19);
        assert_eq!(parse_log_stamp(&s), Some(DEC6 + 37.0));
    }

    #[test]
    fn naive_iso_matches_python() {
        let t = parse_naive("2026-12-06T14:03:22.5").unwrap();
        assert_eq!(iso_naive(t), "2026-12-06T14:03:22.500000");
        let t = parse_naive("2026-12-06T14:03:22").unwrap();
        assert_eq!(iso_naive(t), "2026-12-06T14:03:22");
        assert_eq!(plain_naive(t), "2026-12-06 14:03:22");
        assert!(parse_naive("2026-13-06T14:03:22").is_none());
        assert!(parse_naive("yesterday").is_none());
        let a = parse_naive("2026-12-06 14:00:00").unwrap();
        assert_eq!(naive_diff_secs(a, t), 202.0);
    }

    #[test]
    fn summary_stamp_has_the_python_shape() {
        let s = summary_stamp(DEC6);
        let parts: Vec<&str> = s.split(' ').collect();
        assert_eq!(parts.len(), 4, "{s}");
        assert!(["Dec", "Nov"].contains(&parts[1]));
    }
}
