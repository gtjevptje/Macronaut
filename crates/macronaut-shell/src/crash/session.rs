// SPDX-License-Identifier: GPL-3.0-or-later
//! Capture during a session.
//!
//! Arming writes `crashes\session-<pid>-<epoch_ms>.json`; a clean exit
//! deletes it with its sidecars. A marker still there at the next start
//! means this session ended without shutting down. Beside it:
//! `.log` (breadcrumbs, JSON lines, flushed per line), `.fatal` (causes of
//! death, JSON lines), `.state` (what runs right now, overwritten at most once
//! a second), `.dropped` (how many breadcrumbs went over the cap) and
//! `.native` (left to the FFI crate's structured-exception handler).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use serde_json::{Map, Value, json};

use super::SCHEMA;
use super::scrub::{Scrubber, cut};
use crate::platform::WallClock;

/// Breadcrumbs kept per session; a hard stop if something ever logs per
/// event.
pub const MAX_BREADCRUMBS: usize = 300;
/// The `.state` file and the `.dropped` counter are rewritten at most this
/// often (seconds).
pub const STATE_MIN_INTERVAL: f64 = 1.0;
/// Command-line flags that mean "not a user session": arming there would
/// turn a normal exit into a phantom crash.
pub const NON_SESSION_FLAGS: [&str; 2] = ["--apply-update", "--selftest"];

/// The fields each breadcrumb kind may carry. Anything else is dropped
/// before it reaches the disk, so a crumb can never quietly start carrying
/// script contents or typed text. A kind not listed keeps no fields.
pub const CRUMB_FIELDS: &[(&str, &[&str])] = &[
    (
        "session_start",
        &["version", "frozen", "runtime", "os", "os_release", "arch"],
    ),
    ("run_start", &["nodes", "speed", "detached", "backend"]),
    ("stop_requested", &["running"]),
    ("run_end", &[]),
    ("crash_reports_sent", &["sent", "remaining"]),
    ("fatal", &["type"]),
    ("ui", &["level", "msg"]),
];

/// What a session records about the build and the machine, and nothing
/// that identifies a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionEnv {
    /// The running version, read at arming time: an update applied later
    /// must not take the blame for this session's crash.
    pub version: String,
    /// A release build (Python's "frozen").
    pub frozen: bool,
    /// `rust <version of the toolchain>` or similar.
    pub runtime: String,
    /// `Windows`.
    pub os: String,
    /// The Windows version (`10`, `11`), supplied by the FFI crate.
    pub os_release: String,
    /// `AMD64` or `ARM64`, the names 2.x reports used.
    pub arch: String,
}

impl SessionEnv {
    /// This build on this machine; `os_release` comes from the FFI crate.
    pub fn current(os_release: &str) -> Self {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "AMD64",
            "aarch64" => "ARM64",
            "x86" => "x86",
            other => other,
        };
        SessionEnv {
            version: crate::version::APP_VERSION.to_string(),
            frozen: !crate::updater::is_development_build(),
            runtime: "rust".to_string(),
            os: if cfg!(windows) {
                "Windows"
            } else {
                std::env::consts::OS
            }
            .to_string(),
            os_release: os_release.to_string(),
            arch: arch.to_string(),
        }
    }

    fn fields(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("version".into(), json!(self.version));
        m.insert("frozen".into(), json!(self.frozen));
        m.insert("runtime".into(), json!(self.runtime));
        m.insert("os".into(), json!(self.os));
        m.insert("os_release".into(), json!(self.os_release));
        m.insert("arch".into(), json!(self.arch));
        m
    }
}

/// The paths of one session's six files.
pub fn session_files(base: &Path) -> [PathBuf; 6] {
    let with = |ext: &str| {
        let mut s = base.as_os_str().to_owned();
        s.push(ext);
        PathBuf::from(s)
    };
    [
        with(".json"),
        with(".log"),
        with(".native"),
        with(".fatal"),
        with(".state"),
        with(".dropped"),
    ]
}

struct Inner {
    armed: bool,
    crumbs: Option<File>,
    count: usize,
    dropped: u64,
    state_last: f64,
    dropped_last: f64,
}

