// SPDX-License-Identifier: GPL-3.0-or-later
//! The apply swap: THE CONTRACT.
//!
//! A released Python 2.3.7 updates into this exe by starting the downloaded
//! file as
//!
//! ```text
//! <updates\Macronaut-<ver>.exe> --apply-update --target <old exe> --pid <old pid> --relaunch
//! ```
//!
//! and exiting at once. That process must, before anything else (no window,
//! no settings, no crash arming): wait for the old pid to end, rename the old
//! exe to `<target>.old`, copy itself over the target, roll back on failure,
//! log, relaunch, exit 0. Every flag name, exit code, file name and message
//! here is relied on by copies already in the field and by
//! `tools/rehearse_swap.py`; none of them may change.
//!
//! The other half, [`start_update`], is what this app does when *it* is the
//! old process.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::UpdateError;
use super::log::UpdateLog;
use super::manifest::SETUP_PREFIX;
use crate::platform::{
    CommandLauncher, Launcher, Notifier, ProcessProbe, RealFs, SignatureCheck, Sleeper, SwapFs,
    SystemClock, SystemSleeper, WallClock,
};

/// The flag that selects apply mode.
pub const APPLY_FLAG: &str = "--apply-update";
/// The flag whose next argument is the exe to replace.
pub const TARGET_FLAG: &str = "--target";
/// The flag whose next argument is the old process id.
pub const PID_FLAG: &str = "--pid";
/// The bare flag that asks for the target to be started afterwards.
pub const RELAUNCH_FLAG: &str = "--relaunch";

/// The swap happened.
pub const EXIT_OK: i32 = 0;
/// The swap failed (message box shown, log written).
pub const EXIT_FAILED: i32 = 1;
/// `--target` or `--pid` missing or unusable; nothing touched, nothing shown.
pub const EXIT_BAD_ARGS: i32 = 2;

/// How long the old process gets to exit.
pub const EXIT_WAIT: Duration = Duration::from_secs(30);
/// How often it is asked about.
pub const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// Title of every apply-mode message box.
pub const MESSAGE_TITLE: &str = "Macronaut update";

/// Whether an unsigned or badly signed update is refused. Off while the exe
/// ships unsigned: enforcing it now would strand every user. Switch it on in
/// the same release that first ships signed.
pub const REQUIRE_SIGNATURE: bool = false;

/// The parsed apply-mode command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplyArgs {
    /// The exe to replace (may contain spaces; one argv element).
    pub target: PathBuf,
    /// The old process to wait for.
    pub pid: u32,
    /// Start the target afterwards.
    pub relaunch: bool,
}

/// Why the apply-mode command line cannot be used. Every variant exits 2.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApplyArgError {
    /// No `--target`, or nothing (or an empty string) after it.
    #[error("--target is missing")]
    MissingTarget,
    /// No `--pid`, or nothing (or an empty string) after it.
    #[error("--pid is missing")]
    MissingPid,
    /// `--pid` is not a process id.
    #[error("--pid is not a number: {0:?}")]
    BadPid(String),
}

impl ApplyArgError {
    /// The exit code: always [`EXIT_BAD_ARGS`].
    pub fn exit_code(&self) -> i32 {
        EXIT_BAD_ARGS
    }
}

/// The argument right after the first `flag`, anywhere in `args`.
fn value_after<'a, S: AsRef<OsStr>>(args: &'a [S], flag: &str) -> Option<&'a OsStr> {
    let i = args.iter().position(|a| a.as_ref() == OsStr::new(flag))?;
    args.get(i + 1).map(AsRef::as_ref).filter(|v| !v.is_empty())
}

