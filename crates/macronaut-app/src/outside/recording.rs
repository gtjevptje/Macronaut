// SPDX-License-Identifier: GPL-3.0-or-later
//! A recording session: live keyboard and mouse through the
//! [`Recorder`] on a thread of its own, and the recorded steps laid on the
//! canvas as one chain right of what is there.

use super::recorder::{Input, Step, insert_gap_waits};
use macronaut_core::script::{Kind, Port, Script};
use macronaut_win::hooks::{HookEvent, MouseAction};

/// How far right of the rightmost node the chain starts, as in 2.3.7.
pub const CHAIN_DX: f64 = 240.0;
/// The first step's y.
pub const CHAIN_Y0: f64 = -20.0;
/// The distance between two steps of the chain.
pub const CHAIN_DY: f64 = 104.0;

/// Lays `steps` on `script` as one chain, every pause of half a second or
/// more as a Wait step of its own, wired step to step, with Start wired to
/// its head when Start leads nowhere yet. Returns the ids of the new
/// nodes, first to last.
pub fn lay_out(script: &mut Script, steps: Vec<Step>) -> Vec<String> {
    let x = script
        .nodes
        .iter()
        .map(|n| n.pos[0])
        .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))))
        .unwrap_or(0.0)
        + CHAIN_DX;
    let mut y = CHAIN_Y0;
    let mut ids: Vec<String> = Vec::new();
    for step in insert_gap_waits(steps) {
        let id = script.add(step.into_kind(), x, y);
        if let Some(prev) = ids.last() {
            script.connect(prev, Port::Out, &id);
        }
        ids.push(id);
        y += CHAIN_DY;
    }
    let start = script
        .nodes
        .iter()
        .find(|n| matches!(n.kind, Kind::Start))
        .map(|n| n.id.clone());
    if let (Some(start), Some(first)) = (start, ids.first())
        && script.target(&start, Port::Out).is_none()
    {
        script.connect(&start, Port::Out, first);
    }
    ids
}

/// What a finished recording leaves: the chain on the canvas, its last
/// step selected and in view, and the script marked as changed at once
/// (the window may be minimised, drawing no frame that would notice, when
/// the tray's Quit asks about unsaved work).
pub fn take_into(app: &mut crate::app::App, steps: Vec<Step>) {
    let ids = lay_out(&mut app.script, steps);
    if let Some(last) = ids.last() {
        app.canvas.selected = std::iter::once(last.clone()).collect();
        app.canvas.request_fit();
        app.dirty = app.script != app.saved;
    }
}

/// A hook event as recorder input; `None` for what the recorder skips:
/// input a program injected (a run's own clicks, another macro tool) and
/// keys the hook could not name. `own_window` says whether a press landed
/// on one of Macronaut's windows.
pub fn input_of(ev: &HookEvent, own_window: impl Fn(i32, i32) -> bool) -> Option<Input> {
    match ev {
        HookEvent::Key(k) if !k.injected => Some(Input::Key {
            name: k.name.clone()?,
            down: k.down,
        }),
        HookEvent::Mouse(m) if !m.injected => Some(match m.action {
            MouseAction::Move => Input::Move { x: m.x, y: m.y },
            MouseAction::Down(button) => Input::Press {
                button,
                x: m.x,
                y: m.y,
                own_window: own_window(m.x, m.y),
            },
            MouseAction::Up(button) => Input::Release {
                button,
                x: m.x,
                y: m.y,
            },
            MouseAction::Wheel { horizontal, delta } => Input::Wheel { horizontal, delta },
        }),
        _ => None,
    }
}

#[cfg(windows)]
pub use sys::Session;

#[cfg(windows)]
mod sys {
    use super::super::recorder::{Flow, Recorder, Step};
    use super::input_of;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    /// A recording in progress. Dropping it removes the hooks.
    pub struct Session {
        hooks: Option<macronaut_win::hooks::Hooks>,
        thread: Option<JoinHandle<()>>,
        stop: Arc<AtomicBool>,
        /// The steps, once the recording ended (stop key or [`Session::stop`]).
        pub done: Receiver<Vec<Step>>,
    }