/// One armed session.
pub struct CrashSession {
    base: PathBuf,
    clock: Arc<dyn WallClock>,
    scrubber: Scrubber,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for CrashSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrashSession")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

impl CrashSession {
    /// Arm a session in `dir`. `None` when `argv` holds a non-session flag
    /// or anything fails; a failed arming leaves no file behind, because a
    /// lone marker would be harvested as a silent crash on every launch.
    pub fn arm(
        dir: &Path,
        argv: &[String],
        env: &SessionEnv,
        pid: u32,
        clock: Arc<dyn WallClock>,
        scrubber: Scrubber,
    ) -> Option<CrashSession> {
        if argv.iter().any(|a| NON_SESSION_FLAGS.contains(&a.as_str())) {
            return None;
        }
        let stamp = clock.now();
        let base = dir.join(format!("session-{pid}-{}", (stamp * 1000.0) as i64));
        let files = session_files(&base);
        let attempt = (|| -> std::io::Result<File> {
            fs::create_dir_all(dir)?;
            let mut info = env.fields();
            info.insert("schema".into(), json!(SCHEMA));
            info.insert("pid".into(), json!(pid));
            info.insert("started".into(), json!(stamp));
            fs::write(&files[0], Value::Object(info).to_string())?;
            OpenOptions::new().create(true).append(true).open(&files[1])
        })();
        let crumbs = match attempt {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!(error = %e, "crash capture could not arm");
                for p in &files {
                    let _ = fs::remove_file(p);
                }
                return None;
            }
        };
        let session = CrashSession {
            base,
            clock,
            scrubber,
            inner: Mutex::new(Inner {
                armed: true,
                crumbs: Some(crumbs),
                count: 0,
                dropped: 0,
                state_last: f64::NEG_INFINITY,
                dropped_last: f64::NEG_INFINITY,
            }),
        };
        let fields: Vec<(String, Value)> = env.fields().into_iter().collect();
        session.breadcrumb_owned("session_start", fields);
        Some(session)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The session's base path (`…\session-<pid>-<ms>`, no extension).
    pub fn base(&self) -> &Path {
        &self.base
    }

    /// Where a native (structured-exception) handler should write.
    pub fn native_path(&self) -> PathBuf {
        session_files(&self.base)[2].clone()
    }

    /// Whether the session is still armed.
    pub fn is_armed(&self) -> bool {
        self.lock().armed
    }

    fn clean_value(&self, v: Value) -> Value {
        match v {
            Value::String(s) => Value::String(cut(&self.scrubber.scrub(&s), 400)),
            Value::Null | Value::Bool(_) | Value::Number(_) => v,
            other => Value::String(cut(&self.scrubber.scrub(&other.to_string()), 400)),
        }
    }

    /// Record one state change. Never call this per event.
    pub fn breadcrumb(&self, kind: &str, fields: &[(&str, Value)]) {
        self.breadcrumb_owned(
            kind,
            fields
                .iter()
                .map(|(k, v)| ((*k).to_string(), v.clone()))
                .collect(),
        );
    }

    fn breadcrumb_owned(&self, kind: &str, fields: Vec<(String, Value)>) {
        let allowed: &[&str] = CRUMB_FIELDS
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or(&[], |(_, f)| *f);
        let now = self.clock.now();
        let mut drop_note: Option<u64> = None;
        {
            let mut g = self.lock();
            if !g.armed || g.crumbs.is_none() {
                return;
            }
            if g.count >= MAX_BREADCRUMBS {
                g.dropped += 1;
                if now - g.dropped_last >= STATE_MIN_INTERVAL {
                    g.dropped_last = now;
                    drop_note = Some(g.dropped);
                }
            } else {
                g.count += 1;
                let mut rec = Map::new();
                rec.insert("t".into(), json!(round3(now)));
                rec.insert("kind".into(), json!(kind));
                for (k, v) in fields {
                    if allowed.contains(&k.as_str()) {
                        rec.insert(k, self.clean_value(v));
                    } else {
                        tracing::debug!(kind, field = %k, "breadcrumb field not allowed; dropped");
                    }
                }
                if let Some(f) = g.crumbs.as_mut() {
                    let line = format!("{}\n", Value::Object(rec));
                    let _ = f.write_all(line.as_bytes()).and_then(|()| f.flush());
                }
            }
        }
        if let Some(n) = drop_note {
            let _ = fs::write(
                &session_files(&self.base)[5],
                json!({ "dropped": n }).to_string(),
            );
        }
    }

