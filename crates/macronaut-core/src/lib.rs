// SPDX-License-Identifier: GPL-3.0-or-later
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
//! Macronaut engine: script format, interpreter, converter. Pure: nothing in
//! this crate touches the mouse, the keyboard or the screen.

pub mod convert;
pub mod estimate;
pub mod exec;
pub mod interp;
pub mod library;
pub mod motion;
pub mod script;
pub mod starters;
pub mod summary;
pub mod testing;
pub mod value;
pub mod vars;
