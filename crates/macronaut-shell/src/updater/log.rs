// SPDX-License-Identifier: GPL-3.0-or-later
//! `update.log`: one line per event, `YYYY-MM-DD HH:MM:SS <msg>` in local
//! time, appended as UTF-8. Every failure to write it is ignored: the log
//! exists to explain an update, never to stop one.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::platform::WallClock;

/// The update log at one path.
#[derive(Clone, Debug)]
pub struct UpdateLog {
    path: PathBuf,
}

/// One `updated to <version> at <target>` line read back.
#[derive(Clone, Debug, PartialEq)]
pub struct UpdateRecord {
    /// When it was written, as Unix seconds (read as local time).
    pub at: f64,
    /// The version that was installed.
    pub version: String,
}

impl UpdateLog {
    /// The log at `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        UpdateLog { path: path.into() }
    }

    /// The file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append one line stamped with `clock`'s time. Never fails.
    pub fn append(&self, clock: &dyn WallClock, msg: &str) {
        let line = format!("{} {msg}\n", crate::clock::log_stamp(clock.now()));
        let result = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .and_then(|mut f| f.write_all(line.as_bytes()));
        if let Err(e) = result {
            tracing::warn!(error = %e, "could not write update.log");
        }
        tracing::info!(target: "macronaut::update", "{msg}");
    }

    /// Every `updated to …` line, oldest first. A missing or unreadable log
    /// gives none.
    pub fn updates(&self) -> Vec<UpdateRecord> {
        let Ok(bytes) = std::fs::read(&self.path) else {
            return Vec::new();
        };
        String::from_utf8_lossy(&bytes)
            .lines()
            .filter_map(|line| {
                let stamp = line.get(..19)?;
                let rest = line.get(20..)?.strip_prefix("updated to ")?;
                let (version, _) = rest.split_once(" at ")?;
                Some(UpdateRecord {
                    at: crate::clock::parse_log_stamp(stamp)?,
                    version: version.to_string(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeClock;
    use crate::testutil::TempDir;

    #[test]
    fn lines_are_stamped_and_read_back() {
        let d = TempDir::new("updlog");
        let log = UpdateLog::new(d.path().join("update.log"));
        let clock = FakeClock::at(1_796_515_200.0);
        log.append(&clock, "ERROR something");
        log.append(&clock, r"updated to 2.5.0 at C:\Apps\Macronaut.exe");
        let text = std::fs::read_to_string(log.path()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].len(), 19 + 1 + "ERROR something".len());
        assert_eq!(
            log.updates(),
            vec![UpdateRecord {
                at: 1_796_515_200.0,
                version: "2.5.0".into()
            }]
        );
    }

    #[test]
    fn a_log_in_a_missing_folder_is_silently_skipped() {
        let d = TempDir::new("updlog-missing");
        let log = UpdateLog::new(d.path().join("nope").join("update.log"));
        log.append(&FakeClock::at(0.0), "x");
        assert!(log.updates().is_empty());
    }
}
