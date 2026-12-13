// SPDX-License-Identifier: GPL-3.0-or-later
//! The application state: the open script, the auto-clicker's settings, what
//! is running, and the state of the window around them. Drawing lives in
//! `ui`; this file holds what the drawing reads and changes.

use crate::canvas::Canvas;
use crate::theme::Design;
use crate::ui::overlay::Overlay;
use crate::ui::toast::Toasts;
use macronaut_core::script::Script;
use macronaut_shell::paths::DataDir;
use macronaut_shell::settings::Settings;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

/// The auto-clicker's settings, the controls of 2.3.7's Basic face. Field
/// names are the `settings.json` keys the Basic face read and wrote, so a
/// loader can map them one to one.
#[derive(Clone, Debug, PartialEq)]
pub struct ClickerSettings {
    /// Click as fast as the machine can; the interval is kept, not cleared.
    pub max_speed: bool,
    /// The click interval in milliseconds (the h, m, s and ms fields).
    pub interval_ms: u64,
    /// `"left"` or `"right"`.
    pub button: String,
    /// Jitter the cursor so the movement is not machine-perfect.
    pub human_mode: bool,
    /// `"infinite"` (until stopped) or `"count"`.
    pub limit_mode: String,
    /// How many clicks when `limit_mode` is `"count"`.
    pub limit_count: u64,
    /// Click at a picked spot instead of the cursor (`use_fixed` in the
    /// auto-click data the face built; not stored in `settings.json`).
    pub use_fixed: bool,
    /// The picked spot, in screen pixels.
    pub fixed_x: i64,
    /// The picked spot, in screen pixels.
    pub fixed_y: i64,
    /// Stop after this many seconds; 0 is "Never" (`stop_after_secs`, not
    /// stored: the face always opened on Never).
    pub stop_after_secs: u64,
}

impl Default for ClickerSettings {
    fn default() -> Self {
        ClickerSettings {
            max_speed: false,
            interval_ms: 1000,
            button: "left".into(),
            human_mode: true,
            limit_mode: "infinite".into(),
            // The face showed 10 in the repeat field until the user chose a
            // count; the stored 100 was only read in count mode.
            limit_count: 10,
            use_fixed: false,
            fixed_x: 0,
            fixed_y: 0,
            stop_after_secs: 0,
        }
    }
}

/// The interval split into the face's four fields: hours (at most 23, as
/// the field allows), minutes, seconds, milliseconds.
pub fn split_interval(ms: u64) -> [u64; 4] {
    let h = (ms / 3_600_000).min(23);
    let rest = ms - h * 3_600_000;
    let rest = rest.min(59 * 60_000 + 59 * 1000 + 999);
    [h, rest / 60_000, rest % 60_000 / 1000, rest % 1000]
}

/// The four fields joined back into milliseconds.
pub fn join_interval(parts: [u64; 4]) -> u64 {
    parts[0] * 3_600_000 + parts[1] * 60_000 + parts[2] * 1000 + parts[3]
}

impl ClickerSettings {
    /// The interval a run uses; `None` means as fast as possible. An
    /// all-zero interval counts as Max speed, as in 2.3.7, so it can never
    /// fall through to a sleep floor.
    pub fn effective_interval_ms(&self) -> Option<u64> {
        if self.max_speed || self.interval_ms == 0 {
            None
        } else {
            Some(self.interval_ms)
        }
    }

    /// Clicks per second at this interval; `None` at max speed.
    pub fn clicks_per_second(&self) -> Option<f64> {
        self.effective_interval_ms().map(|ms| 1000.0 / ms as f64)
    }

    /// How many clicks before the run stops by itself; 0 is until stopped.
    pub fn click_limit(&self) -> u64 {
        if self.limit_mode == "count" {
            self.limit_count.max(1)
        } else {
            0
        }
    }

    /// Whether "Right" is chosen.
    pub fn right_button(&self) -> bool {
        self.button == "right"
    }
}

/// What a start runs: the open script, or the auto-clicker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunTarget {
    /// The script on the canvas.
    Script,
    /// The auto-clicker of the drawer.
    Clicker,
}

