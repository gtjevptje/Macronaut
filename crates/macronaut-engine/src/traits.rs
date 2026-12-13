// SPDX-License-Identifier: GPL-3.0-or-later
//! The three seams the engine acts through: input, screen and time.

use macronaut_core::script::{Button, ImageTarget, KeyPositions, SendAs, TextTarget};

/// Why an input call did not happen.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum InputError {
    /// The backend has no key by this name. The engine skips that key and
    /// carries on with the rest of the step, so one typo in a combo does
    /// not cost the whole run.
    #[error("unknown key: {0}")]
    UnknownKey(String),
    /// The backend failed (driver gone, OS refused). The step fails.
    #[error("input backend failed: {0}")]
    Failed(String),
}

/// Why a look at the screen did not happen. The engine treats every one as
/// a miss for that poll: a detect step keeps looking until its timeout.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ScreenError {
    /// The screenshot could not be taken.
    #[error("screen grab failed: {0}")]
    Grab(String),
    /// The template could not be read or matched.
    #[error("image match failed: {0}")]
    Match(String),
    /// The text recogniser failed.
    #[error("text recognition failed: {0}")]
    Ocr(String),
}

/// How one Type step asks for its text to be delivered.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeOpts {
    /// Characters per second, already multiplied by the run's speed. `None`
    /// is the backend's safe pace (~33 ch/s, every key still held).
    pub cps: Option<f64>,
    /// Never `Auto`: the engine resolves it with `Input::default_send_as`.
    pub send_as: SendAs,
    /// Never `Default`: the engine resolves it from the settings.
    pub key_positions: KeyPositions,
    /// Press a real Shift around capitals (setting `type_shift_for_capitals`).
    pub shift_for_capitals: bool,
}

/// The input backend. Coordinates are logical virtual-desktop pixels (the
/// same space a Click step's x, y are in). No method sleeps on its own
/// account except `type_text`, which paces the string it was given.
pub trait Input {
    /// Put the pointer at (x, y) in one step; the engine does the gliding.
    fn move_to(&mut self, x: i32, y: i32) -> Result<(), InputError>;
    /// Where the pointer is; `None` when the backend cannot say.
    fn position(&mut self) -> Option<(i32, i32)>;
    /// Press a mouse button where the pointer is.
    fn button_down(&mut self, button: Button) -> Result<(), InputError>;
    /// Release a mouse button.
    fn button_up(&mut self, button: Button) -> Result<(), InputError>;
    /// One wheel notch: (0, +1) up, (0, -1) down, (+1, 0) right, (-1, 0) left.
    fn wheel(&mut self, dx: i32, dy: i32) -> Result<(), InputError>;
    /// Press a key by name (lowercase).
    fn key_down(&mut self, name: &str) -> Result<(), InputError>;
    /// Release a key by name; releasing a key that is not down is harmless.
    fn key_up(&mut self, name: &str) -> Result<(), InputError>;
    /// Type a whole string: ONE call per Type step, never one per character
    /// and never batched into one event array. The backend paces it and asks
    /// `keep_going` before each character.
    fn type_text(
        &mut self,
        text: &str,
        opts: &TypeOpts,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<(), InputError>;
    /// What a Type step's `send_as: auto` means on this backend.
    fn default_send_as(&self) -> SendAs;
}

/// The logical virtual desktop a frame was grabbed from: it may
/// start at a negative x when a monitor sits left of the primary one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desktop {
    /// Left edge, negative when a monitor sits left of the primary one.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width in logical pixels.
    pub w: i32,
    /// Height in logical pixels.
    pub h: i32,
}

/// A region in frame (physical) pixels: x, y, w, h.
pub type PhysRegion = [i32; 4];

/// One screenshot of every monitor. `rgba` is `width * height * 4` bytes in
/// physical pixels; `desktop` is the logical area it covers, so the ratio of
/// the two is the display scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// Row-major RGBA bytes, `width * height * 4` of them.
    pub rgba: Vec<u8>,
    /// The logical desktop area the frame covers.
    pub desktop: Desktop,
}

