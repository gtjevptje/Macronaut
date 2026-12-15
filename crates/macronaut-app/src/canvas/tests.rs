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
    /// The modifiers held during every frame.
    mods: Modifiers,
    sent_mods: Modifiers,
    /// The text the canvas last put on the system clipboard.
    copied: Option<String>,
    /// What the last frame drew, in stacking order.
    shapes: Vec<egui::epaint::ClippedShape>,
    /// A text field drawn over the canvas and given the keyboard, when set.
    field: Option<String>,
}

impl Rig {
    fn new(script: Script) -> Rig {
        let mut r = Rig {
            ctx: egui::Context::default(),
            canvas: Canvas::default(),
            script,
            d: design(),
            time: 0.0,
            mods: Modifiers::NONE,
            sent_mods: Modifiers::NONE,
            copied: None,
            shapes: Vec::new(),
            field: None,
        };
        r.frame(Vec::new());
        r.frame(Vec::new());
        r
    }

    fn frame(&mut self, mut events: Vec<Event>) {
        self.time += 0.05;
        if self.sent_mods != self.mods {
            events.insert(0, Event::ModifiersChanged(self.mods));
            self.sent_mods = self.mods;
        }
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (canvas, script, d) = (&mut self.canvas, &mut self.script, &self.d);
        let field = &mut self.field;
        let theme = d.theme("cosmic");
        let mut out = self.ctx.run_ui(input, |ui| {
            canvas.ui(ui, script, d, theme);
            if let Some(text) = field.as_mut() {
                egui::Area::new(ui.scope_id().with("rig-field"))
                    .fixed_pos(pos2(10.0, 10.0))
                    .show(ui.ctx(), |ui| {
                        ui.text_edit_singleline(text).request_focus();
                    });
            }
        });
        out.textures_delta.clear();
        self.shapes = std::mem::take(&mut out.shapes);
        for cmd in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = cmd {
                self.copied = Some(t.clone());
            }
        }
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
    println!(
        "clip {:?} sel {:?} modal {} typing {}",
        rig.canvas.clipboard.is_some(),
        rig.canvas.selected,
        rig.canvas.modal,
        rig.ctx.egui_wants_keyboard_input()
    );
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
            Item::Step(i, _) => Some(crate::ui::palette::ITEMS[*i].label.to_string()),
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

/// Issue #5: an empty scene point below the chain and where it is on
/// screen.
fn empty_spot(rig: &Rig) -> (Pos2, Pos2) {
    let at = pos2(468.0, 200.0);
    let screen = rig.canvas.to_screen(rig.canvas.view, at);
    assert!(rig.canvas.view.contains(screen), "{screen:?}");
    assert_eq!(rig.canvas.hit(&rig.script, &rig.geo(), at), Hit::Nothing);
    (at, screen)
}

fn centre_of(rig: &Rig, id: &str) -> Pos2 {
    rig.geo().rect(rig.script.node(id).unwrap()).center()
}

#[test]
fn a_drop_on_empty_canvas_with_nothing_selected_stands_alone_at_the_point() {
    let mut rig = Rig::new(chain().0);
    rig.canvas.last_added = Some("n3".into());
    let (at, screen) = empty_spot(&rig);
    let (c, s, d) = (&mut rig.canvas, &mut rig.script, &rig.d);
    let id = c.drop_at(s, wait(), screen, d).unwrap();
    assert!(
        centre_of(&rig, &id).distance(at) <= rig.d.n("grid"),
        "lands where it was dropped"
    );
    assert!(
        !rig.script.wires.iter().any(|w| w.to == id || w.from == id),
        "not wired to the node added last"
    );
    assert!(rig.canvas.take_requests().is_empty(), "no editor opens");
    assert_eq!(rig.canvas.selected, BTreeSet::from([id]));
}

#[test]
fn a_drop_with_a_step_selected_follows_that_step_not_the_last_added() {
    let mut rig = Rig::new(chain().0);
    let (a, b) = ("n2".to_string(), "n3".to_string());
    rig.canvas.last_added = Some(b.clone());
    rig.canvas.selected = BTreeSet::from([a.clone()]);
    let (at, screen) = empty_spot(&rig);
    let (c, s, d) = (&mut rig.canvas, &mut rig.script, &rig.d);
    let id = c.drop_at(s, wait(), screen, d).unwrap();
    assert!(centre_of(&rig, &id).distance(at) <= rig.d.n("grid"));
    assert_eq!(rig.script.target(&a, Port::Out), Some(id.as_str()));
    assert_eq!(
        rig.script.target(&id, Port::Out),
        Some(b.as_str()),
        "the old next step follows the new one"
    );
    assert_eq!(rig.script.target(&b, Port::Out), None);
    assert!(rig.canvas.take_requests().is_empty());
}

#[test]
fn a_drop_onto_a_step_goes_after_it_without_covering_its_next() {
    let mut rig = Rig::new(chain().0);
    let (a, b) = ("n2".to_string(), "n3".to_string());
    // Something else is selected: the step under the drop wins.
    rig.canvas.selected = BTreeSet::from([b.clone()]);
    let on_a = rig.canvas.to_screen(rig.canvas.view, centre_of(&rig, &a));
    let (c, s, d) = (&mut rig.canvas, &mut rig.script, &rig.d);
    let id = c.drop_at(s, wait(), on_a, d).unwrap();
    assert_eq!(rig.script.target(&a, Port::Out), Some(id.as_str()));
    assert_eq!(rig.script.target(&id, Port::Out), Some(b.as_str()));
    let geo = rig.geo();
    let (rn, ra, rb) = (
        geo.rect(rig.script.node(&id).unwrap()),
        geo.rect(rig.script.node(&a).unwrap()),
        geo.rect(rig.script.node(&b).unwrap()),
    );
    assert!(rn.left() > ra.right(), "in the column after the step");
    assert!(!rn.intersects(rb), "moved down past the step already there");
}

#[test]
fn the_drag_highlights_the_step_the_drop_would_follow() {
    let mut rig = Rig::new(chain().0);
    let (a, b) = ("n2".to_string(), "n3".to_string());
    let end = rig.script.add(Kind::End, 312.0, -260.0);
    rig.frame(Vec::new());
    let (_, empty) = empty_spot(&rig);
    let screen_rect = |rig: &Rig, id: &str| {
        rig.canvas.rect_to_screen(
            rig.canvas.view,
            rig.geo().rect(rig.script.node(id).unwrap()),
        )
    };
    let target =
        |rig: &Rig, kind: &Kind, p: Pos2| rig.canvas.drop_target(&rig.script, kind, p, &rig.d);
    let on = |rig: &Rig, id: &str| screen_rect(rig, id).center();
    // Nothing selected: empty canvas highlights nothing.
    assert_eq!(target(&rig, &wait(), empty), None);
    rig.canvas.selected = BTreeSet::from([a.clone()]);
    // Over the selected step, over another step, over empty canvas.
    assert_eq!(
        target(&rig, &wait(), on(&rig, &a)),
        Some(screen_rect(&rig, &a))
    );
    assert_eq!(
        target(&rig, &wait(), on(&rig, &b)),
        Some(screen_rect(&rig, &b))
    );
    assert_eq!(target(&rig, &wait(), empty), Some(screen_rect(&rig, &a)));
    // A step that cannot lead on, a comment box, and off the canvas.
    assert_eq!(target(&rig, &wait(), on(&rig, &end)), None);
    assert_eq!(
        target(&rig, &Kind::Frame(Frame::default()), on(&rig, &a)),
        None
    );
    assert_eq!(target(&rig, &wait(), pos2(-5.0, -5.0)), None);
}

#[test]
fn a_dropped_step_opens_its_editor_on_a_double_click() {
    let mut rig = Rig::new(chain().0);
    let (_, screen) = empty_spot(&rig);
    let (c, s, d) = (&mut rig.canvas, &mut rig.script, &rig.d);
    let id = c.drop_at(s, wait(), screen, d).unwrap();
    assert!(rig.canvas.take_requests().is_empty());
    rig.frame(Vec::new());
    let at = rig.canvas.to_screen(rig.canvas.view, centre_of(&rig, &id));
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    rig.frame(vec![Event::PointerMoved(at)]);
    rig.frame(vec![press(true)]);
    rig.frame(vec![press(false)]);
    rig.frame(vec![press(true)]);
    rig.frame(vec![press(false)]);
    assert_eq!(
        rig.canvas.take_requests(),
        [Request::Edit { id, fresh: false }]
    );
}

#[test]
fn the_palette_click_follows_the_selected_step() {
    let d = design();
    let (mut s, a, b) = chain();
    let mut c = Canvas {
        selected: BTreeSet::from([a.clone()]),
        last_added: Some(b.clone()),
        ..Default::default()
    };
    let id = c.add(&mut s, wait(), None, &d);
    assert_eq!(s.target(&a, Port::Out), Some(id.as_str()));
    assert_eq!(s.target(&id, Port::Out), Some(b.as_str()));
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

impl Rig {
    /// A plain left click at a screen point: the pointer moves there, then
    /// the button goes down and up in separate frames.
    fn click_at(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: self.mods,
            }]);
        }
    }

    /// A left-button drag between two screen points.
    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        let mods = self.mods;
        let button = move |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: mods,
        };
        self.frame(vec![button(from, true)]);
        self.frame(vec![Event::PointerMoved(to)]);
        self.frame(vec![button(to, false)]);
    }
}