    /// Record what runs right now, overwriting the last answer, at most once
    /// a second.
    pub fn state(&self, node: &str, kind: &str) {
        let now = self.clock.now();
        {
            let mut g = self.lock();
            if !g.armed || now - g.state_last < STATE_MIN_INTERVAL {
                return;
            }
            g.state_last = now;
        }
        let rec = json!({
            "t": round3(now),
            "node": cut(&self.scrubber.scrub(node), 200),
            "kind": cut(&self.scrubber.scrub(kind), 200),
        });
        let _ = fs::write(&session_files(&self.base)[4], rec.to_string());
    }

    /// Append a cause of death to `.fatal`: `kind` is `panic` for a Rust
    /// panic; `text` is scrubbed and cut to 20 000 characters.
    pub fn fatal(&self, kind: &str, text: &str, extra: &[(&str, Value)]) {
        let mut rec = Map::new();
        rec.insert("kind".into(), json!(kind));
        rec.insert("t".into(), json!(self.clock.now()));
        rec.insert(
            "text".into(),
            json!(cut(&self.scrubber.scrub(text), 20_000)),
        );
        for (k, v) in extra {
            let v = match v {
                Value::String(s) => json!(cut(&self.scrubber.scrub(s), 2000)),
                other => other.clone(),
            };
            rec.insert((*k).to_string(), v);
        }
        let line = format!("{}\n", Value::Object(rec));
        let _ = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&session_files(&self.base)[3])
            .and_then(|mut f| f.write_all(line.as_bytes()));
    }

    /// The clean-exit marker: close the files and delete all six. Safe to
    /// call twice.
    pub fn disarm(&self) {
        {
            let mut g = self.lock();
            if !g.armed {
                return;
            }
            g.armed = false;
            g.crumbs = None;
        }
        for p in session_files(&self.base) {
            let _ = fs::remove_file(p);
        }
    }

    /// Record a panic: `.fatal` gets `kind: panic` with the message, the
    /// place, the thread and a backtrace; a `fatal` breadcrumb follows.
    /// Takes no lock that the panicking code could be holding for long.
    pub fn record_panic(&self, info: &std::panic::PanicHookInfo<'_>) {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "Box<dyn Any>".to_string());
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".into());
        let thread = std::thread::current()
            .name()
            .unwrap_or("<unnamed>")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture();
        let text = format!(
            "thread '{thread}' panicked at {location}:\n{message}\nstack backtrace:\n{backtrace}"
        );
        self.fatal(
            "panic",
            &text,
            &[
                ("type", json!("panic")),
                ("thread", json!(thread)),
                ("message", json!(message)),
            ],
        );
        // The crumb needs the lock; if the panic happened while it was held,
        // skip it rather than deadlock.
        match self.inner.try_lock() {
            Ok(g) => drop(g),
            Err(TryLockError::WouldBlock) => return,
            Err(TryLockError::Poisoned(_)) => {}
        }
        self.breadcrumb("fatal", &[("type", json!("panic"))]);
    }
}

/// The process-wide reporter the app arms once. Tests make their own.
#[derive(Debug)]
pub struct CrashReporter {
    slot: Mutex<Option<Arc<CrashSession>>>,
}

/// The app's reporter.
pub static REPORTER: CrashReporter = CrashReporter::new();

impl CrashReporter {
    /// An unarmed reporter.
    pub const fn new() -> Self {
        CrashReporter {
            slot: Mutex::new(None),
        }
    }

