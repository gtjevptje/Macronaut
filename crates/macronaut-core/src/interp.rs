// SPDX-License-Identifier: GPL-3.0-or-later
//! The interpreter: walks a script node by node, drives an `Executor` for
//! everything that touches the world, and reports what it did as events.
//!
//! It decides only where the run goes next. Timing inside a step (the
//! recorded gap, speed scaling, glides) is the executor's business; the one
//! sleep the interpreter owns is a node's "Delay before", which is real time
//! and not scaled by the run's speed.

use crate::exec::{Executor, Status};
use crate::script::{Condition, ErrorMode, Kind, LoopMode, Node, Port, Script, Test};
use crate::summary;
use crate::value::Value;
use crate::vars::{self, Vars};
use std::collections::HashMap;

/// The most nodes one run may step through before it is called runaway.
pub const MAX_STEPS: u64 = 2_000_000;
/// The abort reason a runaway run reports.
pub const STEP_LIMIT_REASON: &str = "step limit exceeded (possible infinite loop)";

/// One line of the run log.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The run begins.
    RunStart {
        /// The variables it starts with.
        vars: Vars,
    },
    /// The run arrives at a node.
    NodeEnter {
        /// The node's id.
        id: String,
        /// The node's one-line summary.
        desc: String,
        /// The name the user gave the node.
        name: String,
    },
    /// A jump: the id of the node it lands on, `None` when there is none.
    Goto {
        /// The id of the node it lands on, `None` when no node carries the name.
        target: Option<String>,
    },
    /// A Set-variable node changed a variable.
    SetVar {
        /// The variable.
        name: String,
        /// Its value now.
        value: Value,
    },
    /// An If node chose a branch.
    Branch {
        /// The If node's id.
        id: String,
        /// What the condition answered.
        result: bool,
        /// The port the run leaves by.
        port: Port,
    },
    /// A loop starts another pass of its body.
    LoopIter {
        /// The Loop node's id.
        id: String,
        /// The pass number, from 1.
        iter: u64,
    },
    /// A loop is finished.
    LoopDone {
        /// The Loop node's id.
        id: String,
        /// How many passes it ran.
        iters: u64,
    },
    /// A step ran once.
    Action {
        /// The node's id.
        id: String,
        /// Whether it succeeded.
        ok: bool,
        /// Which attempt this was, from 1.
        attempt: u32,
        /// The name the user gave the node.
        name: String,
        /// The node's one-line summary.
        desc: String,
    },
    /// A failed step is about to be tried again.
    Retry {
        /// The node's id.
        id: String,
        /// The attempt that failed.
        attempt: u32,
        /// How many retries the step allows.
        of: u32,
    },
    /// A failed step that the run got past: `via` is "error_port", "skip"
    /// or "goto:<name>".
    Recover {
        /// The node's id.
        id: String,
        /// How: "error_port", "skip" or "goto:<name>".
        via: String,
    },
    /// Something went wrong that the run got past.
    Error {
        /// The node it happened at, if any.
        id: Option<String>,
        /// What happened, in words.
        msg: String,
    },
    /// The run ends early as an error.
    Abort {
        /// The node it ended at, if any.
        id: Option<String>,
        /// Why.
        reason: String,
    },
    /// The run is over.
    RunEnd {
        /// How it ended.
        status: Status,
        /// How many nodes it stepped through.
        steps: u64,
        /// The variables as the run left them.
        vars: Vars,
    },
}

type LogFn<'a> = Box<dyn FnMut(&Event) + 'a>;

/// Where a node sends the run.
enum Next {
    To(Option<String>),
    /// A step failed with nowhere to go: the run ends as an error.
    Abort,
}

/// Walks one script from its start node, driving an executor.
pub struct Interpreter<'a, E: Executor> {
    script: &'a Script,
    exec: &'a mut E,
    on_event: Option<LogFn<'a>>,
    /// How many nodes one run may step through before it is aborted as runaway.
    pub max_steps: u64,
    vars: Vars,
    loop_iter: HashMap<String, u64>,
    index: HashMap<&'a str, usize>,
    status: Status,
}

