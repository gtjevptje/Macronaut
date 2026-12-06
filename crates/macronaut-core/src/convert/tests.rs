// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::exec::Status;
use crate::interp::{Event, Interpreter};
use crate::testing::FakeExecutor;
use serde_json::json;

fn conv(v: J) -> Script {
    match convert(&v) {
        Ok(s) => s,
        Err(e) => panic!("did not convert: {e}"),
    }
}

/// A v2 file with one action node holding `step`, wired from Start.
fn one_step(step: J) -> Script {
    conv(json!({"version": 2, "nodes": [
        {"id": "n1", "type": "start", "data": {}},
        {"id": "n2", "type": "action", "data": {"step": step}}],
        "edges": [{"id": "e3", "src": "n1", "dst": "n2", "src_port": "out"}]}))
}

fn kind_of(s: &Script, id: &str) -> Kind {
    s.node(id).map(|n| n.kind.clone()).unwrap_or(Kind::End)
}

fn run(s: &Script) -> (Status, FakeExecutor, Vec<Event>) {
    let mut ex = FakeExecutor::new();
    let mut log = Vec::new();
    let st = Interpreter::new(s, &mut ex)
        .with_log(|e| log.push(e.clone()))
        .run();
    (st, ex, log)
}

#[test]
fn a_v1_step_list_runs_in_file_order() {
    // T3
    let s = conv(json!({"version": 1, "steps": [
        {"kind": "wait", "data": {"ms": 10}},
        {"kind": "text", "data": {"text": "a"}},
        {"kind": "key", "data": {"keys": ["enter"]}}]}));
    let (st, ex, _) = run(&s);
    assert_eq!(st, Status::Done);
    assert_eq!(
        ex.summaries(),
        vec!["Wait 10 ms", "Type: \"a\"", "Key: ENTER"]
    );
    assert_eq!(s.nodes.first().map(|n| n.name.as_str()), Some("start"));
    assert!(matches!(s.nodes.last().map(|n| &n.kind), Some(Kind::End)));
    assert_eq!(s.nodes.get(2).map(|n| n.pos), Some([0.0, 240.0]));
    assert_eq!(s.meta.get("converted_from"), Some(&json!(1)));
}

#[test]
fn a_v1_file_without_a_version_still_converts() {
    // T4, and the "{}" a test or a user may leave behind is an empty script.
    let s = conv(json!({"steps": [{"kind": "wait", "data": {"ms": 1}}]}));
    assert_eq!(run(&s).1.acted.len(), 1);
    let s = conv(json!({}));
    assert_eq!(s.nodes.len(), 2);
    assert_eq!(run(&s).0, Status::Done);
}

#[test]
fn the_start_name_is_backfilled_but_never_stolen() {
    // T6 / T7
    let s = conv(json!({"version": 2, "nodes": [{"id": "a", "type": "start", "data": {}}]}));
    assert_eq!(s.nodes[0].name, "start");
    let s = conv(json!({"version": 2, "nodes": [
        {"id": "a", "type": "start", "data": {}},
        {"id": "b", "type": "label", "data": {"name": "start"}}]}));
    assert_eq!(s.nodes[0].name, "");
    assert_eq!(s.nodes[1].name, "start");
}

#[test]
fn an_error_wire_on_a_step_that_cannot_fail_is_dropped() {
    // T9 / T56 / T57
    let s = conv(json!({"version": 2, "nodes": [
        {"id": "a", "type": "action", "data": {"step": {"kind": "click", "data": {}}}},
        {"id": "b", "type": "action", "data": {"step": {"kind": "wait_image", "data": {}}}},
        {"id": "c", "type": "end", "data": {}}],
        "edges": [
        {"id": "e1", "src": "a", "dst": "c", "src_port": "error"},
        {"id": "e2", "src": "b", "dst": "c", "src_port": "error"},
        {"id": "e3", "src": "c", "dst": "a", "src_port": "out"},
        {"id": "e4", "src": "a", "dst": "gone", "src_port": "out"}]}));
    assert_eq!(
        s.wires,
        vec![Wire {
            from: "b".into(),
            port: Port::Error,
            to: "c".into()
        }]
    );
}

