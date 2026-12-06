// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a run's input, screen and clock come from: the real Windows
//! backends, or the engine's recording fakes (tests, screenshot runs).

use super::{Made, Parts};
use macronaut_engine::fakes::{FakeClock, FakeInput, FakeScreen};
use macronaut_engine::{Clock, SystemClock};

/// Which parts the app builds its runs from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    /// The recording fakes on the real clock: nothing reaches the mouse,
    /// the keyboard or the screen. What an `App` starts with, so a test or
    /// a screenshot run can never move the user's pointer.
    #[default]
    Fakes,
    /// The real backends, chosen by the `input_backend` setting when each
    /// run starts.
    Windows,
}

/// The fakes on any clock: virtual time in tests, the system clock when the
/// app runs on fakes.
pub struct FakeParts<C: Clock + Send + 'static> {
    /// The input; keep a clone to look at what the run did.
    pub input: FakeInput,
    /// The screen; keep a clone to script what it shows.
    pub screen: FakeScreen,
    /// The clock.
    pub clock: C,
}

impl FakeParts<SystemClock> {
    /// Fakes that take real time, so a run on them lasts as long as the
    /// real one would.
    pub fn real_time() -> Self {
        let clock = FakeClock::new();
        FakeParts {
            input: FakeInput::new(&clock),
            screen: FakeScreen::new(),
            clock: SystemClock::default(),
        }
    }
}

impl FakeParts<FakeClock> {
    /// Fakes on virtual time: a run takes no real time at all.
    #[cfg(test)]
    pub fn virtual_time() -> Self {
        let clock = FakeClock::new();
        FakeParts {
            input: FakeInput::new(&clock),
            screen: FakeScreen::new(),
            clock,
        }
    }
}

#[cfg(test)]
thread_local! {
    static GIVEN: std::cell::RefCell<Option<FakeParts<FakeClock>>> =
        const { std::cell::RefCell::new(None) };
}

/// Hands the next run launched on this thread its own fakes on virtual
/// time, so a test of the whole app can script the screen and read the
/// input the run sent.
#[cfg(test)]
pub fn give(parts: FakeParts<FakeClock>) {
    GIVEN.with(|g| *g.borrow_mut() = Some(parts));
}

/// The fakes a test gave for the next run (see [`give`]); always `None`
/// outside tests.
pub fn given() -> Option<FakeParts<FakeClock>> {
    #[cfg(test)]
    return GIVEN.with(|g| g.borrow_mut().take());
    #[cfg(not(test))]
    None
}

impl<C: Clock + Send + 'static> Parts for FakeParts<C> {
    type I = FakeInput;
    type S = FakeScreen;
    type C = C;
    fn make(self) -> Made<FakeInput, FakeScreen, C> {
        Made {
            input: self.input,
            screen: self.screen,
            clock: self.clock,
            keyboard: "fake".into(),
            mouse: "fake".into(),
            notes: Vec::new(),
        }
    }
}

#[cfg(windows)]
pub use win::WinParts;

#[cfg(windows)]
mod win {
    use super::{Made, Parts};
    use macronaut_core::script::{Button, SendAs};
    use macronaut_engine::{Input, InputError, SystemClock, TypeOpts};
    use macronaut_win::interception::InterceptionBackend;
    use macronaut_win::interception::dll::Interception;
    use macronaut_win::screen::WinScreen;
    use macronaut_win::sendinput::{KeyRoute, SendInputBackend};
    use macronaut_win::win_os::WinOs;
    use std::path::PathBuf;

    /// The real backends, built on the run's own thread.
    pub struct WinParts {
        /// `input_backend` from the settings.
        pub input_backend: String,
        /// Where `--identify` saved the Interception devices.
        pub device_file: Option<PathBuf>,
    }

    /// SendInput or the Interception driver, decided when the run starts.
    pub enum WinInput {
        /// SendInput, by virtual keys or scancodes.
        Send(SendInputBackend<WinOs>),
        /// The Interception driver.
        Driver(Box<InterceptionBackend<Interception, WinOs>>),
    }

    macro_rules! both {
        ($self:ident, $b:ident => $e:expr) => {
            match $self {
                WinInput::Send($b) => $e,
                WinInput::Driver($b) => $e,
            }
        };
    }

    impl Input for WinInput {
        fn move_to(&mut self, x: i32, y: i32) -> Result<(), InputError> {
            both!(self, b => b.move_to(x, y))
        }
        fn position(&mut self) -> Option<(i32, i32)> {
            both!(self, b => b.position())
        }
        fn button_down(&mut self, button: Button) -> Result<(), InputError> {
            both!(self, b => b.button_down(button))
        }
        fn button_up(&mut self, button: Button) -> Result<(), InputError> {
            both!(self, b => b.button_up(button))
        }
        fn wheel(&mut self, dx: i32, dy: i32) -> Result<(), InputError> {
            both!(self, b => b.wheel(dx, dy))
        }
        fn key_down(&mut self, name: &str) -> Result<(), InputError> {
            both!(self, b => b.key_down(name))
        }
        fn key_up(&mut self, name: &str) -> Result<(), InputError> {
            both!(self, b => b.key_up(name))
        }
        fn type_text(
            &mut self,
            text: &str,
            opts: &TypeOpts,
            keep_going: &dyn Fn() -> bool,
        ) -> Result<(), InputError> {
            both!(self, b => b.type_text(text, opts, keep_going))
        }
        fn default_send_as(&self) -> SendAs {
            both!(self, b => b.default_send_as())
        }
    }

    fn send_input(route: KeyRoute) -> WinInput {
        WinInput::Send(SendInputBackend::new(
            WinOs::new(),
            SystemClock::default(),
            route,
        ))
    }

    impl Parts for WinParts {
        type I = WinInput;
        type S = WinScreen;
        type C = SystemClock;
        fn make(self) -> Made<WinInput, WinScreen, SystemClock> {
            let mut notes = Vec::new();
            let choice = self.input_backend.trim().to_ascii_lowercase();
            let (input, name) = match choice.as_str() {
                "interception" => match Interception::open(None) {
                    Ok(driver) => {
                        let file = self.device_file.unwrap_or_default();
                        let backend = InterceptionBackend::new(
                            Some(driver),
                            WinOs::new(),
                            SystemClock::default(),
                            &file,
                        );
                        (WinInput::Driver(Box::new(backend)), "interception")
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "Interception unavailable; using SendInput");
                        notes.push(format!(
                            "keyboard backend: {e} Using SendInput scancodes for this run."
                        ));
                        (send_input(KeyRoute::Scancodes), "sendinput")
                    }
                },
                "sendinput" => (send_input(KeyRoute::Scancodes), "sendinput"),
                _ => (send_input(KeyRoute::VirtualKeys), "pynput"),
            };
            Made {
                input,
                screen: WinScreen::new(),
                clock: SystemClock::default(),
                keyboard: name.into(),
                mouse: name.into(),
                notes,
            }
        }
    }
}
