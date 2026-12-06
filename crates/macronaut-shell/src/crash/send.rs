// SPDX-License-Identifier: GPL-3.0-or-later
//! Uploading reports to Sentry.
//!
//! The DSN is a write-only ingest key (EU region): it can submit events and
//! read nothing, so it is safe inside a client anyone can unpack.

use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::harvest::{discard, load, pending};
use crate::updater::http::Http;

/// The built-in DSN. Empty compiles sending out.
pub const SENTRY_DSN: &str = "https://fa6cd6f6a797e3d8caa66a2d20ae9510@o4511846076579840.ingest.de.sentry.io/4511846183338064";
/// A crash report is never worth a hang.
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(12);
/// Reports sent per launch; a backlog should not cost a minute of startup.
pub const MAX_PER_LAUNCH: usize = 5;
/// The User-Agent and client name of uploads.
pub const CLIENT: &str = concat!("macronaut/", env!("CARGO_PKG_VERSION"));

/// The DSN to use: `dsn` when not blank, else the built-in one.
pub fn effective_dsn(dsn: &str) -> &str {
    let d = dsn.trim();
    if d.is_empty() { SENTRY_DSN.trim() } else { d }
}

/// Whether sending is compiled in.
pub fn enabled() -> bool {
    !SENTRY_DSN.trim().is_empty()
}

/// `scheme://key[:secret]@host/project` to `(envelope URL, key)`. `None`
/// for anything else: a typo in a DSN costs reports, never a startup.
pub fn parse_dsn(dsn: &str) -> Option<(String, String)> {
    let s = dsn.trim();
    if s.contains('\n') {
        return None;
    }
    let (scheme, rest) = if let Some(r) = s.strip_prefix("https://") {
        ("https", r)
    } else {
        ("http", s.strip_prefix("http://")?)
    };
    let key_end = rest.find(['@', ':', '/'])?;
    let (key, after_key) = rest.split_at(key_end);
    if key.is_empty() {
        return None;
    }
    let after_auth = match after_key.as_bytes().first() {
        Some(b'@') => after_key.get(1..)?,
        Some(b':') => after_key.split_once('@')?.1,
        _ => return None,
    };
    let (host, project) = after_auth.split_once('/')?;
    if host.is_empty() || project.is_empty() {
        return None;
    }
    let project = project.trim_matches('/');
    if project.is_empty() {
        return None;
    }
    Some((
        format!("{scheme}://{host}/api/{project}/envelope/"),
        key.to_string(),
    ))
}

/// A random 32-hex-digit event id (uuid4-shaped, without a uuid crate).
pub fn new_event_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::with_capacity(32);
    for salt in 0u8..2 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u8(salt);
        h.write_u64(crate::platform::now_epoch().to_bits());
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

/// One stack frame for Sentry.
fn frame(file: &str, line: i64, func: &str, ctx: Option<&str>, in_app: bool) -> Value {
    json!({
        "filename": file,
        "abs_path": file,
        "lineno": line,
        "function": func,
        "context_line": ctx,
        "in_app": in_app,
    })
}

/// `File "x.py", line 12, in func` -> (file, line, func).
fn python_frame_line(line: &str) -> Option<(String, i64, String)> {
    let rest = line.trim_start().strip_prefix("File \"")?;
    let (file, rest) = rest.split_once('"')?;
    let rest = rest.strip_prefix(", line ")?;
    let (num, func) = rest.split_once(", in ")?;
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) || func.is_empty() {
        return None;
    }
    Some((file.to_string(), num.parse().ok()?, func.to_string()))
}

/// Frames of a Python traceback, oldest first.
fn python_frames(text: &str) -> Vec<Value> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some((file, lineno, func)) = python_frame_line(line) else {
            continue;
        };
        let ctx = lines
            .get(i + 1)
            .filter(|next| python_frame_line(next).is_none())
            .map(|n| n.trim())
            .filter(|c| !c.is_empty());
        let in_app = !file.replace('\\', "/").contains("site-packages");
        out.push(frame(&file, lineno, &func, ctx, in_app));
    }
    out
}

