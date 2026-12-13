// SPDX-License-Identifier: GPL-3.0-or-later
//! Recording doubles for `Input`, `Screen` and `Clock`. They share one
//! virtual time, so a test runs instantly and can assert exact timings.
//! Each is a cheap handle (`Clone`) over shared state: give one copy to the
//! engine and keep one to look at.

use crate::traits::{
    Clock, Desktop, Found, FoundText, Frame, Input, InputError, PhysRegion, Screen, ScreenError,
    TypeOpts,
};
use macronaut_core::script::{Button, ImageTarget, SendAs, TextTarget};
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct ClockState {
    t: f64,
    sleeps: Vec<f64>,
    /// Set this flag once virtual time reaches this point.
    stop_at: Option<(f64, Arc<AtomicBool>)>,
}

/// Virtual time: `sleep` advances it by exactly what was asked.
#[derive(Clone, Default)]
pub struct FakeClock {
    s: Arc<Mutex<ClockState>>,
}

impl FakeClock {
    /// A clock at time zero.
    pub fn new() -> Self {
        Self::default()
    }
    /// The virtual time now.
    pub fn t(&self) -> f64 {
        lock(&self.s).t
    }
    /// Every individual sleep the engine asked the clock for.
    pub fn sleeps(&self) -> Vec<f64> {
        lock(&self.s).sleeps.clone()
    }
    /// Press Stop (set `flag`) when virtual time reaches `at`.
    pub fn stop_at(&self, at: f64, flag: Arc<AtomicBool>) {
        lock(&self.s).stop_at = Some((at, flag));
    }
    fn advance(&self, secs: f64) {
        let mut s = lock(&self.s);
        s.t += secs;
        if let Some((at, flag)) = &s.stop_at
            && s.t >= *at - 1e-12
        {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

impl Clock for FakeClock {
    fn now(&self) -> f64 {
        self.t()
    }
    fn sleep(&mut self, secs: f64) {
        if secs.is_finite() && secs > 0.0 {
            lock(&self.s).sleeps.push(secs);
            self.advance(secs);
        }
    }
}

/// One thing the engine did to the input backend.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    /// `move_to(x, y)`.
    Move(i32, i32),
    /// `button_down`.
    Down(Button),
    /// `button_up`.
    Up(Button),
    /// One wheel notch.
    Wheel(i32, i32),
    /// `key_down(name)`.
    KeyDown(String),
    /// `key_up(name)`.
    KeyUp(String),
    /// `type_text(text, opts)`.
    Type(String, TypeOpts),
}

type CallPred = Box<dyn Fn(&Call) -> bool + Send>;

struct InputState {
    clock: FakeClock,
    calls: Vec<(f64, Call)>,
    pos: Option<(i32, i32)>,
    /// Key names the backend does not know.
    unknown: HashSet<String>,
    /// A call that fails (the backend raising).
    fail_on: Option<CallPred>,
    /// Press Stop right after a matching call.
    stop_on: Option<(CallPred, Arc<AtomicBool>)>,
    default_send_as: SendAs,
    /// Where the user holds the pointer, whatever the engine moved.
    user_at: Option<(i32, i32)>,
}

/// Records every call with the fake clock's time.
#[derive(Clone)]
pub struct FakeInput {
    s: Arc<Mutex<InputState>>,
}

impl FakeInput {
    /// A backend on `clock`'s time, the pointer at (0, 0).
    pub fn new(clock: &FakeClock) -> Self {
        FakeInput {
            s: Arc::new(Mutex::new(InputState {
                clock: clock.clone(),
                calls: Vec::new(),
                pos: Some((0, 0)),
                unknown: HashSet::new(),
                fail_on: None,
                stop_on: None,
                default_send_as: SendAs::Chars,
                user_at: None,
            })),
        }
    }
    /// Every call with the time it was made.
    pub fn calls(&self) -> Vec<(f64, Call)> {
        lock(&self.s).calls.clone()
    }
    /// Every call, without times.
    pub fn just_calls(&self) -> Vec<Call> {
        lock(&self.s).calls.iter().map(|(_, c)| c.clone()).collect()
    }
    /// Forget the calls so far.
    pub fn clear(&self) {
        lock(&self.s).calls.clear();
    }
    /// Put the pointer somewhere; `None` makes the position unreadable.
    pub fn set_pos(&self, pos: Option<(i32, i32)>) {
        lock(&self.s).pos = pos;
    }
    /// The user takes the mouse: from now on the pointer reads as being
    /// here, wherever the engine moves it (`None`: the user lets go).
    pub fn set_user_moves_to(&self, at: Option<(i32, i32)>) {
        lock(&self.s).user_at = at;
    }
    /// Where the pointer is.
    pub fn pos(&self) -> Option<(i32, i32)> {
        lock(&self.s).pos
    }
    /// Make the backend reject this key name.
    pub fn set_unknown(&self, key: &str) {
        lock(&self.s).unknown.insert(key.to_string());
    }
    /// Make the backend fail on calls matching `f`.
    pub fn fail_on(&self, f: impl Fn(&Call) -> bool + Send + 'static) {
        lock(&self.s).fail_on = Some(Box::new(f));
    }
    /// Set `flag` (press Stop) right after a call matching `f`.
    pub fn stop_on(&self, f: impl Fn(&Call) -> bool + Send + 'static, flag: Arc<AtomicBool>) {
        lock(&self.s).stop_on = Some((Box::new(f), flag));
    }
    /// What `send_as: auto` resolves to.
    pub fn set_default_send_as(&self, s: SendAs) {
        lock(&self.s).default_send_as = s;
    }

    fn record(&self, c: Call) -> Result<(), InputError> {
        let mut s = lock(&self.s);
        if let Some(f) = &s.fail_on
            && f(&c)
        {
            return Err(InputError::Failed(format!("backend failed on {c:?}")));
        }
        if let Call::Move(x, y) = c
            && s.pos.is_some()
        {
            s.pos = Some((x, y));
        }
        let t = s.clock.t();
        if let Some((f, flag)) = &s.stop_on
            && f(&c)
        {
            flag.store(true, Ordering::SeqCst);
        }
        s.calls.push((t, c));
        Ok(())
    }
}

impl Input for FakeInput {
    fn move_to(&mut self, x: i32, y: i32) -> Result<(), InputError> {
        self.record(Call::Move(x, y))
    }
    fn position(&mut self) -> Option<(i32, i32)> {
        let s = lock(&self.s);
        s.user_at.or(s.pos)
    }
    fn button_down(&mut self, b: Button) -> Result<(), InputError> {
        self.record(Call::Down(b))
    }
    fn button_up(&mut self, b: Button) -> Result<(), InputError> {
        self.record(Call::Up(b))
    }
    fn wheel(&mut self, dx: i32, dy: i32) -> Result<(), InputError> {
        self.record(Call::Wheel(dx, dy))
    }
    fn key_down(&mut self, name: &str) -> Result<(), InputError> {
        if lock(&self.s).unknown.contains(name) {
            return Err(InputError::UnknownKey(name.to_string()));
        }
        self.record(Call::KeyDown(name.to_string()))
    }
    fn key_up(&mut self, name: &str) -> Result<(), InputError> {
        if lock(&self.s).unknown.contains(name) {
            return Err(InputError::UnknownKey(name.to_string()));
        }
        self.record(Call::KeyUp(name.to_string()))
    }
    fn type_text(
        &mut self,
        text: &str,
        opts: &TypeOpts,
        _keep_going: &dyn Fn() -> bool,
    ) -> Result<(), InputError> {
        self.record(Call::Type(text.to_string(), opts.clone()))
    }
    fn default_send_as(&self) -> SendAs {
        lock(&self.s).default_send_as
    }
}

struct ScreenState {
    frame: Result<Frame, ScreenError>,
    images: VecDeque<Result<Option<Found>, ScreenError>>,
    image_default: Result<Option<Found>, ScreenError>,
    texts: VecDeque<Result<Option<FoundText>, ScreenError>>,
    text_default: Result<Option<FoundText>, ScreenError>,
    image_ok: bool,
    text_ok: bool,
    existing: Option<HashSet<String>>,
    title: Option<String>,
    active: Option<PhysRegion>,
    window: Option<(String, String)>,
    maximized: bool,
    covered: bool,
    grabs: usize,
    finds: Vec<(String, Option<PhysRegion>)>,
    text_finds: Vec<(String, Option<PhysRegion>)>,
    titles: VecDeque<Option<String>>,
    id: Option<u64>,
    ids: VecDeque<Option<u64>>,
    shows: VecDeque<bool>,
    windows: Vec<String>,
    raised: Vec<String>,
    refuse_raise: bool,
    own: VecDeque<bool>,
    own_asks: Vec<(i32, i32)>,
}

/// Scripted answers: queued results first, then the default.
#[derive(Clone)]
pub struct FakeScreen {
    s: Arc<Mutex<ScreenState>>,
}

impl Default for FakeScreen {
    fn default() -> Self {
        Self::new()
    }
}

/// A plain frame of one colour, physical size = logical size.
pub fn solid_frame(w: u32, h: u32, rgb: [u8; 3]) -> Frame {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..w * h {
        rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    Frame {
        width: w,
        height: h,
        rgba,
        desktop: Desktop {
            x: 0,
            y: 0,
            w: w as i32,
            h: h as i32,
        },
    }
}

impl FakeScreen {
    /// A screen with a black 64x48 frame where nothing is ever found.
    pub fn new() -> Self {
        FakeScreen {
            s: Arc::new(Mutex::new(ScreenState {
                frame: Ok(solid_frame(64, 48, [0, 0, 0])),
                images: VecDeque::new(),
                image_default: Ok(None),
                texts: VecDeque::new(),
                text_default: Ok(None),
                image_ok: true,
                text_ok: true,
                existing: None,
                title: None,
                active: None,
                window: None,
                maximized: false,
                covered: false,
                grabs: 0,
                finds: Vec::new(),
                text_finds: Vec::new(),
                titles: VecDeque::new(),
                id: None,
                ids: VecDeque::new(),
                shows: VecDeque::new(),
                windows: Vec::new(),
                raised: Vec::new(),
                refuse_raise: false,
                own: VecDeque::new(),
                own_asks: Vec::new(),
            })),
        }
    }
    /// What every grab returns.
    pub fn set_frame(&self, f: Result<Frame, ScreenError>) {
        lock(&self.s).frame = f;
    }
    /// Queue the answer to the next image search.
    pub fn push_image(&self, r: Result<Option<Found>, ScreenError>) {
        lock(&self.s).images.push_back(r);
    }
    /// The answer once the queue is empty.
    pub fn set_image_default(&self, r: Result<Option<Found>, ScreenError>) {
        lock(&self.s).image_default = r;
    }
    /// Queue the answer to the next text search.
    pub fn push_text(&self, r: Result<Option<FoundText>, ScreenError>) {
        lock(&self.s).texts.push_back(r);
    }
    /// Whether the matcher and OCR work.
    pub fn set_available(&self, image: bool, text: bool) {
        let mut s = lock(&self.s);
        s.image_ok = image;
        s.text_ok = text;
    }
    /// Only these template paths exist (default: every path exists).
    pub fn set_existing(&self, paths: &[&str]) {
        lock(&self.s).existing = Some(paths.iter().map(|p| p.to_string()).collect());
    }
    /// The foreground window title.
    pub fn set_title(&self, t: Option<&str>) {
        lock(&self.s).title = t.map(str::to_string);
    }
    /// Queue the answer to the next title read (then `set_title`'s).
    pub fn push_title(&self, t: Option<&str>) {
        lock(&self.s).titles.push_back(t.map(str::to_string));
    }
    /// Which window is in front, by handle.
    pub fn set_foreground_id(&self, id: Option<u64>) {
        lock(&self.s).id = id;
    }
    /// Queue the answer to the next handle read (then `set_foreground_id`'s).
    pub fn push_foreground_id(&self, id: Option<u64>) {
        lock(&self.s).ids.push_back(id);
    }
    /// Queue the answer to the next "does this point show the window in
    /// front" (then `set_covered`'s).
    pub fn push_front_shows(&self, shows: bool) {
        lock(&self.s).shows.push_back(shows);
    }
    /// The titles of every visible window.
    pub fn set_windows(&self, titles: &[&str]) {
        lock(&self.s).windows = titles.iter().map(|t| t.to_string()).collect();
    }
    /// The windows asked to come to the front, in order.
    pub fn raised(&self) -> Vec<String> {
        lock(&self.s).raised.clone()
    }
    /// Windows refuses to bring any window forward.
    pub fn refuse_raise(&self) {
        lock(&self.s).refuse_raise = true;
    }
    /// Where the window in front is, in frame pixels.
    pub fn set_active_window(&self, r: Option<PhysRegion>) {
        lock(&self.s).active = r;
    }
    /// Which program and window class is in front.
    pub fn set_foreground(&self, w: Option<(&str, &str)>) {
        lock(&self.s).window = w.map(|(p, c)| (p.to_string(), c.to_string()));
    }
    /// Queue the answer to the next "is this point over Macronaut?" (then
    /// no).
    pub fn push_own_window(&self, over: bool) {
        lock(&self.s).own.push_back(over);
    }
    /// Every point the engine asked about, in order.
    pub fn own_asks(&self) -> Vec<(i32, i32)> {
        lock(&self.s).own_asks.clone()
    }
    /// Whether the window in front is maximised.
    pub fn set_maximized(&self, maximized: bool) {
        lock(&self.s).maximized = maximized;
    }
    /// Whether another window lies over the window in front everywhere.
    pub fn set_covered(&self, covered: bool) {
        lock(&self.s).covered = covered;
    }
    /// How many grabs were taken.
    pub fn grabs(&self) -> usize {
        lock(&self.s).grabs
    }
    /// Every image search: (path, region).
    pub fn finds(&self) -> Vec<(String, Option<PhysRegion>)> {
        lock(&self.s).finds.clone()
    }
    /// Every text search: (text, region).
    pub fn text_finds(&self) -> Vec<(String, Option<PhysRegion>)> {
        lock(&self.s).text_finds.clone()
    }
}

impl Screen for FakeScreen {
    fn grab(&mut self) -> Result<Frame, ScreenError> {
        let mut s = lock(&self.s);
        s.grabs += 1;
        s.frame.clone()
    }
    fn find_image(
        &mut self,
        _frame: &Frame,
        target: &ImageTarget,
        region: Option<PhysRegion>,
        _keep_going: &dyn Fn() -> bool,
    ) -> Result<Option<Found>, ScreenError> {
        let mut s = lock(&self.s);
        s.finds.push((target.image_path.clone(), region));
        match s.images.pop_front() {
            Some(r) => r,
            None => s.image_default.clone(),
        }
    }
    fn find_text(
        &mut self,
        _frame: &Frame,
        _target: &TextTarget,
        text: &str,
        region: Option<PhysRegion>,
    ) -> Result<Option<FoundText>, ScreenError> {
        let mut s = lock(&self.s);
        s.text_finds.push((text.to_string(), region));
        match s.texts.pop_front() {
            Some(r) => r,
            None => s.text_default.clone(),
        }
    }
    fn available_image(&self) -> bool {
        lock(&self.s).image_ok
    }
    fn available_text(&self) -> bool {
        lock(&self.s).text_ok
    }
    fn template_exists(&self, path: &str) -> bool {
        match &lock(&self.s).existing {
            Some(set) => set.contains(path),
            None => true,
        }
    }
    fn foreground_window_title(&mut self) -> Option<String> {
        let mut s = lock(&self.s);
        match s.titles.pop_front() {
            Some(t) => t,
            None => s.title.clone(),
        }
    }
    fn active_window_region(&mut self, _frame: &Frame) -> Option<PhysRegion> {
        lock(&self.s).active
    }
    fn front_shows(&mut self, _frame: &Frame, _x: i32, _y: i32) -> bool {
        let mut s = lock(&self.s);
        match s.shows.pop_front() {
            Some(b) => b,
            None => !s.covered,
        }
    }
    fn foreground_window(&mut self) -> Option<(String, String)> {
        lock(&self.s).window.clone()
    }
    fn foreground_maximized(&mut self) -> Option<bool> {
        let s = lock(&self.s);
        s.window.as_ref().map(|_| s.maximized)
    }
    fn foreground_id(&mut self) -> Option<u64> {
        let mut s = lock(&self.s);
        match s.ids.pop_front() {
            Some(id) => id,
            None => s.id,
        }
    }
    fn window_titles(&mut self) -> Vec<String> {
        lock(&self.s).windows.clone()
    }
    fn own_window_at(&mut self, x: i32, y: i32) -> bool {
        let mut s = lock(&self.s);
        s.own_asks.push((x, y));
        s.own.pop_front().unwrap_or(false)
    }
    fn bring_to_front(&mut self, title: &str) {
        let mut s = lock(&self.s);
        s.raised.push(title.to_string());
        if !s.refuse_raise {
            s.title = Some(title.to_string());
        }
    }
}
