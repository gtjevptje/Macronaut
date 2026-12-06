// SPDX-License-Identifier: GPL-3.0-or-later
//! Turning sessions that never disarmed into reports, at startup
//! before this session arms.
//!
//! One rule is new here: a released 2.3.7 that installs an update from its
//! Settings page quits without disarming, so the first start of this build
//! would report that clean exit as a silent crash of 2.3.7. A session whose
//! version is older than an `updated to …` line in `update.log` written after
//! it started is that phantom, and is dropped without a report.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::SCHEMA;
use super::scrub::{Scrubber, cut};
use super::session::{MAX_BREADCRUMBS, session_files};
use crate::platform::ProcessProbe;
use crate::updater::log::UpdateLog;

/// Reports kept waiting; the newest win.
pub const MAX_PENDING: usize = 20;
/// After this long a session is harvested even if its pid looks alive:
/// pids are recycled, and believing one forever would hide a crash forever.
pub const STALE_SESSION_S: f64 = 12.0 * 3600.0;
/// An update line this much older than a session's start still counts, to
/// absorb a daylight-saving change between the two clocks.
const PHANTOM_SLACK_S: f64 = 3600.0;

/// What a harvest needs.
pub struct Harvest<'a> {
    /// `~/.macronaut/crashes`.
    pub dir: &'a Path,
    /// This process; its own session is never harvested.
    pub own_pid: u32,
    /// Liveness of other sessions' processes.
    pub probe: &'a dyn ProcessProbe,
    /// Unix seconds now.
    pub now: f64,
    /// `update.log`, for the phantom rule.
    pub update_log: Option<&'a UpdateLog>,
    /// Scrubs the native dump.
    pub scrubber: &'a Scrubber,
}

fn read_jsonl(path: &Path, limit: usize) -> Vec<Value> {
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    let all: Vec<Value> = String::from_utf8_lossy(&bytes)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let skip = all.len().saturating_sub(limit);
    all.into_iter().skip(skip).collect()
}

fn mtime(p: &Path) -> Option<f64> {
    let t = fs::metadata(p).ok()?.modified().ok()?;
    t.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs_f64())
}

fn sorted_with_prefix(dir: &Path, prefix: &str, suffix: &str) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with(prefix) && n.ends_with(suffix)
        })
        .map(|e| e.path())
        .collect();
    v.sort_by_key(|p| p.file_name().map(|n| n.to_os_string()));
    v
}

impl Harvest<'_> {
    fn is_phantom(&self, info: &Map<String, Value>) -> bool {
        let (Some(log), Some(version), Some(started)) = (
            self.update_log,
            info.get("version").and_then(Value::as_str),
            info.get("started").and_then(Value::as_f64),
        ) else {
            return false;
        };
        log.updates().iter().any(|u| {
            u.at + PHANTOM_SLACK_S >= started && crate::version::is_newer(&u.version, version)
        })
    }

    /// Harvest every abandoned session. Returns the report files written.
    pub fn run(&self) -> Vec<PathBuf> {
        let mut written = Vec::new();
        for sp in sorted_with_prefix(self.dir, "session-", ".json") {
            let info: Map<String, Value> = fs::read(&sp)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            let pid = info.get("pid").and_then(Value::as_u64);
            if pid == Some(u64::from(self.own_pid)) {
                continue;
            }
            let started = info.get("started").and_then(Value::as_f64);
            let age = started.map_or(f64::INFINITY, |s| self.now - s);
            let alive = pid
                .and_then(|p| u32::try_from(p).ok())
                .is_some_and(|p| self.probe.is_alive(p));
            if alive && age < STALE_SESSION_S {
                continue;
            }
            let stem = sp.with_extension("");
            let files = session_files(&stem);
            if self.is_phantom(&info) {
                tracing::info!(session = %sp.display(), "dropped a session ended by an update");
                for p in &files {
                    let _ = fs::remove_file(p);
                }
                continue;
            }
            if let Some(out) = self.report(&info, &files) {
                written.push(out);
            }
            for p in &files {
                let _ = fs::remove_file(p);
            }
        }
        trim(self.dir);
        written
    }

    fn report(&self, info: &Map<String, Value>, files: &[PathBuf; 6]) -> Option<PathBuf> {
        let [_, log, native, fatal, state, dropped] = files;
        let crumbs = read_jsonl(log, MAX_BREADCRUMBS);
        let fatal = read_jsonl(fatal, 10);
        let native = fs::read(native)
            .map(|b| cut(&self.scrubber.scrub(&String::from_utf8_lossy(&b)), 20_000))
            .unwrap_or_default();
        let doing = fs::read(state)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .unwrap_or(Value::Null);
        let dropped = fs::read(dropped)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.get("dropped").and_then(Value::as_i64))
            .unwrap_or(0);
        let started = info.get("started").cloned().unwrap_or(Value::Null);
        let get = |k: &str| info.get(k).cloned().unwrap_or(Value::Null);
        let silent = fatal.is_empty() && native.is_empty();
        let report = json!({
            "schema": SCHEMA,
            "kind": "crash",
            "version": info.get("version").cloned().unwrap_or_else(|| json!("unknown")),
            "frozen": get("frozen"),
            "python": get("python"),
            "runtime": get("runtime"),
            "os": get("os"),
            "os_release": get("os_release"),
            "arch": get("arch"),
            "started": started,
            "last_seen": mtime(log).map_or_else(|| started.clone(), |m| json!(m)),
            "fatal": fatal,
            "native": native,
            "breadcrumbs": crumbs,
            "breadcrumbs_dropped": dropped,
            "doing": doing,
            "silent": silent,
        });
        let stamp = (started.as_f64().unwrap_or(self.now) * 1000.0) as i64;
        let out = self.dir.join(format!("crash-{stamp}.json"));
        let mut buf = Vec::new();
        let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
        serde::Serialize::serialize(&report, &mut ser).ok()?;
        match fs::write(&out, buf) {
            Ok(()) => Some(out),
            Err(e) => {
                tracing::warn!(error = %e, "could not write a crash report");
                None
            }
        }
    }
}