    impl Session {
        /// Installs keyboard and mouse hooks and starts recording.
        pub fn start(wake: impl Fn() + Send + 'static) -> Result<Session, String> {
            let (hooks, events) =
                macronaut_win::hooks::Hooks::install(true, true).map_err(|e| e.to_string())?;
            let stop = Arc::new(AtomicBool::new(false));
            let (tx, done) = channel();
            let flag = stop.clone();
            let thread = std::thread::Builder::new()
                .name("macronaut-recorder".into())
                .spawn(move || {
                    // Event times are stamped on arrival: the hook's own
                    // clock ticks too coarsely for double-click timing.
                    let t0 = Instant::now();
                    let mut rec = Recorder::new(0.0);
                    let own = |x, y| macronaut_win::desktop::own_window_at(x, y);
                    while !flag.load(Ordering::Relaxed) {
                        match events.recv_timeout(Duration::from_millis(50)) {
                            Ok(ev) => {
                                let Some(input) = input_of(&ev, own) else {
                                    continue;
                                };
                                if rec.feed(input, t0.elapsed().as_secs_f64()) == Flow::Stop {
                                    break;
                                }
                            }
                            Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    let _ = tx.send(rec.finish(t0.elapsed().as_secs_f64()));
                    wake();
                })
                .map_err(|e| e.to_string())?;
            Ok(Session {
                hooks: Some(hooks),
                thread: Some(thread),
                stop,
                done,
            })
        }

        /// Ends the recording; the steps arrive on [`Session::done`].
        pub fn stop(&self) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            self.hooks = None;
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_core::script::{Button, Click, Node, Wait};
    use macronaut_win::hooks::{KeyEvent, MouseEvent};

    fn step(kind: Kind) -> Step {
        Step {
            kind,
            delay_ms: 0.0,
        }
    }

    #[test]
    fn the_chain_goes_right_of_the_script_and_start_leads_to_it() {
        let mut s = Script::default();
        s.nodes.push(Node::new("start", Kind::Start, 0.0, 0.0));
        s.nodes
            .push(Node::new("w", Kind::Wait(Wait::default()), 300.0, 80.0));
        let ids = lay_out(
            &mut s,
            vec![
                step(Kind::Click(Click::default())),
                step(Kind::Wait(Wait::default())),
            ],
        );
        assert_eq!(ids.len(), 2);
        let a = s.node(&ids[0]).map(|n| n.pos);
        let b = s.node(&ids[1]).map(|n| n.pos);
        assert_eq!(a, Some([540.0, -20.0]));
        assert_eq!(b, Some([540.0, 84.0]));
        assert_eq!(s.target(&ids[0], Port::Out), Some(ids[1].as_str()));
        assert_eq!(s.target("start", Port::Out), Some(ids[0].as_str()));
    }

    #[test]
    fn a_wired_start_is_left_alone_and_an_empty_canvas_starts_at_240() {
        let mut s = Script::default();
        s.nodes.push(Node::new("start", Kind::Start, -500.0, 0.0));
        s.nodes
            .push(Node::new("w", Kind::Wait(Wait::default()), -400.0, 0.0));
        s.connect("start", Port::Out, "w");
        let ids = lay_out(&mut s, vec![step(Kind::Click(Click::default()))]);
        assert_eq!(s.target("start", Port::Out), Some("w"));
        assert_eq!(s.node(&ids[0]).map(|n| n.pos), Some([-160.0, -20.0]));
        let mut empty = Script::default();
        let ids = lay_out(&mut empty, vec![step(Kind::Click(Click::default()))]);
        assert_eq!(empty.node(&ids[0]).map(|n| n.pos), Some([240.0, -20.0]));
        assert!(lay_out(&mut empty, vec![]).is_empty());
    }

    #[test]
    fn a_recording_marks_the_script_changed_and_selects_its_last_step() {
        let design = crate::theme::Design::load().unwrap();
        let mut app = crate::app::App::new(design, crate::demo::script(), "t");
        assert!(!app.dirty);
        take_into(&mut app, vec![]);
        assert!(!app.dirty, "an empty recording changes nothing");
        take_into(
            &mut app,
            vec![
                step(Kind::Click(Click::default())),
                step(Kind::Wait(Wait::default())),
            ],
        );
        assert!(app.dirty);
        assert_eq!(app.canvas.selected.len(), 1);
        let last = app.canvas.selected.iter().next().cloned().unwrap();
        assert!(matches!(
            app.script.node(&last).map(|n| &n.kind),
            Some(Kind::Wait(_))
        ));
    }

    #[test]
    fn injected_input_is_not_recorded_and_presses_know_their_window() {
        let key = |injected| {
            HookEvent::Key(KeyEvent {
                vk: 0x41,
                scan: 0x1e,
                extended: false,
                down: true,
                injected,
                time_ms: 0,
                name: Some("a".into()),
            })
        };
        let none = |_, _| false;
        assert_eq!(
            input_of(&key(false), none),
            Some(Input::Key {
                name: "a".into(),
                down: true
            })
        );
        assert_eq!(input_of(&key(true), none), None);
        let press = HookEvent::Mouse(MouseEvent {
            x: -50,
            y: 10,
            action: MouseAction::Down(Button::Left),
            injected: false,
            time_ms: 0,
        });
        let mine = |x: i32, _| x < 0;
        assert_eq!(
            input_of(&press, mine),
            Some(Input::Press {
                button: Button::Left,
                x: -50,
                y: 10,
                own_window: true
            })
        );
    }
}
