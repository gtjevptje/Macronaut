// SPDX-License-Identifier: GPL-3.0-or-later
//! What this start of the exe is, decided from the command line before
//! anything else happens, and which data folder a normal start uses.
//!
//! Precedence: `--apply-update` anywhere wins over
//! everything, then `--selftest`, then a window. Only a window start reads
//! the development flags (`--screenshot`, `--state`, `--theme`, `--zoom`,
//! `--size`, `--data-dir`); anything unknown is ignored and the app starts.

use crate::shot::ShotState;
use macronaut_shell::cli::{self, ApplyArgError, ApplyArgs, Launch};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The folder that, beside the exe, makes a copy portable: its data stays
/// there instead of in the user's profile (how trial builds are kept away
/// from the real scripts and settings).
pub const PORTABLE_DIR_NAME: &str = "MacronautData";

/// What this start does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// `--apply-update`: replace the old exe with the
    /// downloaded one and start it, and nothing else.
    ApplyUpdate(Result<ApplyArgs, ApplyArgError>),
    /// `--selftest`: the headless checks.
    SelfTest,
    /// A window: the app, or a development screenshot.
    Window(WindowArgs),
}

/// The flags a window start reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowArgs {
    /// `--screenshot <file>`: draw, save the window as a PNG, quit.
    pub screenshot: Option<PathBuf>,
    /// `--theme <key>`: open on this theme.
    pub theme: Option<String>,
    /// `--zoom <f>`: the canvas zoom for the screenshot.
    pub zoom: Option<f32>,
    /// `--state <name>`: which state of the window to photograph.
    pub state: ShotState,
    /// `--data-dir <path>`: use this data folder.
    pub data_dir: Option<PathBuf>,
    /// `--size <w>x<h>`: the screenshot window's inner size.
    pub size: Option<[f32; 2]>,
}

/// `"900x560"` as `[900.0, 560.0]`; `None` for anything else.
pub fn parse_size(text: &str) -> Option<[f32; 2]> {
    let (w, h) = text.split_once(['x', 'X'])?;
    let (w, h): (f32, f32) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w >= 1.0 && h >= 1.0).then_some([w, h])
}

impl WindowArgs {
    /// A screenshot run: no data folder, no single-instance lock, no crash
    /// session, no network.
    pub fn is_screenshot(&self) -> bool {
        self.screenshot.is_some()
    }
}

/// The argument right after `flag`, when there is one.
fn value<'a>(args: &'a [OsString], flag: &str) -> Option<&'a OsStr> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1)
        .map(OsString::as_os_str)
        .filter(|v| !v.is_empty())
}

/// Sorts the whole command line (program name included).
pub fn parse(args: &[OsString]) -> Action {
    match cli::parse(args) {
        Launch::ApplyUpdate(r) => Action::ApplyUpdate(r),
        Launch::SelfTest => Action::SelfTest,
        Launch::Gui => {
            let text = |flag: &str| value(args, flag).map(|v| v.to_string_lossy().into_owned());
            Action::Window(WindowArgs {
                screenshot: value(args, "--screenshot").map(PathBuf::from),
                theme: text("--theme"),
                zoom: text("--zoom").and_then(|z| z.parse().ok()),
                state: text("--state")
                    .and_then(|s| ShotState::from_name(&s))
                    .unwrap_or_default(),
                data_dir: value(args, "--data-dir").map(PathBuf::from),
                size: text("--size").and_then(|s| parse_size(&s)),
            })
        }
    }
}

/// Where a normal start keeps its data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataChoice {
    /// `--data-dir <path>`.
    Explicit(PathBuf),
    /// `MacronautData` beside the exe: a portable copy.
    Portable(PathBuf),
    /// `%USERPROFILE%\.macronaut` (with the one-time copy of the legacy
    /// folder), found from the environment, never a known-folder API.
    Home(PathBuf),
    /// No home directory could be found at all.
    Nowhere,
}

/// The data folder of a normal start: `--data-dir` when given; else a
/// `MacronautData` folder beside `exe`; else the home folder's
/// `.macronaut`. `is_dir` and `home` are passed in so a test can answer.
pub fn choose_data_dir(
    flag: Option<&Path>,
    exe: Option<&Path>,
    is_dir: impl Fn(&Path) -> bool,
    home: Option<PathBuf>,
) -> DataChoice {
    if let Some(p) = flag {
        return DataChoice::Explicit(p.to_path_buf());
    }
    if let Some(beside) = exe
        .and_then(Path::parent)
        .map(|d| d.join(PORTABLE_DIR_NAME))
        .filter(|d| is_dir(d))
    {
        return DataChoice::Portable(beside);
    }
    match home {
        Some(h) => DataChoice::Home(h),
        None => DataChoice::Nowhere,
    }
}

