// SPDX-License-Identifier: GPL-3.0-or-later
//! Whole-window tests of the editors: each editor drawn headless, opened and
//! confirmed untouched (it must hand back exactly the node it got), the
//! validation rules, Cancel, and the screen requests. No OS window, no real
//! input: events are handed to egui.

use super::*;
use crate::ui::overlay::Overlay;
use egui::{Event, Key as EKey, Modifiers, Pos2, RawInput, Rect, vec2};
use macronaut_core::script::*;
use macronaut_core::vars::CmpOp;

struct Harness {
    ctx: egui::Context,
    app: App,
    time: f64,
}

impl Harness {
    fn with(script: Script) -> Harness {
        let design = crate::theme::Design::load().unwrap();
        Harness {
            ctx: egui::Context::default(),
            app: App::new(design, script, "test"),
            time: 0.0,
        }
    }

    fn frame_with(&mut self, mut events: Vec<Event>, modifiers: Modifiers) -> egui::FullOutput {
        self.time += 0.05;
        events.insert(0, Event::ModifiersChanged(modifiers));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 780.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(input, |ui| crate::ui::draw(app, ui));
        out.textures_delta.clear();
        out
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.frame_with(events, Modifiers::NONE)
    }

    fn settle(&mut self) -> egui::FullOutput {
        let mut out = self.frame(vec![]);
        for _ in 0..12 {
            out = self.frame(vec![]);
        }
        out
    }

    fn key(&mut self, key: EKey) {
        self.frame(vec![key_event(key, true)]);
        self.frame(vec![key_event(key, false)]);
        self.settle();
    }

    fn open(&mut self, id: &str) {
        self.app.open(Overlay::NodeEditor(id.to_string()));
        self.settle();
    }
}

fn key_event(key: EKey, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// One node of every kind that has an editor, each with settings away from
/// the defaults so a field an editor forgets shows up.
fn samples() -> Vec<Kind> {
    let common = Common {
        gap_ms: 120.0,
        enabled: false,
    };
    vec![
        Kind::Click(Click {
            x: -1500,
            y: 40,
            button: Button::X2,
            clicks: 2,
            hold: false,
            hold_ms: 750.0,
            mods: vec![Modifier::Ctrl, Modifier::Shift],
            common: common.clone(),
        }),
        Kind::Move(Move {
            x: 12,
            y: 34,
            common: common.clone(),
        }),
        Kind::Drag(Drag {
            x: 1,
            y: 2,
            to_x: 300,
            to_y: 400,
            button: Button::Right,
            duration_ms: 650.0,
            mods: vec![Modifier::Alt],
            common: common.clone(),
        }),
        Kind::Scroll(Scroll {
            direction: Direction::Left,
            amount: 7,
            speed_nps: 12.5,
            at_cursor: false,
            x: 5,
            y: 6,
            mods: vec![Modifier::Win],
            common: common.clone(),
        }),
        Kind::AutoClick(AutoClick {
            click_type: ClickType::Hold,
            hold_duration_ms: 250.0,
            interval_ms: 333.0,
            cps: 3.0,
            randomize: true,
            human_mode: true,
            use_fixed: true,
            fixed_x: -20,
            fixed_y: 30,
            click_limit: 50,
            pause_on_focus: true,
            focus_window: "Game".into(),
            wait_for_image: true,
            image_path: "x.png".into(),
            ..Default::default()
        }),
        Kind::Key(Key {
            keys: vec!["ctrl".into(), "c".into()],
            mode: KeyMode::Hold,
            hold_ms: 1500.0,
            repeat: 3,
            common: common.clone(),
        }),
        Kind::Type(TypeText {
            text: "line one\nline two {n}".into(),
            send_as: SendAs::Keys,
            speed_cps: 20.0,
            key_positions: KeyPositions::Us,
            common: common.clone(),
        }),
        Kind::Wait(Wait {
            ms: 2500.0,
            common: common.clone(),
        }),
        Kind::DetectImage(DetectImage {
            target: ImageTarget {
                image_path: "C:/nowhere/target.png".into(),
                confidence: 0.65,
                region: Some([10, 20, 300, 200]),
                timeout_s: 12.0,
            },
            then: ThenClick {
                click: true,
                button: Button::Middle,
                clicks: 2,
                offset_x: 4,
                offset_y: -3,
            },
            common: common.clone(),
        }),
        Kind::DetectText(DetectText {
            target: TextTarget {
                text: "Victory".into(),
                case_sensitive: true,
                min_score: 0.7,
                fuzzy: false,
                region: None,
                timeout_s: 3.0,
                store_var: "seen".into(),
                active_window: true,
                window_title: "owner/repo".into(),
            },
            then: ThenClick::default(),
            common: common.clone(),
        }),
        Kind::DetectPixel(DetectPixel {
            target: PixelTarget {
                x: 10,
                y: 20,
                color: "#12ab34".into(),
                tolerance: 4,
                timeout_s: 1.0,
            },
            then: ThenClick {
                click: true,
                ..Default::default()
            },
            common,
        }),
        Kind::If(If {
            condition: Condition {
                negate: true,
                test: Test::Var {
                    name: "laps".into(),
                    op: CmpOp::Ge,
                    value: "5".into(),
                },
            },
        }),
        Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Text(TextTarget {
                    text: "Ready".into(),
                    timeout_s: 4.0,
                    region: Some([0, 0, 50, 50]),
                    ..Default::default()
                }),
            },
        }),
        Kind::Loop(Loop {
            mode: LoopMode::Until,
            count: 9,
            max_iters: 777,
            condition: Condition {
                negate: false,
                test: Test::Pixel(PixelTarget {
                    x: 1,
                    y: 2,
                    color: "#000000".into(),
                    tolerance: 0,
                    timeout_s: 0.0,
                }),
            },
        }),
        Kind::Loop(Loop {
            mode: LoopMode::RepeatN,
            count: 12,
            ..Default::default()
        }),
        Kind::Goto(Goto {
            target: "start".into(),
        }),
        Kind::SetVar(SetVar {
            var: "laps".into(),
            op: macronaut_core::vars::SetOp::Mul,
            value: "2".into(),
        }),
        Kind::Label,
        Kind::End,
        Kind::Frame(Frame {
            text: "Title\nbody".into(),
            w: 500.0,
            h: 300.0,
        }),
        Kind::Note(Note {
            text: "old note".into(),
        }),
    ]
}