/// Start followed by `n` waits in a chain, like a long script setup.
fn long_chain(n: usize) -> Script {
    let mut s = Script::blank();
    let mut prev = "n1".to_string();
    for i in 0..n {
        let id = s.add(wait(), 312.0 + 244.0 * i as f64, -26.0);
        s.connect(&prev, Port::Out, &id);
        prev = id;
    }
    s
}

#[test]
fn a_node_on_top_is_clicked_before_the_port_of_one_underneath() {
    // A new node lands on the view's middle, often on top of older nodes;
    // clicking it must select it, not start a wire from a port below it.
    let mut rig = Rig::new(long_chain(3));
    let under = rig.script.nodes.last().unwrap().id.clone();
    let port = {
        let n = rig.script.node(&under).unwrap();
        rig.geo().out_port(n, Port::Out)
    };
    let top = rig.script.add(wait(), n_x(&rig, &under) + 100.0, -26.0);
    rig.frame(Vec::new());
    assert!(
        rig.geo()
            .rect(rig.script.node(&top).unwrap())
            .contains(port)
    );
    let at = rig.canvas.to_screen(rig.canvas.view, port);
    rig.canvas.selected.clear();
    rig.click_at(at);
    assert_eq!(rig.canvas.selected, BTreeSet::from([top]));
}

