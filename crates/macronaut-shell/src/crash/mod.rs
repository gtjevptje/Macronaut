// SPDX-License-Identifier: GPL-3.0-or-later
//! Crash reports: a session marker that a clean exit removes, a
//! harvest at the next start that turns a marker left behind into a report,
//! the ask-once consent, and the upload to Sentry.
//!
//! Startup order: [`harvest::harvest`], then
//! [`session::CrashReporter::install`], then
//! [`session::install_panic_hook`], then the updater's cleanup. Apply mode
//! and `--selftest` come before all of it and never arm. Both quit paths
//! must call [`session::CrashReporter::disarm`] before the process ends,
//! including the quit that starts an update.

pub mod consent;
pub mod feedback;
pub mod harvest;
pub mod scrub;
pub mod send;
pub mod session;

/// The folder name under the data folder.
pub const DIR_NAME: &str = "crashes";
/// Bumped when the report shape changes; reports outlive the build that
/// wrote them.
pub const SCHEMA: i64 = 1;
