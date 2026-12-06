// SPDX-License-Identifier: GPL-3.0-or-later
//! Recovery of the unsaved canvas: `recovery.json` =
//! `{"format": 1, "saved_at": <epoch>, "path": <source or "">, "flow": <script>}`,
//! written atomically every 20 s when the canvas changed and on close, and
//! offered once at the next start.
//!
//! The script is stored as its JSON; reading it goes through
//! `macronaut_core::convert::load_any`, so a recovery file written by 2.x (old
//! graph format) is offered too.

use std::path::{Path, PathBuf};
use std::time::Duration;

use macronaut_core::convert::load_any;
use macronaut_core::script::Script;
use serde_json::{Map, Value, json};

use crate::atomic::write_atomic;

/// The canvas grid; comparisons round every node to it.
pub const GRID: f64 = 26.0;
/// The payload format.
pub const FORMAT: i64 = 1;
/// How often the canvas is considered for a write.
pub const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(20);

/// A readable recovery file.
#[derive(Clone, Debug, PartialEq)]
pub struct Payload {
    /// When it was written (Unix seconds; 0 when unreadable).
    pub saved_at: f64,
    /// The file the canvas was loaded from or saved to, or empty.
    pub path: String,
    /// The script as JSON.
    pub flow: Map<String, Value>,
}

/// Write `flow` as the recovery copy. `true` when written. Never replaces a
/// good copy with a partial one.
pub fn write(file: &Path, flow: &Value, source_path: &str, now: f64) -> bool {
    let payload = json!({
        "format": FORMAT,
        "saved_at": now,
        "path": source_path,
        "flow": flow,
    });
    match write_atomic(file, ".recovery-", payload.to_string().as_bytes()) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(error = %e, "could not write recovery.json");
            false
        }
    }
}

/// The stored payload, or `None` for every kind of damage: missing,
/// truncated, not JSON, not an object, another format, no flow object.
pub fn read(file: &Path) -> Option<Payload> {
    let v: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let o = v.as_object()?;
    if o.get("format").and_then(Value::as_i64) != Some(FORMAT)
        || o.get("format").is_some_and(Value::is_f64)
    {
        return None;
    }
    let flow = o.get("flow")?.as_object()?.clone();
    Some(Payload {
        saved_at: o.get("saved_at").and_then(Value::as_f64).unwrap_or(0.0),
        path: o
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        flow,
    })
}

/// Forget the recovery copy. A missing file is success.
pub fn clear(file: &Path) {
    if let Err(e) = std::fs::remove_file(file)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %e, "could not delete recovery.json");
    }
}

fn snap(v: f64) -> f64 {
    (v / GRID).round_ties_even() * GRID
}

/// The script as compared: every node on the canvas grid. Opening a script
/// snaps its nodes, and every shipped starter is stored off-grid, so a raw
/// comparison would ask every new user to recover a starter they only looked
/// at.
fn normalised(s: &Script) -> Script {
    let mut s = s.clone();
    for n in &mut s.nodes {
        n.pos = [snap(n.pos[0]), snap(n.pos[1])];
    }
    s
}

/// The script worth offering back, or `None`: no work in it (a bare Start
/// is not work), or identical (after grid rounding) to the file it names. A
/// source file that cannot be read is a reason to offer.
pub fn offerable(payload: Option<&Payload>) -> Option<Script> {
    let p = payload?;
    let (script, _) = load_any(&Value::Object(p.flow.clone()).to_string(), "recovery.json").ok()?;
    if !script.has_work() {
        return None;
    }
    if !p.path.is_empty() {
        let source = PathBuf::from(&p.path);
        let on_disk = std::fs::read(&source).ok().and_then(|b| {
            let name = source
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            load_any(&String::from_utf8_lossy(&b), &name).ok()
        });
        if let Some((disk, _)) = on_disk
            && normalised(&disk) == normalised(&script)
        {
            return None;
        }
    }
    Some(script)
}

/// One line for the question: `"<N steps>, last on the canvas <when>"`
/// (the Start node is not a step).
pub fn describe(payload: &Payload, now: f64) -> String {
    let nodes = payload
        .flow
        .get("nodes")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let steps = nodes.saturating_sub(1);
    let step_text = if steps == 1 {
        "1 step".to_string()
    } else {
        format!("{steps} steps")
    };
    let age = (now - payload.saved_at).max(0.0);
    let when = if age < 90.0 {
        "moments ago".to_string()
    } else if age < 3600.0 {
        format!("{} minutes ago", (age / 60.0).floor() as i64)
    } else if age < 86_400.0 {
        let h = (age / 3600.0).floor() as i64;
        if h == 1 {
            "an hour ago".into()
        } else {
            format!("{h} hours ago")
        }
    } else {
        let d = (age / 86_400.0).floor() as i64;
        if d == 1 {
            "yesterday".into()
        } else {
            format!("{d} days ago")
        }
    };
    format!("{step_text}, last on the canvas {when}")
}

