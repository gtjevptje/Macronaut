// SPDX-License-Identifier: GPL-3.0-or-later
//! The crash-report half of a normal start, before the
//! window: turn sessions that never ended cleanly into reports, then arm
//! this session, then the panic hook and the native-fault handler, then
//! the updater's cleanup of old files. Harvesting first is the point: arming
//! first would let this session's own marker be looked at.
//!
//! Apply mode and `--selftest` never get here. Every step swallows its own
//! failure: a broken crash folder must never stop the app from starting.

use macronaut_shell::crash::harvest::Harvest;
use macronaut_shell::crash::scrub::Scrubber;
use macronaut_shell::crash::session::{CrashReporter, SessionEnv};
use macronaut_shell::paths::DataDir;
use macronaut_shell::platform::{ProcessProbe, WallClock};
use macronaut_shell::updater::log::UpdateLog;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The steps of [`run`], one call each, so their order can be checked.
pub trait BootSteps {
    /// Turn abandoned sessions into reports (dropping the phantom left by
    /// an update from 2.3.7's Settings page).
    fn harvest(&mut self);
    /// Arm this session; the `.native` file's path when armed.
    fn arm(&mut self) -> Option<PathBuf>;
    /// Record panics into the session.
    fn panic_hook(&mut self);
    /// Record native faults into `native`.
    fn native_handler(&mut self, native: &Path);
    /// Delete `<exe>.old` and stale downloads.
    fn cleanup(&mut self);
}

/// Runs the steps in their one correct order. Returns whether the session
/// is armed.
pub fn run(steps: &mut dyn BootSteps) -> bool {
    steps.harvest();
    let native = steps.arm();
    steps.panic_hook();
    if let Some(p) = &native {
        steps.native_handler(p);
    }
    steps.cleanup();
    native.is_some()
}

/// The real steps, against a data folder.
pub struct Boot<'a> {
    /// The data folder.
    pub data: &'a DataDir,
    /// This process.
    pub pid: u32,
    /// This exe, for the `.old` cleanup.
    pub exe: Option<&'a Path>,
    /// The command line, which arming checks once more for non-session
    /// flags.
    pub argv: Vec<String>,
    /// Whether other sessions' processes still run.
    pub probe: &'a dyn ProcessProbe,
    /// Unix time.
    pub clock: Arc<dyn WallClock>,
    /// The reporter to arm.
    pub reporter: &'static CrashReporter,
    /// What this build and machine are.
    pub env: SessionEnv,
    /// Installs the panic hook (the real one is process-wide).
    pub install_panic_hook: fn(&'static CrashReporter),
    /// Installs the native-fault handler for a `.native` path.
    pub install_native: fn(&Path) -> bool,
    /// The version whose staged download survives the cleanup.
    pub version: &'a str,
}

