// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place the app touches the data folder: loading the settings and
//! the last script at start-up, writing the settings back (debounced, so a
//! dragged slider does not write sixty times a second), saving the open
//! script, the recovery copy of an unsaved canvas, the first-launch
//! conversion of 2.x scripts and the starters of an empty library.
//!
//! Every function that reads or writes takes the data folder as a
//! parameter, so tests point it at a temporary folder. `App.data` is `None`
//! in tests and screenshot runs; the frame tick then writes nothing.

use crate::app::{App, file_stem};
use crate::ui::overlay::{Confirm, ConfirmAction, Leave, Overlay};
use macronaut_core::library::{self, convert_folder, save_atomic, scale_regions};
use macronaut_core::script::Script;
use macronaut_shell::paths::DataDir;
use macronaut_shell::recovery::{self, Autosaver};
use macronaut_shell::settings::Settings;
use std::path::{Path, PathBuf};

/// How long the settings must stay unchanged before they are written.
pub const SETTINGS_DEBOUNCE_S: f64 = 0.5;
/// The name of the folder, inside the data folder, that keeps the 2.x
/// originals of converted scripts.
pub const BACKUP_DIR_NAME: &str = "scripts-2.x-originals";
/// The name an unsaved, never-named script carries.
pub const UNTITLED: &str = "Untitled";

/// The scale of the primary monitor, physical pixels per logical pixel.
/// Scripts written by 2.x stored screen regions in logical pixels; the
/// conversion multiplies them by this so they land on the same place.
/// It is the main monitor's scale on a real launch and 1.0 in tests and
/// screenshot runs, which never ask the system.
pub fn primary_scale() -> f64 {
    crate::outside::primary_scale()
}

/// Seconds on a clock that only moves forward, shared by everything that
/// feeds or reads the live statistics.
pub fn mono_now() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

/// What the store remembers between frames.
#[derive(Debug, Default)]
pub struct Store {
    /// The settings as last written (or loaded); `None` before the first
    /// load, which makes the first tick a write.
    saved: Option<Settings>,
    /// A change not yet written and when it was last seen to move.
    pending: Option<(Settings, f64)>,
    /// How many times the settings file was written (for tests).
    pub(crate) writes: u32,
    /// The 20 s recovery writer.
    autosaver: Autosaver,
    /// When the recovery copy was last considered.
    autosave_at: Option<f64>,
    /// The user answered the unsaved-changes question on quit.
    pub(crate) quit_confirmed: bool,
    /// The script the recovery question offers back.
    pub(crate) recovered: Option<Script>,
    /// A line to show once the window is up.
    pending_toast: Option<String>,
    /// The "above other windows" state last sent to the window.
    on_top: Option<bool>,
}

/// The settings file's view of the app's own fields: the auto-clicker, the
/// playback speed, the theme, the Start / Stop hotkey and the drawer.
pub fn settings_from_app(app: &mut App) {
    let s = &mut app.settings;
    let c = &app.clicker;
    s.max_speed = c.max_speed;
    s.interval_ms = c.interval_ms as i64;
    s.button = c.button.clone();
    s.human_mode = c.human_mode;
    s.limit_mode = c.limit_mode.clone();
    // The count is only meaningful in count mode; leaving it alone
    // otherwise keeps the file as the user left it.
    if c.limit_mode == "count" {
        s.limit_count = c.limit_count as i64;
    }
    s.fixed_x = c.fixed_x;
    s.fixed_y = c.fixed_y;
    s.seq_speed = app.speed;
    if s.theme != app.theme {
        s.theme = app.theme.clone();
        s.theme_chosen = true;
    }
    s.start_stop_hotkey = app.hotkey.clone();
    s.last_face = if app.ui.drawer_open {
        "basic"
    } else {
        "advanced"
    }
    .into();
    s.compact_clicker = app.ui.fold.folded;
    s.autoclicker_seen |= app.ui.drawer_open;
    s.panel_intro_done |= app.ui.drawer_open;
}

