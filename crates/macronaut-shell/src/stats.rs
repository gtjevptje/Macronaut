// SPDX-License-Identifier: GPL-3.0-or-later
//! Run history and live rates: `sessions.json` is a list of
//! `{"start_time": iso, "end_time": iso|null, "total_clicks", "total_keystrokes"}`
//! in local time without a zone, the last 500 kept.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::clock::{NaiveLocal, iso_naive, naive_diff_secs, parse_naive, plain_naive};

/// Sessions kept on disk.
pub const MAX_HISTORY: usize = 500;
/// The window of the live rates, in seconds.
pub const RATE_WINDOW: f64 = 5.0;
/// The Stats tab refreshes this often.
pub const REFRESH_MS: u64 = 250;
/// The CSV header.
pub const CSV_HEADER: [&str; 7] = [
    "Start",
    "End",
    "Duration(s)",
    "Clicks",
    "Keystrokes",
    "Avg CPS",
    "Avg KPS",
];

/// One run.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// When it started (local, no zone).
    pub start: NaiveLocal,
    /// When it ended; `None` while running.
    pub end: Option<NaiveLocal>,
    /// Clicks sent.
    pub clicks: u64,
    /// Keys sent.
    pub keystrokes: u64,
}

impl Session {
    /// Seconds from start to end (or `now`), at least a millisecond.
    pub fn duration_secs(&self, now: NaiveLocal) -> f64 {
        naive_diff_secs(self.start, self.end.unwrap_or(now)).max(0.001)
    }
    /// Average clicks per second.
    pub fn cps(&self, now: NaiveLocal) -> f64 {
        self.clicks as f64 / self.duration_secs(now)
    }
    /// Average keys per second.
    pub fn kps(&self, now: NaiveLocal) -> f64 {
        self.keystrokes as f64 / self.duration_secs(now)
    }

    fn to_json(&self) -> Value {
        json!({
            "start_time": iso_naive(self.start),
            "end_time": self.end.map(iso_naive),
            "total_clicks": self.clicks,
            "total_keystrokes": self.keystrokes,
        })
    }

    fn from_json(v: &Value) -> Option<Session> {
        let start = parse_naive(v.get("start_time")?.as_str()?)?;
        let end = match v.get("end_time") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.is_empty() => None,
            Some(e) => Some(parse_naive(e.as_str()?)?),
        };
        let count = |k: &str| -> Option<u64> {
            match v.get(k) {
                None | Some(Value::Null) => Some(0),
                Some(Value::Number(n)) => {
                    n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64))
                }
                Some(Value::String(s)) => s.trim().parse().ok(),
                _ => None,
            }
        };
        Some(Session {
            start,
            end,
            clicks: count("total_clicks")?,
            keystrokes: count("total_keystrokes")?,
        })
    }

    /// One CSV row (times `YYYY-MM-DD HH:MM:SS`, `—` for an open end,
    /// duration to 0.1, rates to 0.01).
    pub fn csv_row(&self, now: NaiveLocal) -> [String; 7] {
        [
            plain_naive(self.start),
            self.end.map_or_else(|| "—".to_string(), plain_naive),
            format!("{:.1}", self.duration_secs(now)),
            self.clicks.to_string(),
            self.keystrokes.to_string(),
            format!("{:.2}", self.cps(now)),
            format!("{:.2}", self.kps(now)),
        ]
    }
}

/// History plus the live counters of the current run.
#[derive(Debug)]
pub struct StatsManager {
    path: PathBuf,
    /// Finished runs, oldest first.
    pub sessions: Vec<Session>,
    current: Option<Session>,
    started_mono: Option<f64>,
    clicks: VecDeque<f64>,
    keys: VecDeque<f64>,
}