impl<'a, E: Executor> Interpreter<'a, E> {
    /// An interpreter for `script` that acts through `exec`. The run gets its own copy of the script's variables.
    pub fn new(script: &'a Script, exec: &'a mut E) -> Self {
        let mut index = HashMap::new();
        for (i, n) in script.nodes.iter().enumerate() {
            // The first node with an id wins, as the file order says.
            index.entry(n.id.as_str()).or_insert(i);
        }
        Interpreter {
            script,
            exec,
            on_event: None,
            max_steps: MAX_STEPS,
            vars: script.variables.clone(),
            loop_iter: HashMap::new(),
            index,
            status: Status::Idle,
        }
    }

    /// Deliver every event to `f` as it happens.
    pub fn with_log(mut self, f: impl FnMut(&Event) + 'a) -> Self {
        self.on_event = Some(Box::new(f));
        self
    }

    /// The variables as they stand: after `run`, as the run left them.
    pub fn vars(&self) -> &Vars {
        &self.vars
    }

    /// How the last run ended, or `Idle` before one.
    pub fn status(&self) -> Status {
        self.status
    }

    fn emit(&mut self, e: Event) {
        if let Some(f) = self.on_event.as_mut() {
            f(&e);
        }
    }

    /// Run from the start node until the graph ends, Stop is asked for, a
    /// step fails with nowhere to go, or the step limit is hit.
    pub fn run(&mut self) -> Status {
        self.status = Status::Running;
        let vars = self.vars.clone();
        self.emit(Event::RunStart { vars });
        let mut cur: Option<usize> = self
            .script
            .start()
            .and_then(|n| self.index.get(n.id.as_str()).copied());
        let mut steps: u64 = 0;
        while let Some(i) = cur {
            if !self.exec.running() {
                break;
            }
            steps += 1;
            if steps > self.max_steps {
                self.status = Status::Error;
                self.emit(Event::Abort {
                    id: None,
                    reason: STEP_LIMIT_REASON.to_string(),
                });
                break;
            }
            let script = self.script;
            match self.step(&script.nodes[i]) {
                Next::To(Some(id)) => cur = self.index.get(id.as_str()).copied(),
                Next::To(None) => cur = None,
                Next::Abort => {
                    self.status = Status::Error;
                    break;
                }
            }
        }
        if self.status == Status::Running {
            self.status = if self.exec.running() {
                Status::Done
            } else {
                Status::Stopped
            };
        }
        self.exec.end_run();
        let (status, vars) = (self.status, self.vars.clone());
        self.emit(Event::RunEnd {
            status,
            steps,
            vars,
        });
        self.status
    }

    fn target(&self, node: &Node, port: Port) -> Option<String> {
        self.script.target(&node.id, port).map(str::to_string)
    }

    fn pre_delay(&mut self, node: &Node) {
        if !node.kind.delay_applies() {
            return;
        }
        let ms = node.delay_ms;
        // A hand-edited file cannot carry inf through JSON, but a script built
        // in code can: sleeping forever is never what it meant.
        if ms.is_finite() && ms > 0.0 {
            self.exec.sleep(ms / 1000.0);
        }
    }

    fn step(&mut self, node: &'a Node) -> Next {
        self.emit(Event::NodeEnter {
            id: node.id.clone(),
            desc: summary::node(node),
            name: node.name.clone(),
        });
        self.pre_delay(node);
        match &node.kind {
            Kind::Start | Kind::Label | Kind::Note(_) | Kind::Reroute | Kind::Frame(_) => {
                Next::To(self.target(node, Port::Out))
            }
            Kind::End => Next::To(None),
            Kind::Goto(g) => {
                let dst = self.jump(&node.id, &g.target);
                Next::To(dst)
            }
            Kind::SetVar(s) => {
                vars::apply_set(&s.var, s.op, &s.value, &mut self.vars);
                let value = self.vars.get(&s.var).cloned().unwrap_or_default();
                self.emit(Event::SetVar {
                    name: s.var.clone(),
                    value,
                });
                Next::To(self.target(node, Port::Out))
            }
            Kind::If(c) => {
                let result = self.eval(&node.id, &c.condition);
                let port = if result { Port::True } else { Port::False };
                self.emit(Event::Branch {
                    id: node.id.clone(),
                    result,
                    port,
                });
                Next::To(self.target(node, port))
            }
            Kind::Loop(_) => self.step_loop(node),
            _ => self.step_action(node),
        }
    }