/// Where the window was last: `[x, y, w, h]` in physical pixels, or `None`
/// when no place was ever saved (2.3.7 wrote -1, -1 for that).
pub fn saved_place(s: &Settings) -> Option<[i32; 4]> {
    let n = |v: i64| i32::try_from(v).ok();
    let place = [
        n(s.advanced_x)?,
        n(s.advanced_y)?,
        n(s.advanced_w)?,
        n(s.advanced_h)?,
    ];
    let unset = place[0] == -1 && place[1] == -1;
    (!unset && place[2] > 0 && place[3] > 0).then_some(place)
}

/// Where the window opens, in the workspace coordinates of
/// [`saved_place`] and `restore_place` (screen coordinates less the
/// primary work area's top-left, which a taskbar at the top or left
/// moves): the saved place while some monitor shows it; otherwise (a
/// first launch, or a place on a monitor that is gone) centred on the
/// primary monitor's work area `work` (screen coordinates) at `size`, cut
/// down to fit it. `None` leaves the window where Windows put it.
pub fn start_place(
    saved: Option<[i32; 4]>,
    on_a_monitor: impl Fn([i32; 4]) -> bool,
    work: Option<[i32; 4]>,
    size: Option<[i32; 2]>,
) -> Option<[i32; 4]> {
    let [wx, wy, ww, wh] = work.unwrap_or([0, 0, 0, 0]);
    if let Some(place) = saved.filter(|[x, y, w, h]| on_a_monitor([x + wx, y + wy, *w, *h])) {
        return Some(place);
    }
    if ww <= 0 || wh <= 0 {
        return None;
    }
    let [w, h] = size.filter(|s| s[0] > 0 && s[1] > 0)?;
    let (w, h) = (w.min(ww), h.min(wh));
    Some([(ww - w) / 2, (wh - h) / 2, w, h])
}

/// Keeps the window's place in the settings, to restore at the next start
/// (the settings write follows on its own).
pub fn note_place(s: &mut Settings, place: [i32; 4]) {
    let [x, y, w, h] = place.map(i64::from);
    (s.advanced_x, s.advanced_y, s.advanced_w, s.advanced_h) = (x, y, w, h);
}

/// The app's own fields from the settings, as at start-up. A user whose
/// last face in 2.3.7 was Basic finds the auto-clicker drawer open.
pub fn app_from_settings(app: &mut App) {
    let s = &app.settings;
    let c = &mut app.clicker;
    c.max_speed = s.max_speed;
    c.interval_ms = s.interval_ms.max(0) as u64;
    c.button = if s.button == "right" { "right" } else { "left" }.into();
    c.human_mode = s.human_mode;
    c.limit_mode = if s.limit_mode == "count" {
        "count"
    } else {
        "infinite"
    }
    .into();
    if c.limit_mode == "count" {
        c.limit_count = s.limit_count.max(1) as u64;
    }
    c.fixed_x = s.fixed_x;
    c.fixed_y = s.fixed_y;
    app.speed = s.seq_speed.clamp(0.1, 50.0);
    app.theme = s.theme.clone();
    app.hotkey = if s.start_stop_hotkey.trim().is_empty() {
        "f8".into()
    } else {
        s.start_stop_hotkey.clone()
    };
    // The first start of this version, fresh or upgraded, opens with the
    // panel collapsed and its button shimmering, whatever the file says;
    // after one open the app remembers how it was left.
    let intro = !s.panel_intro_done;
    app.ui.drawer_open = !intro && s.last_face == "basic";
    let folded = !intro && s.compact_clicker;
    // Closed folded, opened folded: the panel is the auto-clicker drawer,
    // so the hotkey starts the auto-clicker.
    app.ui.fold = crate::ui::compact::Fold::at_start(folded);
    if folded {
        app.ui.fold.drawer_before = app.ui.drawer_open;
        app.ui.drawer_open = true;
    }
}