/// Frames of a Rust backtrace (`  N: func` then `at path:line:col`),
/// oldest first.
fn rust_frames(text: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut pending_fn: Option<String> = None;
    for line in text.lines() {
        let t = line.trim();
        if let Some(at) = t.strip_prefix("at ") {
            let Some(func) = pending_fn.take() else {
                continue;
            };
            let mut parts = at.rsplitn(3, ':');
            let (_col, lineno, file) = (parts.next(), parts.next(), parts.next());
            let (file, lineno) = match (file, lineno.and_then(|l| l.parse::<i64>().ok())) {
                (Some(f), Some(n)) => (f.to_string(), n),
                _ => (at.to_string(), 0),
            };
            let norm = file.replace('\\', "/");
            let in_app = !norm.contains(".cargo/registry")
                && !norm.contains("/rustc/")
                && !func.starts_with("std::")
                && !func.starts_with("core::")
                && !func.starts_with("alloc::");
            out.push(frame(&file, lineno, &func, None, in_app));
        } else if let Some((num, func)) = t.split_once(": ")
            && !num.is_empty()
            && num.bytes().all(|b| b.is_ascii_digit())
        {
            pending_fn = Some(func.to_string());
        }
    }
    out.reverse();
    out
}

/// The type-and-message of a Python traceback's last line.
fn python_exception_value(text: &str) -> (String, String) {
    const SUFFIXES: [&str; 5] = ["Error", "Exception", "Exit", "Interrupt", "Warning"];
    let trimmed = text.trim();
    if let Some(line) = trimmed.lines().rfind(|l| !l.trim().is_empty()) {
        let s = line.trim();
        let head_len = s
            .char_indices()
            .find(|(_, c)| !(c.is_alphanumeric() || *c == '_' || *c == '.'))
            .map_or(s.len(), |(i, _)| i);
        let (head, rest) = s.split_at(head_len);
        let first_ok = head
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        if first_ok
            && SUFFIXES.iter().any(|x| head.ends_with(x))
            && (rest.is_empty() || rest.starts_with(": "))
        {
            return (
                head.to_string(),
                rest.get(2..).unwrap_or("").trim().to_string(),
            );
        }
        if !line.starts_with(' ')
            && let Some((h, r)) = line.split_once(':')
            && !h.is_empty()
            && !h.trim().contains(' ')
        {
            return (h.trim().to_string(), r.trim().to_string());
        }
    }
    match trimmed.lines().last() {
        Some(l) if !trimmed.is_empty() => ("Error".into(), super::scrub::cut(l, 200)),
        _ => ("Error".into(), "Unknown".into()),
    }
}

/// A stable grouping key from a native dump's topmost frame.
fn native_key(native: &str) -> String {
    let base = |f: &str| f.rsplit(['\\', '/']).next().unwrap_or(f).to_string();
    for line in native.lines() {
        if let Some((file, _, func)) = python_frame_line(line) {
            return format!("{}:{func}", base(&file));
        }
    }
    if let Some(top) = rust_frames(native).last() {
        let f = top.get("filename").and_then(Value::as_str).unwrap_or("");
        let func = top.get("function").and_then(Value::as_str).unwrap_or("");
        return format!("{}:{func}", base(f));
    }
    "unknown".into()
}

fn s_or(v: Option<&Value>, default: &str) -> String {
    match v {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::Null) | None => default.to_string(),
        Some(Value::String(_)) => default.to_string(),
        Some(Value::Bool(false)) => default.to_string(),
        Some(other) => other.to_string(),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        Some(Value::Bool(true)) => true,
    }
}

