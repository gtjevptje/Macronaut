// SPDX-License-Identifier: GPL-3.0-or-later
//! A recording `Executor` that touches nothing: for tests and dry runs.

use crate::exec::Executor;
use crate::script::{Condition, Kind, Node};
use crate::summary;
use crate::vars::Vars;
use std::cell::Cell;

/// Decides what an action does in the fake: `Ok(true)` done, `Ok(false)` failed, `Err` an error.
pub type ActRule = Box<dyn FnMut(&Node, &mut Vars) -> Result<bool, String>>;
/// Decides what a sensor answers in the fake.
pub type SenseRule = Box<dyn FnMut(&Condition, &mut Vars) -> Result<bool, String>>;

/// Records every action (node id and summary), sleep and sensor question.
/// `running()` answers true until it has been asked `budget` times, standing in for
/// the user pressing Stop.
pub struct FakeExecutor {
    /// How many `running()` calls answer true; then the fake acts as if Stop was pressed.
    pub budget: u64,
    /// How many times `running()` has been asked.
    pub calls: Cell<u64>,
    /// Every action run: the node's id and its summary.
    pub acted: Vec<(String, String)>,
    /// Every sleep asked for, in seconds.
    pub slept: Vec<f64>,
    /// Every sensor condition asked about.
    pub sensed: Vec<Condition>,
    /// How many times the run was reported as ended.
    pub ended: u32,
    /// What an action does.
    pub act_rule: ActRule,
    /// What a sensor answers.
    pub sense_rule: SenseRule,
}

impl Default for FakeExecutor {
    fn default() -> Self {
        FakeExecutor::new()
    }
}

impl FakeExecutor {
    /// Detect steps fail (nothing is on this screen), every other step
    /// succeeds, and every sensor says no.
    pub fn new() -> FakeExecutor {
        FakeExecutor {
            budget: u64::MAX,
            calls: Cell::new(0),
            acted: Vec::new(),
            slept: Vec::new(),
            sensed: Vec::new(),
            ended: 0,
            act_rule: Box::new(|n, _| {
                Ok(!matches!(
                    n.kind,
                    Kind::DetectImage(_) | Kind::DetectText(_) | Kind::DetectPixel(_)
                ))
            }),
            sense_rule: Box::new(|_, _| Ok(false)),
        }
    }
    /// Stop after `budget` calls to `running()`.
    pub fn with_budget(mut self, budget: u64) -> Self {
        self.budget = budget;
        self
    }
    /// Use `f` to decide what each action does.
    pub fn acting(
        mut self,
        f: impl FnMut(&Node, &mut Vars) -> Result<bool, String> + 'static,
    ) -> Self {
        self.act_rule = Box::new(f);
        self
    }
    /// Use `f` to decide what each sensor answers.
    pub fn sensing(
        mut self,
        f: impl FnMut(&Condition, &mut Vars) -> Result<bool, String> + 'static,
    ) -> Self {
        self.sense_rule = Box::new(f);
        self
    }
    /// The summaries of the actions run, in order.
    pub fn summaries(&self) -> Vec<String> {
        self.acted.iter().map(|(_, s)| s.clone()).collect()
    }
    /// The ids of the actions run, in order.
    pub fn ids(&self) -> Vec<String> {
        self.acted.iter().map(|(i, _)| i.clone()).collect()
    }
}

impl Executor for FakeExecutor {
    fn running(&self) -> bool {
        let c = self.calls.get().saturating_add(1);
        self.calls.set(c);
        c < self.budget
    }
    fn sleep(&mut self, secs: f64) {
        self.slept.push(secs);
    }
    fn end_run(&mut self) {
        self.ended += 1;
    }
    fn act(&mut self, node: &Node, vars: &mut Vars) -> Result<bool, String> {
        self.acted.push((node.id.clone(), summary::node(node)));
        (self.act_rule)(node, vars)
    }
    fn sense(&mut self, cond: &Condition, vars: &mut Vars) -> Result<bool, String> {
        self.sensed.push(cond.clone());
        (self.sense_rule)(cond, vars)
    }
}