/// Apply mode's command line. `None` when [`APPLY_FLAG`] is absent (a normal
/// start); otherwise the arguments or why they cannot be used.
///
/// `args` is the whole command line as the process got it (the program name
/// included, as the Python searched `sys.argv`). Flags are found anywhere;
/// `--target` and `--pid` take the next element as their value.
pub fn parse_apply_args<S: AsRef<OsStr>>(args: &[S]) -> Option<Result<ApplyArgs, ApplyArgError>> {
    if !args.iter().any(|a| a.as_ref() == OsStr::new(APPLY_FLAG)) {
        return None;
    }
    let relaunch = args.iter().any(|a| a.as_ref() == OsStr::new(RELAUNCH_FLAG));
    let target = value_after(args, TARGET_FLAG);
    let pid = value_after(args, PID_FLAG);
    let result = match (target, pid) {
        (None, _) => Err(ApplyArgError::MissingTarget),
        (_, None) => Err(ApplyArgError::MissingPid),
        (Some(t), Some(p)) => {
            let text = p.to_string_lossy();
            text.trim()
                .trim_start_matches('+')
                .parse::<u32>()
                .map(|pid| ApplyArgs {
                    target: PathBuf::from(t),
                    pid,
                    relaunch,
                })
                .map_err(|_| ApplyArgError::BadPid(text.into_owned()))
        }
    };
    Some(result)
}

/// Everything apply mode touches, injectable for tests.
pub struct ApplyEnv<'a> {
    /// Asks whether the old process lives.
    pub probe: &'a dyn ProcessProbe,
    /// Shows the failure box.
    pub notifier: &'a dyn Notifier,
    /// Waits between polls.
    pub sleeper: &'a dyn Sleeper,
    /// Renames and copies.
    pub fs: &'a dyn SwapFs,
    /// Starts the target afterwards.
    pub launcher: &'a dyn Launcher,
    /// Stamps the log.
    pub clock: &'a dyn WallClock,
    /// `update.log`.
    pub log: UpdateLog,
    /// This process's own exe (the staged file in `updates\`).
    pub own_exe: std::io::Result<PathBuf>,
    /// This build's version, for the log line.
    pub own_version: &'a str,
}

