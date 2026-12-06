// SPDX-License-Identifier: GPL-3.0-or-later
//! The seam between the interpreter (which only decides where the run goes
//! next) and whatever really clicks, types and looks at the screen.

use crate::script::{Condition, Node};
use crate::vars::Vars;

/// What the interpreter drives. The live engine implements it against the
/// real mouse, keyboard and screen; tests implement it with a recording fake.
pub trait Executor {
    /// False once Stop was asked for. Checked between nodes and retries.
    fn running(&self) -> bool;
    /// Sleep that ends early when Stop is asked for.
    fn sleep(&mut self, secs: f64);
    /// Run one action node. `Ok(true)` done, `Ok(false)` failed (a Detect
    /// that did not find its target), `Err` an error with a message.
    fn act(&mut self, node: &Node, vars: &mut Vars) -> Result<bool, String>;
    /// Evaluate an image, text or pixel condition against the screen.
    fn sense(&mut self, cond: &Condition, vars: &mut Vars) -> Result<bool, String>;
    /// Called once when a run ends, however it ends, so the executor can
    /// let go of anything a step left held (keys, mouse buttons).
    fn end_run(&mut self) {}
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not started.
    Idle,
    /// In progress.
    Running,
    /// Ran to its end.
    Done,
    /// Stop was asked for.
    Stopped,
    /// A step failed with nowhere to go, or the run ran away.
    Error,
}

impl Status {
    /// The lowercase word for the status, as the run log writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Idle => "idle",
            Status::Running => "running",
            Status::Done => "done",
            Status::Stopped => "stopped",
            Status::Error => "error",
        }
    }
}
