// SPDX-License-Identifier: GPL-3.0-or-later
//! Write a file by writing a temp file beside it and renaming it over.
//!
//! Opening the real file for writing truncates it first, so a failure in the
//! middle (antivirus lock, full disk) used to leave an empty settings file
//! that a tolerant load then read as "all defaults": every binding lost, with
//! no error anywhere. A rename either happens whole or not at all.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_name(dir: &Path, prefix: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let stamp = crate::platform::now_epoch().to_bits();
    dir.join(format!("{prefix}{}-{n}-{stamp:x}.tmp", std::process::id()))
}

/// Write `bytes` to `target` atomically. The temp file is
/// `<dir>\<prefix><unique>.tmp` and is removed on failure. No fsync: the
/// guarantee wanted is "the previous file survives a failed write".
pub fn write_atomic(target: &Path, prefix: &str, bytes: &[u8]) -> io::Result<()> {
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&dir)?;
    let tmp = temp_name(&dir, prefix);
    let result = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        drop(f);
        fs::rename(&tmp, target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn replaces_the_file_and_leaves_no_temp() {
        let d = TempDir::new("atomic");
        let t = d.path().join("settings.json");
        fs::write(&t, "old").unwrap();
        write_atomic(&t, ".settings-", b"new").unwrap();
        assert_eq!(fs::read_to_string(&t).unwrap(), "new");
        let names: Vec<_> = fs::read_dir(d.path()).unwrap().collect();
        assert_eq!(names.len(), 1);
    }

    #[test]
    fn a_failed_write_keeps_the_old_file_and_removes_the_temp() {
        let d = TempDir::new("atomic-fail");
        // The target is a directory, so the rename must fail.
        let t = d.path().join("blocked");
        fs::create_dir(&t).unwrap();
        fs::write(t.join("keep"), "x").unwrap();
        assert!(write_atomic(&t, ".settings-", b"new").is_err());
        assert!(t.join("keep").is_file());
        let leftovers = fs::read_dir(d.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0);
    }
}