fn n_x(rig: &Rig, id: &str) -> f64 {
    rig.script.node(id).unwrap().pos[0]
}

#[test]
fn zoomed_out_a_click_inside_a_node_selects_it_not_its_port() {
    // The port's grab zone is 9 screen pixels, which at a low zoom is most
    // of a node's width; inside the node only the port itself counts.
    let mut rig = Rig::new(chain().0);
    rig.canvas.zoom = 0.18;
    rig.canvas.fit_pending = false;
    let a = rig.script.node("n2").unwrap().clone();
    let r = rig.geo().rect(&a);
    let inside = pos2(r.right() - 40.0, r.center().y);
    assert_eq!(
        rig.canvas.hit(&rig.script, &rig.geo(), inside),
        Hit::Node("n2".into())
    );
    // Just outside the edge, the port still answers.
    let outside = pos2(r.right() + 20.0, r.center().y);
    assert_eq!(
        rig.canvas.hit(&rig.script, &rig.geo(), outside),
        Hit::OutPort("n2".into(), Port::Out)
    );
}

#[test]
fn ctrl_drag_ctrl_c_click_elsewhere_ctrl_v_pastes_where_the_pointer_is() {
    let mut rig = Rig::new(chain().0);
    let rect = |rig: &Rig, id: &str| {
        let r = rig.geo().rect(rig.script.node(id).unwrap());
        rig.canvas.rect_to_screen(rig.canvas.view, r)
    };
    let (ra, rb) = (rect(&rig, "n2"), rect(&rig, "n3"));
    // Ctrl+drag a band round both nodes.
    rig.mods = Modifiers::COMMAND;
    rig.drag(ra.min - vec2(8.0, 8.0), rb.max + vec2(8.0, 8.0));
    assert_eq!(
        rig.canvas.selected,
        BTreeSet::from(["n2".to_string(), "n3".to_string()])
    );
    // Ctrl+C with the pointer still over the canvas.
    rig.event(Event::Copy);
    let text = rig
        .copied
        .clone()
        .expect("Ctrl+C put the block on the clipboard");
    rig.mods = Modifiers::NONE;
    // Click on empty canvas below the nodes, then Ctrl+V.
    let target = pos2(ra.min.x + 30.0, rb.max.y + 120.0);
    rig.click_at(target);
    assert!(
        rig.canvas.selected.is_empty(),
        "the click cleared the selection"
    );
    rig.mods = Modifiers::COMMAND;
    rig.frame(vec![Event::PointerMoved(target), Event::Paste(text)]);
    assert_eq!(rig.script.nodes.len(), 5, "both nodes were pasted");
    let scene = rig.canvas.to_scene(rig.canvas.view, target);
    let grid = rig.d.n("grid") as f64;
    let (x, y) = (
        geo::snap(scene.x as f64, grid),
        geo::snap(scene.y as f64, grid),
    );
    let (n4, n5) = (
        rig.script.node("n4").unwrap(),
        rig.script.node("n5").unwrap(),
    );
    assert_eq!(n4.pos, [x, y], "the block's top-left lands on the pointer");
    assert_eq!(n5.pos[0] - n4.pos[0], 312.0, "the block keeps its shape");
}

