// SPDX-License-Identifier: GPL-3.0-or-later
//! The seams to the operating system.
//!
//! Each trait here is something the shell needs but cannot do with plain
//! `std`: asking whether a process lives, showing a message box, checking a
//! signature or a package identity. The FFI crate implements them for Windows;
//! [`crate::fakes`] implements them for tests. Where `std` is enough (time,
//! sleeping, starting a process, file renames) a real implementation is here.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Whether a process id still belongs to a running process.
pub trait ProcessProbe: Send + Sync {
    /// True while `pid` runs. When the answer cannot be had, an
    /// implementation follows the rule of section 0: a process that cannot be
    /// opened counts as gone, one whose exit code cannot be read counts as
    /// alive.
    fn is_alive(&self, pid: u32) -> bool;
}

/// A native message box, the only way apply mode can talk to a person: it
/// runs before any window exists.
pub trait Notifier: Send + Sync {
    /// Show an error box with this title and text and wait for it to close.
    fn error(&self, title: &str, message: &str);
}

/// Whether this process runs with an MSIX package identity (a Store build).
pub trait PackageIdentity: Send + Sync {
    /// True when the process has a package identity.
    fn has_package_identity(&self) -> bool;
}

/// The verdict of an Authenticode check on a downloaded file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureStatus {
    /// True when the file carries a trusted embedded signature.
    pub trusted: bool,
    /// Why not, in words for the update log (for example `not signed`).
    pub reason: String,
}

/// Checks the embedded signature of a file.
pub trait SignatureCheck: Send + Sync {
    /// The verdict for `path`. Never fails: an error is an untrusted verdict
    /// with the error as its reason.
    fn status(&self, path: &Path) -> SignatureStatus;
}

/// Monotonic time and sleeping, so waits can be tested without waiting.
pub trait Sleeper: Send + Sync {
    /// Time since an arbitrary fixed point; only differences mean anything.
    fn monotonic(&self) -> Duration;
    /// Block for `d`.
    fn sleep(&self, d: Duration);
}

/// Wall-clock time as Unix seconds, so date rules can be tested.
pub trait WallClock: Send + Sync {
    /// Seconds since 1970-01-01 UTC.
    fn now(&self) -> f64;
}

/// Starts programs without waiting for them.
pub trait Launcher: Send + Sync {
    /// Start `exe` with `args`, detached from this process (no console, not
    /// killed with it). `new_group` also puts it in its own process group,
    /// which the installer path asks for.
    fn spawn_detached(&self, exe: &Path, args: &[OsString], new_group: bool) -> io::Result<()>;
}

/// The file operations of the apply swap, so a test can make one of them fail
/// while the rest still happen on real files.
pub trait SwapFs: Send + Sync {
    /// Rename `from` to `to`, replacing `to` if it exists.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Copy the bytes of `from` over `to`, keeping the modification time.
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Delete a file.
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    /// Whether anything exists at `path`.
    fn exists(&self, path: &Path) -> bool;
}

/// The real clock: [`Instant`] and [`std::thread::sleep`].
#[derive(Debug)]
pub struct SystemSleeper {
    start: Instant,
}

impl SystemSleeper {
    /// A sleeper whose zero is now.
    pub fn new() -> Self {
        SystemSleeper {
            start: Instant::now(),
        }
    }
}

impl Default for SystemSleeper {
    fn default() -> Self {
        Self::new()
    }
}

impl Sleeper for SystemSleeper {
    fn monotonic(&self) -> Duration {
        self.start.elapsed()
    }
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }
}

/// The real wall clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl WallClock for SystemClock {
    fn now(&self) -> f64 {
        now_epoch()
    }
}

/// Seconds since the Unix epoch, as a float like Python's `time.time()`.
pub fn now_epoch() -> f64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs_f64(),
        // A clock set before 1970 is not worth failing over.
        Err(_) => 0.0,
    }
}

/// Starts programs with [`std::process::Command`].
#[derive(Debug, Default, Clone, Copy)]
pub struct CommandLauncher;

/// `DETACHED_PROCESS`: the child gets no console, so nothing flashes.
pub const DETACHED_PROCESS: u32 = 0x0000_0008;
/// `CREATE_NEW_PROCESS_GROUP`.
pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

impl Launcher for CommandLauncher {
    fn spawn_detached(&self, exe: &Path, args: &[OsString], new_group: bool) -> io::Result<()> {
        let mut cmd = std::process::Command::new(exe);
        cmd.args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut flags = DETACHED_PROCESS;
            if new_group {
                flags |= CREATE_NEW_PROCESS_GROUP;
            }
            cmd.creation_flags(flags);
        }
        #[cfg(not(windows))]
        let _ = new_group;
        // The child is not waited for on purpose: the caller exits right
        // after, and the child must outlive it.
        cmd.spawn().map(drop)
    }
}

/// The real file system.
#[derive(Debug, Default, Clone, Copy)]
pub struct RealFs;

impl SwapFs for RealFs {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        // std's rename replaces an existing target on Windows
        // (MoveFileExW with MOVEFILE_REPLACE_EXISTING), like os.replace.
        std::fs::rename(from, to)
    }
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        // CopyFileExW keeps the last-write time, as shutil.copy2 did.
        std::fs::copy(from, to).map(drop)
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
}
