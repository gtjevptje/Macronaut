// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-node run durations measured on this machine:
//! `runstats\<key>.json` = `{"nodes": {"<node id>": [ms, …]}}`, newest
//! first, nine kept, read back as the median.
//!
//! A sidecar, not part of the script: how long a Detect takes belongs to
//! this screen and this machine, and a shared script must not carry someone
//! else's timings. Decoration for the run view: a corrupt file means "no
//! measurements yet", never an error.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Samples kept per node.
pub const KEEP: usize = 9;
/// Nodes folded in per record; a runaway graph must not grow the file.
pub const MAX_NODES: usize = 2000;

/// Node id to samples, newest first.
pub type Samples = BTreeMap<String, Vec<i64>>;

/// A file-safe key for a script name: runs of anything but
/// `[A-Za-z0-9._-]` become `-`, `-` and `.` are stripped from both ends,
/// cut to 80; an empty result is `_unsaved` (one shared bucket for unsaved
/// scripts).
pub fn key_for(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        return "_unsaved".into();
    }
    let mut out = String::new();
    let mut in_run = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            out.push(c);
            in_run = false;
        } else if !in_run {
            out.push('-');
            in_run = true;
        }
    }
    let safe = out.trim_matches(|c| c == '-' || c == '.');
    let safe = if safe.is_empty() { "_unsaved" } else { safe };
    safe.chars().take(80).collect()
}

fn as_ms(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite())
                .map(|f| f.trunc() as i64)
        }),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// The median of `samples`: the middle of the sorted list (upper middle for
/// an even count).
pub fn median(samples: &[i64]) -> Option<i64> {
    let mut s = samples.to_vec();
    s.sort_unstable();
    s.get(s.len() / 2).copied()
}

/// The `runstats` folder.
#[derive(Clone, Debug)]
pub struct RunStats {
    dir: PathBuf,
}

impl RunStats {
    /// Measurements kept in `dir` (`~/.macronaut/runstats`).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        RunStats { dir: dir.into() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.json", key_for(name)))
    }

    /// The stored samples for a script; empty when none or unreadable.
    pub fn load(&self, name: &str) -> Samples {
        let Some(raw) = std::fs::read(self.path(name))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            return Samples::new();
        };
        let Some(nodes) = raw.get("nodes").and_then(Value::as_object) else {
            return Samples::new();
        };
        nodes
            .iter()
            .filter_map(|(k, v)| {
                let list = v.as_array()?;
                Some((
                    k.clone(),
                    list.iter().filter_map(as_ms).take(KEEP).collect(),
                ))
            })
            .collect()
    }

    /// Node id to median duration in ms.
    pub fn medians(&self, name: &str) -> BTreeMap<String, i64> {
        medians_of(&self.load(name))
    }

    /// Fold one run's per-node averages in, newest first, and return the
    /// medians. Negative and non-finite values are skipped; nothing to fold
    /// leaves the file as it is.
    pub fn record(&self, name: &str, timings: &[(String, f64)]) -> BTreeMap<String, i64> {
        if timings.is_empty() {
            return self.medians(name);
        }
        let mut data = self.load(name);
        for (id, ms) in timings.iter().take(MAX_NODES) {
            if !ms.is_finite() {
                continue;
            }
            let v = ms.round_ties_even() as i64;
            if v < 0 {
                continue;
            }
            let list = data.entry(id.clone()).or_default();
            list.insert(0, v);
            list.truncate(KEEP);
        }
        let nodes: Map<String, Value> = data
            .iter()
            .map(|(k, v)| (k.clone(), Value::from(v.clone())))
            .collect();
        let mut doc = Map::new();
        doc.insert("nodes".into(), Value::Object(nodes));
        let write = std::fs::create_dir_all(&self.dir)
            .and_then(|()| std::fs::write(self.path(name), Value::Object(doc).to_string()));
        if let Err(e) = write {
            tracing::debug!(error = %e, "run timings not saved");
        }
        medians_of(&data)
    }

    /// Delete a script's measurements.
    pub fn forget(&self, name: &str) {
        let _ = std::fs::remove_file(self.path(name));
    }

    /// The folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn medians_of(data: &Samples) -> BTreeMap<String, i64> {
    data.iter()
        .filter_map(|(k, v)| median(v).map(|m| (k.clone(), m)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn t(pairs: &[(&str, f64)]) -> Vec<(String, f64)> {
        pairs.iter().map(|(k, v)| ((*k).to_string(), *v)).collect()
    }

    // Spec item 69.
    #[test]
    fn medians_come_back_and_resist_a_freak_sample() {
        let d = TempDir::new("rs-median");
        let rs = RunStats::new(d.path());
        for ms in [800.0, 810.0, 30_000.0] {
            rs.record("Farm", &t(&[("n4", ms)]));
        }
        assert_eq!(rs.medians("Farm").get("n4"), Some(&810));
    }

    #[test]
    fn only_the_last_nine_are_kept_newest_first() {
        let d = TempDir::new("rs-keep");
        let rs = RunStats::new(d.path());
        for i in 0..12 {
            rs.record("x", &t(&[("n1", f64::from(i))]));
        }
        assert_eq!(rs.load("x")["n1"], vec![11, 10, 9, 8, 7, 6, 5, 4, 3]);
    }

    // Spec item 70.
    #[test]
    fn empty_corrupt_and_junk_are_all_quiet() {
        let d = TempDir::new("rs-quiet");
        let rs = RunStats::new(d.path());
        assert!(rs.medians("never").is_empty());
        std::fs::write(d.path().join("bad.json"), "{nope").unwrap();
        assert!(rs.load("bad").is_empty());
        rs.record("j", &t(&[("a", -5.0), ("b", f64::NAN), ("c", 12.6)]));
        assert_eq!(rs.load("j").keys().collect::<Vec<_>>(), vec!["c"]);
        assert_eq!(rs.load("j")["c"], vec![13]);
        let before = std::fs::read(d.path().join("j.json")).unwrap();
        rs.record("j", &[]);
        assert_eq!(
            std::fs::read(d.path().join("j.json")).unwrap(),
            before,
            "nothing recorded"
        );
        let text = String::from_utf8(before).unwrap();
        assert_eq!(text, r#"{"nodes":{"c":[13]}}"#, "plain compact JSON");
    }

    #[test]
    fn names_become_safe_filenames_and_scripts_do_not_share() {
        assert_eq!(key_for(""), "_unsaved");
        assert_eq!(key_for("   "), "_unsaved");
        assert_eq!(key_for("My script: v2!"), "My-script-v2");
        assert_eq!(key_for("..//.."), "_unsaved");
        assert_eq!(key_for(&"a".repeat(100)).len(), 80);
        let d = TempDir::new("rs-share");
        let rs = RunStats::new(d.path());
        rs.record("A", &t(&[("n1", 5.0)]));
        rs.record("B", &t(&[("n1", 9.0)]));
        assert_eq!(rs.medians("A")["n1"], 5);
        assert_eq!(rs.medians("B")["n1"], 9);
    }
}