/// One harvested report as a Sentry event. `release` is the version that
/// crashed, not the one uploading; crashes with no stack get a fingerprint
/// so they group usefully.
pub fn to_event(report: &Map<String, Value>, event_id: &str, now: f64) -> Value {
    let empty = Vec::new();
    let fatal = report
        .get("fatal")
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let started = report
        .get("started")
        .filter(|v| truthy(Some(v)))
        .cloned()
        .unwrap_or_else(|| json!(now));
    let python = report.get("python").and_then(Value::as_str).unwrap_or("");
    let (platform, runtime) = if python.is_empty() {
        (
            "native",
            json!({"name": "rust", "version": s_or(report.get("runtime"), "")}),
        )
    } else {
        ("python", json!({"name": "python", "version": python}))
    };
    let frozen = truthy(report.get("frozen"));
    let mut tags = Map::new();
    tags.insert("os".into(), json!(s_or(report.get("os"), "?")));
    tags.insert(
        "os_release".into(),
        json!(s_or(report.get("os_release"), "?")),
    );
    tags.insert("arch".into(), json!(s_or(report.get("arch"), "?")));
    tags.insert("frozen".into(), json!(if frozen { "yes" } else { "no" }));
    tags.insert(
        "silent".into(),
        json!(if truthy(report.get("silent")) {
            "yes"
        } else {
            "no"
        }),
    );
    let mut extra = Map::new();

    let doing = report.get("doing").and_then(Value::as_object);
    if let Some(d) = doing.filter(|d| !d.is_empty()) {
        extra.insert(
            "last_node".into(),
            d.get("node").cloned().unwrap_or(Value::Null),
        );
        extra.insert(
            "last_node_kind".into(),
            d.get("kind").cloned().unwrap_or(Value::Null),
        );
        if truthy(d.get("kind")) {
            tags.insert("node_kind".into(), json!(s_or(d.get("kind"), "")));
        }
    }
    let native = report.get("native").and_then(Value::as_str).unwrap_or("");
    if !native.is_empty() {
        extra.insert(
            "native_traceback".into(),
            json!(super::scrub::cut(native, 8000)),
        );
    }

    let mut crumbs = Vec::new();
    for c in report
        .get("breadcrumbs")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
    {
        let Some(c) = c.as_object() else { continue };
        let kind = c.get("kind");
        let data: Map<String, Value> = c
            .iter()
            .filter(|(k, _)| k.as_str() != "t" && k.as_str() != "kind")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let kind_s = s_or(kind, "");
        crumbs.push(json!({
            "timestamp": c.get("t").filter(|t| truthy(Some(t))).cloned().unwrap_or_else(|| started.clone()),
            "category": s_or(kind, "note"),
            "level": if kind_s == "fatal" || kind_s == "error" { "error" } else { "info" },
            "message": kind_s,
            "data": data,
        }));
        if kind_s == "run_start" && truthy(c.get("backend")) {
            tags.insert("input_backend".into(), json!(s_or(c.get("backend"), "")));
        }
    }
    let dropped = report.get("breadcrumbs_dropped");
    if truthy(dropped) {
        extra.insert(
            "breadcrumbs_dropped".into(),
            dropped.cloned().unwrap_or(Value::Null),
        );
    }

    let mut event = Map::new();
    event.insert("event_id".into(), json!(event_id));
    event.insert("timestamp".into(), started.clone());
    event.insert("platform".into(), json!(platform));
    event.insert("level".into(), json!("fatal"));
    event.insert("logger".into(), json!("macronaut.crash"));
    event.insert(
        "release".into(),
        json!(s_or(report.get("version"), "unknown")),
    );
    event.insert(
        "environment".into(),
        json!(if frozen { "production" } else { "development" }),
    );
    event.insert(
        "sdk".into(),
        json!({"name": "macronaut.crashsend", "version": crate::version::APP_VERSION}),
    );
    event.insert(
        "contexts".into(),
        json!({
            "os": {"name": s_or(report.get("os"), "Windows"), "version": s_or(report.get("os_release"), "")},
            "runtime": runtime,
        }),
    );
    if !crumbs.is_empty() {
        let skip = crumbs.len().saturating_sub(100);
        let last: Vec<Value> = crumbs.into_iter().skip(skip).collect();
        event.insert("breadcrumbs".into(), json!({ "values": last }));
    }

    let kind_of = |f: &Value| {
        f.get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let grouped = fatal.iter().find(|f| {
        matches!(
            kind_of(f).as_str(),
            "exception" | "thread_exception" | "panic"
        )
    });
    if let Some(f) = grouped {
        let kind = kind_of(f);
        let text = f.get("text").and_then(Value::as_str).unwrap_or("");
        let (etype, evalue, frames) = if kind == "panic" {
            let msg = f
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| text.lines().nth(1).unwrap_or("").to_string());
            ("panic".to_string(), msg, rust_frames(text))
        } else {
            let (t, v) = python_exception_value(text);
            (t, v, python_frames(text))
        };
        let mut entry = json!({
            "type": etype,
            "value": evalue,
            "mechanism": {"type": kind, "handled": false},
        });
        if !frames.is_empty() {
            entry["stacktrace"] = json!({ "frames": frames });
        }
        event.insert("exception".into(), json!({ "values": [entry] }));
    } else if let Some(qt) = fatal.iter().find(|f| kind_of(f) == "qt_fatal") {
        let msg = qt.get("text").and_then(Value::as_str).unwrap_or("").trim();
        event.insert(
            "message".into(),
            json!({"formatted": format!("Qt fatal: {}", super::scrub::cut(msg, 300))}),
        );
        event.insert(
            "fingerprint".into(),
            json!(["qt-fatal", super::scrub::cut(msg, 120)]),
        );
    } else if !native.is_empty() {
        event.insert(
            "message".into(),
            json!({"formatted": "Native crash (no exception)"}),
        );
        event.insert("fingerprint".into(), json!(["native", native_key(native)]));
    } else {
        event.insert(
            "message".into(),
            json!({"formatted": "Process ended without shutting down (no exception, no signal)"}),
        );
        let kind = doing
            .and_then(|d| d.get("kind"))
            .filter(|k| truthy(Some(k)))
            .map_or_else(|| "idle".to_string(), |k| s_or(Some(k), "idle"));
        event.insert("fingerprint".into(), json!(["silent-exit", kind]));
    }
    event.insert("tags".into(), Value::Object(tags));
    event.insert("extra".into(), Value::Object(extra));
    Value::Object(event)
}

