// SPDX-License-Identifier: GPL-3.0-or-later
//! The live engine: one action node at a time, against `Input`, `Screen` and
//! `Clock`, step for step as Macronaut 2.3.7 ran them.
//!
//! Two rules run through every method here:
//! - Stop is never a failure. A run stopped in the middle of any step returns
//!   `Ok(true)` so the interpreter's failure routing (retry, error port,
//!   abort) never fires because the user pressed Stop.
//! - Whatever goes down comes back up: modifiers, a Tap's keys, a Hold
//!   click's button and a drag's button are released on every path out,
//!   errors and Stop included.

use crate::keys::parse_key;
use crate::live::{LiveSpeed, clamp_to_region, type_rate};
use crate::traits::{Clock, Frame, Input, InputError, Screen, TypeOpts};
use macronaut_core::exec::Executor;
use macronaut_core::motion::{
    self, DRAG_SETTLE_MS, Jitter, MAX_SCROLL_NPS, TRAVEL_SNAP_PX, XorShift, drag_duration_ms,
    drag_path, travel_duration_ms, travel_path, travel_within,
};
use macronaut_core::script::title_names;
use macronaut_core::script::{
    AutoClick, Button, Click, ClickType, Condition, DetectImage, DetectPixel, DetectText, Drag,
    ImageTarget, Key, KeyMode, KeyPositions, Kind, Modifier, Node, PixelTarget, Scroll, SendAs,
    Test, TextTarget, ThenClick, TypeText, WindowTarget,
};
use macronaut_core::value::Value;
use macronaut_core::vars::{Vars, compare, substitute};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The longest the engine sleeps before looking at the stop flag again.
pub const SLEEP_SLICE_S: f64 = 0.010;
/// How often a Detect image step or image condition looks again.
pub const IMAGE_POLL_S: f64 = 0.3;
/// How often a Detect text step or text condition reads again.
pub const TEXT_POLL_S: f64 = 0.5;
/// How often a window condition looks again: it costs nothing.
pub const WINDOW_POLL_S: f64 = 0.1;
/// How often a Detect pixel step looks again.
pub const PIXEL_POLL_S: f64 = 0.2;
/// How often a paused auto-click checks the focused window.
pub const FOCUS_POLL_S: f64 = 0.1;
/// How often an auto-click waiting on its image looks again.
pub const GATE_POLL_S: f64 = 0.3;
/// Between arriving on a detected target and clicking it, so a hover
/// state the target shows on arrival has a frame to appear in.
pub const DETECT_CLICK_SETTLE_S: f64 = 0.05;
/// How far from where the glide left it the pointer may be at a guarded
/// click (logical pixels): rounding, never a user's hand.
pub const POINTER_SLACK_PX: i32 = 4;
/// The most often an auto-click reports its count.
pub const PROGRESS_EVERY_S: f64 = 0.2;
/// The slowest the speed box goes.
pub const MIN_SPEED: f64 = 0.1;
/// The fastest the speed box goes.
pub const MAX_SPEED: f64 = 50.0;
/// `key_hold_ms` when the setting is missing or nonsense.
pub const DEFAULT_KEY_HOLD_MS: f64 = 60.0;

/// What a run reads once from the app settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// The speed box: 0.1..50, 2 plays twice as fast.
    pub speed: f64,
    /// The per-key settle and the repeat gap (`key_hold_ms`, default 60).
    pub key_hold_ms: f64,
    /// Glide the pointer to each target instead of jumping there.
    pub smooth_mouse: bool,
    /// Glide speed in pixels per second.
    pub mouse_travel_pps: f64,
    /// Wider glide wander (bow 6% / 28 px, tremor 2 px).
    pub human_mode: bool,
    /// Key names and characters never pressed (`keystroke_blacklist`).
    pub blacklist: Vec<String>,
    /// What a Type step's `key_positions: default` means.
    pub type_key_positions: KeyPositions,
    /// Press a real Shift around typed capitals.
    pub type_shift_for_capitals: bool,
    /// Seed for the glide wobble and the auto-click jitter.
    pub seed: u64,
    /// What a Type step with no rate of its own types at, in characters a
    /// second (`typing_speed_cps`); `None` is the backend's safe pace.
    pub type_default_cps: Option<f64>,
    /// The least time between two typed keys (`keystroke_interval_ms`); 0
    /// leaves the rate alone.
    pub type_min_gap_ms: f64,
    /// Keep every click inside this x, y, w, h (`use_region`).
    pub click_region: Option<[i32; 4]>,
    /// Pause before each step, and between auto-clicks, while the window
    /// in front does not have this in its title (`pause_on_focus_loss`);
    /// empty never pauses.
    pub focus_title: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            speed: 1.0,
            key_hold_ms: DEFAULT_KEY_HOLD_MS,
            smooth_mouse: true,
            mouse_travel_pps: motion::DEFAULT_TRAVEL_PPS,
            human_mode: false,
            blacklist: Vec::new(),
            type_key_positions: KeyPositions::Layout,
            type_shift_for_capitals: false,
            seed: 0x9E37_79B9_7F4A_7C15,
            type_default_cps: None,
            type_min_gap_ms: 0.0,
            click_region: None,
            focus_title: String::new(),
        }
    }
}

impl Settings {
    /// Multiplies every recorded gap: `1 / speed`, speed clamped to 0.1..50.
    pub fn speed_factor(&self) -> f64 {
        crate::live::speed_factor(self.speed)
    }
}

/// How often a skipped auto-click looks again when its interval is
/// shorter (Max speed): over Macronaut, nothing needs a faster answer.
const OVER_SELF_POLL_S: f64 = 0.05;

type WarnFn = Box<dyn FnMut(&str) + Send>;
type HeldFn = Box<dyn FnMut(&[(String, String)]) + Send>;
type ProgressFn = Box<dyn FnMut(u64) + Send>;