    /// Resolve a Go to by node name and report it. A name nothing carries
    /// ends the run as done, as in Macronaut 2.x, and says so in the log.
    fn jump(&mut self, from: &str, name: &str) -> Option<String> {
        let dst = self.script.find_by_name(name).map(|n| n.id.clone());
        self.emit(Event::Goto {
            target: dst.clone(),
        });
        if dst.is_none() {
            let msg = if name.is_empty() {
                "Go to has no target, so the run ends here".to_string()
            } else {
                format!("Go to “{name}”: no node has that name, so the run ends here")
            };
            self.emit(Event::Error {
                id: Some(from.to_string()),
                msg,
            });
        }
        dst
    }

    fn eval(&mut self, id: &str, c: &Condition) -> bool {
        let res = match &c.test {
            Test::Always => true,
            Test::Never => false,
            Test::Var { name, op, value } => vars::compare(name, *op, value, &self.vars),
            Test::Image(_) | Test::Text(_) | Test::Pixel(_) | Test::Window(_) => {
                match self.exec.sense(c, &mut self.vars) {
                    Ok(b) => b,
                    Err(msg) => {
                        self.emit(Event::Error {
                            id: Some(id.to_string()),
                            msg: format!("condition error: {msg}"),
                        });
                        false
                    }
                }
            }
        };
        res != c.negate
    }

    fn step_loop(&mut self, node: &Node) -> Next {
        let Kind::Loop(l) = &node.kind else {
            return Next::To(None);
        };
        let it = self.loop_iter.get(&node.id).copied().unwrap_or(0);
        let cont = it < l.max_iters
            && match l.mode {
                LoopMode::RepeatN => i128::from(it) < i128::from(l.count),
                LoopMode::Forever => true,
                LoopMode::While => self.eval(&node.id, &l.condition),
                LoopMode::Until => !self.eval(&node.id, &l.condition),
            };
        if cont {
            let iter = it + 1;
            self.loop_iter.insert(node.id.clone(), iter);
            self.emit(Event::LoopIter {
                id: node.id.clone(),
                iter,
            });
            Next::To(self.target(node, Port::Body))
        } else {
            // Reset, so the next time the run arrives here it starts afresh.
            self.loop_iter.remove(&node.id);
            self.emit(Event::LoopDone {
                id: node.id.clone(),
                iters: it,
            });
            Next::To(self.target(node, Port::Done))
        }
    }

    fn step_action(&mut self, node: &Node) -> Next {
        let on_err = node.on_error.clone().unwrap_or_default();
        let retries = on_err.retries;
        let retry_delay = if on_err.retry_delay_s.is_finite() {
            on_err.retry_delay_s.max(0.0)
        } else {
            0.0
        };
        // A disabled step, and one whose settings were never filled in, does
        // nothing and counts as done.
        let skip = match node.kind.common() {
            Some(c) => !c.enabled,
            None => true,
        };
        let desc = summary::node(node);
        let mut attempt: u32 = 0;
        let ok = loop {
            attempt = attempt.saturating_add(1);
            let ok = if skip {
                true
            } else {
                match self.exec.act(node, &mut self.vars) {
                    Ok(b) => b,
                    Err(msg) => {
                        self.emit(Event::Error {
                            id: Some(node.id.clone()),
                            msg,
                        });
                        false
                    }
                }
            };
            self.emit(Event::Action {
                id: node.id.clone(),
                ok,
                attempt,
                name: node.name.clone(),
                desc: desc.clone(),
            });
            if ok || attempt > retries || !self.exec.running() {
                break ok;
            }
            self.emit(Event::Retry {
                id: node.id.clone(),
                attempt,
                of: retries,
            });
            self.exec.sleep(retry_delay);
        };
        if ok {
            return Next::To(self.target(node, Port::Out));
        }
        // A wired error port always wins: it is a visible try/catch.
        if let Some(t) = self.target(node, Port::Error) {
            self.emit(Event::Recover {
                id: node.id.clone(),
                via: "error_port".into(),
            });
            return Next::To(Some(t));
        }
        match on_err.mode {
            ErrorMode::Skip => {
                self.emit(Event::Recover {
                    id: node.id.clone(),
                    via: "skip".into(),
                });
                Next::To(self.target(node, Port::Out))
            }
            ErrorMode::Goto => {
                self.emit(Event::Recover {
                    id: node.id.clone(),
                    via: format!("goto:{}", on_err.goto),
                });
                Next::To(self.jump(&node.id, &on_err.goto))
            }
            ErrorMode::Stop => {
                self.emit(Event::Abort {
                    id: Some(node.id.clone()),
                    reason: "step failed".into(),
                });
                Next::Abort
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::*;
    use crate::testing::FakeExecutor;
    use crate::vars::{CmpOp, SetOp};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn wait(ms: f64) -> Kind {
        Kind::Wait(Wait {
            ms,
            ..Default::default()
        })
    }
    fn typ(t: &str) -> Kind {
        Kind::Type(TypeText {
            text: t.into(),
            ..Default::default()
        })
    }
    fn detect() -> Kind {
        Kind::DetectText(DetectText {
            target: TextTarget {
                text: "x".into(),
                ..Default::default()
            },
            ..Default::default()
        })
    }
    fn var_if(name: &str, op: CmpOp, value: &str, negate: bool) -> Kind {
        Kind::If(If {
            condition: Condition {
                negate,
                test: Test::Var {
                    name: name.into(),
                    op,
                    value: value.into(),
                },
            },
        })
    }
    fn named(s: &mut Script, id: &str, name: &str) {
        if let Some(n) = s.node_mut(id) {
            n.name = name.into();
        }
    }

    /// Run with a fresh fake; returns (status, the fake, the log).
    fn run(s: &Script, mut ex: FakeExecutor) -> (Status, FakeExecutor, Vec<Event>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let l2 = log.clone();
        let status = {
            let mut it =
                Interpreter::new(s, &mut ex).with_log(move |e| l2.borrow_mut().push(e.clone()));
            it.run()
        };
        let log = log.borrow().clone();
        (status, ex, log)
    }

    fn if_graph(kind: Kind) -> Script {
        let mut s = Script::blank();
        let i = s.add(kind, 0.0, 0.0);
        let t = s.add(typ("T"), 0.0, 0.0);
        let f = s.add(typ("F"), 0.0, 0.0);
        s.connect("n1", Port::Out, &i);
        s.connect(&i, Port::True, &t);
        s.connect(&i, Port::False, &f);
        s
    }

    #[test]
    fn if_true_takes_the_true_port() {
        // T22
        let s = if_graph(Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Always,
            },
        }));
        let (st, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.summaries(), vec!["Type: \"T\""]);
    }

