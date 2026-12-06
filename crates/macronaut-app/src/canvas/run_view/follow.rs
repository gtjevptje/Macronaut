// SPDX-License-Identifier: GPL-3.0-or-later
//! Keeps the running node in sight. The run log slides over the canvas's
//! right edge when a run starts, which can hide the very node that runs;
//! when the run moves on to a node outside the uncovered part, the view
//! pans to centre it there; so does the log opening over it. A node already in sight never moves the view,
//! so a user who pans during a run is only followed when the run leaves
//! what they can see.

use super::super::{Canvas, Geo};
use egui::Rect;
use macronaut_core::script::Script;

impl Canvas {
    /// Pan once per node the run enters (or cover change), and only when that node is not
    /// fully inside `view` minus the run log's cover.
    pub(in crate::canvas) fn follow_run(&mut self, view: Rect, script: &Script, geo: &Geo) {
        let Some(id) = self.run.current.clone() else {
            return;
        };
        // A cover that changes (the log slides open) is a new look too.
        let key = (id.clone(), self.run.cover_right.to_bits());
        if self.run.followed.as_ref() == Some(&key) {
            return;
        }
        self.run.followed = Some(key);
        let Some(n) = script.node(&id) else {
            return;
        };
        let mut clear = view;
        clear.max.x -= self.run.cover_right;
        if clear.width() <= 0.0 || clear.height() <= 0.0 {
            return;
        }
        let r = geo.rect(n);
        let on_screen =
            Rect::from_min_max(self.to_screen(view, r.min), self.to_screen(view, r.max));
        if clear.contains_rect(on_screen) {
            return;
        }
        self.pan = r.center().to_vec2() - (clear.center() - view.min) / self.zoom;
    }
}

#[cfg(test)]
mod tests {
    use crate::canvas::Canvas;
    use crate::theme::Design;
    use egui::{Rect, pos2, vec2};
    use macronaut_core::interp::Event;
    use macronaut_core::script::{Kind, Script};

    fn enter(c: &mut Canvas, s: &Script, id: &str) {
        let ev = Event::NodeEnter {
            id: id.into(),
            desc: String::new(),
            name: String::new(),
        };
        c.run.apply(&ev, s, 0.0);
    }

    #[test]
    fn a_node_under_the_run_log_is_brought_into_sight_once() {
        let Ok(d) = Design::load() else {
            panic!("the design loads");
        };
        let geo = super::Geo { d: &d };
        let mut s = Script::blank();
        let near = s.add(Kind::End, 0.0, 0.0);
        let far = s.add(Kind::End, 900.0, 0.0);
        let mut c = Canvas::default();
        let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
        c.zoom = 1.0;
        c.pan = vec2(-20.0, -20.0);
        c.run.set_cover(320.0);
        c.run
            .begin(&s, &Default::default(), &Default::default(), 0.0);

        enter(&mut c, &s, &near);
        c.follow_run(view, &s, &geo);
        assert_eq!(c.pan, vec2(-20.0, -20.0), "a node in sight keeps the view");

        enter(&mut c, &s, &far);
        c.follow_run(view, &s, &geo);
        let moved = c.pan;
        assert_ne!(moved, vec2(-20.0, -20.0), "the covered node is followed");
        let centre = c.to_screen(view, geo.rect(s.node(&far).unwrap_or(&s.nodes[0])).center());
        assert!(
            centre.x < 1000.0 - 320.0,
            "it lands left of the log: {centre:?}"
        );

        c.pan = vec2(5000.0, 0.0);
        c.follow_run(view, &s, &geo);
        assert_eq!(
            c.pan,
            vec2(5000.0, 0.0),
            "the user's own pan wins until the run moves on"
        );
    }
}