/// The question's text.
pub fn question(payload: &Payload, now: f64) -> String {
    format!(
        "Macronaut closed with a script on the canvas that was never saved.\n\n{}\n\nOpen it again?",
        describe(payload, now)
    )
}

/// The question's title.
pub const QUESTION_TITLE: &str = "Unsaved script";

fn canonical(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            Value::Object(
                keys.into_iter()
                    .map(|k| (k.clone(), canonical(m.get(k).unwrap_or(&Value::Null))))
                    .collect(),
            )
        }
        Value::Array(a) => Value::Array(a.iter().map(canonical).collect()),
        other => other.clone(),
    }
}

/// The 20 s autosave: writes only when the canvas differs from what it last
/// wrote, so an idle canvas does not rewrite the file every tick.
#[derive(Debug, Default)]
pub struct Autosaver {
    last: Option<String>,
}

impl Autosaver {
    /// A saver that has written nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Write when changed. `true` when it wrote.
    pub fn tick(&mut self, file: &Path, flow: &Value, source_path: &str, now: f64) -> bool {
        let blob = canonical(flow).to_string();
        if self.last.as_deref() == Some(blob.as_str()) {
            return false;
        }
        let ok = write(file, flow, source_path, now);
        if ok {
            self.last = Some(blob);
        }
        ok
    }

    /// The forced write on close.
    pub fn force(&mut self, file: &Path, flow: &Value, source_path: &str, now: f64) -> bool {
        self.last = None;
        self.tick(file, flow, source_path, now)
    }