#[test]
fn the_first_edge_on_a_port_is_the_one_kept() {
    let s = conv(json!({"version": 2, "nodes": [
        {"id": "a", "type": "start"}, {"id": "b", "type": "end"}, {"id": "c", "type": "end"}],
        "edges": [{"src": "a", "dst": "b"}, {"src": "a", "dst": "c"}]}));
    assert_eq!(s.target("a", Port::Out), Some("b"));
    // ...even when the first one leads nowhere, because that is where 2.x went.
    let s = conv(json!({"version": 2, "nodes": [
        {"id": "a", "type": "start"}, {"id": "c", "type": "end"}],
        "edges": [{"src": "a", "dst": "zz"}, {"src": "a", "dst": "c"}]}));
    assert_eq!(s.target("a", Port::Out), None);
}

#[test]
fn a_newer_version_and_an_unknown_node_type_still_open_and_pass_through() {
    // T18
    let s = conv(json!({"version": 99, "nodes": [
        {"id": "a", "type": "start"},
        {"id": "b", "type": "teleporter", "data": {"zap": 1}},
        {"id": "c", "type": "action", "data": {"step": {"kind": "wait", "data": {"ms": 5}}}}],
        "edges": [{"src": "a", "dst": "b"}, {"src": "b", "dst": "c"}], "extra": true}));
    assert_eq!(
        kind_of(&s, "b"),
        Kind::Note(Note {
            text: "teleporter".into()
        })
    );
    assert_eq!(run(&s).1.summaries(), vec!["Wait 5 ms"]);
    assert_eq!(s.meta.get("converted_from"), Some(&json!(99)));
}

#[test]
fn a_preset_kind_gives_an_empty_node_its_family_and_its_ports() {
    // T47 / T48
    let s = conv(json!({"version": 2, "nodes": [
        {"id": "a", "type": "action", "data": {"preset_kind": "wait_text"}},
        {"id": "b", "type": "end"}],
        "edges": [{"src": "a", "dst": "b", "src_port": "error"}]}));
    assert_eq!(
        kind_of(&s, "a"),
        Kind::Unset(Unset {
            family: "wait_text".into()
        })
    );
    assert_eq!(s.wires.len(), 1);
    assert_eq!(kind_of(&s, "a").family(), Family::Detect);
}

#[test]
fn node_settings_move_to_their_new_places() {
    let s = conv(
        json!({"version": 2, "nodes": [{"id": "a", "type": "action", "x": "12", "y": 7.5, "data": {
        "name": "go", "color": "#ff0000", "delay_before_ms": "250",
        "on_error": {"mode": "continue", "retries": "2"},
        "step": {"kind": "wait", "data": {"ms": 9, "enabled": false}, "delay_ms": "30"}}}]}),
    );
    let n = &s.nodes[0];
    assert_eq!(n.name, "go");
    assert_eq!(n.color.as_deref(), Some("#ff0000"));
    assert_eq!(n.delay_ms, 250.0);
    assert_eq!(n.pos, [12.0, 7.5]);
    let oe = n.on_error.clone().unwrap_or_default();
    assert_eq!(
        (oe.mode, oe.retries, oe.retry_delay_s),
        (ErrorMode::Skip, 2, 0.5)
    );
    assert_eq!(
        n.kind,
        Kind::Wait(Wait {
            ms: 9.0,
            common: Common {
                gap_ms: 30.0,
                enabled: false
            }
        })
    );
}

#[test]
fn a_nonsense_delay_reads_as_no_delay_and_a_string_one_is_honoured() {
    // T169 / T170 / T171 / T172
    for bad in [
        json!(null),
        json!(""),
        json!("x"),
        json!([]),
        json!({}),
        json!(-99999),
        json!("inf"),
        json!("nan"),
    ] {
        let s = one_step(json!({"kind": "click", "data": {"x": 1}, "delay_ms": bad}));
        assert_eq!(
            kind_of(&s, "n2").common().map(|c| c.gap_ms),
            Some(0.0),
            "{bad}"
        );
    }
    let s = one_step(json!({"kind": "click", "data": {}, "delay_ms": "250"}));
    assert_eq!(kind_of(&s, "n2").common().map(|c| c.gap_ms), Some(250.0));
    let s = one_step(json!({"kind": "click", "data": {}, "delay_ms": 250}));
    assert_eq!(kind_of(&s, "n2").common().map(|c| c.gap_ms), Some(250.0));
}

