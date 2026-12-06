// SPDX-License-Identifier: GPL-3.0-or-later
//! A run of the demo script told as a fixed list of reports, for the
//! screenshot states: the window shows a run without anything running.

use super::RunMsg;
use macronaut_core::exec::Status;
use macronaut_core::interp::Event;
use macronaut_core::script::{Kind, Port, Script};
use macronaut_core::summary;
use macronaut_core::value::Value;
use macronaut_core::vars::Vars;

/// How far the told run gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// In the second lap of the loop, W held down.
    Running,
    /// The Type step failed and the run aborted.
    Failed,
    /// All five laps, the drag and the end.
    Done,
}

struct Teller<'a> {
    script: &'a Script,
    out: Vec<RunMsg>,
    at: f64,
    steps: u64,
}

impl Teller<'_> {
    fn id(&self, pick: fn(&Kind) -> bool) -> String {
        self.script
            .nodes
            .iter()
            .find(|n| pick(&n.kind))
            .map(|n| n.id.clone())
            .unwrap_or_default()
    }
    fn ev(&mut self, event: Event) {
        self.at += 0.05;
        self.out.push(RunMsg::Event { at: self.at, event });
    }
    fn enter(&mut self, id: &str) {
        self.steps += 1;
        let (name, desc) = match self.script.node(id) {
            Some(n) => (n.name.clone(), summary::node(n)),
            None => (String::new(), String::new()),
        };
        self.ev(Event::NodeEnter {
            id: id.into(),
            desc,
            name,
        });
    }
    fn act(&mut self, id: &str, ok: bool) {
        let (name, desc) = match self.script.node(id) {
            Some(n) => (n.name.clone(), summary::node(n)),
            None => (String::new(), String::new()),
        };
        self.enter(id);
        self.ev(Event::Action {
            id: id.into(),
            ok,
            attempt: 1,
            name,
            desc,
        });
    }
    fn end(&mut self, status: Status) {
        let steps = self.steps;
        self.ev(Event::RunEnd {
            status,
            steps,
            vars: Vars::new(),
        });
        self.out.push(RunMsg::Finished {
            at: self.at,
            status,
        });
    }
}

/// The demo script's run up to `stage`, as the run thread would report it.
pub fn demo_run(script: &Script, stage: Stage) -> Vec<RunMsg> {
    let mut t = Teller {
        script,
        out: vec![RunMsg::Backend {
            keyboard: "sendinput".into(),
            mouse: "sendinput".into(),
        }],
        at: 0.0,
        steps: 0,
    };
    let start = t.id(|k| matches!(k, Kind::Start));
    let detect = t.id(|k| matches!(k, Kind::DetectText(_)));
    let click = t.id(|k| matches!(k, Kind::Click(_)));
    let typ = t.id(|k| matches!(k, Kind::Type(_)));
    let lp = t.id(|k| matches!(k, Kind::Loop(_)));
    let key = t.id(|k| matches!(k, Kind::Key(_)));
    let set = t.id(|k| matches!(k, Kind::SetVar(_)));
    let iff = t.id(|k| matches!(k, Kind::If(_)));
    let drag = t.id(|k| matches!(k, Kind::Drag(_)));
    let end = t.id(|k| matches!(k, Kind::End));

    t.ev(Event::RunStart { vars: Vars::new() });
    t.enter(&start);
    t.act(&detect, true);
    t.act(&click, true);
    if stage == Stage::Failed {
        t.enter(&typ);
        t.ev(Event::Error {
            id: Some(typ.clone()),
            msg: "input backend failed: the game window closed".into(),
        });
        t.ev(Event::Action {
            id: typ.clone(),
            ok: false,
            attempt: 1,
            name: String::new(),
            desc: script.node(&typ).map(summary::node).unwrap_or_default(),
        });
        t.ev(Event::Abort {
            id: Some(typ),
            reason: "step failed".into(),
        });
        t.end(Status::Error);
        return t.out;
    }
    t.act(&typ, true);
    let laps = if stage == Stage::Running { 2 } else { 5 };
    for lap in 1..=laps {
        t.enter(&lp);
        t.ev(Event::LoopIter {
            id: lp.clone(),
            iter: lap,
        });
        if stage == Stage::Running && lap == laps {
            t.enter(&key);
            t.out.push(RunMsg::Held {
                at: t.at,
                keys: vec![("w".into(), key.clone())],
            });
            return t.out;
        }
        t.act(&key, true);
        t.enter(&set);
        t.ev(Event::SetVar {
            name: "laps".into(),
            value: Value::Int(lap as i64),
        });
    }
    t.enter(&lp);
    t.ev(Event::LoopDone {
        id: lp.clone(),
        iters: laps,
    });
    t.enter(&iff);
    t.ev(Event::Branch {
        id: iff,
        result: true,
        port: Port::True,
    });
    t.act(&drag, true);
    t.enter(&end);
    t.end(Status::Done);
    t.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stage_tells_a_run_that_ends_as_it_should() {
        let s = crate::demo::script();
        let running = demo_run(&s, Stage::Running);
        assert!(!running.iter().any(|m| matches!(m, RunMsg::Finished { .. })));
        assert!(matches!(running.last(), Some(RunMsg::Held { .. })));
        for (stage, want) in [(Stage::Failed, Status::Error), (Stage::Done, Status::Done)] {
            let msgs = demo_run(&s, stage);
            assert!(
                matches!(msgs.last(), Some(RunMsg::Finished { status, .. }) if *status == want)
            );
        }
    }
}