/// How much of a run log a showcase report carries: its last characters,
/// where the run went wrong.
pub const SHOWCASE_LOG_CHARS: usize = 16_000;

/// A showcase run that ended wrong, as a Sentry event: the ending as the
/// message (one issue per ending) and the run log, with the user's home
/// path and account name taken out, in `extra`.
pub fn showcase_event(
    reason: &str,
    log: &str,
    scrubber: &super::scrub::Scrubber,
    event_id: &str,
    now: f64,
) -> Value {
    let log = scrubber.scrub(log);
    let n = log.chars().count();
    let tail: String = log
        .chars()
        .skip(n.saturating_sub(SHOWCASE_LOG_CHARS))
        .collect();
    json!({
        "event_id": event_id,
        "timestamp": now,
        "platform": "native",
        "level": "warning",
        "logger": "macronaut.showcase",
        "release": crate::version::APP_VERSION,
        "environment": if cfg!(debug_assertions) { "development" } else { "production" },
        "sdk": {"name": "macronaut.crashsend", "version": crate::version::APP_VERSION},
        "message": {"formatted": format!("Star Macronaut: {}", scrubber.scrub(reason))},
        "fingerprint": ["showcase", scrubber.scrub(reason)],
        "tags": {"source": "showcase"},
        "extra": {"run_log": tail},
    })
}

/// The envelope: header, item header, payload, each line ending in `\n`.
pub fn envelope(event: &Value, dsn: &str, now: f64) -> Vec<u8> {
    let payload = event.to_string().into_bytes();
    let header = json!({
        "event_id": event.get("event_id").cloned().unwrap_or(Value::Null),
        "dsn": dsn,
        "sent_at": crate::clock::utc_z(now),
    });
    let item = json!({"type": "event", "length": payload.len()});
    let mut out = Vec::with_capacity(payload.len() + 256);
    out.extend_from_slice(header.to_string().as_bytes());
    out.push(b'\n');
    out.extend_from_slice(item.to_string().as_bytes());
    out.push(b'\n');
    out.extend_from_slice(&payload);
    out.push(b'\n');
    out
}