/// A script with `kind` as its second node, named, delayed and with an
/// error plan, so the shared fields are checked too.
fn script_with(kind: Kind) -> (Script, String) {
    let mut s = Script::blank();
    let id = s.add(kind, 260.0, 0.0);
    if let Some(n) = s.node_mut(&id) {
        n.name = "target".into();
        n.color = Some("#f43f5e".into());
        if n.kind.delay_applies() {
            n.delay_ms = 350.0;
        }
        if n.kind.common().is_some() {
            n.on_error = Some(OnError {
                retries: 2,
                retry_delay_s: 1.5,
                mode: ErrorMode::Goto,
                goto: "start".into(),
            });
        }
    }
    (s, id)
}

#[test]
fn every_editor_hands_back_the_node_it_was_given() {
    for kind in samples() {
        let (script, id) = script_with(kind);
        let before = script.node(&id).cloned();
        let mut h = Harness::with(script);
        h.open(&id);
        assert_eq!(h.app.ui.overlay, Overlay::NodeEditor(id.clone()));
        // Open the error block too, so its fields are drawn.
        if let Some(s) = h.app.ui.editor.session.as_mut() {
            s.state.errors_open = true;
        }
        let out = h.settle();
        assert!(
            out.shapes.len() > 150,
            "{:?} painted only {} shapes",
            before.as_ref().map(|n| &n.kind),
            out.shapes.len()
        );
        h.key(EKey::Enter);
        assert_eq!(
            h.app.ui.overlay,
            Overlay::None,
            "OK did not close {before:?}"
        );
        assert_eq!(h.app.script.node(&id).cloned(), before);
    }
}

#[test]
fn an_edit_lands_in_the_script_only_on_ok() {
    let (script, id) = script_with(samples().remove(0));
    let mut h = Harness::with(script);
    h.open(&id);
    if let Some(s) = h.app.ui.editor.session.as_mut()
        && let Kind::Click(c) = &mut s.work.kind
    {
        c.x = 999;
    }
    h.settle();
    assert!(
        matches!(&h.app.script.node(&id).unwrap().kind, Kind::Click(c) if c.x == -1500),
        "the working copy leaked into the script"
    );
    h.key(EKey::Escape);
    assert!(matches!(&h.app.script.node(&id).unwrap().kind, Kind::Click(c) if c.x == -1500));
    h.open(&id);
    if let Some(s) = h.app.ui.editor.session.as_mut()
        && let Kind::Click(c) = &mut s.work.kind
    {
        assert_eq!(c.x, -1500, "a cancelled edit came back on reopening");
        c.x = 999;
    }
    h.key(EKey::Enter);
    assert!(matches!(&h.app.script.node(&id).unwrap().kind, Kind::Click(c) if c.x == 999));
    assert!(h.app.dirty);
}

