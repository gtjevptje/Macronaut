// SPDX-License-Identifier: GPL-3.0-or-later
//! The recorder: live input in, script steps out. Pure: the hook thread stamps each event with a fine
//! clock and feeds it here, so every rule runs in tests without a hook.
//!
//! A step is built when it is known what it was: a press becomes a click,
//! and its release may turn it into a drag or a held click; keys become a
//! step when the last of an overlapping group is released, so two keys
//! held together stay together. Pauses of [`GAP_WAIT_MS`] or more become
//! Wait steps of their own when the recording ends.

use macronaut_core::motion::DRAG_SETTLE_MS;
use macronaut_core::script::{
    Button, Click, Direction, Drag, Key, KeyMode, Kind, Modifier, Move, Scroll, Wait,
};
use std::collections::BTreeSet;

/// Two clicks of one button this close in time are a double-click.
pub const DBLCLICK_S: f64 = 0.40;
/// ...and this close in place, on both axes.
pub const DBLCLICK_PX: i32 = 6;
/// A press that moved further than this before its release is a drag:
/// further than a hand shakes while clicking, closer than any real drag.
pub const DRAG_PX: i32 = 12;
/// A press held this long is a held click.
pub const HOLD_S: f64 = 0.35;
/// A pointer that stops this long has been put somewhere on purpose.
pub const DWELL_S: f64 = 0.40;
/// A rest only counts as somewhere else this far from where the last step
/// left the pointer.
pub const REST_PX: i32 = 24;
/// Wheel notches this close together are one spin.
pub const SCROLL_MERGE_S: f64 = 0.40;
/// A key held this long is a deliberate hold, not a tap.
pub const HOLD_MIN_MS: f64 = 300.0;
/// Steps this close to the stop are the stop itself (the click on Stop).
pub const STOP_GRACE_S: f64 = 0.25;
/// A pause at least this long becomes a Wait step of its own.
pub const GAP_WAIT_MS: f64 = 500.0;

/// The keys that end a recording and are never recorded. `esc` is the
/// hook's name for Escape; `escape` is kept for the spelling 2.3.7 used.
pub const STOP_KEYS: [&str; 3] = ["f8", "esc", "escape"];

/// One input event as the recorder reads it.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// A key went down or up, by the hook's name (`a`, `f5`, `shift_l`).
    Key {
        /// The key's name.
        name: String,
        /// Down (true) or up.
        down: bool,
    },
    /// A mouse button went down.
    Press {
        /// Which button.
        button: Button,
        /// Where, desktop pixels.
        x: i32,
        /// Where, desktop pixels.
        y: i32,
        /// The press landed on one of Macronaut's own windows.
        own_window: bool,
    },
    /// A mouse button came up.
    Release {
        /// Which button.
        button: Button,
        /// Where, desktop pixels.
        x: i32,
        /// Where, desktop pixels.
        y: i32,
    },
    /// The wheel turned.
    Wheel {
        /// The tilt wheel.
        horizontal: bool,
        /// 1/120 notches, positive up or right.
        delta: i32,
    },
    /// The pointer moved.
    Move {
        /// Where, desktop pixels.
        x: i32,
        /// Where, desktop pixels.
        y: i32,
    },
}

/// What a fed event means for the recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// Keep recording.
    Go,
    /// A stop key was pressed: finish now.
    Stop,
}

/// A recorded step: what it does and the pause before it, in ms.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// What the step does (Click, Drag, Move, Scroll, Key or Wait).
    pub kind: Kind,
    /// The pause before it, milliseconds.
    pub delay_ms: f64,
}

impl Step {
    /// The step as a node kind, its pause written as the step's gap.
    pub fn into_kind(self) -> Kind {
        let mut kind = self.kind;
        if let Some(c) = kind.common_mut() {
            c.gap_ms = self.delay_ms.max(0.0);
        }
        kind
    }
}

/// A step and when it was last touched.
#[derive(Clone, Debug)]
struct Rec {
    step: Step,
    at: f64,
    scroll_started: Option<f64>,
}

