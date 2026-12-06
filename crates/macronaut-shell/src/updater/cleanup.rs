// SPDX-License-Identifier: GPL-3.0-or-later
//! Startup cleanup: the previous exe left by a swap and stale
//! downloads. Every failure is ignored: a leftover file is cosmetic.

use std::path::Path;

use super::apply::backup_path;

/// What [`cleanup`] removed, for the log and the tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleaned {
    /// File names removed.
    pub removed: Vec<String>,
}

fn remove(p: &Path, out: &mut Cleaned) {
    match std::fs::remove_file(p) {
        Ok(()) => out.removed.push(
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::debug!(error = %e, path = %p.display(), "cleanup left a file"),
    }
}

/// Delete `<own exe>.old`, and in `updates_dir` every `Macronaut-*.exe`
/// other than `Macronaut-<own version>.exe` (installers included) and every
/// `*.part`. Names match case-insensitively, as Windows globbing did.
pub fn cleanup(own_exe: Option<&Path>, updates_dir: &Path, own_version: &str) -> Cleaned {
    let mut out = Cleaned::default();
    if let Some(exe) = own_exe {
        remove(&backup_path(exe), &mut out);
    }
    let keep = format!("Macronaut-{own_version}.exe");
    let Ok(entries) = std::fs::read_dir(updates_dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        let stale_exe = lower.starts_with("macronaut-") && lower.ends_with(".exe") && name != keep;
        let part = lower.ends_with(".part");
        if stale_exe || part {
            remove(&entry.path(), &mut out);
        }
    }
    out.removed.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    // Spec item 87.
    #[test]
    fn startup_cleanup_removes_old_stale_and_part_files() {
        let d = TempDir::new("cleanup");
        let app = d.path().join("app");
        let upd = d.path().join("updates");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&upd).unwrap();
        let exe = app.join("Macronaut.exe");
        for f in [&exe, &app.join("Macronaut.exe.old")] {
            std::fs::write(f, "x").unwrap();
        }
        for n in [
            "Macronaut-2.5.0.exe",
            "Macronaut-2.3.7.exe",
            "Macronaut-Setup-2.5.0.exe",
            "Macronaut-2.6.0.exe.part",
            "notes.txt",
        ] {
            std::fs::write(upd.join(n), "x").unwrap();
        }
        let c = cleanup(Some(&exe), &upd, "2.5.0");
        assert_eq!(
            c.removed,
            vec![
                "Macronaut-2.3.7.exe",
                "Macronaut-2.6.0.exe.part",
                "Macronaut-Setup-2.5.0.exe",
                "Macronaut.exe.old"
            ]
        );
        assert!(exe.exists());
        assert!(upd.join("Macronaut-2.5.0.exe").exists());
        assert!(upd.join("notes.txt").exists());
        // Nothing left to do is fine, also with no updates folder at all.
        assert!(
            cleanup(Some(&exe), &d.path().join("none"), "2.5.0")
                .removed
                .is_empty()
        );
    }
}
