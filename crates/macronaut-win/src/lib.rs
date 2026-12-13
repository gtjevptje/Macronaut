// SPDX-License-Identifier: GPL-3.0-or-later
//! Every Windows call Macronaut makes, behind safe functions.
//!
//! This is the one crate of the workspace allowed `unsafe`. Each module
//! keeps its logic pure and testable (key tables, typing plans, the hotkey
//! matcher, the driver's device file) and its FFI in a few small functions,
//! so the tests exercise the logic without ever injecting input or changing
//! the desktop.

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
pub mod desktop;
pub mod hooks;
pub mod hotkeys;
pub mod interception;
pub mod keys;
pub mod platform;
pub mod sendinput;

#[cfg(windows)]
pub mod capture;
#[cfg(windows)]
pub mod ocr;
#[cfg(windows)]
pub mod process;
#[cfg(windows)]
pub mod registry;
#[cfg(windows)]
pub mod screen;
#[cfg(windows)]
pub mod seh;
#[cfg(windows)]
pub mod session_end;
#[cfg(windows)]
pub mod win_os;