/// A key that is down.
#[derive(Clone, Debug)]
struct HeldKey {
    name: String,
    down_t: f64,
    delay_ms: f64,
    mods: BTreeSet<Modifier>,
}

/// A key that went down and up, waiting for the rest of its chord.
#[derive(Clone, Debug)]
struct ChordRec {
    key: String,
    down_t: f64,
    up_t: f64,
    delay_ms: f64,
    mods: BTreeSet<Modifier>,
}

/// A modifier that is down: when, and whether a step has claimed it.
#[derive(Clone, Copy, Debug)]
struct ModInfo {
    m: Modifier,
    down_t: f64,
    used: bool,
}

/// The recorder's state between events. Times are seconds on one clock.
#[derive(Debug)]
pub struct Recorder {
    t_last: f64,
    recs: Vec<Rec>,
    mods: Vec<ModInfo>,
    down: Vec<(Button, f64, usize)>,
    keys_down: Vec<HeldKey>,
    chord: Vec<ChordRec>,
    last_move: Option<(i32, i32, f64)>,
    rest: Option<(i32, i32, f64)>,
    last_pos: Option<(i32, i32)>,
}

/// The modifier a key name is, if any.
fn modifier(name: &str) -> Option<Modifier> {
    macronaut_win::keys::Modifier::from_name(name).map(|m| match m {
        macronaut_win::keys::Modifier::Ctrl => Modifier::Ctrl,
        macronaut_win::keys::Modifier::Alt => Modifier::Alt,
        macronaut_win::keys::Modifier::Shift => Modifier::Shift,
        macronaut_win::keys::Modifier::Win => Modifier::Win,
    })
}

fn near(a: (i32, i32), b: (i32, i32), px: i32) -> bool {
    (a.0 - b.0).abs() <= px && (a.1 - b.1).abs() <= px
}

impl Recorder {
    /// A recording that starts at `t0`.
    pub fn new(t0: f64) -> Recorder {
        Recorder {
            t_last: t0,
            recs: Vec::new(),
            mods: Vec::new(),
            down: Vec::new(),
            keys_down: Vec::new(),
            chord: Vec::new(),
            last_move: None,
            rest: None,
            last_pos: None,
        }
    }

    /// Takes one event at time `now`.
    pub fn feed(&mut self, input: Input, now: f64) -> Flow {
        match input {
            Input::Key { name, down: true } => return self.key_down(&name.to_lowercase(), now),
            Input::Key { name, down: false } => self.key_up(&name.to_lowercase(), now),
            Input::Press {
                button,
                x,
                y,
                own_window,
            } => {
                // A press on Macronaut's own window is the user working
                // Macronaut; its release then finds nothing and is
                // dropped too.
                if !own_window {
                    self.press(button, x, y, now);
                }
            }
            Input::Release { button, x, y } => self.release(button, x, y, now),
            Input::Wheel { horizontal, delta } => self.wheel(horizontal, delta, now),
            Input::Move { x, y } => self.moved(x, y, now),
        }
        Flow::Go
    }

    /// Ends the recording at `now` and returns its steps, each with the
    /// pause before it; [`insert_gap_waits`] turns the long pauses into
    /// Wait steps when they are laid on the canvas.
    pub fn finish(mut self, now: f64) -> Vec<Step> {
        // The last moment before a stop is the stop itself.
        while self.recs.last().is_some_and(|r| now - r.at < STOP_GRACE_S) {
            self.recs.pop();
        }
        // Keys still held keep their hold, measured up to now. Each is
        // taken out before it is finished, so the last one flushes the
        // chord rather than waiting for keys that will never come up.
        self.keys_down.sort_by(|a, b| a.down_t.total_cmp(&b.down_t));
        while !self.keys_down.is_empty() {
            let k = self.keys_down.remove(0);
            self.finish_key(k, now);
        }
        self.flush_chord();
        self.recs.into_iter().map(|r| r.step).collect()
    }

