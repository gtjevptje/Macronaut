// SPDX-License-Identifier: GPL-3.0-or-later
//! The canvas in a headless egui context: hit-testing, the keys, every
//! menu action, the requests it hands the window, and a whole-window draw
//! of a 300-node script.

use super::menu::{Action, Item};
use super::*;
use crate::app::App;
use crate::ui::overlay::Overlay;
use egui::{Event, Key, Modifiers, RawInput, pos2, vec2};
use macronaut_core::script::{Frame, Wait};

fn design() -> Design {
    Design::load().unwrap()
}

fn wait() -> Kind {
    Kind::Wait(Wait::default())
}

/// Start → a → b on one row.
fn chain() -> (Script, String, String) {
    let mut s = Script::blank();
    let a = s.add(wait(), 312.0, -26.0);
    let b = s.add(wait(), 624.0, -26.0);
    s.connect("n1", Port::Out, &a);
    s.connect(&a, Port::Out, &b);
    (s, a, b)
}

/// One canvas drawn headless, the size of a typical canvas well.
struct Rig {
    ctx: egui::Context,
    canvas: Canvas,
    script: Script,
    d: Design,
    time: f64,
}

impl Rig {
    fn new(script: Script) -> Rig {
        let mut r = Rig {
            ctx: egui::Context::default(),
            canvas: Canvas::default(),
            script,
            d: design(),
            time: 0.0,
        };
        r.frame(Vec::new());
        r.frame(Vec::new());
        r
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.05;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (canvas, script, d) = (&mut self.canvas, &mut self.script, &self.d);
        let theme = d.theme("cosmic");
        let mut out = self.ctx.run_ui(input, |ui| canvas.ui(ui, script, d, theme));
        out.textures_delta.clear();
    }

    /// A key pressed with the pointer over the canvas.
    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let at = self.canvas.view.center();
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
    }

    fn event(&mut self, e: Event) {
        let at = self.canvas.view.center();
        self.frame(vec![Event::PointerMoved(at), e]);
    }

    fn geo(&self) -> Geo<'_> {
        Geo { d: &self.d }
    }
}

#[test]
fn hit_testing_finds_ports_nodes_box_titles_grips_and_wires() {
    let mut rig = Rig::new(chain().0);
    let (a, b) = ("n2".to_string(), "n3".to_string());
    let d = design();
    let f = edit::wrap_in_frame(
        &mut rig.script,
        &BTreeSet::from([b.clone()]),
        &Geo { d: &d },
    )
    .unwrap();
    rig.frame(Vec::new());
    let (c, s, geo) = (&rig.canvas, &rig.script, rig.geo());
    let na = s.node(&a).unwrap();
    assert_eq!(
        c.hit(s, &geo, geo.out_port(na, Port::Out)),
        Hit::OutPort(a.clone(), Port::Out)
    );
    assert_eq!(c.hit(s, &geo, geo.rect(na).center()), Hit::Node(a.clone()));
    let fr = geo.rect(s.node(&f).unwrap());
    assert_eq!(
        c.hit(s, &geo, fr.min + vec2(30.0, 6.0)),
        Hit::Frame(f.clone())
    );
    assert_eq!(
        c.hit(s, &geo, fr.max - vec2(2.0, 2.0)),
        Hit::FrameGrip(f.clone())
    );
    // The box body is see-through: the node standing in it answers.
    let nb = geo.rect(s.node(&b).unwrap());
    assert_eq!(c.hit(s, &geo, nb.center()), Hit::Node(b.clone()));
    let wire = c.wire_path(&s.wires[1]).unwrap();
    let mid = wire[wire.len() / 2];
    assert_eq!(c.hit(s, &geo, mid), Hit::Wire(a.clone(), Port::Out));
    assert_eq!(c.hit(s, &geo, pos2(-900.0, 900.0)), Hit::Nothing);
}

#[test]
fn delete_removes_the_selection_but_never_start() {
    let mut rig = Rig::new(chain().0);
    rig.canvas.selected = BTreeSet::from(["n1".into(), "n2".into()]);
    rig.key(Key::Delete, Modifiers::NONE);
    assert!(rig.script.node("n2").is_none());
    assert!(rig.script.node("n1").is_some());
    assert!(rig.canvas.selected.contains("n1"));
}