    #[test]
    fn if_false_takes_the_false_port() {
        // T23
        let s = if_graph(Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Never,
            },
        }));
        let (_, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(ex.summaries(), vec!["Type: \"F\""]);
    }

    #[test]
    fn if_negate_inverts_the_answer() {
        // T24, and negate applies after a sensor too
        let s = if_graph(Kind::If(If {
            condition: Condition {
                negate: true,
                test: Test::Always,
            },
        }));
        let (_, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(ex.summaries(), vec!["Type: \"F\""]);
        let s = if_graph(Kind::If(If {
            condition: Condition {
                negate: true,
                test: Test::Image(ImageTarget::default()),
            },
        }));
        let (_, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(ex.summaries(), vec!["Type: \"T\""]);
        assert_eq!(ex.sensed.len(), 1);
    }

    #[test]
    fn a_sensor_error_counts_false_and_is_logged() {
        let s = if_graph(Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Pixel(PixelTarget::default()),
            },
        }));
        let (st, ex, log) = run(
            &s,
            FakeExecutor::new().sensing(|_, _| Err("no screen".into())),
        );
        assert_eq!(st, Status::Done);
        assert_eq!(ex.summaries(), vec!["Type: \"F\""]);
        assert!(
            log.iter().any(
                |e| matches!(e, Event::Error { msg, .. } if msg == "condition error: no screen")
            )
        );
    }

    fn loop_graph(l: Loop) -> (Script, String) {
        let mut s = Script::blank();
        let lp = s.add(Kind::Loop(l), 0.0, 0.0);
        let body = s.add(wait(1.0), 0.0, 0.0);
        let done = s.add(typ("done"), 0.0, 0.0);
        s.connect("n1", Port::Out, &lp);
        s.connect(&lp, Port::Body, &body);
        s.connect(&body, Port::Out, &lp);
        s.connect(&lp, Port::Done, &done);
        (s, lp)
    }

    #[test]
    fn loop_repeat_n_runs_the_body_count_times_then_done() {
        // T25
        let (s, lp) = loop_graph(Loop {
            count: 3,
            ..Default::default()
        });
        let (st, ex, log) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(
            ex.summaries(),
            vec!["Wait 1 ms", "Wait 1 ms", "Wait 1 ms", "Type: \"done\""]
        );
        assert!(log.contains(&Event::LoopDone { id: lp, iters: 3 }));
    }

    #[test]
    fn a_loop_counting_to_zero_or_less_runs_nothing() {
        for count in [0, -5] {
            let (s, _) = loop_graph(Loop {
                count,
                ..Default::default()
            });
            let (_, ex, _) = run(&s, FakeExecutor::new());
            assert_eq!(ex.summaries(), vec!["Type: \"done\""]);
        }
    }

    #[test]
    fn loop_while_re_evaluates_on_every_entry() {
        // T26
        let n = Rc::new(RefCell::new(0));
        let n2 = n.clone();
        let (s, _) = loop_graph(Loop {
            mode: LoopMode::While,
            condition: Condition {
                negate: false,
                test: Test::Image(ImageTarget::default()),
            },
            ..Default::default()
        });
        let ex = FakeExecutor::new().sensing(move |_, _| {
            *n2.borrow_mut() += 1;
            Ok(*n2.borrow() <= 2)
        });
        let (_, ex, _) = run(&s, ex);
        assert_eq!(*n.borrow(), 3);
        assert_eq!(ex.summaries().len(), 3);
        let (s, _) = loop_graph(Loop {
            mode: LoopMode::Until,
            condition: Condition {
                negate: false,
                test: Test::Always,
            },
            ..Default::default()
        });
        let (_, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(ex.summaries(), vec!["Type: \"done\""]);
    }

    #[test]
    fn loop_max_iters_caps_forever() {
        // T27
        let (s, _) = loop_graph(Loop {
            mode: LoopMode::Forever,
            max_iters: 5,
            ..Default::default()
        });
        let (st, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.summaries().len(), 6);
    }

    #[test]
    fn nested_loops_reset_the_inner_counter() {
        // T28
        let mut s = Script::blank();
        let outer = s.add(
            Kind::Loop(Loop {
                count: 3,
                ..Default::default()
            }),
            0.0,
            0.0,
        );
        let inner = s.add(
            Kind::Loop(Loop {
                count: 2,
                ..Default::default()
            }),
            0.0,
            0.0,
        );
        let body = s.add(wait(5.0), 0.0, 0.0);
        s.connect("n1", Port::Out, &outer);
        s.connect(&outer, Port::Body, &inner);
        s.connect(&inner, Port::Body, &body);
        s.connect(&body, Port::Out, &inner);
        s.connect(&inner, Port::Done, &outer);
        let (st, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.acted.len(), 6);
    }

    #[test]
    fn goto_jumps_to_a_label_by_name() {
        // T29
        let mut s = Script::blank();
        let g = s.add(
            Kind::Goto(Goto {
                target: "here".into(),
            }),
            0.0,
            0.0,
        );
        let skipped = s.add(typ("skipped"), 0.0, 0.0);
        let lab = s.add(Kind::Label, 0.0, 0.0);
        named(&mut s, &lab, "here");
        let after = s.add(typ("after"), 0.0, 0.0);
        s.connect("n1", Port::Out, &g);
        s.connect(&skipped, Port::Out, &lab);
        s.connect(&lab, Port::Out, &after);
        let (st, ex, log) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.summaries(), vec!["Type: \"after\""]);
        assert!(log.contains(&Event::Goto { target: Some(lab) }));
    }

    #[test]
    fn a_goto_to_a_missing_name_ends_done_and_says_which_name() {
        // T461, the deliberate fix: still `done`, but no longer silent.
        let mut s = Script::blank();
        let g = s.add(
            Kind::Goto(Goto {
                target: "nowhere".into(),
            }),
            0.0,
            0.0,
        );
        s.connect("n1", Port::Out, &g);
        let (st, _, log) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert!(log.contains(&Event::Goto { target: None }));
        assert!(
            log.iter().any(|e| matches!(e, Event::Error { id: Some(i), msg } if *i == g && msg.contains("“nowhere”"))),
            "{log:?}"
        );
    }

    #[test]
    fn a_counter_loop_built_from_set_var_and_a_var_condition() {
        // T30
        let mut s = Script::blank();
        s.variables.insert("i".into(), Value::Int(0));
        let inc = s.add(
            Kind::SetVar(SetVar {
                var: "i".into(),
                op: SetOp::Add,
                value: "1".into(),
            }),
            0.0,
            0.0,
        );
        let chk = s.add(var_if("i", CmpOp::Lt, "4", false), 0.0, 0.0);
        let body = s.add(typ("{i}"), 0.0, 0.0);
        s.connect("n1", Port::Out, &inc);
        s.connect(&inc, Port::Out, &chk);
        s.connect(&chk, Port::True, &body);
        s.connect(&body, Port::Out, &inc);
        let mut ex = FakeExecutor::new();
        let status;
        let vars;
        {
            let mut it = Interpreter::new(&s, &mut ex);
            status = it.run();
            vars = it.vars().clone();
        }
        assert_eq!(status, Status::Done);
        assert_eq!(vars["i"], Value::Int(4));
        assert_eq!(ex.acted.len(), 3);
        // The script's own starting values are left alone.
        assert_eq!(s.variables["i"], Value::Int(0));
    }

    #[test]
    fn variables_reach_the_executor_for_substitution() {
        // T31: substitution is the executor's job; it gets the live table.
        let mut s = Script::blank();
        s.variables.insert("who".into(), "world".into());
        let t = s.add(typ("hello {who}"), 0.0, 0.0);
        s.connect("n1", Port::Out, &t);
        let seen = Rc::new(RefCell::new(String::new()));
        let s2 = seen.clone();
        let ex = FakeExecutor::new().acting(move |n, v| {
            if let Kind::Type(t) = &n.kind {
                *s2.borrow_mut() = vars::substitute(&t.text, v);
            }
            Ok(true)
        });
        run(&s, ex);
        assert_eq!(*seen.borrow(), "hello world");
    }

    #[test]
    fn a_var_condition_compares_text_when_it_is_not_a_number() {
        // T32
        let mut s = if_graph(var_if("name", CmpOp::Eq, "bob", false));
        s.variables.insert("name".into(), "bob".into());
        let (_, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(ex.summaries(), vec!["Type: \"T\""]);
    }

    fn failing(on_error: Option<OnError>) -> (Script, String) {
        let mut s = Script::blank();
        let a = s.add(detect(), 0.0, 0.0);
        let next = s.add(typ("next"), 0.0, 0.0);
        s.connect("n1", Port::Out, &a);
        s.connect(&a, Port::Out, &next);
        if let Some(n) = s.node_mut(&a) {
            n.on_error = on_error;
        }
        (s, a)
    }

    #[test]
    fn a_step_retries_then_succeeds() {
        // T33
        let (s, a) = failing(Some(OnError {
            retries: 3,
            retry_delay_s: 0.25,
            ..Default::default()
        }));
        let tries = Rc::new(RefCell::new(0));
        let t2 = tries.clone();
        let ex = FakeExecutor::new().acting(move |n, _| {
            if matches!(n.kind, Kind::DetectText(_)) {
                *t2.borrow_mut() += 1;
                return Ok(*t2.borrow() >= 3);
            }
            Ok(true)
        });
        let (st, ex, log) = run(&s, ex);
        assert_eq!(st, Status::Done);
        assert_eq!(*tries.borrow(), 3);
        assert_eq!(ex.slept, vec![0.25, 0.25]);
        assert!(log.contains(&Event::Retry {
            id: a.clone(),
            attempt: 2,
            of: 3
        }));
        assert_eq!(
            ex.summaries().last().map(String::as_str),
            Some("Type: \"next\"")
        );
    }

    #[test]
    fn a_failed_step_with_no_plan_stops_the_run_as_an_error() {
        // T34
        let (s, a) = failing(None);
        let (st, ex, log) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Error);
        assert_eq!(ex.acted.len(), 1);
        assert!(log.contains(&Event::Abort {
            id: Some(a),
            reason: "step failed".into()
        }));
        assert!(matches!(
            log.last(),
            Some(Event::RunEnd {
                status: Status::Error,
                ..
            })
        ));
    }

    #[test]
    fn skip_carries_on_out_of_the_out_port() {
        // T35
        let (s, a) = failing(Some(OnError {
            mode: ErrorMode::Skip,
            ..Default::default()
        }));
        let (st, ex, log) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.summaries()[1], "Type: \"next\"");
        assert!(log.contains(&Event::Recover {
            id: a,
            via: "skip".into()
        }));
    }

    #[test]
    fn a_wired_error_port_wins_over_on_error() {
        // T36
        let (mut s, a) = failing(Some(OnError {
            mode: ErrorMode::Skip,
            ..Default::default()
        }));
        let catch = s.add(typ("caught"), 0.0, 0.0);
        s.connect(&a, Port::Error, &catch);
        let (st, ex, log) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.summaries()[1], "Type: \"caught\"");
        assert!(log.contains(&Event::Recover {
            id: a,
            via: "error_port".into()
        }));
    }

    #[test]
    fn on_error_goto_jumps_to_the_named_node() {
        // T37
        let (mut s, a) = failing(Some(OnError {
            mode: ErrorMode::Goto,
            goto: "fix".into(),
            ..Default::default()
        }));
        let lab = s.add(Kind::Label, 0.0, 0.0);
        named(&mut s, &lab, "fix");
        let fix = s.add(typ("fixing"), 0.0, 0.0);
        s.connect(&lab, Port::Out, &fix);
        let (st, ex, log) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.summaries()[1], "Type: \"fixing\"");
        assert!(log.contains(&Event::Recover {
            id: a.clone(),
            via: "goto:fix".into()
        }));
        // ...and to a name that is not there: done, with an error line.
        let (s, _) = failing(Some(OnError {
            mode: ErrorMode::Goto,
            goto: "gone".into(),
            ..Default::default()
        }));
        let (st, _, log) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert!(
            log.iter()
                .any(|e| matches!(e, Event::Error { msg, .. } if msg.contains("“gone”")))
        );
    }

    #[test]
    fn an_executor_error_is_logged_and_counts_as_a_failure() {
        let (s, a) = failing(Some(OnError {
            mode: ErrorMode::Skip,
            ..Default::default()
        }));
        let ex = FakeExecutor::new().acting(|n, _| {
            if matches!(n.kind, Kind::DetectText(_)) {
                Err("boom".into())
            } else {
                Ok(true)
            }
        });
        let (st, _, log) = run(&s, ex);
        assert_eq!(st, Status::Done);
        assert!(log.contains(&Event::Error {
            id: Some(a.clone()),
            msg: "boom".into()
        }));
        assert!(
            log.iter()
                .any(|e| matches!(e, Event::Action { id, ok: false, .. } if *id == a))
        );
    }

    #[test]
    fn retries_stop_when_the_run_is_stopped() {
        let (s, _) = failing(Some(OnError {
            retries: 50,
            mode: ErrorMode::Skip,
            ..Default::default()
        }));
        // running(): the loop head for Start and for the step, then after the first attempt.
        let (st, ex, _) = run(&s, FakeExecutor::new().with_budget(3));
        assert_eq!(st, Status::Stopped);
        assert_eq!(ex.acted.len(), 1);
        assert_eq!(
            ex.ended, 1,
            "a stopped run still tells the executor it ended"
        );
    }

    #[test]
    fn every_run_tells_the_executor_it_ended_exactly_once() {
        let (s, _) = failing(None);
        let (st, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Error);
        assert_eq!(ex.ended, 1);
        let (st, ex, _) = run(&Script::blank(), FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.ended, 1);
    }

    #[test]
    fn the_step_limit_stops_a_runaway() {
        // T38 / T21: a label-goto ring does nothing and would spin forever.
        let mut s = Script::blank();
        let lab = s.add(Kind::Label, 0.0, 0.0);
        named(&mut s, &lab, "ring");
        let g = s.add(
            Kind::Goto(Goto {
                target: "ring".into(),
            }),
            0.0,
            0.0,
        );
        s.connect("n1", Port::Out, &lab);
        s.connect(&lab, Port::Out, &g);
        let mut ex = FakeExecutor::new();
        let log = Rc::new(RefCell::new(Vec::new()));
        let l2 = log.clone();
        let mut it =
            Interpreter::new(&s, &mut ex).with_log(move |e| l2.borrow_mut().push(e.clone()));
        it.max_steps = 1000;
        assert_eq!(it.run(), Status::Error);
        let log = log.borrow();
        assert!(log.contains(&Event::Abort {
            id: None,
            reason: STEP_LIMIT_REASON.into()
        }));
        assert!(matches!(
            log.last(),
            Some(Event::RunEnd { steps: 1001, .. })
        ));
    }

    #[test]
    fn the_run_log_starts_and_ends_and_names_every_node() {
        // T39
        let mut s = Script::blank();
        s.variables.insert("x".into(), Value::Int(1));
        let w = s.add(wait(1500.0), 0.0, 0.0);
        named(&mut s, &w, "pause");
        s.connect("n1", Port::Out, &w);
        let (_, _, log) = run(&s, FakeExecutor::new());
        assert!(matches!(&log[0], Event::RunStart { vars } if vars["x"] == Value::Int(1)));
        assert!(matches!(
            log.last(),
            Some(Event::RunEnd {
                status: Status::Done,
                steps: 2,
                ..
            })
        ));
        assert!(log.contains(&Event::NodeEnter {
            id: w.clone(),
            desc: "Wait 1.5 s".into(),
            name: "pause".into()
        }));
        assert!(log.contains(&Event::Action {
            id: w,
            ok: true,
            attempt: 1,
            name: "pause".into(),
            desc: "Wait 1.5 s".into()
        }));
    }

    #[test]
    fn a_reroute_and_a_note_pass_straight_through() {
        // T40
        let mut s = Script::blank();
        let r = s.add(Kind::Reroute, 0.0, 0.0);
        let n = s.add(Kind::Note(Note { text: "hi".into() }), 0.0, 0.0);
        let t = s.add(typ("x"), 0.0, 0.0);
        s.connect("n1", Port::Out, &r);
        s.connect(&r, Port::Out, &n);
        s.connect(&n, Port::Out, &t);
        let (st, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.summaries(), vec!["Type: \"x\""]);
    }

    #[test]
    fn the_pre_delay_sleeps_real_time_except_where_it_does_not_apply() {
        // §2.3: not speed-scaled; Start, Click, Auto-click and Move ignore it.
        let mut s = Script::blank();
        s.nodes[0].delay_ms = 999.0;
        let c = s.add(Kind::Click(Click::default()), 0.0, 0.0);
        let w = s.add(wait(0.0), 0.0, 0.0);
        let e = s.add(Kind::End, 0.0, 0.0);
        if let Some(n) = s.node_mut(&c) {
            n.delay_ms = 500.0;
        }
        if let Some(n) = s.node_mut(&w) {
            n.delay_ms = 250.0;
        }
        if let Some(n) = s.node_mut(&e) {
            n.delay_ms = 100.0;
        }
        s.connect("n1", Port::Out, &c);
        s.connect(&c, Port::Out, &w);
        s.connect(&w, Port::Out, &e);
        let (_, ex, _) = run(&s, FakeExecutor::new());
        assert_eq!(ex.slept, vec![0.25, 0.1]);
    }

    #[test]
    fn a_disabled_step_and_an_unset_node_count_as_done_without_acting() {
        let mut s = Script::blank();
        let d = s.add(
            Kind::Wait(Wait {
                ms: 5.0,
                common: Common {
                    enabled: false,
                    gap_ms: 0.0,
                },
            }),
            0.0,
            0.0,
        );
        let u = s.add(
            Kind::Unset(Unset {
                family: "click".into(),
            }),
            0.0,
            0.0,
        );
        let t = s.add(typ("x"), 0.0, 0.0);
        s.connect("n1", Port::Out, &d);
        s.connect(&d, Port::Out, &u);
        s.connect(&u, Port::Out, &t);
        let (st, ex, log) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
        assert_eq!(ex.summaries(), vec!["Type: \"x\""]);
        assert!(
            log.iter()
                .any(|e| matches!(e, Event::Action { id, ok: true, .. } if *id == d))
        );
    }

    #[test]
    fn stop_before_the_first_node_ends_stopped() {
        let s = Script::blank();
        let (st, _, log) = run(&s, FakeExecutor::new().with_budget(0));
        assert_eq!(st, Status::Stopped);
        assert!(matches!(log.last(), Some(Event::RunEnd { steps: 0, .. })));
    }

    #[test]
    fn an_empty_script_is_done_at_once() {
        let s = Script::default();
        let (st, _, _) = run(&s, FakeExecutor::new());
        assert_eq!(st, Status::Done);
    }

    #[test]
    fn set_var_reports_the_new_value() {
        let mut s = Script::blank();
        let v = s.add(
            Kind::SetVar(SetVar {
                var: "a".into(),
                op: SetOp::Set,
                value: "7".into(),
            }),
            0.0,
            0.0,
        );
        s.connect("n1", Port::Out, &v);
        let (_, _, log) = run(&s, FakeExecutor::new());
        assert!(log.contains(&Event::SetVar {
            name: "a".into(),
            value: Value::Int(7)
        }));
    }
}
