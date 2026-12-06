// SPDX-License-Identifier: GPL-3.0-or-later
//! `Macronaut.exe --selftest`: proves a built exe carries
//! everything it needs, headless. It opens no window, arms no crash
//! session, injects no input and reads no user data; it may read the
//! screen once (the capture check). The rehearsal tools run it from a copied
//! exe and require exit 0.
//!
//! The report goes to the console that started the exe (a windowed exe
//! attaches to its parent's) and, whole, to `%TEMP%\macronaut-selftest.txt`.

use macronaut_shell::crash::harvest::{self, Harvest};
use macronaut_shell::crash::scrub::Scrubber;
use macronaut_shell::crash::send;
use macronaut_shell::crash::session::{CrashSession, SessionEnv};
use macronaut_shell::platform::SystemClock;
use macronaut_shell::version::{APP_VERSION, UPDATE_MANIFEST_URL, UPDATE_REPO};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The file the whole report is written to, in the temp folder.
pub const REPORT_NAME: &str = "macronaut-selftest.txt";
/// The rule between the header, the checks and the verdict.
pub const RULE_WIDTH: usize = 72;

/// A 2.x script, carried in the exe so the converter can be proved.
const SAMPLE_2X: &str = include_str!("../../../macronaut-core/tests/fixtures/Simple test.json");
/// The licence the app shows.
const LICENSE: &str = include_str!("../../../../LICENSE");

/// One check's outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Its name in the report.
    pub name: &'static str,
    /// A failure means the build must not ship.
    pub critical: bool,
    /// What it found, or why it failed.
    pub result: Result<String, String>,
}

type CheckFn = fn() -> Result<String, String>;

/// Every check, in report order: name, critical, the check.
pub const CHECKS: &[(&str, bool, CheckFn)] = &[
    ("theme", true, theme),
    ("scripts", true, scripts),
    ("converter", true, converter),
    ("starters", true, starters),
    ("image match", true, image_match),
    ("screen", false, screen),
    ("OCR", false, ocr),
    ("legal files", true, legal),
    ("updater", true, updater),
    ("crash reports", true, crash_reports),
    ("windows", true, windows),
    ("input", false, input),
];

/// Runs every check; a panicking check is a failure, not the end.
pub fn run_checks() -> Vec<Outcome> {
    CHECKS
        .iter()
        .map(|&(name, critical, f)| {
            let result = std::panic::catch_unwind(f).unwrap_or_else(|p| {
                let what = p
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_string())
                    .or_else(|| p.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                Err(format!("panic: {what}"))
            });
            Outcome {
                name,
                critical,
                result,
            }
        })
        .collect()
}

/// The report text and the exit code: 0 when every check passed, 1 when
/// any failed (BROKEN when a critical one did, DEGRADED otherwise).
pub fn report(outcomes: &[Outcome], report_path: &Path) -> (String, i32) {
    let rule = "-".repeat(RULE_WIDTH);
    let mut out = format!("Macronaut self-test\n{rule}\n");
    for o in outcomes {
        let (tag, detail) = match &o.result {
            Ok(d) => ("PASS", d.as_str()),
            Err(e) => ("FAIL", e.as_str()),
        };
        out.push_str(&format!("  {tag}  {:<14} {detail}\n", o.name));
    }
    out.push_str(&rule);
    out.push('\n');
    let failed = |critical: bool| -> Vec<&str> {
        outcomes
            .iter()
            .filter(|o| o.result.is_err() && o.critical == critical)
            .map(|o| o.name)
            .collect()
    };
    let (broken, degraded) = (failed(true), failed(false));
    let code = if !broken.is_empty() {
        out.push_str(&format!(
            "BROKEN: {} - do not ship this build.\n",
            broken.join(", ")
        ));
        1
    } else if !degraded.is_empty() {
        out.push_str(&format!(
            "DEGRADED: {} - optional features unavailable.\n",
            degraded.join(", ")
        ));
        1
    } else {
        out.push_str("OK: all checks passed.\n");
        0
    };
    out.push_str(&format!("report: {}\n", report_path.display()));
    (out, code)
}

/// `--selftest`: run, write the report to the temp folder and the console,
/// return the exit code.
pub fn run() -> i32 {
    let path = std::env::temp_dir().join(REPORT_NAME);
    let (text, code) = report(&run_checks(), &path);
    if let Err(e) = std::fs::write(&path, &text) {
        tracing::warn!(error = %e, "the self-test report could not be saved");
    }
    let console = macronaut_win::process::parent_console();
    let written = match console {
        Some(mut c) => c.write_all(text.as_bytes()).is_ok(),
        None => std::io::stdout().write_all(text.as_bytes()).is_ok(),
    };
    if !written {
        tracing::info!("no console to show the self-test report in");
    }
    code
}

