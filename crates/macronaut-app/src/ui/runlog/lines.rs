// SPDX-License-Identifier: GPL-3.0-or-later
//! The run log's lines: one per event, in 2.3.7's words and
//! marks, `[hh:mm:ss]` local time first and nested lines indented under the
//! node they belong to. Pure, so every format is tested as text.

use macronaut_core::interp::Event;
use std::collections::VecDeque;

/// Rows the panel shows; older ones scroll off.
pub const MAX_ROWS: usize = 1500;
/// Lines kept for Copy.
pub const KEEP_LINES: usize = 5000;
/// Lines one frame takes from a run; the rest become one "more events" line.
pub const PER_FRAME: usize = 400;

/// How a line is coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Ordinary text: a node the run arrived at.
    Plain,
    /// Detail under a node: branches, loops, variables.
    Muted,
    /// A step that worked.
    Good,
    /// A step that failed, an error, the run aborted.
    Bad,
    /// A retry, a recovery, lost lines.
    Warn,
    /// The run starting and ending, the input backends.
    Accent,
}

/// One row of the run log.
#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    /// `hh:mm:ss`, local time.
    pub stamp: String,
    /// What happened, mark first.
    pub body: String,
    /// Belongs under the node above it (indented).
    pub nested: bool,
    /// Its colour.
    pub tone: Tone,
    /// The node it is about; clicking the line selects it.
    pub node: Option<String>,
}

impl LogLine {
    /// The line as Copy writes it: `[hh:mm:ss]  ` then the body, nested
    /// lines six spaces in.
    pub fn text(&self) -> String {
        let indent = if self.nested { "      " } else { "  " };
        format!("[{}]{indent}{}", self.stamp, self.body)
    }
}

fn line(body: String, nested: bool, tone: Tone, node: Option<&str>) -> Option<Line> {
    Some(Line {
        body,
        nested,
        tone,
        node: node.map(str::to_string),
    })
}

/// A line without its time: what [`body_of`] makes of an event.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// What happened, mark first.
    pub body: String,
    /// Belongs under the node above it.
    pub nested: bool,
    /// Its colour.
    pub tone: Tone,
    /// The node it is about.
    pub node: Option<String>,
}

/// The run log's words for one event.
pub fn body_of(ev: &Event) -> Option<Line> {
    match ev {
        Event::RunStart { .. } => line("▶ Run started".into(), false, Tone::Accent, None),
        Event::RunEnd { status, steps, .. } => line(
            format!("⏹ Run ended — {}  ({steps} steps)", status.as_str()),
            false,
            match status {
                macronaut_core::exec::Status::Error => Tone::Bad,
                _ => Tone::Accent,
            },
            None,
        ),
        Event::NodeEnter { id, desc, name } => {
            let label = if !name.is_empty() && !desc.is_empty() && name != desc {
                format!("{name} — {desc}")
            } else if name.is_empty() {
                desc.clone()
            } else {
                name.clone()
            };
            line(format!("▸ {label}"), false, Tone::Plain, Some(id))
        }
        Event::Action {
            id,
            ok,
            attempt,
            name,
            desc,
        } => {
            let desc = if desc.is_empty() { "action" } else { desc };
            let body = if name.is_empty() {
                desc.to_string()
            } else {
                format!("{name}: {desc}")
            };
            let mark = if *ok { '✓' } else { '✗' };
            let tries = if *attempt > 1 {
                format!(" (try {attempt})")
            } else {
                String::new()
            };
            let tone = if *ok { Tone::Good } else { Tone::Bad };
            line(format!("{mark} {body}{tries}"), true, tone, Some(id))
        }
        Event::Branch { id, result, port } => line(
            format!("→ {} ({result})", port.as_str()),
            true,
            Tone::Muted,
            Some(id),
        ),
        Event::LoopIter { id, iter } => {
            line(format!("↻ iteration {iter}"), true, Tone::Muted, Some(id))
        }
        Event::LoopDone { id, iters } => line(
            format!("↺ loop done ({iters} iters)"),
            true,
            Tone::Muted,
            Some(id),
        ),
        Event::Retry { id, attempt, of } => line(
            format!("⟳ retry {attempt}/{of}"),
            true,
            Tone::Warn,
            Some(id),
        ),
        Event::Recover { id, via } => {
            line(format!("⚠ recover via {via}"), true, Tone::Warn, Some(id))
        }
        Event::Goto { target } => line(
            format!("↪ goto {}", target.as_deref().unwrap_or("nowhere")),
            true,
            Tone::Muted,
            target.as_deref(),
        ),
        Event::SetVar { name, value } => line(format!("{name} = {value}"), true, Tone::Muted, None),
        Event::Abort { id, reason } => line(
            format!("✗ ABORT — {reason}"),
            false,
            Tone::Bad,
            id.as_deref(),
        ),
        Event::Error { id, msg } => {
            line(format!("! error: {msg}"), false, Tone::Bad, id.as_deref())
        }
    }
}