#[test]
fn keys_do_nothing_while_something_is_open_over_the_window() {
    let mut rig = Rig::new(chain().0);
    rig.canvas.selected = BTreeSet::from(["n2".into()]);
    rig.canvas.modal = true;
    rig.key(Key::Delete, Modifiers::NONE);
    assert!(rig.script.node("n2").is_some());
}

#[test]
fn ctrl_a_selects_everything_and_c_wraps_the_steps() {
    let mut rig = Rig::new(chain().0);
    rig.key(Key::A, Modifiers::COMMAND);
    assert_eq!(rig.canvas.selected.len(), 3);
    rig.key(Key::C, Modifiers::NONE);
    let frames = rig
        .script
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, Kind::Frame(_)))
        .count();
    assert_eq!(frames, 1);
    assert_eq!(
        rig.canvas.selected.len(),
        1,
        "the new box is selected alone"
    );
    // A bare C with nothing selected adds nothing.
    rig.canvas.selected.clear();
    rig.key(Key::C, Modifiers::NONE);
    assert_eq!(rig.script.nodes.len(), 4);
}

#[test]
fn copy_paste_and_duplicate_through_the_keys() {
    let mut rig = Rig::new(chain().0);
    rig.canvas.selected = BTreeSet::from(["n2".into(), "n3".into()]);
    rig.event(Event::Copy);
    let text = rig.canvas.clipboard.as_ref().unwrap().to_text();
    rig.event(Event::Paste(text));
    assert_eq!(rig.script.nodes.len(), 5);
    assert_eq!(rig.canvas.selected.len(), 2, "the copies are selected");
    assert_eq!(rig.canvas.last_added.as_deref(), Some("n5"));
    rig.key(Key::D, Modifiers::COMMAND);
    assert_eq!(rig.script.nodes.len(), 7);
    // Text that is not a copied block pastes nothing.
    rig.event(Event::Paste("hello".into()));
    assert_eq!(rig.script.nodes.len(), 7);
    rig.event(Event::Cut);
    assert_eq!(rig.script.nodes.len(), 5);
}

fn labels(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Entry(l, _, _) | Item::Colour(l) => Some(l.clone()),
            Item::AddNode(_) => Some("Add node".into()),
            Item::Separator => None,
        })
        .collect()
}

#[test]
fn the_menus_hold_2_3_7s_entries() {
    let (s, a, _) = chain();
    let mut c = Canvas::default();
    let start = labels(&c.menu_items(&MenuTarget::Node("n1".into()), &s));
    assert_eq!(start, ["Name\u{2026}", "Colour", "Duplicate", "Copy"]);
    let step = labels(&c.menu_items(&MenuTarget::Node(a.clone()), &s));
    assert_eq!(
        step,
        [
            "Edit\u{2026}",
            "Name\u{2026}",
            "Colour",
            "Duplicate",
            "Copy",
            "Delay before\u{2026}",
            "Error handling\u{2026}",
            "Delete node"
        ]
    );
    c.selected = BTreeSet::from(["n2".into(), "n3".into()]);
    let two = labels(&c.menu_items(&MenuTarget::Node(a.clone()), &s));
    assert!(two.contains(&"Duplicate (2 nodes)".to_string()), "{two:?}");
    let wire = labels(&c.menu_items(&MenuTarget::Wire(a.clone(), Port::Out, Pos2::ZERO), &s));
    assert_eq!(wire, ["Add reroute point", "Delete connection"]);
    let empty = labels(&c.menu_items(&MenuTarget::Canvas(Pos2::ZERO), &s));
    assert_eq!(
        empty,
        [
            "Add node",
            "Comment around selection",
            "Comment box",
            "Fit to view"
        ]
    );
    c.selected.clear();
    c.clipboard = edit::copy(&s, &BTreeSet::from([a]));
    let empty = labels(&c.menu_items(&MenuTarget::Canvas(Pos2::ZERO), &s));
    assert_eq!(empty, ["Add node", "Comment box", "Paste", "Fit to view"]);
}