/// What the app is doing right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RunState {
    /// Nothing runs.
    Idle,
    /// Counting down before a start (`start_delay_seconds`).
    Countdown {
        /// Whole seconds left on the countdown.
        left_s: u32,
    },
    /// A run is going.
    Running {
        /// Clicks made so far (the auto-clicker's live count).
        clicks: u64,
        /// When it started.
        started: Instant,
    },
    /// Live input is being recorded into the script.
    Recording,
}

/// The run state and what it applies to. The methods change the state;
/// `runner::pump` launches the thread a start asks for (it needs the script
/// and the settings) and reports clicks back through `RunState::Running`.
#[derive(Debug)]
pub struct Run {
    /// The current state.
    pub state: RunState,
    /// What the current or last run was for.
    pub target: RunTarget,
    /// Seconds to count down before a start (0 starts at once).
    pub start_delay_s: u32,
    countdown_from: Option<Instant>,
    /// The run's thread, while it goes and until its last report is read.
    pub(crate) handle: Option<crate::runner::RunHandle>,
    /// A start the next `runner::pump` launches.
    pub(crate) launch: bool,
    /// A script a launcher key started: the next launch runs it instead of
    /// the open one.
    pub launch_script: Option<Script>,
    /// Set by the run while the auto-clicker skips clicks over Macronaut.
    pub over_self: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Default for Run {
    fn default() -> Self {
        Run {
            state: RunState::Idle,
            target: RunTarget::Script,
            start_delay_s: 0,
            countdown_from: None,
            handle: None,
            launch: false,
            launch_script: None,
            over_self: Default::default(),
        }
    }
}

impl Run {
    /// Whether anything runs or counts down (recording excluded).
    pub fn busy(&self) -> bool {
        matches!(
            self.state,
            RunState::Countdown { .. } | RunState::Running { .. }
        )
    }