    fn slot(&self) -> MutexGuard<'_, Option<Arc<CrashSession>>> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Arm for this session. `true` if armed (also when it already was).
    pub fn install(
        &self,
        dir: &Path,
        argv: &[String],
        env: &SessionEnv,
        pid: u32,
        clock: Arc<dyn WallClock>,
        scrubber: Scrubber,
    ) -> bool {
        let mut slot = self.slot();
        if slot.as_ref().is_some_and(|s| s.is_armed()) {
            return true;
        }
        match CrashSession::arm(dir, argv, env, pid, clock, scrubber) {
            Some(s) => {
                *slot = Some(Arc::new(s));
                true
            }
            None => false,
        }
    }

    /// The armed session, if any. Never blocks.
    pub fn session(&self) -> Option<Arc<CrashSession>> {
        match self.slot.try_lock() {
            Ok(g) => g.clone(),
            Err(TryLockError::Poisoned(p)) => p.into_inner().clone(),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// Whether a session is armed.
    pub fn is_armed(&self) -> bool {
        self.session().is_some_and(|s| s.is_armed())
    }

    /// Record a breadcrumb when armed.
    pub fn breadcrumb(&self, kind: &str, fields: &[(&str, Value)]) {
        if let Some(s) = self.session() {
            s.breadcrumb(kind, fields);
        }
    }

    /// Record the current node when armed.
    pub fn state(&self, node: &str, kind: &str) {
        if let Some(s) = self.session() {
            s.state(node, kind);
        }
    }

    /// The clean exit. A no-op when never armed.
    pub fn disarm(&self) {
        let taken = self.slot().take();
        if let Some(s) = taken {
            s.disarm();
        }
    }
}

impl Default for CrashReporter {
    fn default() -> Self {
        Self::new()
    }
}

/// Record every panic (main or worker thread) through `reporter`, then run
/// the hook that was there before.
pub fn install_panic_hook(reporter: &'static CrashReporter) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(s) = reporter.session() {
            s.record_panic(info);
        }
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeClock;
    use crate::testutil::TempDir;

    fn env() -> SessionEnv {
        SessionEnv {
            version: "9.9.9".into(),
            frozen: true,
            runtime: "rust".into(),
            os: "Windows".into(),
            os_release: "11".into(),
            arch: "AMD64".into(),
        }
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .map(|r| {
                r.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    fn arm(dir: &Path, clock: Arc<FakeClock>) -> CrashSession {
        CrashSession::arm(dir, &["x".into()], &env(), 4242, clock, Scrubber::default()).unwrap()
    }

    // Spec item 41.
    #[test]
    fn arming_writes_a_session_file_and_a_clean_exit_removes_it() {
        let d = TempDir::new("arm");
        let s = arm(d.path(), Arc::new(FakeClock::at(1000.5)));
        assert_eq!(
            files_in(d.path()),
            vec!["session-4242-1000500.json", "session-4242-1000500.log"]
        );
        let info: Value = serde_json::from_str(
            &fs::read_to_string(d.path().join("session-4242-1000500.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(info["version"], "9.9.9");
        assert_eq!(info["pid"], 4242);
        assert_eq!(info["started"], 1000.5);
        assert_eq!(info["schema"], 1);
        s.fatal("panic", "x", &[]);
        s.state("n1", "action");
        s.disarm();
        assert!(files_in(d.path()).is_empty());
    }

    // Spec item 42.
    #[test]
    fn non_session_runs_never_arm_and_disarm_is_safe() {
        let d = TempDir::new("arm-refuse");
        for flag in NON_SESSION_FLAGS {
            let argv = vec!["x".to_string(), flag.to_string()];
            assert!(
                CrashSession::arm(
                    d.path(),
                    &argv,
                    &env(),
                    1,
                    Arc::new(FakeClock::at(1.0)),
                    Scrubber::default()
                )
                .is_none()
            );
        }
        assert!(files_in(d.path()).is_empty());

        let r = CrashReporter::new();
        r.disarm();
        let clock: Arc<dyn WallClock> = Arc::new(FakeClock::at(5.0));
        assert!(r.install(d.path(), &[], &env(), 7, clock.clone(), Scrubber::default()));
        assert!(r.install(d.path(), &[], &env(), 7, clock, Scrubber::default()));
        assert_eq!(files_in(d.path()).len(), 2, "arming twice is harmless");
        r.disarm();
        r.disarm();
        assert!(files_in(d.path()).is_empty());
    }

    // Spec item 43.
    #[test]
    fn a_failed_arming_leaves_nothing_that_looks_like_a_crash() {
        let d = TempDir::new("arm-fail");
        // A folder where the .log should go makes opening it fail after the
        // marker was written.
        fs::create_dir(d.path().join("session-1-1000.log")).unwrap();
        let got = CrashSession::arm(
            d.path(),
            &[],
            &env(),
            1,
            Arc::new(FakeClock::at(1.0)),
            Scrubber::default(),
        );
        assert!(got.is_none());
        assert!(!d.path().join("session-1-1000.json").exists());
    }

    // Spec item 47.
    #[test]
    fn breadcrumbs_stop_at_the_cap_and_count_the_overflow() {
        let d = TempDir::new("crumbs");
        let clock = Arc::new(FakeClock::at(1.0));
        let s = arm(d.path(), clock.clone());
        for _ in 0..(MAX_BREADCRUMBS + 25) {
            s.breadcrumb("run_end", &[]);
        }
        let log = fs::read_to_string(s.base().with_extension("log")).unwrap();
        assert_eq!(log.lines().count(), MAX_BREADCRUMBS);
        let dropped: Value =
            serde_json::from_str(&fs::read_to_string(s.base().with_extension("dropped")).unwrap())
                .unwrap();
        assert_eq!(
            dropped["dropped"], 1,
            "throttled: written once in the same second"
        );
        clock.advance(1.0);
        s.breadcrumb("run_end", &[]);
        let dropped: Value =
            serde_json::from_str(&fs::read_to_string(s.base().with_extension("dropped")).unwrap())
                .unwrap();
        assert_eq!(dropped["dropped"], 27);
    }

    // Spec item 48.
    #[test]
    fn the_state_marker_overwrites_and_throttles() {
        let d = TempDir::new("state");
        let clock = Arc::new(FakeClock::at(10.0));
        let s = arm(d.path(), clock.clone());
        let read = || -> Value {
            serde_json::from_str(&fs::read_to_string(s.base().with_extension("state")).unwrap())
                .unwrap()
        };
        s.state("n1", "action");
        s.state("n2", "detect");
        assert_eq!(
            read()["node"],
            "n1",
            "the second call inside a second is skipped"
        );
        clock.advance(1.0);
        s.state("n3", "detect");
        let v = read();
        assert_eq!(
            (v["node"].as_str(), v["kind"].as_str()),
            (Some("n3"), Some("detect"))
        );
    }

    // Spec item 50 and 59.
    #[test]
    fn breadcrumb_values_are_scrubbed_bounded_and_pinned() {
        let d = TempDir::new("crumb-scrub");
        let scrub = Scrubber::new(Some(r"C:\Users\Gerrit".into()), vec!["Gerrit".into()]);
        let s = CrashSession::arm(
            d.path(),
            &[],
            &env(),
            3,
            Arc::new(FakeClock::at(1.0)),
            scrub,
        )
        .unwrap();
        s.breadcrumb(
            "ui",
            &[
                (
                    "msg",
                    json!(format!(r"C:\Users\Gerrit\{}", "x".repeat(1000))),
                ),
                ("level", json!(["a", "b"])),
                ("text", json!("typed secret")),
            ],
        );
        s.breadcrumb(
            "run_start",
            &[("nodes", json!(4)), ("image_path", json!("C:/x.png"))],
        );
        let log = fs::read_to_string(s.base().with_extension("log")).unwrap();
        let last2: Vec<Value> = log
            .lines()
            .skip(1)
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let msg = last2[0]["msg"].as_str().unwrap();
        assert!(msg.starts_with("%HOME%\\x"));
        assert_eq!(msg.chars().count(), 400);
        assert_eq!(last2[0]["level"], r#"["a","b"]"#);
        assert!(last2[0].get("text").is_none(), "unknown field dropped");
        assert_eq!(last2[1]["nodes"], 4);
        assert!(last2[1].get("image_path").is_none());
        assert!(!log.contains("Gerrit"));
    }
}