/// The input line said once at the start of a run.
pub fn backend_line(keyboard: &str, mouse: &str) -> Line {
    Line {
        body: format!("⌨ input: keyboard={keyboard}, mouse={mouse}"),
        nested: false,
        tone: Tone::Accent,
        node: None,
    }
}

/// An engine warning, which the log writes as an error line.
pub fn warning_line(msg: &str) -> Line {
    Line {
        body: format!("! error: {msg}"),
        nested: false,
        tone: Tone::Bad,
        node: None,
    }
}

/// The line that stands for events a frame had no room for.
pub fn dropped_line(n: u64) -> Line {
    Line {
        body: format!(
            "… {} more events — the script is running faster than the log can show",
            thousands(n)
        ),
        nested: false,
        tone: Tone::Warn,
        node: None,
    }
}

/// `1234567` as `1,234,567`.
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Whether an event always gets its line, even when a frame is full.
pub fn always_kept(ev: &Event) -> bool {
    matches!(
        ev,
        Event::RunStart { .. } | Event::RunEnd { .. } | Event::Abort { .. } | Event::Error { .. }
    )
}

/// The log's lines, newest last.
#[derive(Clone, Debug, Default)]
pub struct RunLog {
    lines: VecDeque<LogLine>,
    /// Lines left out of this frame so far.
    skipped: u64,
    /// Lines taken this frame.
    this_frame: usize,
    /// Bumped on every change, so the panel knows to follow the tail.
    pub version: u64,
}

