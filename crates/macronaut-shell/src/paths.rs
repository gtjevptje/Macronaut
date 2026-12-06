// SPDX-License-Identifier: GPL-3.0-or-later
//! The data folder `%USERPROFILE%\.macronaut` and every file in it.
//!
//! The home directory comes from the environment, never from the shell's
//! known-folder API: the rehearsal tools point `USERPROFILE` at a scratch
//! folder, and a known-folder lookup would ignore that and write into the
//! real profile.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Name of the data folder inside the home directory.
pub const DATA_DIR_NAME: &str = ".macronaut";
/// The folder an old release (Auto Clicker Pro) used; copied once, never
/// changed or deleted.
pub const LEGACY_DIR_NAME: &str = ".autoclicker_pro";

/// The home directory: `USERPROFILE`, else `HOMEDRIVE` + `HOMEPATH`, else
/// `HOME`. Empty values are skipped.
pub fn home_dir() -> Option<PathBuf> {
    home_from(|k| std::env::var_os(k))
}

/// [`home_dir`] with the environment supplied, for tests.
pub fn home_from(get: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let non_empty = |k: &str| get(k).filter(|v| !v.is_empty());
    if let Some(p) = non_empty("USERPROFILE") {
        return Some(PathBuf::from(p));
    }
    if let (Some(drive), Some(path)) = (non_empty("HOMEDRIVE"), non_empty("HOMEPATH")) {
        let mut s = drive;
        s.push(path);
        return Some(PathBuf::from(s));
    }
    non_empty("HOME").map(PathBuf::from)
}

/// The data folder and the names of everything inside it.
///
/// Constructing one touches nothing; [`DataDir::open_in_home`] is the call
/// that migrates the legacy folder and creates the directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    /// A data folder at an explicit place (tests, tools).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        DataDir { root: root.into() }
    }

    /// `<home>\.macronaut`, without touching the disk.
    pub fn in_home(home: &Path) -> Self {
        DataDir::at(home.join(DATA_DIR_NAME))
    }

    /// The data folder of the current user, without touching the disk.
    pub fn locate() -> Option<Self> {
        home_dir().map(|h| DataDir::in_home(&h))
    }

    /// `<home>\.macronaut`, prepared the way the app expects it at startup:
    /// when it does not exist and `<home>\.autoclicker_pro` does, the whole
    /// legacy tree is copied over first (failures ignored, the legacy folder
    /// left as it was); then the folder is created.
    pub fn open_in_home(home: &Path) -> Self {
        let dir = DataDir::in_home(home);
        let legacy = home.join(LEGACY_DIR_NAME);
        if !dir.root.exists()
            && legacy.is_dir()
            && let Err(e) = copy_tree(&legacy, &dir.root)
        {
            tracing::warn!(error = %e, "could not copy every legacy settings file");
        }
        dir.ensure();
        dir
    }

    /// Create the folder if missing; failures are ignored (every reader is
    /// tolerant of a missing file).
    pub fn ensure(&self) {
        if let Err(e) = fs::create_dir_all(&self.root) {
            tracing::warn!(error = %e, path = %self.root.display(), "cannot create the data folder");
        }
    }

    /// The folder itself.
    pub fn root(&self) -> &Path {
        &self.root
    }
    /// `settings.json` (section 3.1).
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    /// `scripts\`, the library; a script's name is its file stem.
    pub fn scripts_dir(&self) -> PathBuf {
        self.root.join("scripts")
    }
    /// `_deleted\`, where deleted scripts are moved (beside `scripts\`).
    pub fn deleted_dir(&self) -> PathBuf {
        self.root.join("_deleted")
    }
    /// `captures\`, screen-region captures for image steps.
    pub fn captures_dir(&self) -> PathBuf {
        self.root.join("captures")
    }
    /// `captures\_match_test.png`, scratch file of the test-match preview.
    pub fn match_test_file(&self) -> PathBuf {
        self.captures_dir().join("_match_test.png")
    }
    /// `recovery.json` (section 5.3).
    pub fn recovery_file(&self) -> PathBuf {
        self.root.join("recovery.json")
    }
    /// `sessions.json`, the run history (section 5.2).
    pub fn sessions_file(&self) -> PathBuf {
        self.root.join("sessions.json")
    }
    /// `runstats\`, per-script node timings (section 5.2).
    pub fn runstats_dir(&self) -> PathBuf {
        self.root.join("runstats")
    }
    /// `crashes\` (section 4).
    pub fn crashes_dir(&self) -> PathBuf {
        self.root.join("crashes")
    }
    /// `last-run.log`: the run log of the latest run, rewritten when a run
    /// ends, so it can be read (and sent along) after the window closed.
    pub fn last_run_log(&self) -> PathBuf {
        self.root.join("last-run.log")
    }
    /// `updates\`, staged downloads.
    pub fn updates_dir(&self) -> PathBuf {
        self.root.join("updates")
    }
    /// `update.log`, append-only.
    pub fn update_log(&self) -> PathBuf {
        self.root.join("update.log")
    }
    /// `interception.json`, the Interception device slots.
    pub fn interception_file(&self) -> PathBuf {
        self.root.join("interception.json")
    }
    /// `license.json`, left by some 2.x copies. Never written or removed;
    /// named only so nothing else claims the name.
    pub fn license_file(&self) -> PathBuf {
        self.root.join("license.json")
    }
}

