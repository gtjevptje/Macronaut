// SPDX-License-Identifier: GPL-3.0-or-later
//! The exe's command line: what `main` matches on first thing.
//!
//! ```text
//! fn main() {
//!     let args: Vec<OsString> = std::env::args_os().collect();
//!     match macronaut_shell::cli::parse(&args) {
//!         Launch::ApplyUpdate(Ok(a)) => exit(run_apply(&a, &probe, &notifier)),
//!         Launch::ApplyUpdate(Err(e)) => exit(e.exit_code()),
//!         Launch::SelfTest => exit(selftest()),
//!         Launch::Gui => { /* harvest, arm, panic hook, cleanup, window */ }
//!     }
//! }
//! ```
//!
//! Apply mode is checked before anything else: no window, no settings, no
//! crash arming, no single-instance lock. Anything not listed here is
//! ignored and starts the GUI. There is no `--version` flag: the version is
//! in the exe's version resource and in the window title.

use std::ffi::OsStr;

pub use crate::updater::apply::{
    APPLY_FLAG, ApplyArgError, ApplyArgs, EXIT_BAD_ARGS, EXIT_FAILED, EXIT_OK, parse_apply_args,
};

/// Headless diagnostics.
pub const SELFTEST_FLAG: &str = "--selftest";
/// `--selftest`: every check passed.
pub const EXIT_SELFTEST_OK: i32 = 0;
/// `--selftest`: a check failed (broken or degraded).
pub const EXIT_SELFTEST_FAILED: i32 = 1;
/// The normal GUI run ends with this.
pub const EXIT_GUI: i32 = 0;

/// What this start is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// `--apply-update`: replace the old exe with the
    /// downloaded one. `Err` exits with
    /// [`EXIT_BAD_ARGS`] and touches nothing.
    ApplyUpdate(Result<ApplyArgs, ApplyArgError>),
    /// `--selftest`: headless checks, no GUI, no crash arming.
    SelfTest,
    /// Anything else: the app.
    Gui,
}

/// Sort the command line. `args` is the whole of it, program name included.
/// Flags count anywhere; `--apply-update` wins over `--selftest`.
pub fn parse<S: AsRef<OsStr>>(args: &[S]) -> Launch {
    if let Some(r) = parse_apply_args(args) {
        return Launch::ApplyUpdate(r);
    }
    if args.iter().any(|a| a.as_ref() == OsStr::new(SELFTEST_FLAG)) {
        return Launch::SelfTest;
    }
    Launch::Gui
}

impl Launch {
    /// Whether this start is a user session (the only kind that arms crash
    /// capture, takes the single-instance lock and shows a window).
    pub fn is_session(&self) -> bool {
        matches!(self, Launch::Gui)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn apply_comes_first_then_selftest_then_the_gui() {
        let apply = [
            "M.exe",
            "--selftest",
            "--apply-update",
            "--target",
            r"C:\a b\M.exe",
            "--pid",
            "9",
        ];
        assert_eq!(
            parse(&apply),
            Launch::ApplyUpdate(Ok(ApplyArgs {
                target: PathBuf::from(r"C:\a b\M.exe"),
                pid: 9,
                relaunch: false
            }))
        );
        assert_eq!(parse(&["M.exe", "x", "--selftest"]), Launch::SelfTest);
        assert_eq!(parse(&["M.exe", "--version", "whatever"]), Launch::Gui);
        assert_eq!(parse::<&str>(&[]), Launch::Gui);
    }

    #[test]
    fn a_bad_apply_line_exits_2() {
        match parse(&["M.exe", "--apply-update"]) {
            Launch::ApplyUpdate(Err(e)) => assert_eq!(e.exit_code(), EXIT_BAD_ARGS),
            other => panic!("{other:?}"),
        }
        assert_eq!(EXIT_BAD_ARGS, 2);
        assert_eq!((EXIT_OK, EXIT_FAILED), (0, 1));
    }

    #[test]
    fn only_the_gui_is_a_session() {
        assert!(Launch::Gui.is_session());
        assert!(!Launch::SelfTest.is_session());
        assert!(!parse(&["x", "--apply-update"]).is_session());
    }
}