/// Keep only the newest [`MAX_PENDING`] reports (by name).
fn trim(dir: &Path) {
    let reports = pending(dir);
    let extra = reports.len().saturating_sub(MAX_PENDING);
    for p in reports.iter().take(extra) {
        let _ = fs::remove_file(p);
    }
}

/// Reports waiting to be sent, oldest first.
pub fn pending(dir: &Path) -> Vec<PathBuf> {
    sorted_with_prefix(dir, "crash-", ".json")
}

/// One report, or `None` if it cannot be read.
pub fn load(path: &Path) -> Option<Map<String, Value>> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Drop a report (sent or declined).
pub fn discard(path: &Path) {
    let _ = fs::remove_file(path);
}

/// One line for the consent note and the Settings list:
/// `<DD Mon YYYY HH:MM> — <detail> (<version>)`.
pub fn summarize(report: &Map<String, Value>) -> String {
    let stamp = match report.get("started") {
        None | Some(Value::Null) => crate::clock::summary_stamp(0.0),
        Some(v) => v
            .as_f64()
            .map_or_else(|| "unknown time".to_string(), crate::clock::summary_stamp),
    };
    let version = match report.get("version") {
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
        None => "?".into(),
    };
    let fatal = report
        .get("fatal")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty());
    let detail = if let Some(last) = fatal.and_then(|a| a.last()) {
        let text = last
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        match text.lines().last() {
            Some(l) if !text.is_empty() => cut(l, 120),
            _ => last
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("crash")
                .to_string(),
        }
    } else if report
        .get("native")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
    {
        "stopped in native code".into()
    } else {
        "closed without shutting down".into()
    };
    format!("{stamp} — {detail} ({version})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crash::session::{CrashSession, SessionEnv};
    use crate::fakes::{FakeClock, FakeProbe};
    use crate::testutil::TempDir;
    use std::sync::Arc;

    const NOW: f64 = 1_796_515_200.0;

    /// Leave a session behind as a crashed process would.
    fn abandon(dir: &Path, pid: u32, started: Option<f64>, version: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let base = dir.join(format!(
            "session-{pid}-{}",
            (started.unwrap_or(1.0) * 1000.0) as i64
        ));
        let mut info = json!({"version": version, "frozen": true, "python": "3.12.4",
                              "os": "Windows", "os_release": "11", "arch": "AMD64",
                              "schema": 1, "pid": pid});
        if let Some(s) = started {
            info["started"] = json!(s);
        }
        fs::write(base.with_extension("json"), info.to_string()).unwrap();
        fs::write(
            base.with_extension("log"),
            format!(
                "{}\n",
                json!({"t": 1.0, "kind": "run_start", "backend": "sendinput"})
            ),
        )
        .unwrap();
        base
    }

    fn harvest(dir: &Path, probe: &FakeProbe, log: Option<&UpdateLog>) -> Vec<PathBuf> {
        Harvest {
            dir,
            own_pid: 1,
            probe,
            now: NOW,
            update_log: log,
            scrubber: &Scrubber::default(),
        }
        .run()
    }

    fn session_count(dir: &Path) -> usize {
        sorted_with_prefix(dir, "session-", ".json").len()
    }

    // Spec item 44.
    #[test]
    fn an_abandoned_session_becomes_a_report_of_the_version_that_crashed() {
        let d = TempDir::new("harvest");
        abandon(d.path(), 50, Some(NOW - 60.0), "2.3.7");
        let out = harvest(d.path(), &FakeProbe::none_alive(), None);
        assert_eq!(out.len(), 1);
        let r = load(&out[0]).unwrap();
        assert_eq!(r["version"], "2.3.7");
        assert_eq!(r["kind"], "crash");
        assert_eq!(r["breadcrumbs"][0]["kind"], "run_start");
        assert_eq!(session_count(d.path()), 0, "session files removed");
        assert_eq!(
            out[0].file_name().unwrap().to_string_lossy(),
            format!("crash-{}.json", ((NOW - 60.0) * 1000.0) as i64)
        );
        assert!(
            fs::read_to_string(&out[0]).unwrap().starts_with("{\n \""),
            "indent 1"
        );
    }

    // Spec item 45.
    #[test]
    fn live_recent_sessions_are_left_alone_and_others_harvested() {
        let d = TempDir::new("harvest-live");
        abandon(d.path(), 50, Some(NOW - 60.0), "2.3.7");
        assert!(
            harvest(d.path(), &FakeProbe::alive(&[50]), None).is_empty(),
            "live < 12 h"
        );
        assert_eq!(session_count(d.path()), 1);

        let d = TempDir::new("harvest-recycled");
        abandon(d.path(), 50, Some(NOW - STALE_SESSION_S - 1.0), "2.3.7");
        assert_eq!(
            harvest(d.path(), &FakeProbe::alive(&[50]), None).len(),
            1,
            "recycled pid"
        );

        let d = TempDir::new("harvest-undated");
        abandon(d.path(), 50, None, "2.3.7");
        assert_eq!(
            harvest(d.path(), &FakeProbe::alive(&[50]), None).len(),
            1,
            "undatable"
        );

        let d = TempDir::new("harvest-own");
        abandon(d.path(), 1, Some(NOW), "2.3.7");
        assert!(
            harvest(d.path(), &FakeProbe::none_alive(), None).is_empty(),
            "own session"
        );
        assert_eq!(session_count(d.path()), 1);
    }

    // Spec item 46.
    #[test]
    fn a_death_with_no_exception_at_all_is_flagged_silent() {
        let d = TempDir::new("harvest-silent");
        abandon(d.path(), 50, Some(NOW - 60.0), "2.3.7");
        let r = load(&harvest(d.path(), &FakeProbe::none_alive(), None)[0]).unwrap();
        assert_eq!(r["silent"], true);

        let d = TempDir::new("harvest-loud");
        let base = abandon(d.path(), 50, Some(NOW - 60.0), "2.3.7");
        fs::write(
            base.with_extension("fatal"),
            "{\"kind\":\"panic\",\"text\":\"boom\"}\n",
        )
        .unwrap();
        let r = load(&harvest(d.path(), &FakeProbe::none_alive(), None)[0]).unwrap();
        assert_eq!(r["silent"], false);
        assert!(
            summarize(&r).ends_with("— boom (2.3.7)"),
            "{}",
            summarize(&r)
        );
    }

    // Spec item 47.
    #[test]
    fn a_truncated_trail_says_so_and_an_intact_one_does_not() {
        let d = TempDir::new("harvest-dropped");
        let base = abandon(d.path(), 50, Some(NOW - 60.0), "2.3.7");
        fs::write(base.with_extension("dropped"), r#"{"dropped": 12}"#).unwrap();
        abandon(d.path(), 51, Some(NOW - 30.0), "2.3.7");
        let out = harvest(d.path(), &FakeProbe::none_alive(), None);
        assert_eq!(load(&out[0]).unwrap()["breadcrumbs_dropped"], 12);
        assert_eq!(load(&out[1]).unwrap()["breadcrumbs_dropped"], 0);
    }

    // Spec item 49.
    #[test]
    fn only_the_newest_reports_are_kept() {
        let d = TempDir::new("harvest-trim");
        for i in 0..25 {
            fs::write(d.path().join(format!("crash-{}.json", 1000 + i)), "{}").unwrap();
        }
        harvest(d.path(), &FakeProbe::none_alive(), None);
        let left = pending(d.path());
        assert_eq!(left.len(), MAX_PENDING);
        assert_eq!(left[0].file_name().unwrap(), "crash-1005.json");
    }

    // Spec item 50.
    #[test]
    fn a_report_carries_no_script_contents() {
        let d = TempDir::new("harvest-contents");
        let base = abandon(d.path(), 50, Some(NOW - 60.0), "2.3.7");
        fs::write(
            base.with_extension("state"),
            r#"{"t":1,"node":"n1","kind":"action"}"#,
        )
        .unwrap();
        let out = harvest(d.path(), &FakeProbe::none_alive(), None);
        let blob = fs::read_to_string(&out[0]).unwrap();
        for leak in ["image_path", "\"text\"", "keys", "clipboard"] {
            assert!(!blob.contains(leak), "{leak}");
        }
        assert_eq!(load(&out[0]).unwrap()["doing"]["node"], "n1");
    }

    // Spec item 51.
    #[test]
    fn a_broken_data_directory_does_not_raise() {
        let d = TempDir::new("harvest-broken");
        let file = d.path().join("not-a-dir");
        fs::write(&file, "x").unwrap();
        assert!(harvest(&file, &FakeProbe::none_alive(), None).is_empty());
        assert!(pending(&file).is_empty());
    }

    // Spec 1.10 FINDING: the phantom crash left by an update from Settings.
    #[test]
    fn a_session_ended_by_an_update_is_not_a_crash() {
        let d = TempDir::new("harvest-phantom");
        let log = UpdateLog::new(d.path().join("update.log"));
        abandon(&d.path().join("crashes"), 50, Some(NOW - 600.0), "2.3.7");
        log.append(
            &FakeClock::at(NOW - 300.0),
            r"updated to 2.5.0 at C:\x\Macronaut.exe",
        );
        let out = harvest(
            &d.path().join("crashes"),
            &FakeProbe::none_alive(),
            Some(&log),
        );
        assert!(out.is_empty());
        assert_eq!(
            session_count(&d.path().join("crashes")),
            0,
            "and its files are gone"
        );

        // A crash of the new version itself is still reported.
        abandon(&d.path().join("crashes"), 51, Some(NOW - 100.0), "2.5.0");
        let out = harvest(
            &d.path().join("crashes"),
            &FakeProbe::none_alive(),
            Some(&log),
        );
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn an_update_long_before_the_session_does_not_hide_its_crash() {
        let d = TempDir::new("harvest-old-update");
        let log = UpdateLog::new(d.path().join("update.log"));
        log.append(
            &FakeClock::at(NOW - 86_400.0),
            r"updated to 2.5.0 at C:\x\Macronaut.exe",
        );
        abandon(&d.path().join("crashes"), 50, Some(NOW - 600.0), "2.3.7");
        let out = harvest(
            &d.path().join("crashes"),
            &FakeProbe::none_alive(),
            Some(&log),
        );
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn a_rust_session_round_trips_through_harvest() {
        let d = TempDir::new("harvest-rust");
        let env = SessionEnv::current("11");
        let s = CrashSession::arm(
            d.path(),
            &[],
            &env,
            77,
            Arc::new(FakeClock::at(NOW - 5.0)),
            Scrubber::default(),
        )
        .unwrap();
        s.breadcrumb("run_start", &[("backend", json!("interception"))]);
        s.fatal(
            "panic",
            "thread 'main' panicked at src/x.rs:1:1:\nboom",
            &[("message", json!("boom"))],
        );
        drop(s);
        let out = harvest(d.path(), &FakeProbe::none_alive(), None);
        let r = load(&out[0]).unwrap();
        assert_eq!(r["runtime"], "rust");
        assert_eq!(r["fatal"][0]["kind"], "panic");
        assert_eq!(r["breadcrumbs"][1]["backend"], "interception");
    }
}