    /// The auto-clicker runs but skips its clicks: the point is over
    /// Macronaut itself.
    pub fn paused_over_self(&self) -> bool {
        self.clicker_busy() && self.over_self.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether the auto-clicker is the thing running or counting down.
    pub fn clicker_busy(&self) -> bool {
        self.busy() && self.target == RunTarget::Clicker
    }

    fn start(&mut self, target: RunTarget, now: Instant) {
        self.target = target;
        if self.start_delay_s > 0 {
            self.state = RunState::Countdown {
                left_s: self.start_delay_s,
            };
            self.countdown_from = Some(now);
        } else {
            self.state = RunState::Running {
                clicks: 0,
                started: now,
            };
            self.launch = true;
        }
    }

    /// Starts the open script (after the countdown, if one is set).
    pub fn start_script(&mut self) {
        self.start(RunTarget::Script, Instant::now());
    }

    /// Starts the auto-clicker (after the countdown, if one is set).
    pub fn start_clicker(&mut self) {
        self.start(RunTarget::Clicker, Instant::now());
    }

    /// Stops whatever runs, counts down or records.
    pub fn stop(&mut self) {
        self.state = RunState::Idle;
        self.countdown_from = None;
        self.launch = false;
        self.launch_script = None;
        if let Some(h) = &self.handle {
            h.request_stop();
        }
    }

    /// The Start / Stop hotkey: stops what runs; otherwise starts what the
    /// drawer says, the auto-clicker when it is open, the script when not.
    pub fn toggle(&mut self, drawer_open: bool) {
        if self.busy() || self.state == RunState::Recording {
            self.stop();
        } else if drawer_open {
            self.start_clicker();
        } else {
            self.start_script();
        }
    }

    /// Starts or stops recording.
    pub fn toggle_recording(&mut self) {
        if self.state == RunState::Recording {
            self.stop();
        } else if !self.busy() {
            self.state = RunState::Recording;
        }
    }

    /// Moves a countdown on; turns it into a run when it reaches zero.
    /// Returns true while a countdown is still going, so the caller keeps
    /// repainting.
    pub fn tick(&mut self, now: Instant) -> bool {
        let (RunState::Countdown { .. }, Some(from)) = (self.state, self.countdown_from) else {
            return false;
        };
        let gone = now.saturating_duration_since(from).as_secs() as u32;
        if gone >= self.start_delay_s {
            self.state = RunState::Running {
                clicks: 0,
                started: now,
            };
            self.countdown_from = None;
            self.launch = true;
            false
        } else {
            self.state = RunState::Countdown {
                left_s: self.start_delay_s - gone,
            };
            true
        }
    }
}

/// The state of the window around the canvas.
#[derive(Default)]
pub struct UiState {
    /// The auto-clicker drawer is open.
    pub drawer_open: bool,
    /// Compact mode: the window folded into the auto-clicker panel.
    pub fold: crate::ui::compact::Fold,
    /// Where the auto-clicker header drew the compact-mode button this
    /// frame (the tests look for it).
    pub fold_button: Option<egui::Rect>,
    /// Where compact mode drew the auto-clicker panel this frame (the
    /// tests check it never moves on screen).
    pub fold_panel: Option<egui::Rect>,
    /// Where it drew the close chevron this frame.
    pub drawer_close_button: Option<egui::Rect>,
    /// The auto-clicker's controls did not fit and scroll (the compact
    /// window's height is chosen so they never do).
    pub clicker_scrolls: bool,
    /// The run log panel is slid out.
    pub runlog_open: bool,
    /// What is open over the window.
    pub overlay: Overlay,
    /// The last overlay that was open, drawn while it slides out.
    pub overlay_last: Overlay,
    /// The script name while it is being renamed in the title bar.
    pub renaming: Option<String>,
    /// The section of the Settings & Stats drawer, as its place in
    /// `ui::settings::Section::ALL` (0 Hotkeys, the last Statistics).
    pub settings_tab: usize,
    /// The one-line messages at the bottom of the canvas.
    pub toasts: Toasts,
    /// A "Pick a spot" was asked for; the screen picker takes it from here.
    pub pick_spot_requested: bool,
    /// The Library's list, selection and search.
    pub library: crate::ui::library::LibraryState,
    /// The Settings drawer's drafts and dialogs.
    pub settings_page: crate::ui::settings::SettingsPage,
    /// Something the Settings drawer asked another part of the app to do.
    pub settings_request: Option<crate::ui::settings::SettingsRequest>,
    /// The hotkeys or launcher keys changed; the hotkey lane re-registers
    /// them and clears this.
    pub hotkeys_changed: bool,
    /// What an open editor asked of the screen; the screen picker serves it
    /// and answers through `ui::editors::fulfil`.
    pub screen_request: Option<crate::ui::editors::ScreenRequest>,
    /// The open node editor, Node settings and the quick prompts.
    pub editor: crate::ui::editors::Editors,
    /// The opening flourish; off unless `main` arms it.
    pub intro: crate::ui::intro::Intro,
    /// The open "Give feedback" box.
    pub feedback: Option<crate::ui::feedback::FeedbackBox>,
    /// Window time the pointer came onto the title bar's Feedback button,
    /// while its one-time dot still shows.
    pub feedback_hover_since: Option<f64>,
}

/// What `--screenshot` photographs.
pub struct Shot {
    /// Where the PNG goes.
    pub path: PathBuf,
    /// Frames drawn so far.
    pub frames: u32,
    /// A zoom to set on the canvas before the picture.
    pub zoom: Option<f32>,
    /// Set by the screenshot callback once the file is written.
    pub done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// The whole application.
pub struct App {
    /// The numbers and colours of `theme.toml`.
    pub design: Rc<Design>,
    /// The key of the theme in use.
    pub theme: String,
    /// The theme whose visuals egui has; differs from `theme` for one frame
    /// after a change.
    pub applied: String,
    /// The node canvas.
    pub canvas: Canvas,
    /// The open script.
    pub script: Script,
    /// The script as last saved or opened, to tell whether it changed.
    pub saved: Script,
    /// Where the open script lives; `None` until it is first saved.
    pub path: Option<PathBuf>,
    /// The script's name, as the title bar and Save use it.
    pub name: String,
    /// The script differs from what is on disk.
    pub dirty: bool,
    /// The user's settings (`settings.json`). Every part of the app reads
    /// this one object, so a change takes effect at once.
    pub settings: Settings,
    /// The data folder. `None` in tests and screenshot runs, where nothing
    /// is loaded from or saved to the user's own files.
    pub data: Option<DataDir>,
    /// The auto-clicker's settings.
    pub clicker: ClickerSettings,
    /// What runs.
    pub run: Run,
    /// Playback speed of a script (`seq_speed`), 0.1 to 50.
    pub speed: f64,
    /// The Start / Stop hotkey in settings form (`start_stop_hotkey`).
    pub hotkey: String,
    /// The state of the window around the canvas.
    pub ui: UiState,
    /// The logo in the title bar, once loaded.
    pub logo: Option<egui::TextureHandle>,
    /// A dev screenshot run.
    pub shot: Option<Shot>,
    /// What the data store remembers between frames.
    pub store: crate::store::Store,
    /// The run history and the live counters of the Stats tab.
    pub stats: macronaut_shell::stats::StatsManager,
    /// The update check as the Updates card shows it.
    pub updates: crate::ui::settings::updates::UpdateState,
    /// What runs are built from: the fakes until `main` picks the real
    /// backends, so tests and screenshots never touch real input.
    pub backend: crate::runner::Backend,
    /// The main window's handle, once `main` has the real window: its
    /// place is read from it and saved, to come back there next time.
    pub hwnd: Option<isize>,
    /// Who handed this copy out: only a copy from GitHub shows the GitHub
    /// star prompts.
    pub distributor: macronaut_shell::distributor::Distributor,
    /// The run log and what the last run left behind.
    pub live: crate::runner::Live,
    /// Start-up moments, background jobs and the way out.
    pub startup: crate::startup::Startup,
    /// Hotkeys, tray, screen overlays, match tests and the recorder.
    pub outside: crate::outside::OutsideState,
    /// Undo and redo of the open script.
    pub history: crate::history::History,
}

impl App {
    /// A fresh app showing `script` under `name`.
    pub fn new(design: Design, script: Script, name: &str) -> App {
        let theme = design.default_theme.clone();
        App {
            design: Rc::new(design),
            theme,
            applied: String::new(),
            canvas: Canvas::default(),
            saved: script.clone(),
            script,
            path: None,
            name: name.to_string(),
            dirty: false,
            settings: Settings::default(),
            data: None,
            clicker: ClickerSettings::default(),
            run: Run::default(),
            speed: 1.0,
            hotkey: "f8".into(),
            ui: UiState {
                ..Default::default()
            },
            logo: None,
            shot: None,
            store: crate::store::Store::default(),
            // No file until the data folder is known; `store::load` opens
            // the real one.
            stats: macronaut_shell::stats::StatsManager::open(PathBuf::new()),
            updates: Default::default(),
            backend: crate::runner::Backend::default(),
            hwnd: None,
            distributor: macronaut_shell::distributor::Distributor::default(),
            live: crate::runner::Live::default(),
            startup: crate::startup::Startup::default(),
            outside: crate::outside::OutsideState::default(),
            history: crate::history::History::default(),
        }
    }