/// Issue #8: a second comment box from the palette took the same size and
/// the same spot as the first, so it hid the first one exactly. A click on
/// the title you see then selected the box underneath (the hit test took
/// the older of two equal boxes, the drawing put the newer on top), and
/// its outline was painted over: no visual feedback at all.
#[test]
fn a_second_comment_box_from_the_palette_does_not_land_on_the_first() {
    let mut rig = Rig::new(Script::blank());
    let d = design();
    let first = rig
        .canvas
        .add(&mut rig.script, Kind::Frame(Frame::default()), None, &d);
    rig.canvas.take_requests();
    let second = rig
        .canvas
        .add(&mut rig.script, Kind::Frame(Frame::default()), None, &d);
    rig.canvas.take_requests();
    let geo = rig.geo();
    let (a, b) = (
        geo.rect(rig.script.node(&first).unwrap()),
        geo.rect(rig.script.node(&second).unwrap()),
    );
    assert_ne!(a.min, b.min, "the second box hides the first");
    // Both titles stay in sight, so either one can be clicked.
    assert!(b.min.y - a.min.y >= d.n("frame_title_h"), "{a:?} {b:?}");
}

/// Issue #8: of two comment boxes of the same size on one spot, the one
/// drawn on top is the one a click on the title selects.
#[test]
fn of_two_equal_comment_boxes_the_click_takes_the_one_drawn_on_top() {
    let mut s = Script::blank();
    let older = s.add(Kind::Frame(Frame::default()), 0.0, 260.0);
    let newer = s.add(Kind::Frame(Frame::default()), 0.0, 260.0);
    let mut rig = Rig::new(s);
    rig.canvas.selected.clear();
    rig.frame(Vec::new());
    let r = rig.geo().rect(rig.script.node(&newer).unwrap());
    let at = pos2(r.center().x, r.min.y + 6.0);
    assert_eq!(
        rig.canvas.hit(&rig.script, &rig.geo(), at),
        Hit::Frame(newer.clone()),
        "the older box {older} is under it"
    );
    rig.click_at(rig.canvas.to_screen(rig.canvas.view, at));
    assert_eq!(rig.canvas.selected, BTreeSet::from([newer]));
}