/// The live executor. One per run: settings are read once at construction.
pub struct Engine<I: Input, S: Screen, C: Clock> {
    /// The input backend.
    pub input: I,
    /// The screen, matcher and OCR.
    pub screen: S,
    /// The clock every wait is measured on.
    pub clock: C,
    settings: Settings,
    kh: f64,
    speed: LiveSpeed,
    blacklist: HashSet<String>,
    stop: Arc<AtomicBool>,
    /// The title of the window in front the last time a read bound to a
    /// title found another window there; told in the log when the read
    /// gives up.
    wrong_front: Option<String>,
    /// Keys the run holds down, in press order: (name, node id).
    held: Vec<(String, String)>,
    /// The mouse button a drag or a hold click has down.
    held_btn: Option<Button>,
    cur_node: String,
    rng: XorShift,
    on_warn: Option<WarnFn>,
    on_held: Option<HeldFn>,
    on_progress: Option<ProgressFn>,
    /// Set while the auto-clicker skips its clicks because the point is
    /// over Macronaut itself.
    over_self: Arc<AtomicBool>,
}

fn ie(e: InputError) -> String {
    e.to_string()
}

/// A finite, non-negative number, else `default`.
fn sane(v: f64, default: f64) -> f64 {
    if v.is_finite() { v.max(0.0) } else { default }
}