/// POST one event. `true` when Sentry took it, or refused it for good (a
/// 4xx other than 429: retrying would never succeed). 429, 5xx and network
/// failures are `false`: keep the report for a later launch.
pub fn send_event(http: &dyn Http, event: &Value, dsn: &str, now: f64) -> bool {
    let dsn = effective_dsn(dsn);
    let Some((url, key)) = parse_dsn(dsn) else {
        return false;
    };
    let auth = format!("Sentry sentry_version=7, sentry_client={CLIENT}, sentry_key={key}");
    let headers = [
        ("Content-Type", "application/x-sentry-envelope"),
        ("User-Agent", CLIENT),
        ("X-Sentry-Auth", auth.as_str()),
    ];
    match http.post(&url, &headers, &envelope(event, dsn, now), NETWORK_TIMEOUT) {
        Ok(code) if (200..300).contains(&code) => true,
        Ok(code) => (400..500).contains(&code) && code != 429,
        Err(e) => {
            tracing::info!(error = %e, "crash report upload failed; kept for later");
            false
        }
    }
}

/// Upload up to `limit` reports from `crash_dir`, oldest first, stopping at
/// the first failure. Unreadable reports are dropped. Returns
/// `(sent, remaining)`.
pub fn send_pending(
    http: &dyn Http,
    crash_dir: &Path,
    dsn: &str,
    limit: usize,
    now: f64,
) -> (usize, usize) {
    let dsn = effective_dsn(dsn);
    if parse_dsn(dsn).is_none() {
        return (0, pending(crash_dir).len());
    }
    let mut sent = 0;
    for path in pending(crash_dir).into_iter().take(limit) {
        let Some(rep) = load(&path) else {
            discard(&path);
            continue;
        };
        if send_event(http, &to_event(&rep, &new_event_id(), now), dsn, now) {
            discard(&path);
            sent += 1;
        } else {
            break;
        }
    }
    (sent, pending(crash_dir).len())
}

#[cfg(test)]
mod showcase_tests {
    use super::*;
    use crate::crash::scrub::Scrubber;