/// Issue #8: a selected comment box keeps its outline in sight when
/// another box stands over it: the outline is painted after every box.
#[test]
fn a_selected_comment_box_under_another_still_shows_its_outline() {
    let mut s = Script::blank();
    let big = s.add(Kind::Frame(Frame::default()), 0.0, 260.0);
    let small = s.add(Kind::Frame(Frame::default()), 26.0, 286.0);
    if let Some(Kind::Frame(f)) = s.node_mut(&small).map(|n| &mut n.kind) {
        f.w = 260.0;
        f.h = 156.0;
    }
    let mut rig = Rig::new(s);
    rig.canvas.selected = BTreeSet::from([big.clone()]);
    rig.frame(Vec::new());
    let accent = rig.d.theme("cosmic").c("node_selected");
    let band = rig.d.fixed("frame_default");
    let want = rig.canvas.rect_to_screen(
        rig.canvas.view,
        rig.geo().rect(rig.script.node(&big).unwrap()),
    );
    let mut flat = Vec::new();
    fn walk<'a>(s: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            s => out.push(s),
        }
    }
    rig.shapes.iter().for_each(|c| walk(&c.shape, &mut flat));
    let outline = flat
        .iter()
        .rposition(|s| {
            matches!(s, egui::Shape::Rect(r)
            if r.stroke.color == accent && (r.rect.center() - want.center()).length() < 2.0)
        })
        .expect("no outline round the selected box");
    let last_band = flat
        .iter()
        .rposition(|s| matches!(s, egui::Shape::Rect(r) if r.fill == band))
        .unwrap();
    assert!(
        outline > last_band,
        "the outline ({outline}) is painted under a box ({last_band})"
    );
}
// Issue #7: a wire dropped on empty canvas opens the add-step menu there,
// its entries have accelerator letters, and Ctrl+Shift+<letter> adds a step.

/// A key with modifiers, pressed with the pointer at a screen point.
impl Rig {
    fn key_at(&mut self, at: Pos2, key: Key, modifiers: Modifiers) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        self.frame(Vec::new());
    }

    fn port_on_screen(&self, id: &str) -> Pos2 {
        let n = self.script.node(id).unwrap();
        self.canvas
            .to_screen(self.canvas.view, self.geo().out_port(n, Port::Out))
    }
}

const CTRL_SHIFT: Modifiers = Modifiers {
    alt: false,
    ctrl: true,
    shift: true,
    mac_cmd: false,
    command: true,
};

fn family_of(rig: &Rig, id: &str) -> macronaut_core::script::Family {
    rig.script.node(id).unwrap().kind.family()
}

#[test]
fn a_wire_dropped_on_empty_canvas_opens_the_add_step_menu_and_a_letter_picks() {
    let mut rig = Rig::new(chain().0);
    let b = "n3".to_string();
    let (at, screen) = empty_spot(&rig);
    // A step stays selected: the bare C of the menu must pick Click, not
    // put a comment box round the selection.
    rig.canvas.selected = BTreeSet::from(["n2".to_string()]);
    rig.drag(rig.port_on_screen(&b), screen);
    rig.frame(Vec::new());
    assert_eq!(rig.script.nodes.len(), 3, "nothing is added before a pick");
    assert!(
        matches!(&rig.canvas.menu, Some(MenuTarget::Wired(f, Port::Out, p))
            if *f == b && p.distance(at) < 1.0),
        "{:?}",
        rig.canvas.menu
    );
    assert!(rig.canvas.menu_shown, "the menu is open");
    assert_eq!(rig.canvas.menu_at, screen, "at the drop point");
    rig.key_at(screen, Key::C, Modifiers::NONE);
    assert_eq!(rig.script.nodes.len(), 4, "one step, no comment box");
    let new = rig
        .script
        .target(&b, Port::Out)
        .expect("wired from the port");
    let new = new.to_string();
    assert_eq!(family_of(&rig, &new), macronaut_core::script::Family::Click);
    assert!(centre_of(&rig, &new).distance(at) <= rig.d.n("grid"));
    assert_eq!(rig.canvas.selected, BTreeSet::from([new]));
    assert!(!rig.canvas.menu_shown, "the menu closed");
}