fn theme() -> Result<String, String> {
    let d = crate::theme::Design::load().map_err(|e| e.to_string())?;
    let t = d.theme(&d.default_theme);
    let _ = t.c("bg");
    Ok(format!("design loads, default theme {}", d.default_theme))
}

fn scripts() -> Result<String, String> {
    let s = crate::demo::script();
    let text = serde_json::to_string(&s).map_err(|e| e.to_string())?;
    let back: macronaut_core::script::Script =
        serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if back != s {
        return Err("a script changed on its way through JSON".into());
    }
    Ok(format!("{} nodes round-trip", s.nodes.len()))
}

fn converter() -> Result<String, String> {
    let (s, converted) = macronaut_core::convert::load_any(SAMPLE_2X, "Simple test.json")
        .map_err(|e| e.to_string())?;
    if !converted || !s.has_work() {
        return Err("the 2.x sample did not convert into a script with work".into());
    }
    Ok(format!("a 2.x script becomes {} nodes", s.nodes.len()))
}

fn starters() -> Result<String, String> {
    let all = macronaut_core::starters::all();
    if let Some((name, _)) = all.iter().find(|(_, s)| !s.has_work()) {
        return Err(format!("starter '{name}' has nothing to run"));
    }
    Ok(format!("{} starters, each with work", all.len()))
}

/// Seeded noise, the same every run.
fn noise(w: u32, h: u32, seed: u64) -> macronaut_vision::Image {
    let mut x = seed;
    let rgb: Vec<u8> = (0..w * h * 3)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect();
    macronaut_vision::Image::from_rgb(w, h, rgb)
        .unwrap_or_else(|_| macronaut_vision::Image::filled(w, h, [0, 0, 0]))
}

/// The shot the image-match check searches: large enough for the 64 px
/// patch and the colour block, small enough that the check stays well
/// under a second in a debug build.
const MATCH_SHOT: (u32, u32) = (320, 240);

fn image_match() -> Result<String, String> {
    use macronaut_vision::{MatchOptions, Template, find};
    let (w, h) = MATCH_SHOT;
    let shot = noise(w, h, 0x5EED);
    let patch = shot.crop(111, 73, 64, 64).ok_or("crop failed")?;
    let opts = MatchOptions::default();
    let m = find(&shot, &Template::opaque(patch), 0.8, &opts).ok_or("the patch was not found")?;
    if (m.left - 111).abs() > 4 || (m.top - 73).abs() > 4 {
        return Err(format!("found at {},{}, not 111,73", m.left, m.top));
    }
    // The ladder of sizes is proved by the find above; refusing unrelated
    // noise at the shot's own size proves the threshold, at a fraction of
    // the cost of the whole ladder (a miss climbs every rung, twice).
    let other = noise(64, 64, 0xBEEF);
    let one_size = MatchOptions {
        scales: &[1.0],
        ..MatchOptions::default()
    };
    if find(&shot, &Template::opaque(other), 0.95, &one_size).is_some() {
        return Err("unrelated noise was 'found'".into());
    }
    let mut flat = noise(w, h, 7);
    flat.paste(
        &macronaut_vision::Image::filled(70, 40, [12, 200, 90]),
        200,
        150,
    );
    let colour = macronaut_vision::Image::filled(70, 40, [12, 200, 90]);
    let f = find(&flat, &Template::opaque(colour), 0.9, &opts).ok_or("a flat colour was missed")?;
    if (f.left - 200).abs() > 4 || (f.top - 150).abs() > 4 {
        return Err("a flat colour was found in the wrong place".into());
    }
    Ok(format!(
        "patch at {},{} score {:.2}",
        m.left, m.top, m.score
    ))
}

fn screen() -> Result<String, String> {
    let f = macronaut_win::capture::grab().map_err(|e| e.to_string())?;
    if f.width < 320 || f.height < 240 {
        return Err(format!("capture is only {}x{}", f.width, f.height));
    }
    Ok(format!("capture {}x{}", f.width, f.height))
}

fn ocr() -> Result<String, String> {
    let o = macronaut_win::ocr::WinOcr::new().map_err(|e| e.to_string())?;
    Ok(format!("Windows OCR ({})", o.language()))
}

fn legal() -> Result<String, String> {
    if !LICENSE.contains("GNU GENERAL PUBLIC LICENSE") {
        return Err("LICENSE is not the GPL".into());
    }
    let notices = crate::ui::settings::about::NOTICES.unwrap_or_default();
    if !notices.contains("| egui |") {
        return Err("the third-party notices are missing".into());
    }
    Ok("GPL-3.0 licence and third-party notices embedded".into())
}