#[test]
fn every_menu_action_does_what_it_says() {
    let d = design();
    let (mut s, a, b) = chain();
    let mut c = Canvas::default();
    let geo = Geo { d: &d };
    let mid = geo.rect(s.node(&a).unwrap()).right_center() + vec2(40.0, 0.0);

    c.apply(Action::AddReroute(a.clone(), Port::Out, mid), &mut s, &d);
    let bend = s.target(&a, Port::Out).unwrap().to_string();
    assert!(matches!(s.node(&bend).unwrap().kind, Kind::Reroute));
    c.apply(Action::DeleteNode(bend), &mut s, &d);
    assert_eq!(s.target(&a, Port::Out), Some(b.as_str()));

    c.apply(Action::DeleteWire(a.clone(), Port::Out), &mut s, &d);
    assert_eq!(s.target(&a, Port::Out), None);

    c.selected = BTreeSet::from([a.clone()]);
    c.apply(Action::Tint(Some("#ff6b6b".into())), &mut s, &d);
    assert_eq!(s.node(&a).unwrap().color.as_deref(), Some("#ff6b6b"));
    c.apply(Action::Tint(None), &mut s, &d);
    assert_eq!(s.node(&a).unwrap().color, None);

    let before = s.nodes.len();
    c.apply(Action::Duplicate, &mut s, &d);
    assert_eq!(s.nodes.len(), before + 1);
    c.selected = BTreeSet::from([a.clone()]);
    c.apply(Action::Copy, &mut s, &d);
    c.apply(Action::Paste, &mut s, &d);
    assert_eq!(s.nodes.len(), before + 2);

    c.selected = BTreeSet::from([a.clone(), b.clone()]);
    c.apply(Action::DeleteNode(b.clone()), &mut s, &d);
    assert!(
        s.node(&b).is_none() && s.node(&a).is_some(),
        "only that node goes"
    );

    c.selected = BTreeSet::from([a.clone()]);
    c.apply(Action::CommentAround, &mut s, &d);
    assert!(s.nodes.iter().any(|n| matches!(n.kind, Kind::Frame(_))));

    let n = s.nodes.len();
    c.apply(Action::AddNode(0, pos2(0.0, 600.0)), &mut s, &d);
    c.apply(Action::CommentBox(pos2(0.0, 900.0)), &mut s, &d);
    assert_eq!(s.nodes.len(), n + 2);

    c.requests.clear();
    for action in [
        Action::Edit(a.clone()),
        Action::Name(a.clone()),
        Action::Delay(a.clone()),
        Action::ErrorHandling(a.clone()),
    ] {
        c.apply(action, &mut s, &d);
    }
    assert_eq!(
        c.take_requests(),
        [
            Request::Edit {
                id: a.clone(),
                fresh: false
            },
            Request::Name(a.clone()),
            Request::Delay(a.clone()),
            Request::ErrorHandling(a),
        ]
    );
    c.apply(Action::Fit, &mut s, &d);
    assert!(c.fit_pending);
}

#[test]
fn the_palette_add_chains_and_opens_the_editor() {
    let d = design();
    let mut s = Script::blank();
    let mut c = Canvas::default();
    let a = c.add(&mut s, wait(), None, &d);
    let b = c.add(&mut s, wait(), None, &d);
    assert_eq!(s.target("n1", Port::Out), Some(a.as_str()));
    assert_eq!(s.target(&a, Port::Out), Some(b.as_str()));
    assert_eq!(
        c.take_requests(),
        [
            Request::Edit { id: a, fresh: true },
            Request::Edit {
                id: b.clone(),
                fresh: true
            }
        ]
    );
    assert_eq!(c.selected, BTreeSet::from([b]));
}

#[test]
fn the_palette_comment_wraps_a_selection_or_asks_for_text() {
    let d = design();
    let (mut s, a, _) = chain();
    let mut c = Canvas {
        selected: BTreeSet::from([a]),
        ..Default::default()
    };
    let f = c.add(&mut s, Kind::Frame(Frame::default()), None, &d);
    assert!(c.take_requests().is_empty(), "a wrap asks nothing");
    c.selected.clear();
    let g = c.add(&mut s, Kind::Frame(Frame::default()), None, &d);
    assert_ne!(f, g);
    assert_eq!(c.take_requests(), [Request::Edit { id: g, fresh: true }]);
}