#[test]
fn escape_or_a_click_outside_closes_the_wire_menu_with_no_step() {
    let mut rig = Rig::new(chain().0);
    let (_, screen) = empty_spot(&rig);
    let port = rig.port_on_screen("n3");
    rig.drag(port, screen);
    rig.frame(Vec::new());
    assert!(rig.canvas.menu_shown);
    rig.key_at(screen, Key::Escape, Modifiers::NONE);
    assert!(!rig.canvas.menu_shown, "Escape closes it");
    // A letter after it closed adds nothing.
    rig.key_at(screen, Key::W, Modifiers::NONE);

    rig.drag(port, screen);
    rig.frame(Vec::new());
    assert!(rig.canvas.menu_shown);
    rig.click_at(rig.canvas.view.min + vec2(20.0, 20.0));
    rig.frame(Vec::new());
    assert!(!rig.canvas.menu_shown, "a click outside closes it");
    assert_eq!(rig.script.nodes.len(), 3, "no step was added");
    assert_eq!(rig.script.target("n3", Port::Out), None);
}

#[test]
fn a_wire_dropped_on_a_step_still_just_wires_it() {
    let mut rig = Rig::new(chain().0);
    let to = rig.canvas.rect_to_screen(
        rig.canvas.view,
        rig.geo().rect(rig.script.node("n2").unwrap()),
    );
    rig.drag(rig.port_on_screen("n3"), to.center());
    rig.frame(Vec::new());
    assert_eq!(rig.script.target("n3", Port::Out), Some("n2"));
    assert!(!rig.canvas.menu_shown);
}

#[test]
fn the_add_step_menus_show_each_steps_letter_and_shortcut() {
    let (s, a, _) = chain();
    let mut c = Canvas::default();
    let items = c.menu_items(&MenuTarget::Wired(a, Port::Out, Pos2::ZERO), &s);
    let shown: Vec<(String, char, String)> = items
        .iter()
        .filter_map(|i| match i {
            Item::Step(i, _) => Some((
                crate::ui::palette::ITEMS[*i].label.to_string(),
                crate::ui::palette::ITEMS[*i].letter?,
                crate::ui::palette::shortcut_text(*i)?,
            )),
            _ => None,
        })
        .collect();
    let want = [
        ("Click", 'C'),
        ("Type", 'T'),
        ("Wait", 'W'),
        ("Detect", 'D'),
        ("If / Else", 'I'),
        ("Loop", 'L'),
        ("Set Var", 'S'),
        ("Go to", 'G'),
        ("End", 'E'),
    ];
    assert_eq!(shown.len(), want.len(), "{shown:?}");
    for ((label, letter, shortcut), (wl, wc)) in shown.iter().zip(want) {
        assert_eq!((label.as_str(), *letter), (wl, wc));
        assert_eq!(shortcut, &format!("Ctrl+Shift+{wc}"));
    }
}