impl StatsManager {
    /// Load `sessions.json` at `path`; a corrupt file is an empty history
    /// (one bad entry spoils the file, as it did in 2.x).
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let sessions = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.as_array().cloned())
            .and_then(|a| a.iter().map(Session::from_json).collect::<Option<Vec<_>>>())
            .unwrap_or_default();
        StatsManager {
            path,
            sessions,
            current: None,
            started_mono: None,
            clicks: VecDeque::new(),
            keys: VecDeque::new(),
        }
    }

    /// Write the last 500 sessions. Failures are logged only. A manager
    /// opened on an empty path (an app with no data folder) keeps its
    /// history in memory and writes nothing.
    pub fn save(&self) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        let skip = self.sessions.len().saturating_sub(MAX_HISTORY);
        let list: Vec<Value> = self
            .sessions
            .iter()
            .skip(skip)
            .map(Session::to_json)
            .collect();
        let text = serde_json::to_string_pretty(&Value::Array(list)).unwrap_or_default();
        let r = self
            .path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&self.path, text));
        if let Err(e) = r {
            tracing::warn!(error = %e, "could not save sessions.json");
        }
    }

    /// Forget every session and save.
    pub fn clear(&mut self) {
        self.sessions.clear();
        self.save();
    }

    /// A run starts (`now` local, `mono` seconds on a monotonic clock).
    pub fn start(&mut self, now: NaiveLocal, mono: f64) {
        self.current = Some(Session {
            start: now,
            end: None,
            clicks: 0,
            keystrokes: 0,
        });
        self.started_mono = Some(mono);
        self.clicks.clear();
        self.keys.clear();
    }

    /// The run stops: it joins the history, which is saved.
    pub fn end(&mut self, now: NaiveLocal) {
        if let Some(mut s) = self.current.take() {
            s.end = Some(now);
            self.sessions.push(s);
            self.started_mono = None;
            self.save();
        }
    }

    fn prune(q: &mut VecDeque<f64>, mono: f64) {
        while q.front().is_some_and(|&t| t < mono - RATE_WINDOW) {
            q.pop_front();
        }
    }

    /// One click was sent.
    pub fn click(&mut self, mono: f64) {
        self.clicks.push_back(mono);
        Self::prune(&mut self.clicks, mono);
        if let Some(s) = self.current.as_mut() {
            s.clicks += 1;
        }
    }

    /// One key was sent.
    pub fn keystroke(&mut self, mono: f64) {
        self.keys.push_back(mono);
        Self::prune(&mut self.keys, mono);
        if let Some(s) = self.current.as_mut() {
            s.keystrokes += 1;
        }
    }

    fn rate(q: &mut VecDeque<f64>, mono: f64) -> f64 {
        Self::prune(q, mono);
        if q.len() >= 2 {
            q.len() as f64 / RATE_WINDOW
        } else {
            0.0
        }
    }

    /// Clicks in the last five seconds per second (0 under two clicks).
    pub fn current_cps(&mut self, mono: f64) -> f64 {
        Self::rate(&mut self.clicks, mono)
    }

    /// Keys in the last five seconds per second (0 under two keys).
    pub fn current_kps(&mut self, mono: f64) -> f64 {
        Self::rate(&mut self.keys, mono)
    }

    /// Seconds since the run started, 0 when idle.
    pub fn elapsed(&self, mono: f64) -> f64 {
        self.started_mono.map_or(0.0, |t| mono - t)
    }

    /// The current run, if any.
    pub fn current(&self) -> Option<&Session> {
        self.current.as_ref()
    }

    /// The history as CSV (`\r\n` line ends, as Python's csv module wrote).
    pub fn csv(&self, now: NaiveLocal) -> String {
        let mut out = CSV_HEADER.join(",");
        out.push_str("\r\n");
        for s in &self.sessions {
            out.push_str(&s.csv_row(now).join(","));
            out.push_str("\r\n");
        }
        out
    }

    /// Write [`StatsManager::csv`] to `path`.
    pub fn export_csv(&self, path: &Path, now: NaiveLocal) -> std::io::Result<()> {
        std::fs::write(path, self.csv(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn at(s: &str) -> NaiveLocal {
        parse_naive(s).unwrap()
    }

    #[test]
    fn a_run_is_recorded_saved_and_read_back() {
        let d = TempDir::new("stats");
        let p = d.path().join("sessions.json");
        let mut m = StatsManager::open(&p);
        assert!(m.sessions.is_empty());
        m.start(at("2026-12-06T10:00:00"), 0.0);
        for i in 0..10 {
            m.click(f64::from(i) * 0.1);
        }
        m.keystroke(1.0);
        assert_eq!(m.current().unwrap().clicks, 10);
        m.end(at("2026-12-06T10:00:04.5"));
        let back = StatsManager::open(&p);
        assert_eq!(back.sessions.len(), 1);
        assert_eq!(back.sessions[0].clicks, 10);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(
            text.contains("\"start_time\": \"2026-12-06T10:00:00\""),
            "{text}"
        );
        assert!(text.contains("\"end_time\": \"2026-12-06T10:00:04.500000\""));
        let csv = back.csv(at("2026-12-06T11:00:00"));
        assert_eq!(
            csv,
            "Start,End,Duration(s),Clicks,Keystrokes,Avg CPS,Avg KPS\r\n\
             2026-12-06 10:00:00,2026-12-06 10:00:04,4.5,10,1,2.22,0.22\r\n"
        );
    }

    #[test]
    fn a_2x_history_loads_and_a_corrupt_one_is_empty() {
        let d = TempDir::new("stats-2x");
        let p = d.path().join("sessions.json");
        std::fs::write(
            &p,
            r#"[{"start_time": "2026-11-01T09:00:00.123456", "end_time": null, "total_clicks": 3, "total_keystrokes": 0}]"#,
        )
        .unwrap();
        let m = StatsManager::open(&p);
        assert_eq!(m.sessions.len(), 1);
        assert_eq!(m.sessions[0].csv_row(at("2026-11-01T09:00:10"))[1], "—");
        std::fs::write(&p, "{broken").unwrap();
        assert!(StatsManager::open(&p).sessions.is_empty());
    }

    #[test]
    fn only_the_last_500_are_kept() {
        let d = TempDir::new("stats-cap");
        let p = d.path().join("sessions.json");
        let mut m = StatsManager::open(&p);
        for _ in 0..505 {
            m.start(at("2026-12-06T10:00:00"), 0.0);
            m.end(at("2026-12-06T10:00:01"));
        }
        assert_eq!(StatsManager::open(&p).sessions.len(), MAX_HISTORY);
    }

    #[test]
    fn live_rates_use_the_last_five_seconds() {
        let d = TempDir::new("stats-rate");
        let mut m = StatsManager::open(d.path().join("s.json"));
        m.click(0.0);
        assert_eq!(m.current_cps(0.0), 0.0, "under two clicks");
        for i in 1..10 {
            m.click(f64::from(i));
        }
        assert_eq!(m.current_cps(9.0), 6.0 / 5.0, "clicks at 4..9 count");
        assert_eq!(m.current_cps(100.0), 0.0);
    }
}