/// Once per copy: the library keeps the user's own scripts and the two
/// current starters. Every Star Macronaut and each unedited 2.x starter
/// moves to the library's `_archief` (never deleted; an edited 2.x starter
/// stays), Auto-clicker or Idle movement is added back when missing, and
/// when the app would reopen a moved script it opens on the empty canvas.
fn retire_old_starters(app: &mut App, data: &DataDir) {
    if app.settings.old_starters_retired {
        return;
    }
    app.settings.old_starters_retired = true;
    let dir = data.scripts_dir();
    let moved = macronaut_core::starters::retire_old_starters(&dir, Some(&backup_dir(data)));
    let key = |p: &str| p.replace('/', "\\").to_lowercase();
    for (from, to) in &moved {
        tracing::info!(to = %to.display(), "a retired starter was put away");
        if key(&app.settings.last_sequence_path) == key(&from.to_string_lossy()) {
            app.settings.last_sequence_path.clear();
        }
    }
    let added = macronaut_core::starters::add_missing(&dir);
    if !added.is_empty() {
        tracing::info!(?added, "current starters added back");
    }
}

/// Everything at start-up, in order: settings, the conversion of 2.x
/// scripts, the starters of an empty library, the retired starters put
/// away once, the last script, and the recovery question when the last session
/// ended with unsaved work.
pub fn load(app: &mut App, data: &DataDir) {
    data.ensure();
    app.settings = Settings::load(&data.settings_file());
    app.store.saved = Some(app.settings.clone());
    app_from_settings(app);
    app.stats = macronaut_shell::stats::StatsManager::open(data.sessions_file());

    let report = convert_folder(&data.scripts_dir(), &backup_dir(data), primary_scale());
    for (name, why) in &report.failed {
        tracing::warn!(script = %name, reason = %why, "a 2.x script was left as it was");
    }
    if !report.converted.is_empty() {
        app.store.pending_toast = Some(conversion_toast(report.converted.len(), &backup_dir(data)));
    }
    let mut seeded = app.settings.starters_seeded;
    macronaut_core::starters::seed_once(&data.scripts_dir(), &mut seeded);
    app.settings.starters_seeded = seeded;
    retire_old_starters(app, data);

    app.script = Script::blank();
    app.saved = app.script.clone();
    app.name = UNTITLED.into();
    app.path = None;
    let last = PathBuf::from(&app.settings.last_sequence_path);
    if !app.settings.last_sequence_path.is_empty()
        && last.is_file()
        && let Err(e) = open_script(app, &last)
    {
        tracing::info!(error = %e, "the last script could not be reopened");
    }
    offer_recovery(app, data);
}

/// The toast after the first-launch conversion.
pub fn conversion_toast(count: usize, backup: &Path) -> String {
    let n = if count == 1 {
        "1 script was".to_string()
    } else {
        format!("{count} scripts were")
    };
    format!(
        "{n} updated to the new format; the originals are in {}",
        backup.display()
    )
}

/// Where the 2.x originals of converted scripts go.
pub fn backup_dir(data: &DataDir) -> PathBuf {
    data.root().join(BACKUP_DIR_NAME)
}

/// Reads the recovery copy; when it holds work that was never saved, asks
/// whether to open it again. The copy is removed whatever the answer, as
/// the question is asked once.
fn offer_recovery(app: &mut App, data: &DataDir) {
    let file = data.recovery_file();
    let payload = recovery::read(&file);
    let offer = recovery::offerable(payload.as_ref());
    recovery::clear(&file);
    if let (Some(p), Some(script)) = (payload, offer) {
        let now = macronaut_shell::platform::now_epoch();
        app.store.recovered = Some(script);
        app.open(Overlay::Confirm(Confirm {
            title: recovery::QUESTION_TITLE.into(),
            message: recovery::question(&p, now),
            yes: "Yes".into(),
            no: "No".into(),
            action: ConfirmAction::RecoverScript,
        }));
    }
}