impl RunLog {
    /// Forget every line.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.skipped = 0;
        self.this_frame = 0;
        self.version += 1;
    }

    /// Add a line stamped `stamp`. `urgent` lines are never left out.
    pub fn push(&mut self, stamp: &str, l: Line, urgent: bool) {
        if !urgent && self.this_frame >= PER_FRAME {
            self.skipped += 1;
            return;
        }
        self.this_frame += 1;
        self.lines.push_back(LogLine {
            stamp: stamp.to_string(),
            body: l.body,
            nested: l.nested,
            tone: l.tone,
            node: l.node,
        });
        while self.lines.len() > KEEP_LINES {
            self.lines.pop_front();
        }
        self.version += 1;
    }

    /// End a frame: lines left out become one line saying how many.
    pub fn end_frame(&mut self, stamp: &str) {
        if self.skipped > 0 {
            let n = std::mem::take(&mut self.skipped);
            self.this_frame = 0;
            self.push(stamp, dropped_line(n), true);
        }
        self.this_frame = 0;
    }

    /// The rows the panel shows: the last [`MAX_ROWS`].
    pub fn rows(&self) -> impl Iterator<Item = &LogLine> {
        self.lines
            .iter()
            .skip(self.lines.len().saturating_sub(MAX_ROWS))
    }

    /// How many rows the panel shows.
    #[cfg(test)]
    pub fn row_count(&self) -> usize {
        self.lines.len().min(MAX_ROWS)
    }

    /// Whether there is nothing to show.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Every kept line as text, one per line, for Copy.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for l in &self.lines {
            out.push_str(&l.text());
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_core::exec::Status;
    use macronaut_core::script::Port;
    use macronaut_core::value::Value;
    use macronaut_core::vars::Vars;

    fn text(ev: Event) -> String {
        let l = body_of(&ev).unwrap();
        LogLine {
            stamp: "12:00:01".into(),
            body: l.body,
            nested: l.nested,
            tone: l.tone,
            node: l.node,
        }
        .text()
    }

    fn action(ok: bool, attempt: u32, name: &str, desc: &str) -> Event {
        Event::Action {
            id: "n2".into(),
            ok,
            attempt,
            name: name.into(),
            desc: desc.into(),
        }
    }

    #[test]
    fn every_event_reads_as_in_2_3_7() {
        let t = "[12:00:01]  ";
        let n = "[12:00:01]      ";
        assert_eq!(
            text(Event::RunStart { vars: Vars::new() }),
            format!("{t}▶ Run started")
        );
        assert_eq!(
            text(Event::RunEnd {
                status: Status::Stopped,
                steps: 12,
                vars: Vars::new()
            }),
            format!("{t}⏹ Run ended — stopped  (12 steps)")
        );
        let enter = |name: &str, desc: &str| {
            text(Event::NodeEnter {
                id: "n2".into(),
                desc: desc.into(),
                name: name.into(),
            })
        };
        assert_eq!(
            enter("find play", "Find text \"Play\""),
            format!("{t}▸ find play — Find text \"Play\"")
        );
        assert_eq!(enter("", "Wait 1.5 s"), format!("{t}▸ Wait 1.5 s"));
        assert_eq!(enter("same", "same"), format!("{t}▸ same"));
        assert_eq!(enter("named", ""), format!("{t}▸ named"));
        assert_eq!(
            text(action(true, 1, "go", "Left click")),
            format!("{n}✓ go: Left click")
        );
        assert_eq!(
            text(action(false, 3, "", "")),
            format!("{n}✗ action (try 3)")
        );
        assert_eq!(
            text(Event::Branch {
                id: "n3".into(),
                result: false,
                port: Port::False
            }),
            format!("{n}→ false (false)")
        );
        assert_eq!(
            text(Event::LoopIter {
                id: "n4".into(),
                iter: 2
            }),
            format!("{n}↻ iteration 2")
        );
        assert_eq!(
            text(Event::LoopDone {
                id: "n4".into(),
                iters: 5
            }),
            format!("{n}↺ loop done (5 iters)")
        );
        assert_eq!(
            text(Event::Retry {
                id: "n2".into(),
                attempt: 1,
                of: 3
            }),
            format!("{n}⟳ retry 1/3")
        );
        assert_eq!(
            text(Event::Recover {
                id: "n2".into(),
                via: "skip".into()
            }),
            format!("{n}⚠ recover via skip")
        );
        assert_eq!(
            text(Event::Goto {
                target: Some("n7".into())
            }),
            format!("{n}↪ goto n7")
        );
        assert_eq!(
            text(Event::SetVar {
                name: "count".into(),
                value: Value::Int(3)
            }),
            format!("{n}count = 3")
        );
        assert_eq!(
            text(Event::Abort {
                id: None,
                reason: "step failed".into()
            }),
            format!("{t}✗ ABORT — step failed")
        );
        assert_eq!(
            text(Event::Error {
                id: None,
                msg: "boom".into()
            }),
            format!("{t}! error: boom")
        );
    }

    #[test]
    fn backend_warning_and_dropped_lines() {
        assert_eq!(
            backend_line("sendinput", "sendinput").body,
            "⌨ input: keyboard=sendinput, mouse=sendinput"
        );
        assert_eq!(warning_line("x").body, "! error: x");
        assert_eq!(
            dropped_line(1_234_567).body,
            "… 1,234,567 more events — the script is running faster than the log can show"
        );
    }

    #[test]
    fn a_full_frame_folds_the_rest_into_one_line() {
        let mut log = RunLog::default();
        for i in 0..(PER_FRAME + 10) {
            log.push("t", warning_line(&i.to_string()), false);
        }
        log.push(
            "t",
            body_of(&Event::RunStart { vars: Vars::new() }).unwrap(),
            true,
        );
        log.end_frame("t");
        assert_eq!(log.row_count(), PER_FRAME + 2);
        let last = log.rows().last().unwrap().body.clone();
        assert!(last.starts_with("… 10 more events"), "{last}");
        // The next frame starts empty again.
        log.push("t", warning_line("next"), false);
        assert_eq!(log.rows().last().unwrap().body, "! error: next");
    }

    #[test]
    fn the_panel_shows_the_last_rows_and_copy_keeps_more() {
        let mut log = RunLog::default();
        for i in 0..(KEEP_LINES + 50) {
            log.push("t", warning_line(&i.to_string()), true);
        }
        assert_eq!(log.row_count(), MAX_ROWS);
        assert_eq!(log.text().lines().count(), KEEP_LINES);
        assert!(log.text().ends_with(&format!("{}\n", KEEP_LINES + 49)));
        log.clear();
        assert!(log.is_empty());
    }
}