    #[test]
    fn a_showcase_report_carries_the_tail_of_the_log_without_the_user() {
        let s = Scrubber::new(Some(r"C:\Users\pat".into()), vec!["pat".into()]);
        let log = format!(r"{}C:\Users\pat\x the end", "a".repeat(20_000));
        let e = showcase_event("GitHub did not open", &log, &s, "id", 1.0);
        let tail = e["extra"]["run_log"].as_str().unwrap_or_default();
        assert_eq!(tail.chars().count(), SHOWCASE_LOG_CHARS);
        assert!(tail.ends_with(r"%HOME%\x the end"), "{tail}");
        assert!(!tail.contains("pat"));
        assert_eq!(
            e["message"]["formatted"],
            "Star Macronaut: GitHub did not open"
        );
        assert_eq!(e["level"], "warning");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeHttp;
    use crate::testutil::TempDir;
    use crate::updater::http::HttpError;

    const URL: &str =
        "https://o4511846076579840.ingest.de.sentry.io/api/4511846183338064/envelope/";

    fn report(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap()
    }

    // Spec item 52.
    #[test]
    fn dsn_parsing() {
        let (url, key) = parse_dsn(SENTRY_DSN).unwrap();
        assert_eq!(url, URL);
        assert_eq!(key, "fa6cd6f6a797e3d8caa66a2d20ae9510");
        assert_eq!(
            parse_dsn("http://k:secret@host:9000/42/").unwrap(),
            (
                "http://host:9000/api/42/envelope/".to_string(),
                "k".to_string()
            )
        );
        for bad in [
            "",
            "nonsense",
            "https://@host/1",
            "https://k@host/",
            "ftp://k@h/1",
            "https://k/host/1",
        ] {
            assert_eq!(parse_dsn(bad), None, "{bad}");
        }
        assert_eq!(effective_dsn("  "), SENTRY_DSN);
        assert!(enabled());
    }

    // Spec item 53.
    #[test]
    fn the_release_is_the_version_that_crashed_and_dev_runs_are_separate() {
        let e = to_event(
            &report(json!({"version": "2.3.7", "frozen": true, "started": 5.0})),
            "id",
            9.0,
        );
        assert_eq!(e["release"], "2.3.7");
        assert_eq!(e["environment"], "production");
        assert_eq!(e["timestamp"], 5.0);
        let e = to_event(
            &report(json!({"version": "2.5.0", "frozen": false})),
            "id",
            9.0,
        );
        assert_eq!(e["environment"], "development");
        assert_eq!(e["timestamp"], 9.0);
    }

    const TB: &str = "Traceback (most recent call last):\n  File \"C:\\x\\main.py\", line 12, in run\n    go()\n  File \"C:\\py\\site-packages\\cv2\\a.py\", line 3, in go\n    boom()\nValueError: bad thing";

    // Spec item 54.
    #[test]
    fn a_python_traceback_becomes_a_grouped_exception() {
        let e = to_event(
            &report(json!({"python": "3.12", "fatal": [
                {"kind": "exception", "text": TB},
                {"kind": "qt_fatal", "text": "later"}
            ]})),
            "id",
            0.0,
        );
        assert_eq!(e["platform"], "python");
        let ex = &e["exception"]["values"][0];
        assert_eq!(ex["type"], "ValueError");
        assert_eq!(ex["value"], "bad thing");
        assert_eq!(ex["mechanism"]["handled"], false);
        let frames = ex["stacktrace"]["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0]["in_app"], true);
        assert_eq!(frames[0]["context_line"], "go()");
        assert_eq!(
            frames[1]["in_app"], false,
            "third-party frames are not in_app"
        );
        assert!(
            e.get("fingerprint").is_none(),
            "a traceback wins over a later qFatal"
        );
    }

    #[test]
    fn a_rust_panic_becomes_a_grouped_exception() {
        let text = "thread 'main' panicked at src/x.rs:3:5:\nboom\nstack backtrace:\n   0: std::panicking::begin_panic\n             at /rustc/abc/library/std/src/panicking.rs:1:1\n   1: macronaut_app::run\n             at ./src/run.rs:10:5\n   2: some_dep::f\n             at C:\\Users\\u\\.cargo\\registry\\src\\x\\lib.rs:4:2\n";
        let e = to_event(
            &report(
                json!({"runtime": "rust", "fatal": [{"kind": "panic", "text": text, "message": "boom"}]}),
            ),
            "id",
            0.0,
        );
        assert_eq!(e["platform"], "native");
        let ex = &e["exception"]["values"][0];
        assert_eq!(
            (ex["type"].as_str(), ex["value"].as_str()),
            (Some("panic"), Some("boom"))
        );
        let frames = ex["stacktrace"]["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0]["function"], "some_dep::f", "oldest first");
        assert_eq!(frames[0]["in_app"], false, ".cargo/registry is not ours");
        assert_eq!(frames[1]["function"], "macronaut_app::run");
        assert_eq!(frames[1]["lineno"], 10);
        assert_eq!(frames[1]["in_app"], true);
        assert_eq!(frames[2]["in_app"], false);
    }

    #[test]
    fn stackless_crashes_get_fingerprints() {
        let e = to_event(
            &report(json!({"fatal": [{"kind": "qt_fatal", "text": " QThread: Destroyed "}]})),
            "i",
            0.0,
        );
        assert_eq!(e["fingerprint"], json!(["qt-fatal", "QThread: Destroyed"]));
        assert_eq!(e["message"]["formatted"], "Qt fatal: QThread: Destroyed");
        let e = to_event(
            &report(json!({"silent": true, "doing": {"node": "n1", "kind": "detect"}})),
            "i",
            0.0,
        );
        assert_eq!(e["fingerprint"], json!(["silent-exit", "detect"]));
        let e = to_event(&report(json!({"silent": true})), "i", 0.0);
        assert_eq!(e["fingerprint"], json!(["silent-exit", "idle"]));
        let e = to_event(
            &report(json!({"native": "Fatal\n  File \"C:\\a\\b\\matcher.py\", line 9, in find\n"})),
            "i",
            0.0,
        );
        assert_eq!(e["fingerprint"], json!(["native", "matcher.py:find"]));
    }

    // Spec item 55 and 59.
    #[test]
    fn doing_breadcrumbs_and_the_backend_carry_across() {
        let e = to_event(
            &report(json!({
                "doing": {"node": "n4", "kind": "detect"},
                "breadcrumbs": [{"t": 1.5, "kind": "run_start", "nodes": 3, "backend": "interception"},
                                {"t": 2.0, "kind": "fatal", "type": "panic"}],
                "breadcrumbs_dropped": 4,
            })),
            "i",
            0.0,
        );
        assert_eq!(e["extra"]["last_node"], "n4");
        assert_eq!(e["tags"]["node_kind"], "detect");
        assert_eq!(e["tags"]["input_backend"], "interception");
        let b = &e["breadcrumbs"]["values"];
        assert_eq!(b[0]["data"], json!({"nodes": 3, "backend": "interception"}));
        assert_eq!(b[0]["timestamp"], 1.5);
        assert_eq!(b[1]["level"], "error");
        assert_eq!(e["extra"]["breadcrumbs_dropped"], 4);
    }

    // Spec item 56.
    #[test]
    fn the_envelope_is_three_documents_with_a_correct_length() {
        let ev = to_event(
            &report(json!({"version": "1.0", "native": "héllo"})),
            "abc",
            0.0,
        );
        let env = envelope(&ev, SENTRY_DSN, 0.0);
        let text = String::from_utf8(env).unwrap();
        assert!(text.ends_with('\n'));
        let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
        assert_eq!(lines.len(), 3);
        let head: Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(head["event_id"], "abc");
        assert_eq!(head["sent_at"], "1970-01-01T00:00:00Z");
        let item: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(item["length"].as_u64().unwrap() as usize, lines[2].len());
        assert_eq!(item["type"], "event");
    }

    // Spec item 57.
    #[test]
    fn status_codes_decide_keep_or_drop() {
        let ev = json!({"event_id": "x"});
        for (reply, want) in [
            (Ok(200), true),
            (Ok(202), true),
            (Ok(400), true),
            (Ok(403), true),
            (Ok(429), false),
            (Ok(500), false),
            (Ok(503), false),
            (
                Err(HttpError::Transport {
                    transient: true,
                    message: "down".into(),
                }),
                false,
            ),
        ] {
            let http = FakeHttp::new();
            http.on_post(URL, reply.clone());
            assert_eq!(send_event(&http, &ev, "", 0.0), want, "{reply:?}");
        }
        let http = FakeHttp::new();
        http.on_post(URL, Ok(200));
        send_event(&http, &ev, "", 0.0);
        let call = &http.calls()[0];
        assert!(call.headers.contains(&(
            "Content-Type".into(),
            "application/x-sentry-envelope".into()
        )));
        let auth = call
            .headers
            .iter()
            .find(|(k, _)| k == "X-Sentry-Auth")
            .unwrap();
        assert_eq!(
            auth.1,
            format!(
                "Sentry sentry_version=7, sentry_client={CLIENT}, sentry_key=fa6cd6f6a797e3d8caa66a2d20ae9510"
            )
        );
    }

    // Spec item 58.
    #[test]
    fn send_pending_rules() {
        let d = TempDir::new("send");
        for i in 0..8 {
            std::fs::write(
                d.path().join(format!("crash-{}.json", 100 + i)),
                r#"{"version":"1"}"#,
            )
            .unwrap();
        }
        std::fs::write(d.path().join("crash-099.json"), "not json").unwrap();
        let http = FakeHttp::new();
        http.on_post(URL, Ok(200));
        let (sent, left) = send_pending(&http, d.path(), "", MAX_PER_LAUNCH, 0.0);
        assert_eq!(
            (sent, left),
            (4, 4),
            "5 slots: the unreadable one is dropped, 4 sent"
        );
        assert!(!d.path().join("crash-099.json").exists());

        let http = FakeHttp::new();
        http.on_post(URL, Ok(200)).on_post(URL, Ok(503));
        let (sent, left) = send_pending(&http, d.path(), "", MAX_PER_LAUNCH, 0.0);
        assert_eq!((sent, left), (1, 3), "stops at the first failure");
        assert_eq!(http.calls().len(), 2);

        let http = FakeHttp::new();
        assert_eq!(
            send_pending(&http, d.path(), "nonsense-dsn", 5, 0.0),
            (0, 3)
        );
        assert!(http.calls().is_empty());
    }

    #[test]
    fn event_ids_are_32_hex_digits_and_differ() {
        let a = new_event_id();
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(a, new_event_id());
    }
}
