// SPDX-License-Identifier: GPL-3.0-or-later
//! The global hotkey listener: one low-level keyboard hook, read on a
//! thread of its own by two matchers (the main keys and the panic key),
//! each fired key sent to the window as a [`Fired`] and the window woken.
//! The hook never swallows a key: the application in front still gets it.

use super::routing::{Bindings, Fired};
use macronaut_win::hooks::HookEvent;
use macronaut_win::hotkeys::Matcher;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

/// The keys a listener thread matches, swapped in whole by the window.
#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<(u64, Bindings)>>);

impl Shared {
    /// Arms `b`.
    pub fn set(&self, b: Bindings) {
        let mut g = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        g.0 += 1;
        g.1 = b;
    }

    /// The generation and keys armed now.
    fn get(&self) -> (u64, Bindings) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The two matchers, rebuilt when the window arms new keys. A key held
/// while the keys change does not fire on its auto-repeat.
struct Matchers {
    generation: u64,
    main: Matcher<Fired>,
    panic: Matcher<Fired>,
}

impl Matchers {
    fn new() -> Matchers {
        Matchers {
            generation: u64::MAX,
            main: Matcher::new(Vec::<(Fired, String)>::new()),
            panic: Matcher::new(Vec::<(Fired, String)>::new()),
        }
    }

    fn refresh(&mut self, shared: &Shared) {
        let (generation, b) = shared.get();
        if generation != self.generation {
            self.generation = generation;
            self.main.set_hotkeys(Matcher::new(b.main));
            self.panic.set_hotkeys(Matcher::new(b.panic));
        }
    }

    /// The bindings one key event fires: panic first, so a panic key that
    /// is also a main key always aborts.
    fn on_key(&mut self, name: &str, down: bool) -> Vec<Fired> {
        let mut out = self.panic.on_key(name, down);
        out.extend(self.main.on_key(name, down));
        out
    }
}

/// The keyboard hook and the thread reading it. Dropping it removes the
/// hook and ends the thread.
#[cfg(windows)]
pub struct Listener {
    hooks: Option<macronaut_win::hooks::Hooks>,
    thread: Option<JoinHandle<()>>,
    /// The keys the thread matches.
    pub shared: Shared,
    /// What the thread heard.
    pub rx: Receiver<Fired>,
}

#[cfg(windows)]
impl Listener {
    /// Installs the keyboard hook and starts the thread; `wake` asks the
    /// window for a frame.
    pub fn start(wake: impl Fn() + Send + 'static) -> Result<Listener, String> {
        let (hooks, events) =
            macronaut_win::hooks::Hooks::install(true, false).map_err(|e| e.to_string())?;
        let shared = Shared::default();
        let (tx, rx) = channel();
        let thread_shared = shared.clone();
        let thread = std::thread::Builder::new()
            .name("macronaut-hotkeys".into())
            .spawn(move || listen(&events, &thread_shared, &tx, &wake))
            .map_err(|e| e.to_string())?;
        Ok(Listener {
            hooks: Some(hooks),
            thread: Some(thread),
            shared,
            rx,
        })
    }
}

#[cfg(windows)]
impl Drop for Listener {
    fn drop(&mut self) {
        // Removing the hook closes its channel, which ends the thread.
        self.hooks = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The thread: every key event through the matchers until the hook goes.
fn listen(events: &Receiver<HookEvent>, shared: &Shared, tx: &Sender<Fired>, wake: &dyn Fn()) {
    let mut m = Matchers::new();
    while let Ok(ev) = events.recv() {
        let HookEvent::Key(k) = ev else {
            continue;
        };
        let Some(name) = k.name.as_deref() else {
            continue;
        };
        m.refresh(shared);
        let fired = m.on_key(name, k.down);
        if fired.is_empty() {
            continue;
        }
        for f in fired {
            if tx.send(f).is_err() {
                return;
            }
        }
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_win::hooks::KeyEvent;

    fn key(name: &str, down: bool) -> HookEvent {
        HookEvent::Key(KeyEvent {
            vk: 0,
            scan: 0,
            extended: false,
            down,
            injected: false,
            time_ms: 0,
            name: Some(name.into()),
        })
    }

    #[test]
    fn the_thread_reports_what_the_armed_keys_fire() {
        let shared = Shared::default();
        shared.set(Bindings {
            main: vec![(Fired::StartStop, "f8".into())],
            panic: vec![(Fired::Panic, "esc".into())],
        });
        let (etx, erx) = channel();
        let (tx, rx) = channel();
        let woken = Arc::new(Mutex::new(0));
        let w = woken.clone();
        for e in [
            key("f8", true),
            key("f8", true),
            key("f8", false),
            key("a", true),
            key("esc", true),
        ] {
            let _ = etx.send(e);
        }
        drop(etx);
        listen(&erx, &shared, &tx, &move || {
            *w.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        });
        let heard: Vec<Fired> = rx.try_iter().collect();
        assert_eq!(heard, [Fired::StartStop, Fired::Panic]);
        assert_eq!(*woken.lock().unwrap_or_else(PoisonError::into_inner), 2);
    }

    #[test]
    fn new_keys_take_over_without_firing_a_held_one() {
        let shared = Shared::default();
        let mut m = Matchers::new();
        shared.set(Bindings {
            main: vec![(Fired::StartStop, "f8".into())],
            panic: vec![],
        });
        m.refresh(&shared);
        assert_eq!(m.on_key("f8", true), [Fired::StartStop]);
        // Re-armed while F8 is still down: its auto-repeat fires nothing.
        shared.set(Bindings {
            main: vec![(Fired::Trigger, "f8".into())],
            panic: vec![],
        });
        m.refresh(&shared);
        assert!(m.on_key("f8", true).is_empty());
        m.on_key("f8", false);
        assert_eq!(m.on_key("f8", true), [Fired::Trigger]);
        // Emptied, as while recording.
        shared.set(Bindings::default());
        m.refresh(&shared);
        m.on_key("f8", false);
        assert!(m.on_key("f8", true).is_empty());
    }
}