#[test]
fn ctrl_shift_letter_adds_after_the_selected_step_wired_to_it() {
    let mut rig = Rig::new(chain().0);
    let (a, b) = ("n2".to_string(), "n3".to_string());
    rig.canvas.selected = BTreeSet::from([a.clone()]);
    let at = rig.canvas.view.center();
    rig.key_at(at, Key::W, CTRL_SHIFT);
    assert_eq!(rig.script.nodes.len(), 4);
    let new = rig.script.target(&a, Port::Out).unwrap().to_string();
    assert_ne!(new, b);
    assert_eq!(family_of(&rig, &new), macronaut_core::script::Family::Wait);
    assert_eq!(rig.script.target(&new, Port::Out), Some(b.as_str()));
    assert_eq!(rig.canvas.selected, BTreeSet::from([new.clone()]));
    // Again: the chain grows from the new step, so letters can be typed
    // one after another.
    rig.key_at(at, Key::C, CTRL_SHIFT);
    let next = rig.script.target(&new, Port::Out).unwrap().to_string();
    assert_eq!(
        family_of(&rig, &next),
        macronaut_core::script::Family::Click
    );
    assert!(rig.canvas.take_requests().is_empty(), "no editor pops up");
}

#[test]
fn ctrl_shift_letter_with_nothing_selected_adds_at_the_pointer() {
    let mut rig = Rig::new(chain().0);
    let (at, screen) = empty_spot(&rig);
    rig.key_at(screen, Key::T, CTRL_SHIFT);
    assert_eq!(rig.script.nodes.len(), 4);
    let new = rig.script.nodes.last().unwrap().id.clone();
    assert_eq!(family_of(&rig, &new), macronaut_core::script::Family::Type);
    assert!(centre_of(&rig, &new).distance(at) <= rig.d.n("grid"));
    assert!(
        !rig.script
            .wires
            .iter()
            .any(|w| w.to == new || w.from == new)
    );
}

#[test]
fn ctrl_shift_d_and_a_add_a_step_not_duplicate_or_select_all() {
    let mut rig = Rig::new(chain().0);
    rig.canvas.selected = BTreeSet::from(["n2".to_string()]);
    let at = rig.canvas.view.center();
    rig.key_at(at, Key::D, CTRL_SHIFT);
    assert_eq!(rig.script.nodes.len(), 4, "one Detect, no duplicate");
    let new = rig.canvas.selected.iter().next().unwrap().clone();
    assert_eq!(
        family_of(&rig, &new),
        macronaut_core::script::Family::Detect
    );
    rig.key_at(at, Key::Z, CTRL_SHIFT);
    assert_eq!(rig.script.nodes.len(), 4, "Z has no step: it is redo");
}

#[test]
fn ctrl_shift_letters_sleep_while_typing_or_when_a_global_hotkey_owns_them() {
    let mut rig = Rig::new(chain().0);
    let at = rig.canvas.view.center();
    rig.canvas.reserved_hotkeys = vec!["ctrl+shift+w".into()];
    rig.key_at(at, Key::W, CTRL_SHIFT);
    assert_eq!(rig.script.nodes.len(), 3, "a global hotkey keeps its key");
    rig.key_at(at, Key::C, CTRL_SHIFT);
    assert_eq!(rig.script.nodes.len(), 4, "other letters still work");

    rig.field = Some(String::new());
    rig.frame(Vec::new());
    rig.frame(Vec::new());
    assert!(rig.ctx.text_edit_focused());
    rig.key_at(at, Key::C, CTRL_SHIFT);
    assert_eq!(rig.script.nodes.len(), 4, "typing in a field adds nothing");
}

/// The bin stays in sight beside an open run log (the maintainer, 15 Dec 2026).
#[test]
fn the_bin_sits_left_of_an_open_run_log() {
    let d = design();
    let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
    let mut c = Canvas::default();
    let closed = c.trash_rect(view, &d);
    assert!(closed.max.x > 900.0, "bottom-right with the log shut");
    let w = d.s("runlog_panel_w");
    c.run.set_cover(w);
    let open = c.trash_rect(view, &d);
    assert!(open.max.x <= view.max.x - w, "clear of the log: {open:?}");
    assert_eq!(open.max.y, closed.max.y, "same height");
    c.run.set_cover(5000.0);
    assert!(
        view.contains_rect(c.trash_rect(view, &d)),
        "never off the canvas"
    );
}