fn parse_color(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

fn canonical_mods(mods: &[Modifier]) -> Vec<Modifier> {
    let mut m = mods.to_vec();
    m.sort();
    m.dedup();
    m
}

impl<I: Input, S: Screen, C: Clock> Engine<I, S, C> {
    /// An engine for one run with these settings.
    pub fn new(input: I, screen: S, clock: C, settings: Settings) -> Self {
        let kh = sane(settings.key_hold_ms, DEFAULT_KEY_HOLD_MS) / 1000.0;
        let speed = LiveSpeed::new(settings.speed);
        let blacklist = settings
            .blacklist
            .iter()
            .map(|k| k.trim().to_lowercase())
            .filter(|k| !k.is_empty())
            .collect();
        let rng = XorShift(settings.seed.max(1));
        Engine {
            input,
            screen,
            clock,
            settings,
            kh,
            speed,
            blacklist,
            stop: Arc::new(AtomicBool::new(false)),
            wrong_front: None,
            held: Vec::new(),
            held_btn: None,
            cur_node: String::new(),
            rng,
            on_warn: None,
            on_held: None,
            on_progress: None,
            over_self: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The settings this run was started with.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// A log line for the run (an `error{msg}` event in the run log).
    pub fn on_warn(&mut self, f: impl FnMut(&str) + Send + 'static) {
        self.on_warn = Some(Box::new(f));
    }
    /// What is held and which node put it there, after the keys moved.
    pub fn on_held_changed(&mut self, f: impl FnMut(&[(String, String)]) + Send + 'static) {
        self.on_held = Some(Box::new(f));
    }
    /// An auto-click node's running count.
    pub fn on_progress(&mut self, f: impl FnMut(u64) + Send + 'static) {
        self.on_progress = Some(Box::new(f));
    }

    /// The run's speed; turning it changes every gap waited from then on.
    pub fn speed_handle(&self) -> LiveSpeed {
        self.speed.clone()
    }
    /// Read the speed from `speed` instead, so whoever made it can turn it
    /// while the run goes.
    pub fn share_speed(&mut self, speed: LiveSpeed) {
        self.speed = speed;
    }
    /// Stop when `flag` is set instead of on a flag of the engine's own, so
    /// a caller holding it before the run starts can stop the run.
    pub fn share_stop(&mut self, flag: Arc<AtomicBool>) {
        self.stop = flag;
    }

    /// Set `flag` while the auto-clicker skips clicks over Macronaut's own
    /// windows, so the window can say so.
    pub fn share_over_self(&mut self, flag: Arc<AtomicBool>) {
        self.over_self = flag;
    }

    /// The flag Stop sets; share it with the hotkey thread.
    pub fn stop_handle(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }
    /// Ask the run to stop; every wait ends within one sleep slice.
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
    /// False once Stop was asked for.
    pub fn is_running(&self) -> bool {
        !self.stop.load(Ordering::SeqCst)
    }

    /// Keys held right now, in press order: (name, node id).
    pub fn held(&self) -> &[(String, String)] {
        &self.held
    }
    /// The mouse button a drag or hold click has down right now.
    pub fn held_button(&self) -> Option<Button> {
        self.held_btn
    }

    fn warn(&mut self, msg: &str) {
        if let Some(f) = self.on_warn.as_mut() {
            f(msg);
        }
    }
    fn emit_held(&mut self) {
        if let Some(f) = self.on_held.as_mut() {
            f(&self.held);
        }
    }
    fn emit_progress(&mut self, n: u64) {
        if let Some(f) = self.on_progress.as_mut() {
            f(n);
        }
    }

    /// Interruptible sleep: wakes at least every 10 ms to look at Stop.
    /// Zero, negative and NaN return at once.
    pub fn sleep(&mut self, secs: f64) {
        if secs.is_nan() || secs <= 0.0 {
            return;
        }
        let deadline = self.clock.now() + secs;
        while self.is_running() {
            let rem = deadline - self.clock.now();
            if rem <= 0.0 {
                break;
            }
            self.clock.sleep(rem.min(SLEEP_SLICE_S));
        }
    }

    /// Wait until `deadline` (seconds on the engine clock).
    fn sleep_until(&mut self, deadline: f64) {
        let rem = deadline - self.clock.now();
        self.sleep(rem.max(0.0));
    }

    fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (self.rng.unit() + 1.0) / 2.0 * (b - a)
    }
    /// An integer in lo..=hi.
    fn randint(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = (hi - lo + 1) as f64;
        let v = lo + ((self.rng.unit() + 1.0) / 2.0 * span).floor() as i64;
        v.clamp(lo, hi)
    }

    /// A click point kept inside the click region, when one is set.
    fn in_region(&self, x: i32, y: i32) -> (i32, i32) {
        match self.settings.click_region {
            Some(r) => clamp_to_region(x, y, r),
            None => (x, y),
        }
    }

    /// Wait while the window in front is not the one the settings name.
    /// An unreadable title counts as the right window, so a run never
    /// hangs on a machine that cannot say.
    fn wait_for_focus(&mut self) {
        if self.settings.focus_title.trim().is_empty() {
            return;
        }
        let want = self.settings.focus_title.trim().to_string();
        while self.is_running() && !self.autoclick_focus_ok(&want) {
            self.sleep(FOCUS_POLL_S);
        }
    }

    fn blocked(&self, s: &str) -> bool {
        !self.blacklist.is_empty() && self.blacklist.contains(&s.trim().to_lowercase())
    }

    // ── held keys and buttons ────────────────────────────────────────

    fn is_held(&self, name: &str) -> bool {
        self.held.iter().any(|(n, _)| n == name)
    }

    /// Take keys back up. `None` releases everything, newest first. A named
    /// key that is not tracked as held is still released (a Release: W node
    /// releases W). Backend errors are swallowed so one dead key cannot
    /// strand the rest.
    fn release_keys(&mut self, names: Option<&[String]>) -> Vec<String> {
        let before = self.held.len();
        let mut todo: Vec<String> = Vec::new();
        match names {
            None => {
                while let Some((n, _)) = self.held.pop() {
                    todo.push(n);
                }
            }
            Some(list) => {
                for raw in list.iter().rev() {
                    let Some(n) = parse_key(raw) else { continue };
                    self.held.retain(|(h, _)| *h != n);
                    todo.push(n);
                }
            }
        }
        for n in &todo {
            let _ = self.input.key_up(n);
        }
        if self.held.len() != before {
            self.emit_held();
        }
        todo
    }

    fn release_mouse(&mut self) {
        if let Some(b) = self.held_btn.take() {
            let _ = self.input.button_up(b);
        }
    }

    /// Panic release: the mouse button first (a stuck button makes the
    /// desktop unusable), then every key, newest first. Returns the keys.
    pub fn release_all_held(&mut self) -> Vec<String> {
        self.release_mouse();
        if self.held.is_empty() {
            return Vec::new();
        }
        self.release_keys(None)
    }

    /// Call once when a run ends, however it ended: frees whatever is still
    /// down and says so in the log.
    pub fn end_run(&mut self) {
        let keys = self.release_all_held();
        if !keys.is_empty() {
            let msg = format!(
                "run ended with keys still held — released: {}",
                keys.join(", ")
            );
            self.warn(&msg);
        }
    }

    // ── pointer modifiers ─────────────────────────────────

    fn mods_budget_ms(&self, mods: &[Modifier]) -> f64 {
        mods.iter().filter(|m| !self.is_held(m.as_str())).count() as f64 * self.kh * 1000.0
    }

    fn press_mods(&mut self, mods: &[Modifier]) {
        let mut changed = false;
        for m in mods {
            let name = m.as_str();
            if self.is_held(name) {
                continue;
            }
            if self.input.key_down(name).is_err() {
                continue;
            }
            self.held.push((name.to_string(), self.cur_node.clone()));
            changed = true;
            self.sleep(self.kh);
        }
        if changed {
            self.emit_held();
        }
    }

    /// Release only the modifiers this node pressed: one a Hold-down node
    /// was already holding stays down.
    fn release_mods(&mut self, mods: &[Modifier]) {
        let mine: Vec<String> = mods
            .iter()
            .map(|m| m.as_str().to_string())
            .filter(|m| {
                self.held
                    .iter()
                    .any(|(n, by)| n == m && *by == self.cur_node)
            })
            .collect();
        if !mine.is_empty() {
            self.release_keys(Some(&mine));
        }
    }

    // ── pointer travel ────────────────────────────────────

    fn pps(&self) -> Option<f64> {
        Some(self.settings.mouse_travel_pps)
    }

    /// What the glide into this step will cost, taken out of its gap.
    fn travel_budget_ms(&mut self, kind: &Kind) -> f64 {
        if !self.settings.smooth_mouse {
            return 0.0;
        }
        let target = match kind {
            Kind::Click(c) => (c.x, c.y),
            Kind::Move(m) => (m.x, m.y),
            Kind::Drag(d) => (d.x, d.y),
            Kind::Scroll(s) if !s.at_cursor => (s.x, s.y),
            _ => return 0.0,
        };
        let Some((cx, cy)) = self.input.position() else {
            return 0.0;
        };
        let (dx, dy) = ((target.0 - cx) as f64, (target.1 - cy) as f64);
        let dist = (dx * dx + dy * dy).sqrt();
        if dist <= TRAVEL_SNAP_PX {
            return 0.0;
        }
        let mut ms = travel_duration_ms(dist, self.pps());
        if matches!(kind, Kind::Drag(_)) {
            ms += DRAG_SETTLE_MS;
        }
        ms
    }

    /// Glide to (tx, ty). `Ok(false)` when Stop cut it short (the pointer
    /// stays where it got to). `max_ms` compresses the glide's pacing into a
    /// recorded gap, never below `MIN_TRAVEL_MS`; the path's shape is kept.
    fn travel_to(
        &mut self,
        tx: i32,
        ty: i32,
        human: Option<bool>,
        snap_px: Option<f64>,
        max_ms: Option<f64>,
    ) -> Result<bool, String> {
        if !self.settings.smooth_mouse {
            self.input.move_to(tx, ty).map_err(ie)?;
            return Ok(self.is_running());
        }
        let Some((cx, cy)) = self.input.position() else {
            self.input.move_to(tx, ty).map_err(ie)?;
            return Ok(self.is_running());
        };
        let (dx, dy) = ((tx - cx) as f64, (ty - cy) as f64);
        let dist = (dx * dx + dy * dy).sqrt();
        let snap = snap_px.unwrap_or(TRAVEL_SNAP_PX);
        if dist <= snap {
            self.input.move_to(tx, ty).map_err(ie)?;
            return Ok(self.is_running());
        }
        let human = human.unwrap_or(self.settings.human_mode);
        let pps = self.pps();
        let path = travel_path(
            (cx as f64, cy as f64),
            (tx as f64, ty as f64),
            pps,
            Some(&mut self.rng as &mut dyn Jitter),
            human,
        );
        let mut dur = travel_duration_ms(dist, pps);
        if let Some(cap) = max_ms {
            dur = travel_within(dur, cap);
        }
        let period = if path.is_empty() {
            0.0
        } else {
            dur / 1000.0 / path.len() as f64
        };
        let mut deadline = self.clock.now();
        for (x, y) in path {
            if !self.is_running() {
                return Ok(false);
            }
            // Wait first, then move: every point, the last included, gets its
            // slot, so the glide lasts exactly what the budget said.
            deadline += period;
            self.sleep_until(deadline);
            self.input.move_to(x, y).map_err(ie)?;
        }
        Ok(true)
    }

    fn click_n(&mut self, button: Button, clicks: u32) -> Result<(), String> {
        for i in 0..clicks.max(1) {
            if i > 0 && !self.is_running() {
                break;
            }
            self.input.button_down(button).map_err(ie)?;
            self.input.button_up(button).map_err(ie)?;
        }
        Ok(())
    }

    /// Click a point given in frame pixels (what a Detect step found). Goes
    /// through `Input` like every other click, so the selected backend
    /// (Interception for games) is the one that clicks. With `guard` (a
    /// read of the window in front, and that window), the click goes out
    /// only if, after the glide, the same window is still in front under
    /// the same title, nothing lies over the point, and the pointer is
    /// where the glide put it; otherwise there is no click and `Ok(false)`.
    fn click_found(
        &mut self,
        frame: &Frame,
        px: i32,
        py: i32,
        then: &ThenClick,
        guard: Option<(&TextTarget, Option<u64>)>,
    ) -> Result<bool, String> {
        let (lx, ly) = frame.to_logical(px as f64, py as f64);
        let (tx, ty) = self.in_region(lx.round_ties_even() as i32, ly.round_ties_even() as i32);
        if !self.travel_to(tx, ty, None, None, None)? {
            return Ok(true);
        }
        self.sleep(DETECT_CLICK_SETTLE_S);
        if !self.is_running() {
            return Ok(true);
        }
        if let Some((target, read_in)) = guard {
            let same_window = self.front_is(target) == Some(read_in);
            let uncovered = same_window && self.screen.front_shows(frame, px, py);
            let pointer_kept = self.input.position().is_none_or(|(x, y)| {
                (x - tx).abs() <= POINTER_SLACK_PX && (y - ty).abs() <= POINTER_SLACK_PX
            });
            if !(same_window && uncovered && pointer_kept) {
                let why = if !same_window {
                    "another window took the front"
                } else if !uncovered {
                    "a window lies over the spot"
                } else {
                    "the pointer was moved"
                };
                self.warn(&format!(
                    "{why} between reading \"{}\" and clicking it: no click",
                    target.text
                ));
                return Ok(false);
            }
        }
        self.click_n(then.button, then.clicks)?;
        Ok(true)
    }

    // ── per kind ─────────────────────────────────────────────────────

    fn do_click(&mut self, c: &Click, gap_ms: f64) -> Result<bool, String> {
        let (x, y) = self.in_region(c.x, c.y);
        if !self.travel_to(x, y, None, None, Some(gap_ms))? {
            return Ok(true);
        }
        if c.hold {
            self.input.button_down(c.button).map_err(ie)?;
            self.held_btn = Some(c.button);
            self.sleep(sane(c.hold_ms, 1000.0) / 1000.0);
            let b = self.held_btn.take();
            if let Some(b) = b {
                self.input.button_up(b).map_err(ie)?;
            }
        } else {
            self.click_n(c.button, c.clicks)?;
        }
        Ok(true)
    }

    /// Settle, press, settle, travel, settle, release. Every intermediate
    /// move is sent: a drag of one move is a teleport and reads as a click.
    fn do_drag(&mut self, d: &Drag, gap_ms: f64) -> Result<bool, String> {
        let settle = DRAG_SETTLE_MS / 1000.0;
        let dur = drag_duration_ms(d.duration_ms);
        let from = self.in_region(d.x, d.y);
        let path = drag_path(from, self.in_region(d.to_x, d.to_y), dur);
        let period = if path.is_empty() {
            0.0
        } else {
            dur / 1000.0 / path.len() as f64
        };
        let approach = (gap_ms - DRAG_SETTLE_MS).max(0.0);
        if !self.travel_to(from.0, from.1, None, None, Some(approach))? {
            return Ok(true);
        }
        self.sleep(settle);
        if !self.is_running() {
            return Ok(true);
        }
        self.input.button_down(d.button).map_err(ie)?;
        self.held_btn = Some(d.button);
        let r = self.drag_body(&path, period, settle);
        self.release_mouse();
        r
    }

    fn drag_body(&mut self, path: &[(i32, i32)], period: f64, settle: f64) -> Result<bool, String> {
        self.sleep(settle);
        let mut deadline = self.clock.now();
        for &(x, y) in path {
            if !self.is_running() {
                return Ok(true);
            }
            self.input.move_to(x, y).map_err(ie)?;
            deadline += period;
            self.sleep_until(deadline);
        }
        self.sleep(settle);
        Ok(true)
    }

    /// One wheel event per notch; `n` notches paced at `nps` span (n-1)/nps.
    fn do_scroll(&mut self, s: &Scroll, gap_ms: f64) -> Result<bool, String> {
        if !s.at_cursor && !self.travel_to(s.x, s.y, None, None, Some(gap_ms))? {
            return Ok(true);
        }
        let (dx, dy) = s.direction.vector();
        let n = s.amount.max(1);
        let nps = if s.speed_nps.is_finite() {
            s.speed_nps.clamp(0.0, MAX_SCROLL_NPS)
        } else {
            0.0
        };
        let period = if nps > 0.0 { 1.0 / nps } else { 0.0 };
        let mut deadline = self.clock.now();
        for i in 0..n {
            if !self.is_running() {
                return Ok(true);
            }
            self.input.wheel(dx, dy).map_err(ie)?;
            if period > 0.0 {
                deadline += period;
                if i < n - 1 {
                    self.sleep_until(deadline);
                }
            }
        }
        Ok(true)
    }

    fn do_key(&mut self, k: &Key) -> Result<bool, String> {
        if k.keys.iter().any(|key| self.blocked(key)) {
            return Ok(true);
        }
        match k.mode {
            KeyMode::Up => {
                if k.keys.is_empty() {
                    self.release_keys(None);
                } else {
                    self.release_keys(Some(&k.keys));
                }
                Ok(true)
            }
            KeyMode::Down => {
                let mut changed = false;
                let mut result = Ok(true);
                for raw in &k.keys {
                    let Some(name) = parse_key(raw) else { continue };
                    if self.is_held(&name) {
                        continue;
                    }
                    match self.input.key_down(&name) {
                        Ok(()) => {}
                        Err(InputError::UnknownKey(_)) => continue,
                        Err(e) => {
                            result = Err(ie(e));
                            break;
                        }
                    }
                    self.held.push((name, self.cur_node.clone()));
                    changed = true;
                    self.sleep(self.kh);
                }
                if changed {
                    self.emit_held();
                }
                result
            }
            KeyMode::Tap | KeyMode::Hold => {
                let hold_s = if k.mode == KeyMode::Hold && k.hold_ms.is_finite() && k.hold_ms > 0.0
                {
                    k.hold_ms / 1000.0
                } else {
                    self.kh
                };
                let names: Vec<String> = k.keys.iter().filter_map(|n| parse_key(n)).collect();
                for i in 0..k.repeat.max(1) {
                    if !self.is_running() {
                        break;
                    }
                    if i > 0 {
                        self.sleep(self.kh);
                    }
                    let mut pressed: Vec<String> = Vec::new();
                    let r = self.tap_once(&names, hold_s, &mut pressed);
                    for n in pressed.iter().rev() {
                        let _ = self.input.key_up(n);
                    }
                    r?;
                }
                Ok(true)
            }
        }
    }

    /// One press of a combo: every key but the last, each followed by the
    /// key settle, then the last held for `hold_s`. The caller releases.
    fn tap_once(
        &mut self,
        names: &[String],
        hold_s: f64,
        pressed: &mut Vec<String>,
    ) -> Result<(), String> {
        let Some((last, first)) = names.split_last() else {
            return Ok(());
        };
        for n in first {
            match self.input.key_down(n) {
                Ok(()) => {
                    pressed.push(n.clone());
                    self.sleep(self.kh);
                }
                Err(InputError::UnknownKey(_)) => {}
                Err(e) => return Err(ie(e)),
            }
        }
        match self.input.key_down(last) {
            Ok(()) => {
                pressed.push(last.clone());
                self.sleep(hold_s);
            }
            Err(InputError::UnknownKey(_)) => {}
            Err(e) => return Err(ie(e)),
        }
        Ok(())
    }

    fn do_type(&mut self, t: &TypeText, vars: &Vars) -> Result<bool, String> {
        let text: String = substitute(&t.text, vars)
            .chars()
            .filter(|c| {
                self.blacklist.is_empty() || !self.blacklist.contains(&c.to_lowercase().to_string())
            })
            .collect();
        if text.is_empty() {
            return Ok(true);
        }
        let cps = if t.speed_cps.is_finite() && t.speed_cps > 0.0 {
            Some(t.speed_cps)
        } else {
            None
        };
        let cps = type_rate(
            cps.unwrap_or(0.0),
            self.settings.type_default_cps,
            self.settings.type_min_gap_ms,
        )
        .map(|c| c / self.speed.factor());
        let send_as = match t.send_as {
            SendAs::Auto => self.input.default_send_as(),
            s => s,
        };
        let key_positions = match t.key_positions {
            KeyPositions::Default => match self.settings.type_key_positions {
                KeyPositions::Default => KeyPositions::Layout,
                k => k,
            },
            k => k,
        };
        let opts = TypeOpts {
            cps,
            send_as,
            key_positions,
            shift_for_capitals: self.settings.type_shift_for_capitals,
        };
        let stop = self.stop.clone();
        let keep_going = move || !stop.load(Ordering::SeqCst);
        self.input
            .type_text(&text, &opts, &keep_going)
            .map_err(ie)?;
        Ok(true)
    }

    fn deadline(&self, timeout_s: f64) -> Option<f64> {
        if timeout_s.is_finite() && timeout_s > 0.0 {
            Some(self.clock.now() + timeout_s)
        } else {
            None
        }
    }

    fn warn_missing_template(&mut self, path: &str) {
        if !path.is_empty() && !self.screen.template_exists(path) {
            let msg = format!(
                "image file not found: {path} — this step cannot match anything until it is back"
            );
            self.warn(&msg);
        }
    }

    /// One look for an image. Errors (a failed grab, a broken template) are
    /// a miss for this poll, never the end of the step.
    fn look_image(&mut self, target: &ImageTarget) -> Option<(Frame, (i32, i32))> {
        let frame = self.screen.grab().ok()?;
        let region = target.region.and_then(|r| frame.to_physical(r));
        let stop = self.stop.clone();
        let keep = move || !stop.load(Ordering::SeqCst);
        match self.screen.find_image(&frame, target, region, &keep) {
            Ok(Some(f)) => Some((frame, (f.cx, f.cy))),
            _ => None,
        }
    }

    /// The window in front, when it is one `target` may read: its handle
    /// (`Some(None)` when the handle cannot be read), or `None` when the
    /// target names a title the window in front does not have.
    fn front_is(&mut self, target: &TextTarget) -> Option<Option<u64>> {
        let id = self.screen.foreground_id();
        if !target.window_title.trim().is_empty() {
            let title = self.screen.foreground_window_title();
            if !title
                .as_deref()
                .is_some_and(|t| title_names(t, &target.window_title))
            {
                self.wrong_front = Some(title.unwrap_or_default());
                return None;
            }
        }
        Some(id)
    }

    /// A read bound to a title gave up: say which window was in front the
    /// last time it was another one, so the run log shows why.
    fn tell_wrong_front(&mut self, target: &TextTarget) {
        if let Some(title) = self.wrong_front.take() {
            let title = if title.is_empty() { "untitled" } else { &title };
            let msg = format!(
                "\"{}\" was not read: the window in front was \"{title}\", not one titled {}",
                target.text, target.window_title
            );
            self.warn(&msg);
        }
    }

    /// One read. With `active_window`, also the window it was read in: the
    /// same window (and title, when the target names one) before and after
    /// the read, or it does not count.
    fn look_text(
        &mut self,
        target: &TextTarget,
        text: &str,
    ) -> Option<(Frame, crate::traits::FoundText, Option<u64>)> {
        let before = if target.active_window {
            // Not the named window: a miss, without reading at all.
            Some(self.front_is(target)?)
        } else {
            None
        };
        let frame = self.screen.grab().ok()?;
        let region = if target.active_window {
            // No window to look in is a miss, never the whole screen.
            Some(self.screen.active_window_region(&frame)?)
        } else {
            target.region.and_then(|r| frame.to_physical(r))
        };
        match self.screen.find_text(&frame, target, text, region) {
            Ok(Some(f)) if target.active_window => {
                // Words of a window lying over the one in front are not that
                // window's, and a click there would land in the wrong one.
                if !self.screen.front_shows(&frame, f.cx, f.cy) {
                    return None;
                }
                // The window changed during the read: the words may be
                // another window's.
                let after = self.front_is(target)?;
                (Some(after) == before).then_some((frame, f, after))
            }
            Ok(Some(f)) => Some((frame, f, None)),
            _ => None,
        }
    }

    fn do_detect_image(&mut self, d: &DetectImage) -> Result<bool, String> {
        if !self.screen.available_image() {
            // A step that cannot look must not report that it saw: the
            // script would click on blindly.
            return Err(NO_IMAGE_MATCHING.to_string());
        }
        let deadline = self.deadline(d.target.timeout_s);
        self.warn_missing_template(&d.target.image_path);
        while self.is_running() {
            if let Some((frame, (cx, cy))) = self.look_image(&d.target) {
                if d.then.click {
                    self.click_found(
                        &frame,
                        cx + d.then.offset_x,
                        cy + d.then.offset_y,
                        &d.then,
                        None,
                    )?;
                }
                return Ok(true);
            }
            if deadline.is_some_and(|dl| self.clock.now() >= dl) {
                return Ok(false);
            }
            self.sleep(IMAGE_POLL_S);
        }
        Ok(true)
    }

    fn do_detect_text(&mut self, d: &DetectText, vars: &mut Vars) -> Result<bool, String> {
        if !self.screen.available_text() {
            return Err(NO_TEXT_RECOGNITION.to_string());
        }
        let text = substitute(&d.target.text, vars);
        if text.is_empty() {
            return Ok(false);
        }
        let deadline = self.deadline(d.target.timeout_s);
        self.wrong_front = None;
        while self.is_running() {
            if let Some((frame, found, read_in)) = self.look_text(&d.target, &text) {
                self.wrong_front = None;
                if !d.target.store_var.is_empty() {
                    vars.insert(d.target.store_var.clone(), Value::Text(found.text.clone()));
                }
                if d.then.click {
                    let guard = d.target.active_window.then_some((&d.target, read_in));
                    return self.click_found(
                        &frame,
                        found.cx + d.then.offset_x,
                        found.cy + d.then.offset_y,
                        &d.then,
                        guard,
                    );
                }
                return Ok(true);
            }
            if deadline.is_some_and(|dl| self.clock.now() >= dl) {
                self.tell_wrong_front(&d.target);
                return Ok(false);
            }
            self.sleep(TEXT_POLL_S);
        }
        Ok(true)
    }

    fn do_detect_pixel(&mut self, d: &DetectPixel) -> Result<bool, String> {
        let deadline = self.deadline(d.target.timeout_s);
        while self.is_running() {
            if let Some(frame) = self.sense_pixel_frame(&d.target) {
                if d.then.click {
                    self.click_found(&frame, d.target.x, d.target.y, &d.then, None)?;
                }
                return Ok(true);
            }
            if deadline.is_some_and(|dl| self.clock.now() >= dl) {
                return Ok(false);
            }
            self.sleep(PIXEL_POLL_S);
        }
        Ok(true)
    }

    /// The pixel sensor: one grab, one comparison, per channel within the
    /// tolerance. Returns the frame on a hit.
    fn sense_pixel_frame(&mut self, t: &PixelTarget) -> Option<Frame> {
        let want = parse_color(&t.color)?;
        let frame = self.screen.grab().ok()?;
        let got = frame.pixel(t.x, t.y)?;
        let tol = t.tolerance.min(255) as i32;
        let ok = got
            .iter()
            .zip(want)
            .all(|(g, w)| (i32::from(*g) - i32::from(w)).abs() <= tol);
        if ok { Some(frame) } else { None }
    }

    fn sense_image(&mut self, t: &ImageTarget) -> bool {
        if !self.screen.available_image() {
            return false;
        }
        let deadline = self.deadline(t.timeout_s);
        self.warn_missing_template(&t.image_path);
        loop {
            if self.look_image(t).is_some() {
                return true;
            }
            match deadline {
                Some(dl) if self.is_running() && self.clock.now() < dl => self.sleep(IMAGE_POLL_S),
                _ => return false,
            }
        }
    }

    fn sense_text(&mut self, t: &TextTarget, vars: &mut Vars) -> bool {
        if !self.screen.available_text() {
            return false;
        }
        let text = substitute(&t.text, vars);
        if text.is_empty() {
            return false;
        }
        let deadline = self.deadline(t.timeout_s);
        self.wrong_front = None;
        loop {
            if let Some((_, found, _)) = self.look_text(t, &text) {
                if !t.store_var.is_empty() {
                    vars.insert(t.store_var.clone(), Value::Text(found.text));
                }
                self.wrong_front = None;
                return true;
            }
            match deadline {
                Some(dl) if self.is_running() && self.clock.now() < dl => self.sleep(TEXT_POLL_S),
                _ => {
                    self.tell_wrong_front(t);
                    return false;
                }
            }
        }
    }

    /// Whether the window in front answers `t` (with `anywhere`: whether
    /// any visible window has its title), looking until its time-out.
    fn sense_window(&mut self, t: &WindowTarget) -> bool {
        let deadline = self.deadline(t.timeout_s);
        loop {
            if self.window_answers(t) {
                return true;
            }
            match deadline {
                Some(dl) if self.is_running() && self.clock.now() < dl => self.sleep(WINDOW_POLL_S),
                _ => return false,
            }
        }
    }

    fn window_answers(&mut self, t: &WindowTarget) -> bool {
        if t.anywhere && t.bring_front && !t.title.trim().is_empty() {
            if t.title_matches(self.screen.foreground_window_title().as_deref()) {
                return true;
            }
            let Some(w) = self
                .screen
                .window_titles()
                .into_iter()
                .find(|w| title_names(w, &t.title))
            else {
                return false;
            };
            self.screen.bring_to_front(&w);
            return t.title_matches(self.screen.foreground_window_title().as_deref());
        }
        if t.anywhere {
            // Only the title tells one window from another here; no title
            // asked for, there is always some window.
            return t.title.trim().is_empty()
                || self
                    .screen
                    .window_titles()
                    .iter()
                    .any(|w| title_names(w, &t.title));
        }
        let Some((program, class)) = self.screen.foreground_window() else {
            return false;
        };
        t.matches(&program, &class)
            && (t.maximized.is_none() || t.size_matches(self.screen.foreground_maximized()))
            && (t.title.trim().is_empty()
                || t.title_matches(self.screen.foreground_window_title().as_deref()))
    }

    fn autoclick_image_gate(&mut self, a: &AutoClick) -> bool {
        if a.image_path.is_empty()
            || !self.screen.template_exists(&a.image_path)
            || !self.screen.available_image()
        {
            return true;
        }
        let target = ImageTarget {
            image_path: a.image_path.clone(),
            confidence: a.image_confidence,
            region: None,
            timeout_s: 0.0,
        };
        self.look_image(&target).is_some()
    }

    fn autoclick_focus_ok(&mut self, want: &str) -> bool {
        if want.is_empty() {
            return true;
        }
        match self.screen.foreground_window_title() {
            Some(title) => title.to_lowercase().contains(&want.to_lowercase()),
            None => true,
        }
    }

    /// The auto-click node: clicks until a limit or Stop.
    /// Its interval is real time, not scaled by the run's speed.
    fn do_autoclick(&mut self, a: &AutoClick) -> Result<bool, String> {
        let floor = if a.max_speed { 0.001 } else { 0.005 };
        let interval_ms = if a.max_speed {
            0.0
        } else {
            sane(a.interval_ms, 1000.0)
        };
        let rand_ms = sane(a.random_range_ms, 100.0);
        let hold_ms = sane(a.hold_duration_ms, 100.0);
        let stop_after = sane(a.stop_after_secs, 0.0);
        let jitter = if a.jitter_px.is_finite() {
            a.jitter_px.clamp(0.0, 10_000.0) as i64
        } else {
            0
        };
        let mut count: u64 = 0;
        let t0 = self.clock.now();
        let mut last_emit = t0;
        while self.is_running() {
            self.wait_for_focus();
            if !self.is_running() {
                break;
            }
            if a.pause_on_focus && !self.autoclick_focus_ok(&a.focus_window) {
                self.sleep(FOCUS_POLL_S);
                continue;
            }
            if a.wait_for_image && !self.autoclick_image_gate(a) {
                self.sleep(GATE_POLL_S);
                continue;
            }
            let (mut x, mut y) = if a.use_fixed {
                (a.fixed_x as i64, a.fixed_y as i64)
            } else {
                match self.input.position() {
                    Some((cx, cy)) => (cx as i64, cy as i64),
                    None => return Err("cannot read the pointer position".into()),
                }
            };
            if a.human_mode && jitter > 0 {
                x += self.randint(-jitter, jitter);
                y += self.randint(-jitter, jitter);
            }
            if a.use_region {
                let [rx, ry, rw, rh] = a.region.map(|v| v as i64);
                x = (x.min(rx + rw - 1)).max(rx);
                y = (y.min(ry + rh - 1)).max(ry);
            }
            let (x, y) = (
                x.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                y.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            );
            let (x, y) = if a.use_fixed {
                self.in_region(x, y)
            } else {
                // Following the cursor: a cursor outside the region is moved
                // into it, since the click lands where the pointer is.
                let (rx, ry) = self.in_region(x, y);
                if (rx, ry) != (x, y) {
                    self.input.move_to(rx, ry).map_err(ie)?;
                }
                (rx, ry)
            };
            // Never on Macronaut itself: the user must be able to reach
            // Stop, the fields and the fold button while it runs. The click
            // is skipped, not counted, and the run goes on.
            if self.screen.own_window_at(x, y) {
                self.over_self.store(true, Ordering::Relaxed);
                if stop_after > 0.0 && self.clock.now() - t0 >= stop_after {
                    break;
                }
                self.sleep((interval_ms / 1000.0).max(OVER_SELF_POLL_S));
                continue;
            }
            self.over_self.store(false, Ordering::Relaxed);
            if a.use_fixed {
                let snap = if a.human_mode {
                    Some(2.0 * jitter as f64 + TRAVEL_SNAP_PX)
                } else {
                    None
                };
                if !self.travel_to(x, y, Some(a.human_mode), snap, None)? {
                    break;
                }
            }
            // Without a fixed position the click lands wherever the pointer
            // is (Macronaut 2.x compatibility): moving to the jittered point
            // would turn the jitter into a random walk of the pointer.
            match a.click_type {
                ClickType::Single => self.click_n(a.button, 1)?,
                ClickType::Double => self.click_n(a.button, 2)?,
                ClickType::Hold => {
                    let mut dur = hold_ms / 1000.0;
                    if a.human_mode {
                        dur *= self.uniform(0.7, 1.3);
                    }
                    self.input.button_down(a.button).map_err(ie)?;
                    self.held_btn = Some(a.button);
                    self.sleep(dur);
                    if let Some(b) = self.held_btn.take() {
                        self.input.button_up(b).map_err(ie)?;
                    }
                }
            }
            count += 1;
            let now = self.clock.now();
            if now - last_emit >= PROGRESS_EVERY_S {
                self.emit_progress(count);
                last_emit = now;
            }
            if a.click_limit > 0 && count >= a.click_limit {
                break;
            }
            if stop_after > 0.0 && now - t0 >= stop_after {
                break;
            }
            let mut wait = interval_ms / 1000.0;
            if a.randomize || a.human_mode {
                let mut r = rand_ms / 1000.0;
                if a.human_mode {
                    r = r.max(wait * 0.15);
                }
                wait += self.uniform(-r, r);
            }
            self.sleep(wait.max(floor));
        }
        self.over_self.store(false, Ordering::Relaxed);
        self.emit_progress(count);
        Ok(true)
    }

    fn do_kind(&mut self, kind: &Kind, vars: &mut Vars, gap_ms: f64) -> Result<bool, String> {
        match kind {
            Kind::Click(c) => self.do_click(c, gap_ms),
            Kind::Move(m) => {
                self.travel_to(m.x, m.y, None, None, Some(gap_ms))?;
                Ok(true)
            }
            Kind::Drag(d) => self.do_drag(d, gap_ms),
            Kind::Scroll(s) => self.do_scroll(s, gap_ms),
            Kind::Key(k) => self.do_key(k),
            Kind::Type(t) => self.do_type(t, vars),
            Kind::Wait(w) => {
                // Real time, never speed-scaled; a nonsense value waits nothing.
                self.sleep(sane(w.ms, 0.0) / 1000.0);
                Ok(true)
            }
            Kind::DetectImage(d) => self.do_detect_image(d),
            Kind::DetectText(d) => self.do_detect_text(d, vars),
            Kind::DetectPixel(d) => self.do_detect_pixel(d),
            Kind::AutoClick(a) => self.do_autoclick(a),
            _ => Ok(true),
        }
    }
}

/// What a Detect image step fails with when the matcher cannot run.
pub const NO_IMAGE_MATCHING: &str = "Image matching is not available on this PC.";
/// What a Detect text step fails with when no text recogniser is installed.
pub const NO_TEXT_RECOGNITION: &str = "Text recognition is not available on this PC. Add a language with text recognition in Windows Settings.";

impl<I: Input, S: Screen, C: Clock> Executor for Engine<I, S, C> {
    fn running(&self) -> bool {
        self.is_running()
    }

    fn sleep(&mut self, secs: f64) {
        Engine::sleep(self, secs)
    }

    fn end_run(&mut self) {
        Engine::end_run(self);
    }

    /// The preamble of every action: a disabled step succeeds at
    /// once; the recorded gap, scaled by speed, minus what the glide and the
    /// modifiers will cost, is slept; then the kind runs, modifiers around it.
    fn act(&mut self, node: &Node, vars: &mut Vars) -> Result<bool, String> {
        self.cur_node = node.id.clone();
        let Some(common) = node.kind.common() else {
            return Ok(true);
        };
        if !common.enabled {
            return Ok(true);
        }
        let raw = if common.gap_ms.is_finite() {
            common.gap_ms
        } else {
            0.0
        };
        let gap_ms = raw * self.speed.factor();
        let mods = match &node.kind {
            Kind::Click(c) => canonical_mods(&c.mods),
            Kind::Drag(d) => canonical_mods(&d.mods),
            Kind::Scroll(s) => canonical_mods(&s.mods),
            _ => Vec::new(),
        };
        let delay_ms = gap_ms - self.travel_budget_ms(&node.kind) - self.mods_budget_ms(&mods);
        if delay_ms > 0.0 {
            Engine::sleep(self, delay_ms / 1000.0);
        }
        self.wait_for_focus();
        if !self.is_running() {
            return Ok(true);
        }
        self.press_mods(&mods);
        let r = self.do_kind(&node.kind, vars, gap_ms);
        self.release_mods(&mods);
        r
    }

    /// Image, text and pixel sensors (and Always / Never / Var for
    /// completeness). `negate` is the interpreter's to apply, after.
    fn sense(&mut self, cond: &Condition, vars: &mut Vars) -> Result<bool, String> {
        Ok(match &cond.test {
            Test::Always => true,
            Test::Never => false,
            Test::Var { name, op, value } => compare(name, *op, value, vars),
            Test::Image(t) => self.sense_image(t),
            Test::Text(t) => self.sense_text(t, vars),
            // Macronaut 2.x compatibility: the pixel sensor looks once and
            // ignores timeout_s.
            Test::Pixel(t) => self.sense_pixel_frame(t).is_some(),
            Test::Window(t) => self.sense_window(t),
        })
    }
}

impl<I: Input, S: Screen, C: Clock> Drop for Engine<I, S, C> {
    /// A safety net: an engine dropped mid-run (a panic unwinding through the
    /// interpreter) still lets go of the mouse and the keys.
    fn drop(&mut self) {
        self.release_all_held();
    }
}