/// `<target>.old`: the suffix is added, not substituted, so
/// `Macronaut.exe` becomes `Macronaut.exe.old`.
pub fn backup_path(target: &Path) -> PathBuf {
    let mut s: OsString = target.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

fn wait_for_exit(pid: u32, probe: &dyn ProcessProbe, sleeper: &dyn Sleeper) -> bool {
    let deadline = sleeper.monotonic() + EXIT_WAIT;
    while sleeper.monotonic() < deadline {
        if !probe.is_alive(pid) {
            return true;
        }
        sleeper.sleep(POLL_INTERVAL);
    }
    !probe.is_alive(pid)
}

fn fail(env: &ApplyEnv<'_>, msg: &str) -> i32 {
    env.log.append(env.clock, &format!("ERROR {msg}"));
    env.notifier.error(MESSAGE_TITLE, msg);
    EXIT_FAILED
}

/// Apply mode with the real file system, clock, launcher and log
/// (`%USERPROFILE%\.macronaut\update.log`). Returns the exit code.
pub fn run_apply(args: &ApplyArgs, probe: &dyn ProcessProbe, notifier: &dyn Notifier) -> i32 {
    let log_path = match crate::paths::DataDir::locate() {
        Some(d) => {
            // Only the folder: the legacy copy and everything else wait for a
            // normal start.
            d.ensure();
            d.update_log()
        }
        None => PathBuf::from("update.log"),
    };
    let sleeper = SystemSleeper::new();
    let env = ApplyEnv {
        probe,
        notifier,
        sleeper: &sleeper,
        fs: &RealFs,
        launcher: &CommandLauncher,
        clock: &SystemClock,
        log: UpdateLog::new(log_path),
        own_exe: std::env::current_exe(),
        own_version: crate::version::APP_VERSION,
    };
    run_apply_with(args, &env)
}

/// Apply mode against `env`. Returns the exit code.
pub fn run_apply_with(args: &ApplyArgs, env: &ApplyEnv<'_>) -> i32 {
    if !wait_for_exit(args.pid, env.probe, env.sleeper) {
        return fail(
            env,
            "Macronaut is still running, so the update could not be applied. \
             Close it completely and try again.",
        );
    }

    let target = &args.target;
    let backup = backup_path(target);
    // A leftover from an earlier update; failing to delete it is harmless
    // because the rename below replaces it.
    let _ = env.fs.remove_file(&backup);

    let mut renamed = false;
    let swapped = (|| -> std::io::Result<()> {
        if env.fs.exists(target) {
            env.fs.rename(target, &backup)?;
            renamed = true;
        }
        let own = env
            .own_exe
            .as_ref()
            .map_err(|e| std::io::Error::new(e.kind(), e.to_string()))?;
        env.fs.copy(own, target)
    })();

    if let Err(e) = swapped {
        if renamed {
            // Better the old version than no version at all.
            if env.fs.rename(&backup, target).is_err() {
                return fail(
                    env,
                    &format!(
                        "The update failed ({e}) AND the previous version could not be \
                         restored. Your app is at:\n{}\nRename it back to Macronaut.exe \
                         to recover.",
                        backup.display()
                    ),
                );
            }
        }
        return fail(
            env,
            &format!("The update could not be applied ({e}). Macronaut was left unchanged."),
        );
    }

    env.log.append(
        env.clock,
        &format!("updated to {} at {}", env.own_version, target.display()),
    );
    if args.relaunch
        && let Err(e) = env.launcher.spawn_detached(target, &[], false)
    {
        tracing::warn!(error = %e, "could not relaunch the updated app");
    }
    EXIT_OK
}

/// Whether `staged` may be installed under the signature policy; logs the
/// verdict when it is not trusted.
pub fn verify_signature(
    staged: &Path,
    check: &dyn SignatureCheck,
    log: &UpdateLog,
    clock: &dyn WallClock,
    require: bool,
) -> bool {
    let status = check.status(staged);
    if status.trusted {
        return true;
    }
    let name = staged
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if require {
        log.append(
            clock,
            &format!("REFUSED unsigned update {name}: {}", status.reason),
        );
        return false;
    }
    log.append(
        clock,
        &format!(
            "signature not verified for {name}: {} (allowed - REQUIRE_SIGNATURE is off)",
            status.reason
        ),
    );
    true
}

/// What [`start_update`] needs from the running (old) copy.
pub struct StartUpdate<'a> {
    /// The verified file in `updates\`.
    pub staged: &'a Path,
    /// This running exe, the swap target.
    pub own_exe: &'a Path,
    /// This process's id.
    pub own_pid: u32,
    /// Start the app again afterwards.
    pub relaunch: bool,
    /// A Store build refuses.
    pub store_managed: bool,
    /// A development build refuses.
    pub development: bool,
    /// Starts the staged file or the installer.
    pub launcher: &'a dyn Launcher,
    /// The Authenticode check.
    pub signature: &'a dyn SignatureCheck,
    /// The signature policy, normally [`REQUIRE_SIGNATURE`].
    pub require_signature: bool,
    /// `update.log`.
    pub log: &'a UpdateLog,
    /// Stamps the log.
    pub clock: &'a dyn WallClock,
}

/// The old-process side: start the staged exe in apply
/// mode, or run the installer. On `Ok` the caller disarms the crash reporter
/// and exits at once; on `Err` it shows [`super::failure_text`].
pub fn start_update(req: &StartUpdate<'_>) -> Result<(), UpdateError> {
    if req.store_managed {
        return Err(UpdateError::StoreApply);
    }
    if !req.staged.is_file() {
        return Err(UpdateError::StagedMissing);
    }
    if !verify_signature(
        req.staged,
        req.signature,
        req.log,
        req.clock,
        req.require_signature,
    ) {
        return Err(UpdateError::NotSigned);
    }
    let is_installer = req
        .staged
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(SETUP_PREFIX));
    if is_installer {
        // /SILENT, not /VERYSILENT: the user is watching. Setup finds the
        // install through its AppId, so no target is passed.
        let mut args: Vec<OsString> = [
            "/SILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/CLOSEAPPLICATIONS",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        if req.relaunch {
            args.push("/RESTARTAPPLICATIONS".into());
        }
        return req
            .launcher
            .spawn_detached(req.staged, &args, true)
            .map_err(|e| UpdateError::InstallerSpawn(e.to_string()));
    }
    if req.development {
        return Err(UpdateError::Development);
    }
    let dir = req.own_exe.parent().unwrap_or_else(|| Path::new("."));
    if !dir_is_writable(dir) {
        return Err(UpdateError::NoWriteAccess(dir.display().to_string()));
    }
    let mut args: Vec<OsString> = vec![
        APPLY_FLAG.into(),
        TARGET_FLAG.into(),
        req.own_exe.as_os_str().to_owned(),
        PID_FLAG.into(),
        req.own_pid.to_string().into(),
    ];
    if req.relaunch {
        args.push(RELAUNCH_FLAG.into());
    }
    req.launcher
        .spawn_detached(req.staged, &args, true)
        .map_err(|e| UpdateError::UpdaterSpawn(e.to_string()))
}

