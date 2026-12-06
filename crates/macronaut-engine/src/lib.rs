// SPDX-License-Identifier: GPL-3.0-or-later
//! The live executor: what a run does to the mouse, the keyboard and the
//! screen, written against traits so a test never touches any of them.
//!
//! `Engine` implements `macronaut_core::exec::Executor`. The real `Input`,
//! `Screen` and `Clock` (SendInput, Interception, screen grabs, template
//! matching, OCR) live in a later crate; `fakes` holds the recording doubles
//! the tests use.

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::print_stdout,
        clippy::print_stderr,
        clippy::dbg_macro
    )
)]

pub mod engine;
pub mod fakes;
pub mod keys;
pub mod live;
pub mod traits;

pub use engine::{Engine, Settings};
pub use live::LiveSpeed;
pub use traits::{
    Clock, Desktop, Found, FoundText, Frame, Input, InputError, PhysRegion, Screen, ScreenError,
    SystemClock, TypeOpts,
};