#[test]
fn requests_open_the_right_thing_over_the_window() {
    let mut app = App::new(design(), chain().0, "test");
    app.canvas.requests.push(Request::Edit {
        id: "n1".into(),
        fresh: false,
    });
    requests::serve(&mut app);
    assert_eq!(app.ui.overlay, Overlay::None, "Start has nothing to edit");

    let f = app.script.add(Kind::Frame(Frame::default()), 0.0, 300.0);
    app.canvas.requests.push(Request::Edit {
        id: f.clone(),
        fresh: true,
    });
    requests::serve(&mut app);
    assert_eq!(app.ui.overlay, Overlay::NodeEditor(f));
    assert!(
        app.ui.editor.session.as_ref().is_some_and(|s| s.is_new),
        "Cancel takes a new box away"
    );

    app.canvas
        .requests
        .push(Request::ErrorHandling("n2".into()));
    requests::serve(&mut app);
    assert_eq!(app.ui.overlay, Overlay::NodeEditor("n2".into()));
    assert!(
        app.ui
            .editor
            .session
            .as_ref()
            .is_some_and(|s| s.state.errors_open)
    );

    app.canvas.requests.push(Request::Name("n2".into()));
    requests::serve(&mut app);
    assert_eq!(app.ui.overlay, Overlay::NodeName("n2".into()));
    app.canvas.requests.push(Request::Delay("n2".into()));
    requests::serve(&mut app);
    assert_eq!(app.ui.overlay, Overlay::NodeDelay("n2".into()));
}

#[test]
fn the_whole_window_draws_a_300_node_script() {
    let script = shots::battery(300);
    let mut app = App::new(design(), script, "test");
    let ctx = egui::Context::default();
    let mut times = Vec::new();
    for i in 0..6 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            time: Some(i as f64 * 0.05),
            ..Default::default()
        };
        let t = std::time::Instant::now();
        let mut out = ctx.run_ui(input, |ui| crate::ui::draw(&mut app, ui));
        out.textures_delta.clear();
        times.push(t.elapsed());
        assert!(!out.shapes.is_empty());
    }
    let n = app.script.nodes.len();
    assert_eq!(n, 301);
    assert!(app.canvas.routes.path("n300", Port::Out).is_some());
    times.sort();
    eprintln!("300-node window frame, median {:?}", times[times.len() / 2]);
}

#[test]
fn a_wheel_notch_or_a_pinch_counts_as_the_users_zoom_and_a_fit_does_not() {
    let mut rig = Rig::new(chain().0);
    assert!(
        !rig.canvas.take_user_zoomed(),
        "the first fit is not the user's"
    );
    rig.canvas.request_fit();
    rig.frame(Vec::new());
    assert!(!rig.canvas.take_user_zoomed());
    rig.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    assert!(rig.canvas.take_user_zoomed());
    assert!(!rig.canvas.take_user_zoomed(), "taken once");
    rig.event(Event::Zoom(1.2));
    assert!(rig.canvas.take_user_zoomed(), "a pinch counts");
}

/// Issue #1: a Click, AutoClick or Move keeps its wait in `common.gap_ms`,
/// not `delay_ms`, and its card must still show the clock badge, as a Type
/// step's does. The badge shows the raw value the editor shows, not the
/// value scaled by the run's speed.
#[test]
fn every_step_that_waits_shows_its_wait_on_the_card() {
    use super::node::delay_badge;
    use macronaut_core::script::{AutoClick, Click, Move, TypeText};
    use macronaut_core::summary;
    let mut s = Script::blank();
    let mut gap = |mut k: Kind, ms: f64| {
        k.common_mut().unwrap().gap_ms = ms;
        let id = s.add(k, 0.0, 0.0);
        s.nodes.iter().find(|n| n.id == id).unwrap().clone()
    };
    let click = gap(Kind::Click(Click::default()), 1000.0);
    let auto = gap(Kind::AutoClick(AutoClick::default()), 250.0);
    let mv = gap(Kind::Move(Move::default()), 1500.0);
    let quiet = gap(Kind::Click(Click::default()), 0.0);
    assert_eq!(delay_badge(&click), summary::format_duration(1000.0));
    assert_eq!(delay_badge(&auto), summary::format_duration(250.0));
    assert_eq!(delay_badge(&mv), summary::format_duration(1500.0));
    assert_eq!(delay_badge(&quiet), "");

    let id = s.add(Kind::Type(TypeText::default()), 0.0, 0.0);
    let mut ty = s.nodes.iter().find(|n| n.id == id).unwrap().clone();
    assert_eq!(delay_badge(&ty), "");
    ty.delay_ms = 1000.0;
    assert_eq!(delay_badge(&ty), summary::format_duration(1000.0));
}