    /// The Start / Stop hotkey as the face shows it ("F8").
    pub fn hotkey_label(&self) -> String {
        fmt_hotkey(&self.hotkey)
    }

    /// Opens an overlay over the window.
    pub fn open(&mut self, overlay: Overlay) {
        if overlay != Overlay::None {
            self.ui.overlay_last = overlay.clone();
        }
        self.ui.overlay = overlay;
    }

    /// Replaces the canvas with an empty script.
    pub fn clear_script(&mut self) {
        self.script = crate::canvas::edit::cleared();
        self.canvas.selected.clear();
        self.canvas.request_fit();
    }

    /// Saves the script (see `store::save`) and reports the result as a
    /// toast.
    pub fn save(&mut self, now: f64) {
        crate::store::save(self, now);
    }
}

impl eframe::App for App {
    /// Runs also while the window is hidden or minimised, so global
    /// hotkeys and the tray keep working.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::startup::take_show(self, ctx);
        crate::outside::logic(self, ctx);
        if let Some(place) = self.hwnd.and_then(macronaut_win::desktop::window_place) {
            crate::store::note_place(&mut self.settings, place);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        crate::shot::step(self, ui.ctx());
        crate::ui::draw(self, ui);
    }

    /// Every way out ends here (see `startup::shutdown`): the run stops
    /// first, so the keys and buttons it holds are let go before the
    /// process ends.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::startup::shutdown::finish(self);
    }