#[test]
fn ok_refuses_a_key_step_without_keys_and_a_text_step_without_text() {
    for (kind, title) in [
        (Kind::Key(Key::default()), "No key captured"),
        (Kind::DetectText(DetectText::default()), "No text entered"),
    ] {
        let (script, id) = script_with(kind);
        let mut h = Harness::with(script);
        h.open(&id);
        h.key(EKey::Enter);
        assert_eq!(h.app.ui.overlay, Overlay::NodeEditor(id.clone()));
        let problem = h
            .app
            .ui
            .editor
            .session
            .as_ref()
            .and_then(|s| s.state.problem.clone());
        assert_eq!(problem.map(|p| p.0).as_deref(), Some(title));
    }
    // A Release with no keys frees everything held: that is allowed.
    let (script, id) = script_with(Kind::Key(Key {
        mode: KeyMode::Up,
        ..Default::default()
    }));
    let mut h = Harness::with(script);
    h.open(&id);
    h.key(EKey::Enter);
    assert_eq!(h.app.ui.overlay, Overlay::None);
}

#[test]
fn cancel_removes_a_node_that_was_never_set() {
    let mut s = Script::blank();
    let id = s.add(
        Kind::Unset(Unset {
            family: "click".into(),
        }),
        0.0,
        0.0,
    );
    let mut h = Harness::with(s);
    h.open(&id);
    let title = h
        .app
        .ui
        .editor
        .session
        .as_ref()
        .map(|s| shell::head(&s.work.kind, s.is_new).0);
    assert_eq!(title.as_deref(), Some("Add Click"));
    h.key(EKey::Escape);
    assert!(h.app.script.node(&id).is_none());
}

#[test]
fn ok_on_a_new_node_gives_it_the_chosen_kind() {
    let mut s = Script::blank();
    let id = s.add(
        Kind::Unset(Unset {
            family: "wait".into(),
        }),
        0.0,
        0.0,
    );
    let mut h = Harness::with(s);
    h.open(&id);
    h.key(EKey::Enter);
    assert!(matches!(&h.app.script.node(&id).unwrap().kind, Kind::Wait(w) if w.ms == 500.0));
}

#[test]
fn switching_kind_and_back_keeps_what_was_typed() {
    let (script, _) = script_with(Kind::Click(Click {
        x: 7,
        ..Default::default()
    }));
    let mut s = Session::open(&script, "n2").unwrap();
    s.work.kind.common_mut().unwrap().gap_ms = 90.0;
    kinds::switch_kind(&mut s.work, &mut s.state, 3);
    assert!(matches!(&s.work.kind, Kind::Scroll(x) if x.common.gap_ms == 90.0));
    kinds::switch_kind(&mut s.work, &mut s.state, 0);
    assert!(matches!(&s.work.kind, Kind::Click(c) if c.x == 7 && c.common.gap_ms == 90.0));
}

#[test]
fn a_variable_condition_reopens_as_itself() {
    let var = Test::Var {
        name: "n".into(),
        op: CmpOp::Lt,
        value: "3".into(),
    };
    let mut st = EdState::default();
    let mut t = var.clone();
    condition::switch(&mut t, &mut st, condition::Choice::Image, true);
    assert!(matches!(&t, Test::Image(i) if i.confidence == 0.85 && i.timeout_s == 5.0));
    condition::switch(&mut t, &mut st, condition::Choice::Var, true);
    assert_eq!(t, var);
}

#[test]
fn a_screen_answer_fills_the_working_copy_and_the_editor_stays_open() {
    let (script, id) = script_with(samples().remove(8));
    let mut h = Harness::with(script);
    h.open(&id);
    let req = ScreenRequest::CaptureImage { node: id.clone() };
    h.app.ui.screen_request = Some(req.clone());
    h.key(EKey::Escape);
    assert_eq!(
        h.app.ui.overlay,
        Overlay::NodeEditor(id.clone()),
        "Escape closed the editor while a capture was out"
    );
    fulfil(&mut h.app, &req, ScreenAnswer::Image("new.png".into()));
    assert_eq!(h.app.ui.screen_request, None);
    let work = working(&h.app, &id).cloned().unwrap();
    assert!(matches!(&work.kind, Kind::DetectImage(d)
        if d.target.image_path == "new.png" && d.then.offset_x == 0 && d.then.offset_y == 0));

    let region = ScreenRequest::PickRegion { node: id.clone() };
    h.app.ui.screen_request = Some(region.clone());
    fulfil(&mut h.app, &region, ScreenAnswer::Cancelled);
    assert!(matches!(&working(&h.app, &id).unwrap().kind,
        Kind::DetectImage(d) if d.target.region == Some([10, 20, 300, 200])));

    show_match_result(&mut h.app, &id, MatchResult::Image { pct: 91, need: 65 });
    let out = h.settle();
    assert!(out.shapes.len() > 150);
    h.key(EKey::Enter);
    assert!(matches!(&h.app.script.node(&id).unwrap().kind,
        Kind::DetectImage(d) if d.target.image_path == "new.png"));
}