/// Copy a directory tree, continuing past files that fail. Returns the first
/// error, after copying everything else it could.
fn copy_tree(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    let mut first: Option<io::Error> = None;
    for entry in fs::read_dir(src)? {
        let result = entry.and_then(|e| {
            let from = e.path();
            let to = dst.join(e.file_name());
            if e.file_type()?.is_dir() {
                copy_tree(&from, &to)
            } else {
                fs::copy(&from, &to).map(drop)
            }
        });
        if let Err(e) = result {
            first.get_or_insert(e);
        }
    }
    first.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let owned: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |k| {
            owned
                .iter()
                .find(|(kk, _)| kk == k)
                .map(|(_, v)| OsString::from(v))
        }
    }

    // Spec item 91: %USERPROFILE% wins as the home directory.
    #[test]
    fn userprofile_wins_over_every_other_variable() {
        let get = env(&[
            ("USERPROFILE", r"C:\scratch"),
            ("HOMEDRIVE", "D:"),
            ("HOMEPATH", r"\home"),
            ("HOME", r"E:\h"),
        ]);
        assert_eq!(home_from(get), Some(PathBuf::from(r"C:\scratch")));
    }

    #[test]
    fn homedrive_and_homepath_then_home_are_the_fallbacks() {
        let get = env(&[
            ("USERPROFILE", ""),
            ("HOMEDRIVE", "D:"),
            ("HOMEPATH", r"\home"),
        ]);
        assert_eq!(home_from(get), Some(PathBuf::from(r"D:\home")));
        let get = env(&[("HOMEDRIVE", "D:"), ("HOME", r"E:\h")]);
        assert_eq!(home_from(get), Some(PathBuf::from(r"E:\h")));
        assert_eq!(home_from(env(&[])), None);
    }

    #[test]
    fn every_file_lives_under_the_root() {
        let d = DataDir::at(r"C:\x\.macronaut");
        for p in [
            d.settings_file(),
            d.scripts_dir(),
            d.deleted_dir(),
            d.match_test_file(),
            d.recovery_file(),
            d.sessions_file(),
            d.runstats_dir(),
            d.crashes_dir(),
            d.updates_dir(),
            d.update_log(),
            d.interception_file(),
            d.license_file(),
        ] {
            assert!(p.starts_with(d.root()), "{}", p.display());
        }
        assert_eq!(
            d.update_log().file_name().and_then(|n| n.to_str()),
            Some("update.log")
        );
    }

    #[test]
    fn the_legacy_folder_is_copied_once_and_left_alone() {
        let home = TempDir::new("legacy");
        let legacy = home.path().join(LEGACY_DIR_NAME);
        fs::create_dir_all(legacy.join("scripts")).unwrap();
        fs::write(legacy.join("settings.json"), "{}").unwrap();
        fs::write(legacy.join("scripts").join("a.json"), "{}").unwrap();

        let d = DataDir::open_in_home(home.path());
        assert!(d.settings_file().is_file());
        assert!(d.scripts_dir().join("a.json").is_file());
        assert!(
            legacy.join("settings.json").is_file(),
            "legacy folder untouched"
        );

        // A second start with the data folder present copies nothing again.
        fs::write(legacy.join("settings.json"), "changed").unwrap();
        let d = DataDir::open_in_home(home.path());
        assert_eq!(fs::read_to_string(d.settings_file()).unwrap(), "{}");
    }

    #[test]
    fn without_a_legacy_folder_the_folder_is_just_created() {
        let home = TempDir::new("fresh");
        let d = DataDir::open_in_home(home.path());
        assert!(d.root().is_dir());
    }
}
