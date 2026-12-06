// SPDX-License-Identifier: GPL-3.0-or-later
//! How long each node took in one run, for `runstats`: the measurements
//! behind the progress bar of a node whose settings do not say how long it
//! takes.

use macronaut_core::interp::Event;
use std::collections::BTreeMap;

/// Collects the time between a node's arrival and the next node's (or the
/// run's end), and averages it per node.
#[derive(Clone, Debug, Default)]
pub struct NodeTimer {
    open: Option<(String, f64)>,
    sums: BTreeMap<String, (f64, u32)>,
}

impl NodeTimer {
    /// Take one event that happened `at` seconds into the run.
    pub fn take(&mut self, at: f64, event: &Event) {
        match event {
            Event::NodeEnter { id, .. } => {
                self.close(at);
                self.open = Some((id.clone(), at));
            }
            Event::RunEnd { .. } => self.close(at),
            _ => {}
        }
    }

    fn close(&mut self, at: f64) {
        if let Some((id, from)) = self.open.take() {
            let ms = ((at - from) * 1000.0).max(0.0);
            let slot = self.sums.entry(id).or_insert((0.0, 0));
            slot.0 += ms;
            slot.1 += 1;
        }
    }

    /// Each node's mean time in ms, in id order.
    pub fn means(&self) -> Vec<(String, f64)> {
        self.sums
            .iter()
            .map(|(id, (sum, n))| (id.clone(), sum / f64::from((*n).max(1))))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_core::exec::Status;
    use macronaut_core::vars::Vars;

    fn enter(id: &str) -> Event {
        Event::NodeEnter {
            id: id.into(),
            desc: String::new(),
            name: String::new(),
        }
    }

    #[test]
    fn each_node_is_timed_to_the_next_arrival_and_averaged() {
        let mut t = NodeTimer::default();
        t.take(0.0, &enter("a"));
        t.take(0.5, &enter("b"));
        t.take(1.5, &enter("a"));
        t.take(1.6, &enter("b"));
        t.take(
            2.0,
            &Event::RunEnd {
                status: Status::Done,
                steps: 4,
                vars: Vars::new(),
            },
        );
        let m = t.means();
        assert_eq!(m.len(), 2);
        assert!((m[0].1 - 300.0).abs() < 1e-9, "{m:?}");
        assert!((m[1].1 - 700.0).abs() < 1e-9, "{m:?}");
    }
}
