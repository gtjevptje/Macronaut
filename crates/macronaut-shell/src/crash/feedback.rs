// SPDX-License-Identifier: GPL-3.0-or-later
//! The in-app "Give feedback" box, as a Sentry user-feedback envelope.
//!
//! Feedback goes to the same private Sentry project as crash reports, never
//! to a public page. Pressing Send is the consent: no crash-report question
//! is asked. The envelope is one `feedback` item (an event with
//! `contexts.feedback`) followed by its attachments in the same envelope,
//! which is how Sentry links them to the feedback.

use std::fmt;

use serde_json::{Value, json};

use super::scrub::{Scrubber, cut};
use super::send::{CLIENT, NETWORK_TIMEOUT, effective_dsn, parse_dsn};
use crate::updater::http::Http;

/// Sentry rejects a feedback message longer than this (code points).
pub const MAX_MESSAGE_CHARS: usize = 4096;
/// The longest reply address kept.
pub const MAX_EMAIL_CHARS: usize = 254;
/// How much of the run log goes along: its last lines...
pub const LOG_LINES: usize = 200;
/// ...and at most this many of their characters.
pub const LOG_CHARS: usize = 32_000;
/// How much of the open script goes along.
pub const SCRIPT_CHARS: usize = 200_000;

/// The attachment names, as they show in Sentry.
pub const SCREENSHOT_NAME: &str = "window.png";
/// The open script's attachment when it has no name yet.
pub const SCRIPT_NAME: &str = "script.json";
/// The run log's attachment.
pub const LOG_NAME: &str = "recent-log.txt";

/// What the feedback is about: the switch at the top of the box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Something broke.
    #[default]
    Bug,
    /// Something to add.
    Idea,
    /// Anything else.
    Other,
}

impl Kind {
    /// All three, in the switch's order.
    pub const ALL: [Kind; 3] = [Kind::Bug, Kind::Idea, Kind::Other];

    /// The `feedback_kind` tag in Sentry.
    pub fn tag(self) -> &'static str {
        match self {
            Kind::Bug => "bug",
            Kind::Idea => "idea",
            Kind::Other => "other",
        }
    }
}

/// What the user sends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feedback {
    /// Bug, idea or something else.
    pub kind: Kind,
    /// What they wrote.
    pub message: String,
    /// A reply address; blank for none.
    pub email: String,
    /// The window, as a PNG.
    pub screenshot: Option<Vec<u8>>,
    /// The open script, as JSON.
    pub script: Option<String>,
    /// The open script's name, for its attachment; blank when unsaved.
    pub script_name: String,
    /// The recent run log.
    pub log: Option<String>,
}

/// Why feedback was not sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedbackError {
    /// Nothing written.
    Empty,
    /// The reply address does not look like one.
    BadEmail,
    /// This build has no reporting endpoint.
    NoEndpoint,
    /// Sentry answered with this status.
    Refused(u16),
    /// No answer came.
    Network(String),
}

impl fmt::Display for FeedbackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FeedbackError::Empty => write!(f, "Write something first."),
            FeedbackError::BadEmail => {
                write!(f, "That e-mail address does not look right.")
            }
            FeedbackError::NoEndpoint => {
                write!(f, "This build cannot send feedback.")
            }
            FeedbackError::Refused(429) => write!(
                f,
                "The feedback service is busy right now. Wait a minute and try again."
            ),
            FeedbackError::Refused(code) => {
                write!(f, "The feedback service refused it (error {code}).")
            }
            FeedbackError::Network(_) => write!(
                f,
                "Could not reach the feedback service. Check your connection and try again."
            ),
        }
    }
}

/// Whether `message` has something to send.
pub fn has_text(message: &str) -> bool {
    !message.trim().is_empty()
}

/// Whether `email` is blank or looks like an address: one `@`, something
/// before it, a dot after it, no spaces.
pub fn email_ok(email: &str) -> bool {
    let e = email.trim();
    if e.is_empty() {
        return true;
    }
    if e.chars().count() > MAX_EMAIL_CHARS || e.chars().any(char::is_whitespace) {
        return false;
    }
    match e.split_once('@') {
        Some((user, host)) => {
            !user.is_empty()
                && !host.contains('@')
                && host.contains('.')
                && !host.starts_with('.')
                && !host.ends_with('.')
        }
        None => false,
    }
}