    /// After a successful Save or the startup question: forget the copy.
    pub fn retire(&mut self, file: &Path) {
        self.last = None;
        clear(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    const NOW: f64 = 1_796_515_200.0;

    /// A 2.x script with a Start and one Type step, stored off-grid as the
    /// starters are.
    fn old_script_text(x2: f64) -> String {
        json!({
            "version": 2,
            "nodes": [
                {"id": "n1", "type": "start", "data": {}, "x": -40.0, "y": -150.0},
                {"id": "n2", "type": "action", "x": x2, "y": -150.0,
                 "data": {"step": {"kind": "type", "data": {"text": "keep me"}}}}
            ],
            "edges": [{"src": "n1", "dst": "n2", "port": "out"}]
        })
        .to_string()
    }

    fn canvas_json(text: &str) -> Value {
        let (s, _) = load_any(text, "x.json").unwrap();
        serde_json::to_value(&s).unwrap()
    }

    fn bare_start() -> Value {
        canvas_json(
            &json!({"version": 2, "nodes": [{"id": "n1", "type": "start", "data": {}, "x": 0, "y": 0}], "edges": []})
                .to_string(),
        )
    }

    // Spec item 62.
    #[test]
    fn a_script_survives_the_round_trip_and_a_bare_start_is_never_offered() {
        let d = TempDir::new("rec-roundtrip");
        let f = d.path().join("recovery.json");
        let flow = canvas_json(&old_script_text(200.0));
        assert!(write(&f, &flow, "", NOW));
        let p = read(&f).unwrap();
        assert_eq!(Value::Object(p.flow.clone()), flow);
        assert!(offerable(Some(&p)).is_some());

        assert!(write(&f, &bare_start(), "", NOW));
        assert!(offerable(read(&f).as_ref()).is_none());
        assert!(offerable(None).is_none());
    }

    // Spec items 62 and 63.
    #[test]
    fn identical_to_its_file_after_snapping_is_not_offered_but_a_move_is() {
        let d = TempDir::new("rec-same");
        let f = d.path().join("recovery.json");
        let src = d.path().join("script.json");
        std::fs::write(&src, old_script_text(200.0)).unwrap();
        let src_s = src.to_string_lossy().into_owned();

        // Opening snaps the off-grid nodes; that alone is not editing.
        let mut opened = canvas_json(&old_script_text(200.0));
        for n in opened["nodes"].as_array_mut().unwrap() {
            let x = n["pos"][0].as_f64().unwrap();
            let y = n["pos"][1].as_f64().unwrap();
            n["pos"] = json!([snap(x), snap(y)]);
        }
        assert!(write(&f, &opened, &src_s, NOW));
        assert!(offerable(read(&f).as_ref()).is_none(), "merely opened");

        // A sub-cell nudge lands in the same cell: nothing to recover.
        assert!(write(
            &f,
            &canvas_json(&old_script_text(202.0)),
            &src_s,
            NOW
        ));
        assert!(offerable(read(&f).as_ref()).is_none(), "nudge");

        // One node moved by a cell is unsaved work.
        assert!(write(
            &f,
            &canvas_json(&old_script_text(260.0)),
            &src_s,
            NOW
        ));
        assert!(offerable(read(&f).as_ref()).is_some(), "moved");
    }

    #[test]
    fn the_grid_is_the_canvas_grid() {
        assert_eq!(GRID, 26.0);
        assert_eq!(snap(-40.0), -52.0);
        assert_eq!(snap(13.0), 0.0, "ties go to even like Python's round");
    }

    // Spec item 64.
    #[test]
    fn a_vanished_source_is_still_offered() {
        let d = TempDir::new("rec-gone");
        let f = d.path().join("recovery.json");
        let src = d.path().join("gone.json");
        assert!(write(
            &f,
            &canvas_json(&old_script_text(200.0)),
            &src.to_string_lossy(),
            NOW
        ));
        assert!(offerable(read(&f).as_ref()).is_some());
    }

    #[test]
    fn a_damaged_recovery_file_never_reaches_startup() {
        let d = TempDir::new("rec-damage");
        let f = d.path().join("recovery.json");
        for damage in [
            "",
            "{",
            "[]",
            "42",
            r#"{"format": 2, "flow": {}}"#,
            r#"{"format": 1, "flow": []}"#,
            r#"{"format": 1}"#,
            r#"{"format": 1.0, "flow": {}}"#,
        ] {
            std::fs::write(&f, damage).unwrap();
            assert!(read(&f).is_none(), "{damage}");
        }
        std::fs::write(
            &f,
            r#"{"format": 1, "saved_at": 1, "path": "", "flow": {"nodes": "broken"}}"#,
        )
        .unwrap();
        assert!(
            offerable(read(&f).as_ref()).is_none(),
            "a broken flow is not offered"
        );
    }

    #[test]
    fn writing_never_replaces_a_good_copy_with_a_stub() {
        let d = TempDir::new("rec-atomic");
        let f = d.path().join("recovery.json");
        assert!(write(&f, &canvas_json(&old_script_text(200.0)), "", NOW));
        let before = std::fs::read(&f).unwrap();
        // A non-finite number cannot be serialised as JSON; serde writes
        // null, so force a failure another way: make the folder read-only by
        // pointing the write at a directory.
        let blocked = d.path().join("blocked");
        std::fs::create_dir(&blocked).unwrap();
        assert!(!write(&blocked, &json!({}), "", NOW));
        assert_eq!(std::fs::read(&f).unwrap(), before);
    }

    #[test]
    fn describe_says_how_much_and_how_long_ago() {
        let flow = canvas_json(&old_script_text(200.0));
        let p = Payload {
            saved_at: NOW,
            path: String::new(),
            flow: flow.as_object().cloned().unwrap(),
        };
        assert_eq!(
            describe(&p, NOW + 5.0),
            "1 step, last on the canvas moments ago"
        );
        assert!(describe(&p, NOW + 600.0).ends_with("10 minutes ago"));
        assert!(describe(&p, NOW + 3700.0).ends_with("an hour ago"));
        assert!(describe(&p, NOW + 7200.0).ends_with("2 hours ago"));
        assert!(describe(&p, NOW + 90_000.0).ends_with("yesterday"));
        assert!(describe(&p, NOW + 3.0 * 86_400.0).ends_with("3 days ago"));
        assert!(question(&p, NOW).contains("Open it again?"));
    }

    #[test]
    fn clear_is_happy_when_there_is_nothing_to_clear() {
        let d = TempDir::new("rec-clear");
        let f = d.path().join("recovery.json");
        clear(&f);
        clear(&f);
        assert!(read(&f).is_none());
    }

    // Spec items 65 and 66.
    #[test]
    fn an_idle_canvas_does_not_rewrite_the_file_and_save_retires_it() {
        let d = TempDir::new("rec-auto");
        let f = d.path().join("recovery.json");
        let mut a = Autosaver::new();
        let flow = canvas_json(&old_script_text(200.0));
        assert!(a.tick(&f, &flow, "", NOW));
        assert!(!a.tick(&f, &flow, "", NOW + 20.0), "unchanged");
        assert!(a.force(&f, &flow, "", NOW + 40.0), "close always writes");
        assert_eq!(read(&f).unwrap().saved_at, NOW + 40.0);
        a.retire(&f);
        assert!(read(&f).is_none());
        assert!(
            a.tick(&f, &flow, "", NOW + 60.0),
            "after a retire the next tick writes"
        );
    }
}