    fn delay(&mut self, now: f64) -> f64 {
        let ms = (now - self.t_last) * 1000.0;
        self.t_last = now;
        ms
    }

    fn append(&mut self, kind: Kind, delay_ms: f64, now: f64) -> usize {
        match &kind {
            Kind::Click(c) => self.last_pos = Some((c.x, c.y)),
            Kind::Move(m) => self.last_pos = Some((m.x, m.y)),
            Kind::Drag(d) => self.last_pos = Some((d.to_x, d.to_y)),
            _ => {}
        }
        self.recs.push(Rec {
            step: Step { kind, delay_ms },
            at: now,
            scroll_started: None,
        });
        self.recs.len() - 1
    }

    /// The modifiers held now, in their canonical order, claimed by the
    /// step being made so their release does not become a step of its own.
    fn claim_mods(&mut self) -> Vec<Modifier> {
        for m in &mut self.mods {
            m.used = true;
        }
        let set: BTreeSet<Modifier> = self.mods.iter().map(|m| m.m).collect();
        set.into_iter().collect()
    }

    fn moved(&mut self, x: i32, y: i32, now: f64) {
        // Pauses inside a drag belong to the drag.
        if !self.down.is_empty() {
            self.last_move = None;
            return;
        }
        let last = self.last_move.replace((x, y, now));
        let Some((lx, ly, lt)) = last else {
            return;
        };
        if now - lt < DWELL_S {
            return;
        }
        // The pointer always leaves what it just clicked; that is no hover.
        if self.last_pos.is_some_and(|p| near(p, (lx, ly), REST_PX)) {
            return;
        }
        self.rest = Some((lx, ly, lt));
    }

    /// Writes a pending hover as a Move step before whatever comes next;
    /// `at` is where that next step acts, if anywhere.
    fn flush_rest(&mut self, at: Option<(i32, i32)>, now: f64) {
        let Some((rx, ry, rt)) = self.rest.take() else {
            return;
        };
        if at.is_some_and(|a| near(a, (rx, ry), REST_PX)) {
            return;
        }
        let delay = ((rt - self.t_last) * 1000.0).max(0.0);
        self.append(
            Kind::Move(Move {
                x: rx,
                y: ry,
                ..Default::default()
            }),
            delay,
            now,
        );
        self.t_last = rt;
    }

    fn press(&mut self, button: Button, x: i32, y: i32, now: f64) {
        self.flush_rest(Some((x, y)), now);
        if let Some(last) = self.recs.last_mut()
            && let Kind::Click(c) = &mut last.step.kind
            && c.button == button
            && c.clicks == 1
            && !c.hold
            && now - last.at <= DBLCLICK_S
            && near((c.x, c.y), (x, y), DBLCLICK_PX)
        {
            c.clicks = 2;
            last.at = now;
            let idx = self.recs.len() - 1;
            self.down.retain(|d| d.0 != button);
            self.down.push((button, now, idx));
            self.t_last = now;
            return;
        }
        let delay = self.delay(now);
        let mods = self.claim_mods();
        let idx = self.append(
            Kind::Click(Click {
                x,
                y,
                button,
                clicks: 1,
                mods,
                ..Default::default()
            }),
            delay,
            now,
        );
        self.down.retain(|d| d.0 != button);
        self.down.push((button, now, idx));
    }