impl Frame {
    /// The colour at a frame pixel, `None` outside the frame.
    pub fn pixel(&self, x: i32, y: i32) -> Option<[u8; 3]> {
        if x < 0 || y < 0 || x as u32 >= self.width || y as u32 >= self.height {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        match self.rgba.get(i..i + 3)? {
            [r, g, b] => Some([*r, *g, *b]),
            _ => None,
        }
    }

    /// A stored (logical) region in frame pixels. Spec 4.6: a region with no
    /// area is no region at all.
    pub fn to_physical(&self, region: [i32; 4]) -> Option<PhysRegion> {
        let d = self.desktop;
        if d.w <= 0 || d.h <= 0 {
            return None;
        }
        let sx = self.width as f64 / d.w as f64;
        let sy = self.height as f64 / d.h as f64;
        // In f64: a hand-edited region near i32::MIN must not overflow.
        let [rx, ry, rw, rh] = region.map(f64::from);
        let px = ((rx - f64::from(d.x)) * sx).round_ties_even() as i32;
        let py = ((ry - f64::from(d.y)) * sy).round_ties_even() as i32;
        let pw = (rw * sx).round_ties_even() as i32;
        let ph = (rh * sy).round_ties_even() as i32;
        if pw <= 0 || ph <= 0 {
            return None;
        }
        Some([px.max(0), py.max(0), pw, ph])
    }

    /// A frame pixel as a logical desktop point.
    pub fn to_logical(&self, px: f64, py: f64) -> (f64, f64) {
        let d = self.desktop;
        let sx = if d.w > 0 && self.width > 0 {
            self.width as f64 / d.w as f64
        } else {
            1.0
        };
        let sy = if d.h > 0 && self.height > 0 {
            self.height as f64 / d.h as f64
        } else {
            1.0
        };
        (d.x as f64 + px / sx, d.y as f64 + py / sy)
    }
}

/// An image match: the centre of the box, in frame pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    /// Centre x in frame pixels.
    pub cx: i32,
    /// Centre y in frame pixels.
    pub cy: i32,
    /// Match score, 0..1.
    pub score: f64,
}

/// A text match: the centre of the box in frame pixels, and what was read.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundText {
    /// Centre x in frame pixels.
    pub cx: i32,
    /// Centre y in frame pixels.
    pub cy: i32,
    /// The text that was read there.
    pub text: String,
}

/// The screen: grabs, the template matcher and OCR.
pub trait Screen {
    /// A screenshot of every monitor.
    fn grab(&mut self) -> Result<Frame, ScreenError>;
    /// Look for `target.image_path` at `target.confidence`, inside `region`
    /// when given. `keep_going` lets a long multi-scale search end on Stop.
    fn find_image(
        &mut self,
        frame: &Frame,
        target: &ImageTarget,
        region: Option<PhysRegion>,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<Option<Found>, ScreenError>;
    /// Look for `text` (the target after `{var}` substitution) with the
    /// target's matching options, inside `region` when given.
    fn find_text(
        &mut self,
        frame: &Frame,
        target: &TextTarget,
        text: &str,
        region: Option<PhysRegion>,
    ) -> Result<Option<FoundText>, ScreenError>;
    /// Whether template matching works on this machine.
    fn available_image(&self) -> bool;
    /// Whether text recognition works on this machine.
    fn available_text(&self) -> bool;
    /// Whether a template file is on disk (for the missing-file warning).
    fn template_exists(&self, path: &str) -> bool;
    /// The foreground window's title; `None` when it cannot be read.
    fn foreground_window_title(&mut self) -> Option<String>;
    /// Where the window in front sits in `frame`'s pixels; `None` when
    /// there is none to look in (nothing in front, or Macronaut itself).
    fn active_window_region(&mut self, frame: &Frame) -> Option<PhysRegion>;
    /// Whether the frame point `(x, y)` shows the window in front, not a
    /// window lying over it.
    fn front_shows(&mut self, frame: &Frame, x: i32, y: i32) -> bool;
    /// The window in front: its program's file name and its window class;
    /// `None` when there is none (or it is Macronaut itself).
    fn foreground_window(&mut self) -> Option<(String, String)>;
    /// Whether the window in front is maximised; `None` when there is none
    /// (or it is Macronaut itself).
    fn foreground_maximized(&mut self) -> Option<bool>;
    /// Which window is in front, as a handle that stays the same while
    /// that window does; `None` when there is none.
    fn foreground_id(&mut self) -> Option<u64>;
    /// The titles of every visible top-level window but Macronaut's own.
    fn window_titles(&mut self) -> Vec<String>;
    /// Bring the window titled exactly `title` to the front, restoring it
    /// when minimised. Whether it worked shows in the window in front.
    fn bring_to_front(&mut self, title: &str) {
        let _ = title;
    }
    /// Whether the point `(x, y)` (the input's space) shows one of
    /// Macronaut's own windows or a dialog they own: the auto-clicker never
    /// clicks there. A backend that cannot tell says no.
    fn own_window_at(&mut self, x: i32, y: i32) -> bool {
        let _ = (x, y);
        false
    }
}

/// Time. `now` must be a high-resolution clock (never the 15.6 ms tick);
/// `sleep` may overshoot a little but never by a tick.
pub trait Clock {
    /// Seconds since an arbitrary fixed point.
    fn now(&self) -> f64;
    /// Block for `secs`; zero, negative and non-finite return at once.
    fn sleep(&mut self, secs: f64);
}

/// The real clock: `Instant` and `thread::sleep`, both sub-millisecond on
/// Windows 10+ (a high-resolution waitable timer backs `thread::sleep`).
pub struct SystemClock {
    t0: std::time::Instant,
}
impl Default for SystemClock {
    fn default() -> Self {
        SystemClock {
            t0: std::time::Instant::now(),
        }
    }
}
impl Clock for SystemClock {
    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }
    fn sleep(&mut self, secs: f64) {
        // `try_`: a duration too large for `Duration` is a no-op, not a panic.
        if let Ok(d) = std::time::Duration::try_from_secs_f64(secs) {
            std::thread::sleep(d);
        }
    }
}