#[test]
fn modifiers_are_tolerated_in_every_shape() {
    // T173 / T174 / T175 / T179
    let mods = |m: J| match kind_of(
        &one_step(json!({"kind": "click", "data": {"mods": m}})),
        "n2",
    ) {
        Kind::Click(c) => c.mods,
        _ => vec![Modifier::Win],
    };
    for bad in [json!(1), json!(1.5), json!(true), json!(null), json!(0)] {
        assert!(mods(bad).is_empty());
    }
    assert_eq!(mods(json!("ctrl")), vec![Modifier::Ctrl]);
    assert_eq!(
        mods(json!([" CTRL ", "shift", "nope", 3])),
        vec![Modifier::Ctrl, Modifier::Shift]
    );
    assert_eq!(
        mods(json!(["win", "alt", "ctrl"])),
        vec![Modifier::Ctrl, Modifier::Alt, Modifier::Win]
    );
}

#[test]
fn a_key_step_without_a_mode_keeps_its_old_behaviour() {
    // T99
    let key = |d: J| match kind_of(&one_step(json!({"kind": "combo", "data": d})), "n2") {
        Kind::Key(k) => k,
        _ => Key::default(),
    };
    assert_eq!(
        key(json!({"keys": ["e"], "hold_ms": 500})).mode,
        KeyMode::Hold
    );
    assert_eq!(key(json!({"keys": ["e"]})).mode, KeyMode::Tap);
    assert_eq!(
        key(json!({"keys": ["e"], "hold_ms": 500, "mode": "DOWN"})).mode,
        KeyMode::Down
    );
    assert_eq!(
        key(json!({"keys": "f5", "repeat": "0"})).keys,
        vec!["f5".to_string()]
    );
    assert_eq!(key(json!({"keys": "f5", "repeat": "0"})).repeat, 1);
}