    /// Transparent, so the window's rounded corners show what is behind it.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

/// A script name made safe as a Windows file name.
pub fn file_stem(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']).to_string();
    if cleaned.is_empty() {
        "script".into()
    } else {
        cleaned
    }
}

/// A hotkey in settings form ("ctrl+shift+a") as the app shows it
/// ("Ctrl+Shift+A"): each part capitalised, joined with "+".
pub fn fmt_hotkey(key: &str) -> String {
    key.split('+')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => f.to_uppercase().chain(c).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// A count with a no-break space between thousands ("1 284"), as the
/// chip shows it.
pub fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interval_splits_into_the_four_fields_and_back() {
        assert_eq!(split_interval(1000), [0, 0, 1, 0]);
        assert_eq!(split_interval(3_723_004), [1, 2, 3, 4]);
        assert_eq!(join_interval([1, 2, 3, 4]), 3_723_004);
        assert_eq!(split_interval(100), [0, 0, 0, 100]);
        // Hours stop at 23, as the field does; the rest still fits.
        assert_eq!(split_interval(30 * 3_600_000), [23, 59, 59, 999]);
        for ms in [0, 1, 999, 1000, 59_999, 86_399_999] {
            assert_eq!(join_interval(split_interval(ms)), ms);
        }
    }

    #[test]
    fn a_zero_interval_runs_at_max_speed() {
        let mut s = ClickerSettings::default();
        assert_eq!(s.effective_interval_ms(), Some(1000));
        assert_eq!(s.clicks_per_second(), Some(1.0));
        s.interval_ms = 0;
        assert_eq!(s.effective_interval_ms(), None);
        s.interval_ms = 250;
        s.max_speed = true;
        assert_eq!(s.effective_interval_ms(), None);
        s.max_speed = false;
        assert_eq!(s.clicks_per_second(), Some(4.0));
    }

    #[test]
    fn the_click_limit_follows_the_repeat_choice() {
        let mut s = ClickerSettings::default();
        assert_eq!(s.click_limit(), 0);
        s.limit_mode = "count".into();
        assert_eq!(s.click_limit(), 10);
        s.limit_count = 0;
        assert_eq!(s.click_limit(), 1);
    }

    #[test]
    fn the_hotkey_follows_the_drawer() {
        let mut r = Run::default();
        r.toggle(true);
        assert!(r.clicker_busy());
        r.toggle(true);
        assert_eq!(r.state, RunState::Idle);
        r.toggle(false);
        assert!(r.busy() && r.target == RunTarget::Script);
        r.toggle(true);
        assert_eq!(r.state, RunState::Idle);
    }

    #[test]
    fn a_countdown_turns_into_a_run() {
        let mut r = Run {
            start_delay_s: 3,
            ..Default::default()
        };
        let t0 = Instant::now();
        r.start(RunTarget::Clicker, t0);
        assert_eq!(r.state, RunState::Countdown { left_s: 3 });
        assert!(r.tick(t0 + std::time::Duration::from_millis(1500)));
        assert_eq!(r.state, RunState::Countdown { left_s: 2 });
        assert!(!r.tick(t0 + std::time::Duration::from_secs(3)));
        assert!(matches!(r.state, RunState::Running { clicks: 0, .. }));
    }

    #[test]
    fn recording_cannot_start_over_a_run() {
        let mut r = Run::default();
        r.start_script();
        r.toggle_recording();
        assert!(r.busy());
        r.stop();
        r.toggle_recording();
        assert_eq!(r.state, RunState::Recording);
        r.toggle(false);
        assert_eq!(r.state, RunState::Idle);
    }

    #[test]
    fn hotkeys_and_counts_read_like_2_3_7() {
        assert_eq!(fmt_hotkey("f8"), "F8");
        assert_eq!(fmt_hotkey("ctrl+shift+a"), "Ctrl+Shift+A");
        assert_eq!(group_thousands(1284), "1\u{a0}284");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1_000_000), "1\u{a0}000\u{a0}000");
    }

    #[test]
    fn file_names_are_made_safe() {
        assert_eq!(file_stem("my: script?"), "my_ script_");
        assert_eq!(file_stem("  "), "script");
        assert_eq!(file_stem("ends with dot."), "ends with dot");
    }
}