/// The last `n` characters of `s`.
fn tail(s: &str, n: usize) -> String {
    let count = s.chars().count();
    s.chars().skip(count.saturating_sub(n)).collect()
}

/// The last `n` lines of `s`.
pub fn last_lines(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let mut out = lines[lines.len().saturating_sub(n)..].join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// The script's attachment name: its own name, without folders or
/// characters a file name cannot hold, ending in `.json`.
pub fn script_file_name(name: &str) -> String {
    let base = name.rsplit(['\\', '/']).next().unwrap_or("");
    let clean: String = base
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let clean = cut(clean.trim(), 80);
    if clean.is_empty() {
        SCRIPT_NAME.to_string()
    } else if clean.to_lowercase().ends_with(".json") {
        clean
    } else {
        format!("{clean}.json")
    }
}

/// The feedback event: the message in `contexts.feedback`, tagged
/// `kind=feedback` so it never mixes with crashes, this version as release.
pub fn feedback_event(fb: &Feedback, event_id: &str, now: f64) -> Value {
    let mut feedback = json!({
        "message": cut(fb.message.trim(), MAX_MESSAGE_CHARS),
    });
    let email = fb.email.trim();
    if !email.is_empty() {
        feedback["contact_email"] = json!(email);
    }
    json!({
        "event_id": event_id,
        "timestamp": now,
        "platform": "native",
        "level": "info",
        "logger": "macronaut.feedback",
        "release": crate::version::APP_VERSION,
        "environment": if cfg!(debug_assertions) { "development" } else { "production" },
        "sdk": {"name": "macronaut.crashsend", "version": crate::version::APP_VERSION},
        "contexts": {
            "feedback": feedback,
            "os": {"name": "Windows"},
        },
        "tags": {
            "kind": "feedback",
            "feedback_kind": fb.kind.tag(),
            "source": "app",
            "screenshot": if fb.screenshot.is_some() { "yes" } else { "no" },
            "script_and_log": if fb.script.is_some() || fb.log.is_some() { "yes" } else { "no" },
        },
    })
}

/// One attachment: its name, content type and bytes.
pub type Attachment = (String, &'static str, Vec<u8>);

/// The attachments of `fb`, the script and log with the user's home path
/// and account name taken out.
pub fn attachments(fb: &Feedback, scrubber: &Scrubber) -> Vec<Attachment> {
    let mut out = Vec::new();
    if let Some(png) = &fb.screenshot {
        out.push((SCREENSHOT_NAME.to_string(), "image/png", png.clone()));
    }
    if let Some(script) = &fb.script {
        let s = scrubber.scrub_json(&cut(script, SCRIPT_CHARS));
        let name = scrubber.scrub(&script_file_name(&fb.script_name));
        out.push((name, "application/json", s.into_bytes()));
    }
    if let Some(log) = &fb.log {
        let l = tail(&last_lines(&scrubber.scrub(log), LOG_LINES), LOG_CHARS);
        out.push((LOG_NAME.to_string(), "text/plain", l.into_bytes()));
    }
    out
}

/// The envelope: header, the feedback item, then each attachment item.
/// Every item header carries its exact byte length, so binary payloads
/// (the PNG) may hold newlines.
pub fn feedback_envelope(event: &Value, files: &[Attachment], dsn: &str, now: f64) -> Vec<u8> {
    let payload = event.to_string().into_bytes();
    let header = json!({
        "event_id": event.get("event_id").cloned().unwrap_or(Value::Null),
        "dsn": dsn,
        "sent_at": crate::clock::utc_z(now),
    });
    let mut out = Vec::with_capacity(
        payload.len() + files.iter().map(|f| f.2.len() + 160).sum::<usize>() + 256,
    );
    out.extend_from_slice(header.to_string().as_bytes());
    out.push(b'\n');
    let mut push = |head: Value, body: &[u8]| {
        out.extend_from_slice(head.to_string().as_bytes());
        out.push(b'\n');
        out.extend_from_slice(body);
        out.push(b'\n');
    };
    push(
        json!({"type": "feedback", "length": payload.len()}),
        &payload,
    );
    for (name, ctype, bytes) in files {
        push(
            json!({
                "type": "attachment",
                "length": bytes.len(),
                "filename": name,
                "content_type": ctype,
                "attachment_type": "event.attachment",
            }),
            bytes,
        );
    }
    out
}

/// Builds the whole envelope for `fb`: refuses empty text and a bad
/// address before anything is sent.
pub fn build(
    fb: &Feedback,
    scrubber: &Scrubber,
    event_id: &str,
    dsn: &str,
    now: f64,
) -> Result<Vec<u8>, FeedbackError> {
    if !has_text(&fb.message) {
        return Err(FeedbackError::Empty);
    }
    if !email_ok(&fb.email) {
        return Err(FeedbackError::BadEmail);
    }
    let event = feedback_event(fb, event_id, now);
    let files = attachments(fb, scrubber);
    Ok(feedback_envelope(&event, &files, dsn, now))
}

/// Sends `fb` to Sentry once (no retry: the dialog offers Try again).
pub fn send_feedback(
    http: &dyn Http,
    fb: &Feedback,
    scrubber: &Scrubber,
    dsn: &str,
    now: f64,
) -> Result<(), FeedbackError> {
    let dsn = effective_dsn(dsn);
    let Some((url, key)) = parse_dsn(dsn) else {
        return Err(FeedbackError::NoEndpoint);
    };
    let body = build(fb, scrubber, &super::send::new_event_id(), dsn, now)?;
    let auth = format!("Sentry sentry_version=7, sentry_client={CLIENT}, sentry_key={key}");
    let headers = [
        ("Content-Type", "application/x-sentry-envelope"),
        ("User-Agent", CLIENT),
        ("X-Sentry-Auth", auth.as_str()),
    ];
    match http.post(&url, &headers, &body, NETWORK_TIMEOUT) {
        Ok(code) if (200..300).contains(&code) => Ok(()),
        Ok(code) => Err(FeedbackError::Refused(code)),
        Err(e) => Err(FeedbackError::Network(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crash::send::SENTRY_DSN;
    use crate::fakes::FakeHttp;
    use crate::updater::http::HttpError;

    const URL: &str =
        "https://o4511846076579840.ingest.de.sentry.io/api/4511846183338064/envelope/";

    /// Splits an envelope into its header and `(item header, payload)` pairs,
    /// reading each payload by its declared length.
    fn parse(env: &[u8]) -> (Value, Vec<(Value, Vec<u8>)>) {
        let nl = env.iter().position(|b| *b == b'\n').unwrap();
        let header: Value = serde_json::from_slice(&env[..nl]).unwrap();
        let mut rest = &env[nl + 1..];
        let mut items = Vec::new();
        while !rest.is_empty() {
            let nl = rest.iter().position(|b| *b == b'\n').unwrap();
            let head: Value = serde_json::from_slice(&rest[..nl]).unwrap();
            let len = head["length"].as_u64().unwrap() as usize;
            let body = rest[nl + 1..nl + 1 + len].to_vec();
            assert_eq!(rest[nl + 1 + len], b'\n', "each payload ends its line");
            items.push((head, body));
            rest = &rest[nl + 2 + len..];
        }
        (header, items)
    }

    fn pat() -> Scrubber {
        Scrubber::new(Some(r"C:\Users\pat".into()), vec!["pat".into()])
    }

    fn full() -> Feedback {
        Feedback {
            kind: Kind::Bug,
            message: "  The click node misses on my second monitor.  ".into(),
            email: "me@example.com".into(),
            // PNG bytes hold newlines; the declared length must carry them.
            screenshot: Some(b"\x89PNG\r\n\x1a\n\nrest".to_vec()),
            script: Some(r#"{"image":"C:\\Users\\pat\\shot.png"}"#.into()),
            script_name: "Roblox farm".into(),
            log: Some(format!("{}C:\\Users\\pat\\x failed", "line\n".repeat(500))),
        }
    }

    #[test]
    fn the_envelope_is_a_feedback_item_and_its_attachments() {
        let env = build(&full(), &pat(), "abc", SENTRY_DSN, 0.0).unwrap();
        let (header, items) = parse(&env);
        assert_eq!(header["event_id"], "abc");
        assert_eq!(header["dsn"], SENTRY_DSN);
        assert_eq!(items.len(), 4);

        let (head, body) = &items[0];
        assert_eq!(head["type"], "feedback");
        let ev: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(ev["event_id"], "abc", "matches the envelope header");
        let fb = &ev["contexts"]["feedback"];
        assert_eq!(fb["message"], "The click node misses on my second monitor.");
        assert_eq!(fb["contact_email"], "me@example.com");
        assert_eq!(ev["tags"]["kind"], "feedback");
        assert_eq!(ev["tags"]["feedback_kind"], "bug");
        assert_eq!(ev["release"], crate::version::APP_VERSION);
        assert_eq!(ev["level"], "info");
        assert!(ev.get("exception").is_none(), "not a crash");

        let names: Vec<_> = items[1..]
            .iter()
            .map(|(h, _)| {
                assert_eq!(h["type"], "attachment");
                assert_eq!(h["attachment_type"], "event.attachment");
                (
                    h["filename"].as_str().unwrap().to_string(),
                    h["content_type"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                (SCREENSHOT_NAME.into(), "image/png".into()),
                ("Roblox farm.json".into(), "application/json".into()),
                (LOG_NAME.into(), "text/plain".into()),
            ]
        );
        assert_eq!(
            items[1].1, b"\x89PNG\r\n\x1a\n\nrest",
            "the PNG is byte-exact"
        );
    }

    #[test]
    fn the_script_and_log_lose_the_users_name_and_the_log_is_its_tail() {
        let files = attachments(&full(), &pat());
        let script = String::from_utf8(files[1].2.clone()).unwrap();
        let log = String::from_utf8(files[2].2.clone()).unwrap();
        for text in [&script, &log] {
            assert!(!text.to_lowercase().contains("pat"), "{text}");
        }
        assert!(script.contains("%HOME%"));
        assert_eq!(log.lines().count(), LOG_LINES, "the last 200 lines");
        assert!(log.ends_with("%HOME%\\x failed\n"), "{log}");
    }

    #[test]
    fn without_extras_there_is_only_the_feedback_and_no_email() {
        let fb = Feedback {
            message: "Add a dark theme".into(),
            ..Feedback::default()
        };
        let env = build(&fb, &pat(), "id", SENTRY_DSN, 0.0).unwrap();
        let (_, items) = parse(&env);
        assert_eq!(items.len(), 1);
        let ev: Value = serde_json::from_slice(&items[0].1).unwrap();
        assert!(ev["contexts"]["feedback"].get("contact_email").is_none());
        assert_eq!(ev["tags"]["screenshot"], "no");
    }

    #[test]
    fn empty_text_and_a_bad_address_are_refused_before_sending() {
        let http = FakeHttp::new();
        http.on_post(URL, Ok(200));
        for blank in ["", "   \n\t "] {
            let fb = Feedback {
                message: blank.into(),
                ..full()
            };
            assert_eq!(
                send_feedback(&http, &fb, &pat(), "", 0.0),
                Err(FeedbackError::Empty)
            );
        }
        let fb = Feedback {
            email: "not an address".into(),
            ..full()
        };
        assert_eq!(
            send_feedback(&http, &fb, &pat(), "", 0.0),
            Err(FeedbackError::BadEmail)
        );
        assert!(http.calls().is_empty(), "nothing reached the network");
    }

    #[test]
    fn a_long_message_is_cut_to_what_sentry_takes() {
        let fb = Feedback {
            message: "é".repeat(MAX_MESSAGE_CHARS + 50),
            ..Feedback::default()
        };
        let ev = feedback_event(&fb, "id", 0.0);
        let m = ev["contexts"]["feedback"]["message"].as_str().unwrap();
        assert_eq!(m.chars().count(), MAX_MESSAGE_CHARS);
    }

    #[test]
    fn the_kind_is_a_tag_and_the_script_keeps_its_name() {
        for (k, t) in [
            (Kind::Bug, "bug"),
            (Kind::Idea, "idea"),
            (Kind::Other, "other"),
        ] {
            let fb = Feedback {
                kind: k,
                message: "x".into(),
                ..Feedback::default()
            };
            assert_eq!(feedback_event(&fb, "i", 0.0)["tags"]["feedback_kind"], t);
        }
        assert_eq!(script_file_name(""), SCRIPT_NAME);
        assert_eq!(script_file_name("Farm"), "Farm.json");
        assert_eq!(script_file_name(r"C:\x\Farm.JSON"), "Farm.JSON");
        assert_eq!(script_file_name("a:b?"), "ab.json");
        assert_eq!(last_lines("a\nb\nc", 2), "b\nc\n");
        assert_eq!(last_lines("", 2), "");
    }

    #[test]
    fn addresses() {
        for ok in ["", "  ", "a@b.co", "first.last+x@mail.example.org"] {
            assert!(email_ok(ok), "{ok}");
        }
        for bad in ["a", "a@b", "@b.co", "a@@b.co", "a b@c.de", "a@.co", "a@co."] {
            assert!(!email_ok(bad), "{bad}");
        }
    }

    #[test]
    fn status_codes_and_failures_reach_the_dialog() {
        for (reply, want) in [
            (Ok(200), Ok(())),
            (Ok(202), Ok(())),
            (Ok(400), Err(FeedbackError::Refused(400))),
            (Ok(429), Err(FeedbackError::Refused(429))),
            (Ok(503), Err(FeedbackError::Refused(503))),
        ] {
            let http = FakeHttp::new();
            http.on_post(URL, reply);
            assert_eq!(send_feedback(&http, &full(), &pat(), "", 0.0), want);
        }
        let http = FakeHttp::new();
        http.on_post(
            URL,
            Err(HttpError::Transport {
                transient: true,
                message: "down".into(),
            }),
        );
        let err = send_feedback(&http, &full(), &pat(), "", 0.0).unwrap_err();
        assert!(matches!(err, FeedbackError::Network(_)));
        assert!(err.to_string().contains("Try again") || err.to_string().contains("try again"));

        let http = FakeHttp::new();
        assert_eq!(
            send_feedback(&http, &full(), &pat(), "nonsense", 0.0),
            Err(FeedbackError::NoEndpoint)
        );

        let http = FakeHttp::new();
        http.on_post(URL, Ok(200));
        send_feedback(&http, &full(), &pat(), "", 0.0).unwrap();
        let call = &http.calls()[0];
        assert_eq!(call.url, URL);
        assert!(call.headers.contains(&(
            "Content-Type".into(),
            "application/x-sentry-envelope".into()
        )));
        let (_, items) = parse(&call.body);
        assert_eq!(items[0].0["type"], "feedback");
    }
    /// The one real send: `cargo test -p macronaut-shell live_feedback_send
    /// -- --ignored`. Never part of a normal test run.
    #[test]
    #[ignore = "reaches the real Sentry project"]
    fn live_feedback_send() {
        let http = crate::updater::net::UreqHttp::new(crate::version::USER_AGENT);
        let png = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../macronaut-app/assets/macronaut_icon_256.png"
        ))
        .ok();
        let fb = Feedback {
            message: "TEST from the feat/feedback-box branch: checking that Sentry takes the feedback item and its attachments. Ignore.".into(),
            email: String::new(),
            screenshot: png,
            script: Some(r#"{"test": true}"#.into()),
            log: Some("test log line".into()),
            ..Feedback::default()
        };
        let r = send_feedback(
            &http,
            &fb,
            &Scrubber::from_env(),
            "",
            crate::platform::now_epoch(),
        );
        assert_eq!(r, Ok(()));
    }
}