    fn release(&mut self, button: Button, x: i32, y: i32, now: f64) {
        let Some(pos) = self.down.iter().position(|d| d.0 == button) else {
            return;
        };
        let (_, press_t, idx) = self.down.remove(pos);
        let held = now - press_t;
        let Some(rec) = self.recs.get_mut(idx) else {
            return;
        };
        let Kind::Click(c) = &rec.step.kind else {
            return;
        };
        // A press that moved is a drag, checked before the hold because a
        // drag is nearly always held long enough to be one. A double-click
        // never becomes a drag.
        if c.clicks == 1 && !c.hold && !near((c.x, c.y), (x, y), DRAG_PX) {
            let travel = (held * 1000.0 - 2.0 * DRAG_SETTLE_MS).max(0.0).trunc();
            rec.step.kind = Kind::Drag(Drag {
                x: c.x,
                y: c.y,
                to_x: x,
                to_y: y,
                button: c.button,
                duration_ms: travel,
                mods: c.mods.clone(),
                ..Default::default()
            });
            rec.at = now;
            self.last_pos = Some((x, y));
            self.t_last = now;
            return;
        }
        if held >= HOLD_S
            && c.clicks == 1
            && let Kind::Click(c) = &mut rec.step.kind
        {
            c.hold = true;
            c.hold_ms = (held * 1000.0).trunc();
            rec.at = now;
            self.t_last = now;
        }
    }

    fn wheel(&mut self, horizontal: bool, delta: i32, now: f64) {
        if delta == 0 {
            return;
        }
        let direction = match (horizontal, delta > 0) {
            (true, true) => Direction::Right,
            (true, false) => Direction::Left,
            (false, true) => Direction::Up,
            (false, false) => Direction::Down,
        };
        let n = (delta.unsigned_abs() / 120).max(1);
        // No point: a wheel step acts wherever the pointer was left, and the
        // hover is what left it there.
        self.flush_rest(None, now);
        if let Some(last) = self.recs.last_mut()
            && let Kind::Scroll(s) = &mut last.step.kind
            && s.direction == direction
            && now - last.at <= SCROLL_MERGE_S
        {
            s.amount = s.amount.saturating_add(n);
            // n notches span n - 1 gaps, and the engine waits only between
            // them.
            if let Some(started) = last.scroll_started
                && s.amount > 1
                && now > started
            {
                s.speed_nps = f64::from(s.amount - 1) / (now - started);
            }
            last.at = now;
            self.t_last = now;
            return;
        }
        let mods = self.claim_mods();
        let delay = self.delay(now);
        let idx = self.append(
            Kind::Scroll(Scroll {
                direction,
                amount: n,
                speed_nps: 0.0,
                at_cursor: true,
                mods,
                ..Default::default()
            }),
            delay,
            now,
        );
        if let Some(r) = self.recs.get_mut(idx) {
            r.scroll_started = Some(now);
        }
    }

    fn key_down(&mut self, name: &str, now: f64) -> Flow {
        let stop = STOP_KEYS.contains(&name);
        if !stop {
            self.flush_rest(None, now);
        }
        if let Some(m) = modifier(name) {
            if !self.mods.iter().any(|i| i.m == m) {
                self.mods.push(ModInfo {
                    m,
                    down_t: now,
                    used: false,
                });
            }
            return Flow::Go;
        }
        if stop {
            return Flow::Stop;
        }
        // The OS repeats a held key; the step is made once, at release.
        if self.keys_down.iter().any(|k| k.name == name) {
            return Flow::Go;
        }
        let delay_ms = self.delay(now);
        for m in &mut self.mods {
            m.used = true;
        }
        let mods = self.mods.iter().map(|m| m.m).collect();
        self.keys_down.push(HeldKey {
            name: name.to_string(),
            down_t: now,
            delay_ms,
            mods,
        });
        Flow::Go
    }

    fn key_up(&mut self, name: &str, now: f64) {
        if let Some(m) = modifier(name) {
            let Some(pos) = self.mods.iter().position(|i| i.m == m) else {
                return;
            };
            let info = self.mods.remove(pos);
            // Only a modifier held alone, and long enough, is a step.
            let held_ms = (now - info.down_t) * 1000.0;
            if !info.used && held_ms >= HOLD_MIN_MS {
                let delay = (info.down_t - self.t_last) * 1000.0;
                self.append(
                    Kind::Key(Key {
                        keys: vec![m.as_str().to_string()],
                        mode: KeyMode::Hold,
                        hold_ms: held_ms.trunc(),
                        ..Default::default()
                    }),
                    delay,
                    now,
                );
                self.t_last = now;
            }
            return;
        }
        let Some(pos) = self.keys_down.iter().position(|k| k.name == name) else {
            return;
        };
        let k = self.keys_down.remove(pos);
        self.finish_key(k, now);
    }