fn updater() -> Result<String, String> {
    if !UPDATE_MANIFEST_URL.starts_with("https://") {
        return Err("the manifest URL is not HTTPS".into());
    }
    Ok(format!("v{APP_VERSION} -> {UPDATE_REPO}"))
}

/// A scratch folder for the crash check, removed on drop.
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn crash_reports() -> Result<String, String> {
    let dir =
        Scratch(std::env::temp_dir().join(format!("macronaut-selftest-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&dir.0);
    let env = SessionEnv::current("selftest");
    let refused = CrashSession::arm(
        &dir.0,
        &["x".into(), "--apply-update".into()],
        &env,
        1,
        Arc::new(SystemClock),
        Scrubber::default(),
    );
    if refused.is_some() {
        return Err("a session armed in apply mode".into());
    }
    std::fs::create_dir_all(&dir.0).map_err(|e| e.to_string())?;
    let base = dir.0.join("session-999999997-1000");
    let info = serde_json::json!({
        "version": "0.0.1-selftest", "frozen": true, "runtime": "rust", "os": "Windows",
        "os_release": "11", "arch": "AMD64", "schema": 1, "pid": 999_999_997u32,
        "started": 1.0,
    });
    let with = |ext: &str| PathBuf::from(format!("{}{ext}", base.display()));
    std::fs::write(with(".json"), info.to_string()).map_err(|e| e.to_string())?;
    let mut native = macronaut_win::seh::StackText::<256>::new();
    macronaut_win::seh::describe(&mut native, 0xC000_0005, 0x1234, 0x1000);
    std::fs::write(with(".native"), native.bytes()).map_err(|e| e.to_string())?;
    let written = Harvest {
        dir: &dir.0,
        own_pid: std::process::id(),
        probe: &macronaut_win::process::WinPlatform,
        now: macronaut_shell::platform::now_epoch(),
        update_log: None,
        scrubber: &Scrubber::default(),
    }
    .run();
    if written.len() != 1 {
        return Err(format!(
            "{} reports from one planted session",
            written.len()
        ));
    }
    let report = written
        .first()
        .and_then(|p| harvest::load(p))
        .ok_or("the report does not read back")?;
    let event = send::to_event(&report, &send::new_event_id(), 2.0);
    if event["release"] != "0.0.1-selftest" {
        return Err("the report blames the wrong version".into());
    }
    if event["fingerprint"].as_array().is_none_or(Vec::is_empty) {
        return Err("the report has no fingerprint".into());
    }
    Ok("refuses apply mode, harvests a planted crash".into())
}

fn windows() -> Result<String, String> {
    let pid = macronaut_win::process::current_pid();
    if !macronaut_win::process::is_alive(pid) {
        return Err("this process reads as not running".into());
    }
    let release = macronaut_win::registry::windows_release();
    Ok(format!("Windows {release}, pid {pid}"))
}

fn input() -> Result<String, String> {
    let interception = macronaut_win::interception::dll::Interception::available(None);
    Ok(if interception {
        "SendInput; Interception driver installed".into()
    } else {
        "SendInput (Interception driver not installed)".into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(name: &'static str, critical: bool, ok: bool) -> Outcome {
        Outcome {
            name,
            critical,
            result: if ok {
                Ok("fine".into())
            } else {
                Err("Broken: why".into())
            },
        }
    }

    #[test]
    fn the_report_reads_like_2_3_7s() {
        let p = Path::new(r"C:\T\macronaut-selftest.txt");
        let (text, code) = report(&[o("theme", true, true), o("OCR", false, true)], p);
        assert_eq!(code, 0);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Macronaut self-test");
        assert_eq!(lines[1], "-".repeat(72));
        assert_eq!(lines[2], "  PASS  theme          fine");
        assert_eq!(lines[5], "OK: all checks passed.");
        assert_eq!(lines[6], r"report: C:\T\macronaut-selftest.txt");
    }

    #[test]
    fn a_critical_failure_is_broken_and_an_optional_one_degraded() {
        let p = Path::new("r.txt");
        let (text, code) = report(&[o("OCR", false, false), o("theme", true, false)], p);
        assert_eq!(code, 1);
        assert!(text.contains("  FAIL  OCR            Broken: why"));
        assert!(text.contains("BROKEN: theme - do not ship this build."));
        let (text, code) = report(&[o("OCR", false, false)], p);
        assert_eq!(code, 1);
        assert!(text.contains("DEGRADED: OCR - optional features unavailable."));
    }

    #[test]
    fn the_checks_that_need_no_screen_pass_here() {
        for f in [
            theme,
            scripts,
            converter,
            starters,
            image_match,
            legal,
            updater,
        ] {
            assert!(f().is_ok(), "{:?}", f());
        }
        assert!(crash_reports().is_ok(), "{:?}", crash_reports());
    }
}