/// Puts the script the recovery question offered on the canvas.
pub fn accept_recovery(app: &mut App) {
    if let Some(script) = app.store.recovered.take() {
        app.script = script;
        app.canvas.selected.clear();
        app.canvas.request_fit();
    }
}

/// Reads a script file the way every part of the app must: a 2.x file is
/// converted in memory with its regions scaled like the first-launch
/// conversion, so a launcher key runs the same clicks the canvas would.
pub fn read_script(path: &Path) -> Result<Script, String> {
    let (mut script, converted) = library::load(path).map_err(|e| e.to_string())?;
    if converted {
        scale_regions(&mut script, primary_scale());
    }
    Ok(script)
}

/// Opens a script file on the canvas and makes it the script the next
/// launch reopens. A 2.x file is converted in memory (its regions scaled
/// like the first-launch conversion); the file itself changes only on
/// Save.
pub fn open_script(app: &mut App, path: &Path) -> Result<(), String> {
    app.script = read_script(path)?;
    app.saved = app.script.clone();
    app.dirty = false;
    app.path = Some(path.to_path_buf());
    app.name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| UNTITLED.into());
    app.canvas.selected.clear();
    app.canvas.request_fit();
    app.settings.last_sequence_path = path.display().to_string();
    Ok(())
}

/// Where Save writes: the script's own file while its name still matches
/// it, else `<scripts>\<name>.json`, made unique so it never replaces
/// another script. Renaming the script in the title bar and saving is
/// therefore "save as a new name": the file it came from stays as it was.
pub fn save_target(app: &App, data: &DataDir) -> PathBuf {
    let stem = file_stem(&app.name);
    if let Some(p) = &app.path
        && p.file_stem().is_some_and(|s| s.to_string_lossy() == stem)
    {
        return p.clone();
    }
    let dir = data.scripts_dir();
    unique_path(&dir, &stem, |p| Some(p) == app.path.as_deref())
}

/// `<dir>\<stem>.json`, or `<stem> (2).json`, `(3)`, ... when taken.
/// `mine` says whether an existing file is the caller's own, which may be
/// written over.
pub fn unique_path(dir: &Path, stem: &str, mine: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(format!("{stem}.json"));
    if !first.exists() || mine(&first) {
        return first;
    }
    (2u32..)
        .map(|k| dir.join(format!("{stem} ({k}).json")))
        .find(|p| !p.exists() || mine(p))
        .unwrap_or(first)
}

/// Saves the open script (see [`save_target`]) and reports it as a toast.
/// With no data folder (tests, screenshots) it says so and writes nothing.
pub fn save(app: &mut App, now: f64) -> bool {
    let Some(data) = app.data.clone() else {
        app.ui
            .toasts
            .push("Nothing was saved: there is no data folder", now);
        return false;
    };
    save_in(app, &data, now)
}

/// [`save`] into an explicit data folder.
pub fn save_in(app: &mut App, data: &DataDir, now: f64) -> bool {
    let path = save_target(app, data);
    match save_atomic(&path, &app.script) {
        Ok(()) => {
            app.saved = app.script.clone();
            app.dirty = false;
            if let Some(stem) = path.file_stem() {
                app.name = stem.to_string_lossy().into_owned();
            }
            app.settings.last_sequence_path = path.display().to_string();
            app.path = Some(path);
            app.store.autosaver.retire(&data.recovery_file());
            app.ui.toasts.push("Saved", now);
            true
        }
        Err(e) => {
            let file = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            app.ui.toasts.push(
                &format!("Couldn't save to {file}: {e}. Your script is still open here."),
                now,
            );
            false
        }
    }
}

/// The settings written now, whatever the debounce says.
pub fn flush_settings(app: &mut App, data: &DataDir) {
    settings_from_app(app);
    write_settings(app, data);
}

fn write_settings(app: &mut App, data: &DataDir) {
    if let Err(e) = app.settings.save(&data.settings_file()) {
        tracing::warn!(error = %e, "could not save settings.json");
    }
    app.store.writes += 1;
    app.store.saved = Some(app.settings.clone());
    app.store.pending = None;
}