/// Whether a file can be created in `dir` (a real probe: an ACL check alone
/// misses UAC virtualisation and read-only media).
fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".macronaut-write-test-{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(f) => {
            drop(f);
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(e) => e.kind() == std::io::ErrorKind::AlreadyExists,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(a: &[&str]) -> Vec<OsString> {
        a.iter().map(OsString::from).collect()
    }

    // Spec item 26.
    #[test]
    fn flag_values_are_read_positionally() {
        let a = argv(&[
            "x.exe",
            "--apply-update",
            "--target",
            r"C:\a b\M.exe",
            "--pid",
            "42",
        ]);
        let got = parse_apply_args(&a).unwrap().unwrap();
        assert_eq!(
            got.target,
            PathBuf::from(r"C:\a b\M.exe"),
            "a path with spaces is kept"
        );
        assert_eq!(got.pid, 42);
        assert!(!got.relaunch);

        let a = argv(&[
            "--relaunch",
            "--pid",
            "7",
            "x",
            "--target",
            "t",
            "--apply-update",
        ]);
        let got = parse_apply_args(&a).unwrap().unwrap();
        assert_eq!((got.pid, got.relaunch), (7, true), "flags anywhere");
    }

    #[test]
    fn a_normal_start_is_not_apply_mode() {
        assert_eq!(parse_apply_args(&argv(&["x.exe", "--target", "t"])), None);
        assert_eq!(parse_apply_args::<OsString>(&[]), None);
    }

    // Spec item 25.
    #[test]
    fn missing_or_empty_values_exit_2() {
        for (a, want) in [
            (
                vec!["x", "--apply-update", "--pid", "1"],
                ApplyArgError::MissingTarget,
            ),
            (
                vec!["x", "--apply-update", "--target", "t"],
                ApplyArgError::MissingPid,
            ),
            (
                vec!["x", "--apply-update", "--pid", "1", "--target"],
                ApplyArgError::MissingTarget,
            ),
            (
                vec!["x", "--apply-update", "--target", "", "--pid", "1"],
                ApplyArgError::MissingTarget,
            ),
            (
                vec!["x", "--apply-update", "--target", "t", "--pid", "abc"],
                ApplyArgError::BadPid("abc".into()),
            ),
            (
                vec!["x", "--apply-update", "--target", "t", "--pid", "-5"],
                ApplyArgError::BadPid("-5".into()),
            ),
        ] {
            let e = parse_apply_args(&argv(&a)).unwrap().unwrap_err();
            assert_eq!(e, want, "{a:?}");
            assert_eq!(e.exit_code(), 2);
        }
    }

    #[test]
    fn the_first_occurrence_of_a_flag_wins() {
        let a = argv(&[
            "x",
            "--apply-update",
            "--target",
            "a",
            "--target",
            "b",
            "--pid",
            " 9 ",
        ]);
        let got = parse_apply_args(&a).unwrap().unwrap();
        assert_eq!(got.target, PathBuf::from("a"));
        assert_eq!(got.pid, 9, "Python's int() trims");
    }

    #[test]
    fn the_backup_appends_old() {
        assert_eq!(
            backup_path(Path::new(r"C:\x\Macronaut.exe")),
            PathBuf::from(r"C:\x\Macronaut.exe.old")
        );
    }
}