#[test]
fn a_pick_button_raises_its_request() {
    let (script, id) = script_with(samples().remove(2));
    let mut h = Harness::with(script);
    h.open(&id);
    let mut ed_state = EdState::default();
    let names = Vec::new();
    let design = h.app.design.clone();
    let theme = design.theme("cosmic").clone();
    let mut ed = Ed {
        sk: Skin::new(&design, &theme),
        id: &id,
        names: &names,
        pending: None,
        ask: None,
        st: &mut ed_state,
    };
    // Every pick answer lands where its field says.
    let mut node = h.app.script.node(&id).cloned().unwrap();
    let to = ScreenRequest::PickPoint {
        node: id.clone(),
        field: PointField::To,
    };
    answer::apply_answer(&mut node, ed.st, &to, ScreenAnswer::Point(-5, 6));
    assert!(matches!(&node.kind, Kind::Drag(d) if (d.to_x, d.to_y, d.x) == (-5, 6, 1)));
    assert!(ed.ask.take().is_none());
}

#[test]
fn the_key_field_captures_a_combo_through_egui() {
    let (script, id) = script_with(Kind::Key(Key {
        keys: vec!["q".into()],
        ..Default::default()
    }));
    let mut h = Harness::with(script);
    h.open(&id);
    if let Some(s) = h.app.ui.editor.session.as_mut() {
        s.state.capture.arm(Modifiers::NONE);
    }
    let ctrl = Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    h.frame_with(vec![], ctrl);
    h.frame_with(vec![key_event(EKey::K, true)], ctrl);
    h.frame_with(vec![key_event(EKey::K, false)], ctrl);
    h.frame_with(vec![], Modifiers::NONE);
    h.settle();
    let keys = match &working(&h.app, &id).unwrap().kind {
        Kind::Key(k) => k.keys.clone(),
        _ => vec![],
    };
    assert_eq!(keys, vec!["ctrl".to_string(), "k".to_string()]);
    assert_eq!(keys::display_combo(&keys), "Ctrl+K");
}

#[test]
fn the_name_prompt_writes_a_trimmed_name() {
    let (script, id) = script_with(Kind::End);
    let mut h = Harness::with(script);
    h.app.open(Overlay::NodeName(id.clone()));
    h.settle();
    h.app.ui.editor.prompt.name = "  finish  ".into();
    h.key(EKey::Enter);
    assert_eq!(
        h.app.script.node(&id).map(|n| n.name.as_str()),
        Some("finish")
    );
    h.app.open(Overlay::NodeDelay(id.clone()));
    h.settle();
    h.app.ui.editor.prompt.delay_ms = 1250.0;
    h.key(EKey::Enter);
    assert_eq!(h.app.script.node(&id).map(|n| n.delay_ms), Some(1250.0));
}

#[test]
fn node_settings_draws_and_applies_nothing_without_a_tick() {
    let (script, _) = script_with(Kind::Wait(Wait {
        ms: 100.0,
        ..Default::default()
    }));
    let before = script.clone();
    let mut h = Harness::with(script);
    h.app.open(Overlay::NodeSettings);
    let out = h.settle();
    assert!(out.shapes.len() > 150);
    h.key(EKey::Escape);
    assert_eq!(h.app.script, before);
}

/// Issue #9: text copied in Notepad pasted nothing into a Type step. egui
/// only turns Ctrl+V into a paste when the window has a system clipboard,
/// and eframe's `clipboard` feature is off once its default features are.
/// The text fields themselves paste fine (egui handles `Event::Paste`);
/// what was missing is the bridge to Windows, so this checks the build.
#[test]
fn the_window_build_keeps_the_system_clipboard_so_ctrl_v_pastes() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let manifest: toml::Table = std::fs::read_to_string(format!("{dir}/Cargo.toml"))
        .unwrap()
        .parse()
        .unwrap();
    let features = manifest["dependencies"]["eframe"]
        .get("features")
        .and_then(|f| f.as_array())
        .map(|f| f.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>())
        .unwrap_or_default();
    let defaults = manifest["dependencies"]["eframe"]
        .get("default-features")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    assert!(
        defaults || features.contains(&"clipboard"),
        "eframe without its clipboard feature: Ctrl+V pastes nothing ({features:?})"
    );
    // The lock file says the clipboard backend is really built in.
    let lock = std::fs::read_to_string(format!("{dir}/../Cargo.lock")).unwrap();
    assert!(
        lock.contains("name = \"arboard\""),
        "no arboard in Cargo.lock: the window has no system clipboard"
    );
}