    /// One press-and-release joins the chord; the chord is written once no
    /// other key is down.
    fn finish_key(&mut self, k: HeldKey, now: f64) {
        self.chord.push(ChordRec {
            key: k.name,
            down_t: k.down_t,
            up_t: now,
            delay_ms: k.delay_ms,
            mods: k.mods,
        });
        if self.keys_down.is_empty() {
            self.flush_chord();
        }
    }

    /// Writes the chord: one step per stretch of time in which the same
    /// keys were down. Stretches shorter than a hold hand their time to the
    /// next step's delay, so the whole takes as long as it did.
    fn flush_chord(&mut self) {
        let recs = std::mem::take(&mut self.chord);
        let Some(first) = recs.first() else {
            return;
        };
        if recs.len() == 1 {
            let r = first.clone();
            self.emit_keys(
                vec![r.key],
                &r.mods,
                (r.up_t - r.down_t) * 1000.0,
                r.delay_ms,
                r.up_t,
            );
            self.t_last = r.up_t;
            return;
        }
        let mut edges: Vec<f64> = recs.iter().flat_map(|r| [r.down_t, r.up_t]).collect();
        edges.sort_by(f64::total_cmp);
        edges.dedup();
        let mut gap_ms = recs
            .iter()
            .min_by(|a, b| a.down_t.total_cmp(&b.down_t))
            .map_or(0.0, |r| r.delay_ms);
        for w in edges.windows(2) {
            let (t0, t1) = (w[0], w[1]);
            let held_ms = (t1 - t0) * 1000.0;
            let mut down: Vec<&ChordRec> = recs
                .iter()
                .filter(|r| r.down_t <= t0 && r.up_t >= t1)
                .collect();
            if down.is_empty() || held_ms < HOLD_MIN_MS {
                gap_ms += held_ms;
                continue;
            }
            down.sort_by(|a, b| a.down_t.total_cmp(&b.down_t));
            let mods: BTreeSet<Modifier> =
                down.iter().flat_map(|r| r.mods.iter().copied()).collect();
            let keys = down.iter().map(|r| r.key.clone()).collect();
            self.emit_keys(keys, &mods, held_ms, gap_ms, t1);
            gap_ms = 0.0;
        }
        if let Some(last) = edges.last() {
            self.t_last = *last;
        }
    }

    /// One key or combination step; `keys` in press order, the modifiers
    /// put in front in their canonical order.
    fn emit_keys(
        &mut self,
        keys: Vec<String>,
        mods: &BTreeSet<Modifier>,
        held_ms: f64,
        delay_ms: f64,
        at: f64,
    ) {
        let mut all: Vec<String> = mods.iter().map(|m| m.as_str().to_string()).collect();
        all.extend(keys);
        let hold = held_ms >= HOLD_MIN_MS;
        self.append(
            Kind::Key(Key {
                keys: all,
                mode: if hold { KeyMode::Hold } else { KeyMode::Tap },
                hold_ms: if hold { held_ms.trunc() } else { 0.0 },
                ..Default::default()
            }),
            delay_ms,
            at,
        );
    }
}

/// Puts a Wait step before every step whose pause is [`GAP_WAIT_MS`] or
/// longer, and moves the pause into it; the total time stays the same.
pub fn insert_gap_waits(steps: Vec<Step>) -> Vec<Step> {
    let mut out = Vec::with_capacity(steps.len());
    for mut s in steps {
        if s.delay_ms >= GAP_WAIT_MS {
            out.push(Step {
                kind: Kind::Wait(Wait {
                    ms: s.delay_ms.round(),
                    ..Default::default()
                }),
                delay_ms: 0.0,
            });
            s.delay_ms = 0.0;
        }
        out.push(s);
    }
    out
}

#[cfg(test)]
#[path = "recorder_tests.rs"]
mod tests;