#[test]
fn send_as_reads_absent_or_unknown_as_auto() {
    // T121
    for (v, want) in [
        (json!(null), SendAs::Auto),
        (json!("KEYS"), SendAs::Keys),
        (json!("x"), SendAs::Auto),
    ] {
        let s = one_step(json!({"kind": "text", "data": {"text": 5, "send_as": v}}));
        match kind_of(&s, "n2") {
            Kind::Type(t) => {
                assert_eq!(t.send_as, want);
                assert_eq!(t.text, "5");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn scroll_fields_fall_back_the_way_they_did() {
    let sc = |d: J| match kind_of(&one_step(json!({"kind": "scroll", "data": d})), "n2") {
        Kind::Scroll(s) => s,
        _ => Scroll::default(),
    };
    assert_eq!(sc(json!({})).amount, 3);
    assert_eq!(sc(json!({"amount": 0})).amount, 1);
    assert_eq!(sc(json!({"amount": "7"})).amount, 7);
    assert_eq!(sc(json!({"amount": -4})).amount, 1);
    assert_eq!(
        sc(json!({"direction": "sideways"})).direction,
        Direction::Down
    );
    assert_eq!(sc(json!({"direction": "LEFT"})).direction, Direction::Left);
    assert_eq!(sc(json!({"speed_nps": 9999})).speed_nps, 200.0);
    assert_eq!(sc(json!({"speed_nps": -3})).speed_nps, 0.0);
}

#[test]
fn a_pixel_colour_given_as_a_list_becomes_hex() {
    let s = one_step(json!({"kind": "wait_pixel", "data": {"color": [255, 16, 300], "x": 3.6}}));
    match kind_of(&s, "n2") {
        Kind::DetectPixel(p) => {
            assert_eq!(p.target.color, "#ff10ff");
            assert_eq!(p.target.x, 4);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_unknown_comparison_reads_as_not_equal() {
    // T466
    let s = conv(
        json!({"version": 2, "nodes": [{"id": "a", "type": "if", "data": {"condition":
        {"type": "var", "name": "x", "op": "??", "value": 1}}}]}),
    );
    match kind_of(&s, "a") {
        Kind::If(i) => assert_eq!(
            i.condition.test,
            Test::Var {
                name: "x".into(),
                op: CmpOp::Ne,
                value: "1".into()
            }
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn conditions_default_to_always_and_unknown_types_to_never() {
    let c = |v: J| match kind_of(
        &conv(
            json!({"version": 2, "nodes": [{"id": "a", "type": "if", "data": {"condition": v}}]}),
        ),
        "a",
    ) {
        Kind::If(i) => i.condition,
        _ => Condition::default(),
    };
    assert_eq!(c(json!({})).test, Test::Always);
    assert_eq!(c(json!(null)).test, Test::Always);
    assert_eq!(c(json!({"type": "nonsense"})).test, Test::Never);
    assert!(c(json!({"negate": true})).negate);
}

#[test]
fn a_wired_comment_passes_through_and_a_loose_one_becomes_a_frame() {
    let s = conv(json!({"version": 2, "nodes": [
        {"id": "a", "type": "start"},
        {"id": "b", "type": "comment", "data": {"text": "in the wire"}},
        {"id": "c", "type": "comment", "data": {"text": "Title\nbody", "w": 10}},
        {"id": "d", "type": "frame", "data": {"text": "x", "w": "wide", "h": 500}}],
        "edges": [{"src": "a", "dst": "b"}]}));
    assert_eq!(
        kind_of(&s, "b"),
        Kind::Note(Note {
            text: "in the wire".into()
        })
    );
    assert_eq!(
        kind_of(&s, "c"),
        Kind::Frame(Frame {
            text: "Title\nbody".into(),
            w: 180.0,
            h: 260.0
        })
    );
    assert_eq!(
        kind_of(&s, "d"),
        Kind::Frame(Frame {
            text: "x".into(),
            w: 420.0,
            h: 260.0
        })
    );
}

#[test]
fn set_var_keeps_its_variable_out_of_the_node_name() {
    let s = conv(
        json!({"version": 2, "nodes": [{"id": "a", "type": "set_var",
        "data": {"name": "count", "op": "add", "value": 2}}]}),
    );
    assert_eq!(s.nodes[0].name, "");
    assert_eq!(
        kind_of(&s, "a"),
        Kind::SetVar(SetVar {
            var: "count".into(),
            op: SetOp::Add,
            value: "2".into()
        })
    );
}

#[test]
fn every_old_kind_of_go_to_lands_where_it_did() {
    let s = conv(json!({"version": 2, "nodes": [
        {"id": "s", "type": "start"},
        {"id": "g1", "type": "goto", "data": {"target_label": "L"}},
        {"id": "x", "type": "action", "data": {"name": "L", "step": {"kind": "wait", "data": {}}}},
        {"id": "l", "type": "label", "data": {"name": "L"}},
        {"id": "g2", "type": "goto", "data": {"target": "w"}},
        {"id": "w", "type": "action", "data": {"step": {"kind": "wait", "data": {"ms": 2}}}},
        {"id": "g3", "type": "goto", "data": {"target_name": "v"}},
        {"id": "sv", "type": "set_var", "data": {"name": "v", "value": 1}},
        {"id": "g4", "type": "goto", "data": {"target_name": "nowhere"}},
        {"id": "g5", "type": "goto", "data": {"target_label": "x"}}]}));
    let target = |id: &str| match kind_of(&s, id) {
        Kind::Goto(g) => g.target,
        _ => String::new(),
    };
    let lands = |id: &str| s.find_by_name(&target(id)).map(|n| n.id.clone());
    assert_eq!(
        lands("g1").as_deref(),
        Some("l"),
        "a label jump skips a node of another type with that name"
    );
    assert_eq!(lands("g2").as_deref(), Some("w"), "a raw id jump");
    assert_eq!(
        lands("g3").as_deref(),
        Some("sv"),
        "a name jump could land on a Set-variable node"
    );
    assert_eq!(target("g4"), "nowhere");
    assert_eq!(lands("g4"), None);
    assert_eq!(lands("g5"), None);
}

#[test]
fn an_on_error_goto_lands_where_it_did() {
    // T37 through the converter, and the old goto_label spelling.
    let s = conv(json!({"version": 2, "nodes": [
        {"id": "s", "type": "start"},
        {"id": "d", "type": "action", "data": {"on_error": {"mode": "goto", "goto_label": "fix"},
            "step": {"kind": "wait_text", "data": {"text": "x"}}}},
        {"id": "f", "type": "label", "data": {"name": "fix"}},
        {"id": "t", "type": "action", "data": {"step": {"kind": "text", "data": {"text": "fixed"}}}}],
        "edges": [{"src": "s", "dst": "d"}, {"src": "f", "dst": "t"}]}));
    let (st, ex, _) = run(&s);
    assert_eq!(st, Status::Done);
    assert_eq!(ex.summaries(), vec!["Text \"x\"", "Type: \"fixed\""]);
}

#[test]
fn a_damaged_file_says_so_in_words_a_person_can_act_on() {
    // T13 / T17
    for (text, needle) in [
        ("", "is empty"),
        ("   \n", "is empty"),
        ("{\"version\": 2, \"nodes\": [", "cut short"),
        ("[1, 2]", "a list"),
        ("\"hi\"", "a piece of text"),
    ] {
        let Err(e) = load_any(text, "My script.json") else {
            panic!("{text:?} loaded")
        };
        let msg = e.to_string();
        assert!(msg.contains("“My script.json”"), "{msg}");
        assert!(msg.contains(needle), "{msg}");
        assert!(msg.contains("Nothing has been changed"), "{msg}");
    }
    let Err(LoadError::CutShort { pos, len, .. }) = load_any("{\"a\": tru", "x.json") else {
        panic!()
    };
    assert_eq!(len, 9);
    assert!(pos <= len);
}

#[test]
fn a_hand_edited_file_that_is_wrong_says_where_to_look() {
    // T14
    for doc in [
        json!({"version": 2, "nodes": [{"type": "start"}]}),
        json!({"version": 2, "nodes": [{"id": "a"}]}),
        json!({"version": 2, "nodes": [], "edges": [{"src": "a"}]}),
        json!({"version": 2, "nodes": "lots"}),
        json!({"version": 2, "nodes": [5]}),
    ] {
        let Err(e) = load_any(&doc.to_string(), "s.json") else {
            panic!("{doc} loaded")
        };
        let msg = e.to_string();
        assert!(msg.contains("not shaped like a script"), "{msg}");
        assert!(msg.contains("\"src\" and \"dst\""), "{msg}");
    }
}

#[test]
fn a_new_format_file_loads_as_is_and_an_old_one_is_marked_converted() {
    let s = Script::blank();
    let text = serde_json::to_string(&s).unwrap_or_default();
    assert_eq!(load_any(&text, "a.json"), Ok((s, false)));
    let (_, converted) = load_any("{\"version\": 2, \"nodes\": []}", "b.json").unwrap_or_default();
    assert!(converted);
    let bad = load_any(
        "{\"format\": \"macronaut-script\", \"version\": 3, \"nodes\": [{\"id\": 1}]}",
        "c.json",
    );
    assert!(
        matches!(bad, Err(LoadError::Shape { hint: HINT_NEW, .. })),
        "{bad:?}"
    );
}

#[test]
fn a_byte_order_mark_is_not_part_of_the_script() {
    assert!(load_any("\u{feff}{\"steps\": []}", "bom.json").is_ok());
}

// ---------------------------------------------------------------------------
// Fuzzing: no input may panic, and whatever loads must run to a documented end.

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> Option<&'a T> {
        v.get(self.below(v.len()))
    }
}

fn junk(rng: &mut Rng) -> J {
    let options = [
        json!(null),
        json!(""),
        json!("x"),
        json!([]),
        json!({}),
        json!(true),
        json!(false),
        json!(0),
        json!(-1),
        json!(-99999),
        json!(1e300),
        json!(2.5),
        json!("250"),
        json!("nan"),
        json!("inf"),
        json!("n1"),
        json!("start"),
        json!("error"),
        json!("body"),
        json!(["ctrl", 5]),
        json!([1, 2, 3, 4]),
        json!({"type": "var", "name": "x", "op": "??"}),
        json!({"kind": "wait_text", "data": {}}),
        json!("wait_image"),
        json!("goto"),
        json!(10_i64.pow(9)),
    ];
    rng.pick(&options).cloned().unwrap_or(J::Null)
}

fn mutate(v: &mut J, rng: &mut Rng, depth: usize) {
    let here = depth > 6 || rng.below(4) == 0;
    match v {
        J::Object(m) if !m.is_empty() && !here => {
            let keys: Vec<String> = m.keys().cloned().collect();
            let Some(k) = rng.pick(&keys).cloned() else {
                return;
            };
            match rng.below(6) {
                0 => {
                    m.remove(&k);
                }
                1 => {
                    m.insert(format!("{k}_"), junk(rng));
                }
                _ => {
                    if let Some(child) = m.get_mut(&k) {
                        mutate(child, rng, depth + 1);
                    }
                }
            }
        }
        J::Array(a) if !a.is_empty() && !here => {
            let i = rng.below(a.len());
            match rng.below(5) {
                0 => {
                    a.remove(i);
                }
                1 => {
                    if let Some(x) = a.get(i).cloned() {
                        a.push(x);
                    }
                }
                _ => {
                    if let Some(child) = a.get_mut(i) {
                        mutate(child, rng, depth + 1);
                    }
                }
            }
        }
        _ => *v = junk(rng),
    }
}

fn corpus() -> Vec<J> {
    let texts = [
        include_str!("../../tests/fixtures/Node feature test.json"),
        include_str!("../../tests/fixtures/Simple test.json"),
        include_str!("../../tests/fixtures/RickRoll.json"),
        include_str!("../../tests/fixtures/spec-example-1.json"),
        include_str!("../../tests/fixtures/spec-example-2.json"),
    ];
    let mut out: Vec<J> = texts
        .iter()
        .filter_map(|t| serde_json::from_str(t).ok())
        .collect();
    out.push(json!({"version": 1, "steps": [{"kind": "click", "data": {"x": 1}}, {"kind": "scroll", "data": {}}]}));
    out.push(json!({"version": 2, "nodes": [
        {"id": "n1", "type": "start"},
        {"id": "n2", "type": "label", "data": {"name": "a"}},
        {"id": "n3", "type": "set_var", "data": {"name": "x", "op": "add", "value": 1}},
        {"id": "n4", "type": "if", "data": {"condition": {"type": "var", "name": "x", "op": "<", "value": 50}}},
        {"id": "n5", "type": "goto", "data": {"target_label": "a"}},
        {"id": "n6", "type": "loop", "data": {"mode": "forever", "count": "seven"}},
        {"id": "n7", "type": "action", "data": {"on_error": {"mode": "goto", "goto_name": "a", "retries": 2},
            "step": {"kind": "wait_pixel", "data": {"color": [1, 2, 3]}}}}],
        "edges": [
        {"src": "n1", "dst": "n2"}, {"src": "n2", "dst": "n3"}, {"src": "n3", "dst": "n4"},
        {"src": "n4", "dst": "n5", "src_port": "true"}, {"src": "n4", "dst": "n6", "src_port": "false"},
        {"src": "n6", "dst": "n7", "src_port": "body"}, {"src": "n7", "dst": "n6"}]}));
    out
}

#[test]
fn no_file_makes_the_loader_or_the_interpreter_do_something_unplanned() {
    // T16 / T19 / T20 / T21: thousands of mutated documents; each either loads
    // or is refused with a LoadError, and each one that loads runs to a
    // documented end.
    let corpus = corpus();
    let mut rng = Rng(0x2026_1206_dead_beef);
    let (mut loaded, mut refused, mut acted, mut long_runs) = (0, 0, 0usize, 0);
    for round in 0..4000 {
        let Some(base) = rng.pick(&corpus) else {
            continue;
        };
        let mut doc = base.clone();
        for _ in 0..=rng.below(4) {
            mutate(&mut doc, &mut rng, 0);
        }
        let mut text = doc.to_string();
        if round % 7 == 0 {
            let mut cut = rng.below(text.len() + 1);
            while cut > 0 && !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
        }
        match load_any(&text, "fuzz.json") {
            Ok((s, _)) => {
                loaded += 1;
                let mut ex = FakeExecutor::new().with_budget(3000);
                let mut flip = 0u32;
                ex.act_rule = Box::new(move |_, _| {
                    flip = flip.wrapping_add(1);
                    Ok(!flip.is_multiple_of(5))
                });
                let mut steps = 0;
                let st = {
                    let mut it = Interpreter::new(&s, &mut ex).with_log(|e| {
                        if let Event::RunEnd { steps: n, .. } = e {
                            steps = *n;
                        }
                    });
                    it.max_steps = 5000;
                    it.run()
                };
                assert!(
                    matches!(st, Status::Done | Status::Stopped | Status::Error),
                    "{st:?}"
                );
                acted += ex.acted.len();
                if steps > 3 {
                    long_runs += 1;
                }
                // What loaded must also save and load back the same.
                let again = serde_json::to_string(&s).unwrap_or_default();
                assert_eq!(load_any(&again, "again.json").map(|r| r.0), Ok(s));
            }
            Err(e) => {
                refused += 1;
                assert!(e.to_string().contains("fuzz.json"));
            }
        }
    }
    // A fuzzer that never reaches the interpreter proves nothing.
    assert!(
        loaded > 1000 && refused > 100,
        "loaded {loaded}, refused {refused}"
    );
    assert!(
        acted > 5000 && long_runs > 500,
        "acted {acted}, long runs {long_runs}"
    );
}