/// Writes the settings once they have stood still for
/// [`SETTINGS_DEBOUNCE_S`]. Returns how long until the next write is due,
/// so the caller can ask for a repaint then; `None` when nothing waits.
pub fn tick_settings(app: &mut App, data: Option<&DataDir>, now: f64) -> Option<f64> {
    settings_from_app(app);
    if app.store.saved.as_ref() == Some(&app.settings) {
        app.store.pending = None;
        return None;
    }
    let moved = app
        .store
        .pending
        .as_ref()
        .is_none_or(|(s, _)| *s != app.settings);
    if moved {
        app.store.pending = Some((app.settings.clone(), now));
        return Some(SETTINGS_DEBOUNCE_S);
    }
    let since = app.store.pending.as_ref().map_or(0.0, |(_, t)| now - t);
    if since < SETTINGS_DEBOUNCE_S {
        return Some(SETTINGS_DEBOUNCE_S - since);
    }
    match data {
        Some(d) => write_settings(app, d),
        None => {
            app.store.saved = Some(app.settings.clone());
            app.store.pending = None;
        }
    }
    None
}

/// Writes the recovery copy every 20 s while the canvas has unsaved work.
pub fn tick_recovery(app: &mut App, data: &DataDir, now: f64) {
    let due = app
        .store
        .autosave_at
        .is_none_or(|t| now - t >= recovery::AUTOSAVE_INTERVAL.as_secs_f64());
    if !due || !app.dirty {
        return;
    }
    app.store.autosave_at = Some(now);
    if let Ok(flow) = serde_json::to_value(&app.script) {
        let source = app
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        app.store.autosaver.tick(
            &data.recovery_file(),
            &flow,
            &source,
            macronaut_shell::platform::now_epoch(),
        );
    }
}

/// Once per frame: the waiting toast, the settings write, the recovery
/// copy, "above other windows", and the unsaved-changes guard on close.
pub fn on_frame(app: &mut App, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    if let Some(text) = app.store.pending_toast.take() {
        app.ui.toasts.push(&text, now);
    }
    let data = app.data.clone();
    if let Some(wait) = tick_settings(app, data.as_ref(), now) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.01)));
    }
    if let Some(d) = &data {
        tick_recovery(app, d, now);
    }
    if app.store.on_top != Some(app.settings.always_on_top) {
        app.store.on_top = Some(app.settings.always_on_top);
        let level = if app.settings.always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
    }
    if ctx.input(|i| i.viewport().close_requested()) {
        on_close(app, ctx);
    }
}

/// The window is asked to close: with unsaved changes and no answer yet,
/// the close is cancelled and the question asked; otherwise the settings
/// are written and the recovery copy, now pointless, removed.
fn on_close(app: &mut App, ctx: &egui::Context) {
    let guard = app.shot.is_none() && app.dirty && !app.store.quit_confirmed;
    if guard {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        app.open(Overlay::Unsaved(Leave::Quit));
        return;
    }
    if let Some(d) = app.data.clone() {
        flush_settings(app, &d);
        app.store.autosaver.retire(&d.recovery_file());
    }
}

/// Puts a merged script on the canvas as a new, unsaved script.
pub fn put_merged(app: &mut App, script: Script) {
    app.script = script;
    app.saved = Script::blank();
    app.path = None;
    app.name = "Merged script".into();
    app.canvas.selected.clear();
    app.canvas.request_fit();
}

/// Carries out what the unsaved-changes question was asked for, after
/// Save or Discard.
pub fn leave(app: &mut App, ctx: &egui::Context, leave: &Leave) {
    match leave {
        Leave::Quit => {
            app.store.quit_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        Leave::Open(path) => {
            let now = ctx.input(|i| i.time);
            if let Err(e) = open_script(app, path) {
                app.ui.toasts.push(&e, now);
            }
        }
        Leave::Merged(script) => put_merged(app, script.as_ref().clone()),
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
pub(crate) mod tests;
