// SPDX-License-Identifier: GPL-3.0-or-later
//! A small script that shows every kind of node the canvas can draw.

use macronaut_core::script::*;
use macronaut_core::vars::{CmpOp, SetOp};

/// The script the prototype opens with.
pub fn script() -> Script {
    let mut s = Script::blank();
    let g = 26.0;
    // Columns 9g apart, rows 5g apart: the main line on row 0, the loop
    // body above it in its frame, what follows the loop under it.
    let at = |col: f64, row: f64| (col * g * 9.0, row * g * 5.0);

    s.nodes[0].pos = [0.0, g];
    let (x, y) = at(1.0, 0.0);
    let detect = s.add(
        Kind::DetectText(DetectText {
            target: TextTarget {
                text: "Play".into(),
                timeout_s: 10.0,
                ..Default::default()
            },
            then: ThenClick {
                click: true,
                ..Default::default()
            },
            ..Default::default()
        }),
        x,
        y,
    );
    if let Some(n) = s.node_mut(&detect) {
        n.name = "find play".into();
    }
    let (x, y) = at(1.0, 1.0);
    let wait = s.add(
        Kind::Wait(Wait {
            ms: 1500.0,
            ..Default::default()
        }),
        x,
        y,
    );
    let (x, y) = at(2.0, 0.0);
    let click = s.add(
        Kind::Click(Click {
            x: 640,
            y: 360,
            ..Default::default()
        }),
        x,
        y,
    );
    let (x, y) = at(3.0, 0.0);
    let typ = s.add(
        Kind::Type(TypeText {
            text: "gg wp".into(),
            ..Default::default()
        }),
        x,
        y,
    );
    if let Some(n) = s.node_mut(&typ) {
        n.delay_ms = 400.0;
    }
    let (x, y) = (at(4.0, 0.0).0 + g * 3.0, 0.0);
    let lp = s.add(
        Kind::Loop(Loop {
            count: 5,
            ..Default::default()
        }),
        x,
        y,
    );
    let (x, y) = (at(5.0, 0.0).0 + g * 3.0, -g * 6.0);
    let key = s.add(
        Kind::Key(Key {
            keys: vec!["w".into()],
            mode: KeyMode::Hold,
            hold_ms: 800.0,
            ..Default::default()
        }),
        x,
        y,
    );
    let (x, y) = (at(6.0, 0.0).0 + g * 3.0, -g * 6.0);
    let set = s.add(
        Kind::SetVar(SetVar {
            var: "laps".into(),
            op: SetOp::Add,
            value: "1".into(),
        }),
        x,
        y,
    );
    let (x, y) = (at(4.0, 0.0).0 + g * 3.0, g * 9.0);
    let iff = s.add(
        Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Var {
                    name: "laps".into(),
                    op: CmpOp::Ge,
                    value: "5".into(),
                },
            },
        }),
        x,
        y,
    );
    let (x, y) = (at(5.0, 0.0).0 + g * 3.0, g * 7.0);
    let drag = s.add(
        Kind::Drag(Drag {
            x: 100,
            y: 200,
            to_x: 300,
            to_y: 200,
            ..Default::default()
        }),
        x,
        y,
    );
    let (x, y) = (at(5.0, 0.0).0 + g * 3.0, g * 12.0);
    let goto = s.add(
        Kind::Goto(Goto {
            target: "find play".into(),
        }),
        x,
        y,
    );
    let (x, y) = (at(6.0, 0.0).0 + g * 3.0, g * 8.0);
    let end = s.add(Kind::End, x, y);

    s.connect("n1", Port::Out, &detect);
    s.connect(&detect, Port::Out, &click);
    s.connect(&detect, Port::Error, &wait);
    s.connect(&wait, Port::Out, &detect);
    s.connect(&click, Port::Out, &typ);
    s.connect(&typ, Port::Out, &lp);
    s.connect(&lp, Port::Body, &key);
    s.connect(&key, Port::Out, &set);
    s.connect(&set, Port::Out, &lp);
    s.connect(&lp, Port::Done, &iff);
    s.connect(&iff, Port::True, &drag);
    s.connect(&iff, Port::False, &goto);
    s.connect(&drag, Port::Out, &end);

    // The frame holds the loop and its body with 2g to spare all round,
    // the body's wire back to the Loop included.
    s.add(
        Kind::Frame(Frame {
            text: "Run five laps\nhold W, count, repeat".into(),
            w: g * 31.0,
            h: g * 14.0,
        }),
        at(4.0, 0.0).0 + g * 0.5,
        -g * 9.0,
    );
    s.variables
        .insert("laps".into(), macronaut_core::value::Value::Int(0));
    s
}