/// Opens the chosen folder the way the app expects it: created, and for
/// the home folder the legacy copy made first. `None` for
/// [`DataChoice::Nowhere`].
pub fn open_data_dir(choice: &DataChoice) -> Option<macronaut_shell::paths::DataDir> {
    use macronaut_shell::paths::DataDir;
    match choice {
        DataChoice::Explicit(p) | DataChoice::Portable(p) => {
            let d = DataDir::at(p);
            d.ensure();
            Some(d)
        }
        DataChoice::Home(h) => Some(DataDir::open_in_home(h)),
        DataChoice::Nowhere => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &[&str]) -> Vec<OsString> {
        std::iter::once("Macronaut.exe")
            .chain(s.iter().copied())
            .map(OsString::from)
            .collect()
    }

    #[test]
    fn apply_mode_wins_over_every_other_flag_wherever_it_stands() {
        let a = parse(&argv(&[
            "--screenshot",
            "x.png",
            "--selftest",
            "--data-dir",
            "d",
            "--target",
            r"C:\Program Files\M\Macronaut.exe",
            "--pid",
            "77",
            "--relaunch",
            "--apply-update",
        ]));
        assert_eq!(
            a,
            Action::ApplyUpdate(Ok(ApplyArgs {
                target: PathBuf::from(r"C:\Program Files\M\Macronaut.exe"),
                pid: 77,
                relaunch: true,
            }))
        );
        let Action::ApplyUpdate(Err(e)) = parse(&argv(&["--apply-update", "--pid", "3"])) else {
            panic!("a bad apply line is still apply mode")
        };
        assert_eq!(e.exit_code(), 2);
    }

    #[test]
    fn selftest_comes_second_and_ignores_the_window_flags() {
        assert_eq!(
            parse(&argv(&["--theme", "ember", "--selftest"])),
            Action::SelfTest
        );
    }

    #[test]
    fn a_window_start_reads_every_development_flag() {
        let Action::Window(w) = parse(&argv(&[
            "--screenshot",
            "out.png",
            "--theme",
            "ember",
            "--zoom",
            "0.8",
            "--state",
            "clicker",
            "--data-dir",
            r"C:\trial data",
            "--size",
            "900x560",
        ])) else {
            panic!("a window start")
        };
        assert_eq!(w.screenshot, Some(PathBuf::from("out.png")));
        assert_eq!(w.theme.as_deref(), Some("ember"));
        assert_eq!(w.zoom, Some(0.8));
        assert_eq!(w.state, ShotState::Clicker);
        assert_eq!(w.data_dir, Some(PathBuf::from(r"C:\trial data")));
        assert_eq!(w.size, Some([900.0, 560.0]));
        assert!(w.is_screenshot());
    }

    #[test]
    fn unknown_flags_and_values_start_the_app_as_usual() {
        for line in [
            vec![],
            vec!["--version"],
            vec!["--identify", "--state", "nonsense"],
            vec!["--zoom", "big"],
            vec!["--data-dir"],
            vec!["--size", "wide"],
            vec!["--size", "0x380"],
        ] {
            assert_eq!(
                parse(&argv(&line)),
                Action::Window(WindowArgs::default()),
                "{line:?}"
            );
        }
    }

    #[test]
    fn the_data_folder_is_the_flag_then_a_portable_folder_then_home() {
        let exe = Path::new(r"C:\Trial\Macronaut.exe");
        let home = Some(PathBuf::from(r"C:\Users\me"));
        let portable = PathBuf::from(r"C:\Trial\MacronautData");
        let yes = |p: &Path| p == portable;
        let no = |_: &Path| false;
        assert_eq!(
            choose_data_dir(Some(Path::new("D:\\x")), Some(exe), yes, home.clone()),
            DataChoice::Explicit(PathBuf::from("D:\\x"))
        );
        assert_eq!(
            choose_data_dir(None, Some(exe), yes, home.clone()),
            DataChoice::Portable(portable.clone())
        );
        assert_eq!(
            choose_data_dir(None, Some(exe), no, home.clone()),
            DataChoice::Home(PathBuf::from(r"C:\Users\me"))
        );
        assert_eq!(choose_data_dir(None, None, yes, None), DataChoice::Nowhere);
    }

    #[test]
    fn a_portable_folder_is_opened_where_it_is() {
        let root = std::env::temp_dir().join(format!("mn-portable-{}", std::process::id()));
        let dir = root.join(PORTABLE_DIR_NAME);
        let d = open_data_dir(&DataChoice::Portable(dir.clone())).unwrap();
        assert_eq!(d.root(), dir.as_path());
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(open_data_dir(&DataChoice::Nowhere), None);
    }
}