impl BootSteps for Boot<'_> {
    fn harvest(&mut self) {
        let log = UpdateLog::new(self.data.update_log());
        let scrubber = Scrubber::from_env();
        let written = Harvest {
            dir: &self.data.crashes_dir(),
            own_pid: self.pid,
            probe: self.probe,
            now: self.clock.now(),
            update_log: Some(&log),
            scrubber: &scrubber,
        }
        .run();
        if !written.is_empty() {
            tracing::info!(
                reports = written.len(),
                "crash reports from earlier sessions"
            );
        }
    }

    fn arm(&mut self) -> Option<PathBuf> {
        let armed = self.reporter.install(
            &self.data.crashes_dir(),
            &self.argv,
            &self.env,
            self.pid,
            self.clock.clone(),
            Scrubber::from_env(),
        );
        if !armed {
            return None;
        }
        self.reporter.session().map(|s| s.native_path())
    }

    fn panic_hook(&mut self) {
        (self.install_panic_hook)(self.reporter);
    }

    fn native_handler(&mut self, native: &Path) {
        if !(self.install_native)(native) {
            tracing::warn!("the native-fault handler could not be armed");
        }
    }

    fn cleanup(&mut self) {
        let cleaned = macronaut_shell::updater::cleanup::cleanup(
            self.exe,
            &self.data.updates_dir(),
            self.version,
        );
        if !cleaned.removed.is_empty() {
            tracing::info!(files = ?cleaned.removed, "removed old update files");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_shell::fakes::{FakeClock, FakeProbe};
    use macronaut_shell::updater::apply::backup_path;
    use std::fs;

    #[derive(Default)]
    struct Recorder {
        calls: Vec<String>,
        armed: bool,
    }

    impl BootSteps for Recorder {
        fn harvest(&mut self) {
            self.calls.push("harvest".into());
        }
        fn arm(&mut self) -> Option<PathBuf> {
            self.calls.push("arm".into());
            self.armed.then(|| PathBuf::from("s.native"))
        }
        fn panic_hook(&mut self) {
            self.calls.push("panic_hook".into());
        }
        fn native_handler(&mut self, native: &Path) {
            self.calls
                .push(format!("native_handler {}", native.display()));
        }
        fn cleanup(&mut self) {
            self.calls.push("cleanup".into());
        }
    }

    #[test]
    fn it_harvests_before_it_arms_then_hooks_then_cleans_up() {
        let mut r = Recorder {
            armed: true,
            ..Default::default()
        };
        assert!(run(&mut r));
        assert_eq!(
            r.calls,
            [
                "harvest",
                "arm",
                "panic_hook",
                "native_handler s.native",
                "cleanup"
            ]
        );
        let mut r = Recorder::default();
        assert!(!run(&mut r));
        assert_eq!(
            r.calls,
            ["harvest", "arm", "panic_hook", "cleanup"],
            "no native handler without a session to write into"
        );
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Temp {
            let p = std::env::temp_dir().join(format!(
                "mn-boot-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Temp(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn no_hook(_: &'static CrashReporter) {}
    fn no_native(_: &Path) -> bool {
        true
    }

    fn boot<'a>(
        data: &'a DataDir,
        probe: &'a FakeProbe,
        now: f64,
        exe: Option<&'a Path>,
    ) -> Boot<'a> {
        Boot {
            data,
            pid: 4242,
            exe,
            argv: vec!["Macronaut.exe".into()],
            probe,
            clock: Arc::new(FakeClock::at(now)),
            reporter: Box::leak(Box::new(CrashReporter::new())),
            env: SessionEnv::current("11"),
            install_panic_hook: no_hook,
            install_native: no_native,
            version: "2.5.0",
        }
    }

    /// A 2.3.7 session file as the Python build left it.
    fn plant_python_session(data: &DataDir, started: f64) {
        let dir = data.crashes_dir();
        fs::create_dir_all(&dir).unwrap();
        let info = serde_json::json!({
            "version": "2.3.7", "frozen": true, "python": "3.12.4", "os": "Windows",
            "os_release": "11", "arch": "AMD64", "schema": 1, "pid": 31337,
            "started": started,
        });
        fs::write(
            dir.join(format!("session-31337-{}.json", (started * 1000.0) as i64)),
            info.to_string(),
        )
        .unwrap();
    }

    fn reports(data: &DataDir) -> usize {
        macronaut_shell::crash::harvest::pending(&data.crashes_dir()).len()
    }

    #[test]
    fn the_first_start_after_an_update_from_2_3_7_reports_no_phantom_crash() {
        let t = Temp::new("phantom");
        let data = DataDir::at(&t.0);
        data.ensure();
        let started = 1_796_000_000.0;
        plant_python_session(&data, started);
        // What apply mode of this exe wrote when it replaced 2.3.7.
        let stamp = macronaut_shell::clock::log_stamp(started + 600.0);
        fs::write(
            data.update_log(),
            format!("{stamp} updated to 2.5.0 at C:\\Apps\\Macronaut.exe\n"),
        )
        .unwrap();
        let probe = FakeProbe::none_alive();
        let mut b = boot(&data, &probe, started + 700.0, None);
        assert!(run(&mut b));
        assert_eq!(reports(&data), 0, "the update's own exit is no crash");
        let left: Vec<_> = fs::read_dir(data.crashes_dir())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("31337"))
            .collect();
        assert!(left.is_empty(), "the phantom session is gone: {left:?}");
        b.reporter.disarm();
    }

    #[test]
    fn a_real_crash_of_2_3_7_without_an_update_is_still_reported() {
        let t = Temp::new("real");
        let data = DataDir::at(&t.0);
        data.ensure();
        plant_python_session(&data, 1_796_000_000.0);
        let probe = FakeProbe::none_alive();
        let mut b = boot(&data, &probe, 1_796_000_700.0, None);
        run(&mut b);
        assert_eq!(reports(&data), 1);
        b.reporter.disarm();
    }

    #[test]
    fn the_session_is_armed_after_the_harvest_and_cleanup_removes_old_files() {
        let t = Temp::new("arm");
        let data = DataDir::at(&t.0);
        data.ensure();
        let exe = t.0.join("Macronaut.exe");
        fs::write(backup_path(&exe), "old").unwrap();
        fs::create_dir_all(data.updates_dir()).unwrap();
        fs::write(data.updates_dir().join("Macronaut-2.4.0.exe"), "x").unwrap();
        fs::write(data.updates_dir().join("Macronaut-2.5.0.exe"), "x").unwrap();
        let probe = FakeProbe::none_alive();
        let mut b = boot(&data, &probe, 1_796_000_000.0, Some(&exe));
        assert!(run(&mut b));
        assert!(b.reporter.is_armed());
        assert_eq!(reports(&data), 0, "its own fresh session is not harvested");
        assert!(!backup_path(&exe).exists());
        assert!(!data.updates_dir().join("Macronaut-2.4.0.exe").exists());
        assert!(data.updates_dir().join("Macronaut-2.5.0.exe").exists());
        b.reporter.disarm();
        assert!(fs::read_dir(data.crashes_dir()).unwrap().next().is_none());
    }
}
