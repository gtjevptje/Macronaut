// SPDX-License-Identifier: GPL-3.0-or-later
//! An input backend that counts what passes through it, for the
//! auto-clicker's live count and the Stats tab: one click per mouse button
//! pressed, one key per key pressed and per character typed.

use macronaut_core::script::{Button, SendAs};
use macronaut_engine::{Input, InputError, TypeOpts};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// `I` with every press counted. The counters are shared with the window.
pub struct Counted<I: Input> {
    inner: I,
    clicks: Arc<AtomicU64>,
    keys: Arc<AtomicU64>,
}

impl<I: Input> Counted<I> {
    /// Count `inner`'s presses into `clicks` and `keys`.
    pub fn new(inner: I, clicks: Arc<AtomicU64>, keys: Arc<AtomicU64>) -> Self {
        Counted {
            inner,
            clicks,
            keys,
        }
    }
}

impl<I: Input> Input for Counted<I> {
    fn move_to(&mut self, x: i32, y: i32) -> Result<(), InputError> {
        self.inner.move_to(x, y)
    }
    fn position(&mut self) -> Option<(i32, i32)> {
        self.inner.position()
    }
    fn button_down(&mut self, button: Button) -> Result<(), InputError> {
        self.inner.button_down(button)?;
        self.clicks.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn button_up(&mut self, button: Button) -> Result<(), InputError> {
        self.inner.button_up(button)
    }
    fn wheel(&mut self, dx: i32, dy: i32) -> Result<(), InputError> {
        self.inner.wheel(dx, dy)
    }
    fn key_down(&mut self, name: &str) -> Result<(), InputError> {
        self.inner.key_down(name)?;
        self.keys.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    fn key_up(&mut self, name: &str) -> Result<(), InputError> {
        self.inner.key_up(name)
    }
    fn type_text(
        &mut self,
        text: &str,
        opts: &TypeOpts,
        keep_going: &dyn Fn() -> bool,
    ) -> Result<(), InputError> {
        let r = self.inner.type_text(text, opts, keep_going);
        if r.is_ok() {
            self.keys
                .fetch_add(text.chars().count() as u64, Ordering::Relaxed);
        }
        r
    }
    fn default_send_as(&self) -> SendAs {
        self.inner.default_send_as()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_engine::fakes::{FakeClock, FakeInput};

    #[test]
    fn presses_are_counted_and_releases_are_not() {
        let clock = FakeClock::new();
        let fake = FakeInput::new(&clock);
        let (c, k) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let mut inp = Counted::new(fake.clone(), c.clone(), k.clone());
        inp.button_down(Button::Left).unwrap();
        inp.button_up(Button::Left).unwrap();
        inp.key_down("a").unwrap();
        inp.key_up("a").unwrap();
        let opts = TypeOpts {
            cps: None,
            send_as: SendAs::Chars,
            key_positions: macronaut_core::script::KeyPositions::Layout,
            shift_for_capitals: false,
        };
        inp.type_text("héllo", &opts, &|| true).unwrap();
        assert_eq!(c.load(Ordering::Relaxed), 1);
        assert_eq!(k.load(Ordering::Relaxed), 6);
        assert_eq!(fake.just_calls().len(), 5, "every call reaches the backend");
    }
}
