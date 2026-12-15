// SPDX-License-Identifier: GPL-3.0-or-later
//! The canvas states the screenshot run can photograph: 2.3.7's own
//! screenshot script (a loop's return and a long error wire), a node's
//! menu, the empty canvas, a script seen from far away, and 300 nodes.

use crate::app::App;
use macronaut_core::script::*;

/// Which canvas state a `canvas-*` screenshot shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasShot {
    /// `canvas-routes`: the script of 2.3.7's store screenshot.
    Routes,
    /// `canvas-menu-node`: a node's right-click menu open.
    MenuNode,
    /// `canvas-add-menu`: the add-step menu of a wire dropped beside a
    /// node, with each step's letter and shortcut.
    AddMenu,
    /// `canvas-empty`: a cleared canvas.
    Empty,
    /// `canvas-zoomed-out`: the routes script at the smallest zoom.
    ZoomedOut,
    /// `canvas-300`: a 300-node script, fitted.
    Big,
    /// `starter-<n>`: the n-th starter script, fitted.
    Starter(usize),
}

fn key(keys: &[&str]) -> Kind {
    Kind::Key(Key {
        keys: keys.iter().map(|k| k.to_string()).collect(),
        ..Default::default()
    })
}

fn named(s: &mut Script, kind: Kind, col: f64, row: f64, name: &str) -> String {
    let id = s.add(kind, col * 260.0, row * 234.0);
    if let Some(n) = s.node_mut(&id) {
        n.name = name.into();
    }
    id
}

/// The script on 2.3.7's store screenshot: an invoice loop whose return
/// wire runs back under the first row, and a Detect whose error wire runs
/// down to End past the second row.
pub fn routes_script() -> Script {
    let mut s = Script::blank();
    s.nodes[0].pos = [0.0, 0.0];
    let lp = named(
        &mut s,
        Kind::Loop(Loop {
            count: 24,
            ..Default::default()
        }),
        1.0,
        0.0,
        "every invoice",
    );
    let next = named(
        &mut s,
        Kind::Click(Click {
            x: 486,
            y: 372,
            ..Default::default()
        }),
        2.0,
        0.0,
        "the next row",
    );
    let total = named(&mut s, key(&["ctrl", "c"]), 3.0, 0.0, "copy the total");
    let form = named(
        &mut s,
        Kind::DetectText(DetectText {
            target: TextTarget {
                text: "Amount due".into(),
                ..Default::default()
            },
            ..Default::default()
        }),
        4.0,
        0.0,
        "the form is up",
    );
    let amount = named(
        &mut s,
        Kind::Click(Click {
            x: 1284,
            y: 604,
            ..Default::default()
        }),
        0.0,
        1.0,
        "amount box",
    );
    let paste = named(&mut s, key(&["ctrl", "v"]), 1.0, 1.0, "paste it in");
    let reference = named(
        &mut s,
        Kind::Type(TypeText {
            text: "Approved \u{2013} accounts".into(),
            ..Default::default()
        }),
        2.0,
        1.0,
        "our reference",
    );
    let saved = named(
        &mut s,
        Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Text(TextTarget {
                    text: "Saved".into(),
                    ..Default::default()
                }),
            },
        }),
        3.0,
        1.0,
        "did it save?",
    );
    let settle = named(
        &mut s,
        Kind::Wait(Wait {
            ms: 400.0,
            ..Default::default()
        }),
        4.0,
        1.0,
        "let it settle",
    );
    let end = s.add(Kind::End, 1300.0, 360.0);
    if let Some(n) = s.node_mut(&end) {
        n.name = "stop and tell me".into();
    }
    s.connect("n1", Port::Out, &lp);
    s.connect(&lp, Port::Body, &next);
    s.connect(&next, Port::Out, &total);
    s.connect(&total, Port::Out, &form);
    s.connect(&form, Port::Out, &amount);
    s.connect(&form, Port::Error, &end);
    s.connect(&amount, Port::Out, &paste);
    s.connect(&paste, Port::Out, &reference);
    s.connect(&reference, Port::Out, &saved);
    s.connect(&saved, Port::True, &settle);
    s.connect(&saved, Port::False, &end);
    s.connect(&settle, Port::Out, &lp);
    s
}

/// Puts the canvas in `shot`.
pub fn apply(app: &mut App, shot: CanvasShot) {
    match shot {
        CanvasShot::Routes | CanvasShot::ZoomedOut => {
            app.script = routes_script();
            app.canvas.request_fit();
        }
        CanvasShot::MenuNode => {
            app.script = routes_script();
            app.canvas.request_fit();
            app.canvas.open_menu_of("n5");
        }
        CanvasShot::AddMenu => {
            app.script = routes_script();
            app.canvas.request_fit();
            app.canvas.open_add_menu_after("n4");
        }
        CanvasShot::Empty => {
            app.script = super::edit::cleared();
            app.canvas.request_fit();
        }
        CanvasShot::Big => {
            app.script = battery(300);
            app.canvas.request_fit();
        }
        CanvasShot::Starter(i) => {
            if let Some((name, s)) = macronaut_core::starters::all().into_iter().nth(i) {
                app.script = s;
                app.name = name.into();
            }
            app.canvas.request_fit();
        }
    }
    app.saved = app.script.clone();
}

/// A long script in 2.3.7's battery layout: 14 nodes wide, wrapping, so
/// every 14th wire runs back to the start of the next row.
pub fn battery(n: usize) -> Script {
    let mut s = Script::blank();
    let mut prev = s.nodes[0].id.clone();
    for i in 0..n {
        let kind = match i % 4 {
            0 => Kind::Click(Click::default()),
            1 => key(&["ctrl", "c"]),
            2 => Kind::Wait(Wait {
                ms: 250.0,
                ..Default::default()
            }),
            _ => Kind::Type(TypeText {
                text: "hello".into(),
                ..Default::default()
            }),
        };
        let id = s.add(
            kind,
            (i % 14) as f64 * 260.0,
            (i / 14) as f64 * 104.0 + 120.0,
        );
        s.connect(&prev, Port::Out, &id);
        prev = id;
    }
    s
}
