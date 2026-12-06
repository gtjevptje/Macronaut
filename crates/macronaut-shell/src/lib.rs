// SPDX-License-Identifier: GPL-3.0-or-later
//! The parts of Macronaut that are neither the UI, the engine nor raw Windows
//! calls: the data folder, settings, the updater (including the
//! `--apply-update` contract that released 2.x copies depend on), crash
//! reports, the usage counter, run statistics, canvas recovery and the star
//! question.
//!
//! Everything that would touch the operating system beyond plain files goes
//! through a trait in [`platform`], so the whole crate runs headless in tests.
//! The Windows implementations of those traits live in the FFI crate.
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

pub mod atomic;
pub mod cli;
pub mod clock;
pub mod crash;
pub mod distributor;
pub mod fakes;
pub mod paths;
pub mod platform;
pub mod recovery;
pub mod runstats;
pub mod settings;
pub mod star;
pub mod stats;
pub mod updater;
pub mod usage;
pub mod version;

#[cfg(test)]
mod testutil;
