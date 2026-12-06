// SPDX-License-Identifier: GPL-3.0-or-later
//! The scripts a brand-new user finds in their library: each works with
//! nothing filled in (no coordinates, no images), and each carries a frame
//! that says what it does, how to stop it, and which node to change.
//!
//! Seeded only into an empty library: someone who has saved their own work
//! should not find files they did not make beside it, and someone who
//! deleted a starter should not get it back.

use crate::library::save_atomic;
use crate::script::*;
use crate::vars::{CmpOp, SetOp};
use std::fs;
use std::path::Path;

const FRAME_W: f64 = 780.0;
const FRAME_H: f64 = 310.0;
const FRAME_X: f64 = -40.0;
const FRAME_Y: f64 = -150.0;
const ROW_Y: f64 = 40.0;
const COL: f64 = 250.0;

/// The shipped stop keys. Naming them in the frame is the whole safety story
/// for a clicker with no limit.
const STOP: &str = "Esc stops it; F8 starts and stops it too.";

/// The starter scripts' names, in the order they are written. The library
/// sorts by name; each name is a job, not a feature.
pub const NAMES: [&str; 3] = ["Auto-clicker", "Idle movement", STAR_MACRONAUT];

/// The showcase the first launch offers to run.
pub const STAR_MACRONAUT: &str = "Star Macronaut";

fn autoclick(interval_ms: f64, limit: u64) -> Kind {
    // Both the interval (what runs) and the rate (what the node shows).
    // Anything slower than one a second is labelled as a period.
    Kind::AutoClick(AutoClick {
        hold_duration_ms: 100.0,
        interval_ms,
        cps: if interval_ms > 0.0 {
            1000.0 / interval_ms
        } else {
            0.0
        },
        unit: if interval_ms >= 1000.0 {
            RateUnit::Sec
        } else {
            RateUnit::Cps
        },
        click_limit: limit,
        ..AutoClick::default()
    })
}

fn wait(ms: f64) -> Kind {
    Kind::Wait(Wait {
        ms,
        ..Default::default()
    })
}

fn key(name: &str, repeat: u32) -> Kind {
    Kind::Key(Key {
        keys: vec![name.into()],
        mode: KeyMode::Tap,
        repeat,
        ..Default::default()
    })
}

/// A frame, a Start, and one row of named steps wired left to right. Ids
/// follow the Macronaut 2.x numbering (nodes and wires shared one counter), so a
/// starter converted from a Macronaut 2.x file and one built here are the same.
fn build(note: &str, frame: (f64, f64), steps: Vec<(&str, Kind)>) -> Script {
    let mut s = Script::default();
    s.nodes.push(Node::new(
        "n1",
        Kind::Frame(Frame {
            text: note.into(),
            w: frame.0,
            h: frame.1,
        }),
        FRAME_X,
        FRAME_Y,
    ));
    s.nodes.push(Node::new("n2", Kind::Start, 0.0, ROW_Y));
    let mut prev = "n2".to_string();
    let mut counter = 2u32;
    for (i, (name, kind)) in steps.into_iter().enumerate() {
        counter += 1;
        let id = format!("n{counter}");
        counter += 1; // the wire took the next id in Macronaut 2.x
        let mut node = Node::new(id.clone(), kind, (i as f64 + 1.0) * COL, ROW_Y);
        node.name = name.into();
        s.nodes.push(node);
        s.connect(&prev, Port::Out, &id);
        prev = id;
    }
    s.tidy();
    s
}

fn clicker() -> Script {
    build(
        &format!(
            "Auto-clicker\nPut the mouse where you want it to click, then press Play. Ten clicks a second, wherever \
             the pointer is. {STOP}\n\nDouble-click the node to change the speed or the button, or to pin it to one \
             spot instead of following the pointer."
        ),
        (FRAME_W, FRAME_H),
        vec![("ten a second", autoclick(100.0, 0))],
    )
}

fn key_hold(name: &str, hold_ms: f64) -> Kind {
    Kind::Key(Key {
        keys: vec![name.into()],
        mode: KeyMode::Hold,
        hold_ms,
        ..Key::default()
    })
}

/// Holds a step forward and a step back every half minute, so a game sees a
/// player and the character ends where it started.
fn idle_movement() -> Script {
    let mut s = build(
        &format!(
            "Idle movement\nKeeps a game from kicking you for being away: every half minute your character takes a \
             step forward and a step back, so it ends where it started. Press Play, then click into the game — you \
             get five seconds. {STOP}\n\nDouble-click the key nodes to use other keys (W and S here), or the Wait to \
             move more or less often."
        ),
        (1290.0, FRAME_H),
        vec![("five seconds to get there", wait(5000.0))],
    );
    // `build` ends on the Wait it was given.
    let head = s.nodes.last().map(|n| n.id.clone()).unwrap_or_default();
    let lp = Graph::add_to(&mut s, "keep moving", forever(), 2.0 * COL, ROW_Y);
    let fwd = Graph::add_to(
        &mut s,
        "step forward",
        key_hold("w", 300.0),
        3.0 * COL,
        ROW_Y,
    );
    let back = Graph::add_to(&mut s, "step back", key_hold("s", 300.0), 4.0 * COL, ROW_Y);
    let rest = Graph::add_to(&mut s, "half a minute", wait(30_000.0), 5.0 * COL, ROW_Y);
    s.connect(&head, Port::Out, &lp);
    s.connect(&lp, Port::Body, &fwd);
    s.connect(&fwd, Port::Out, &back);
    s.connect(&back, Port::Out, &rest);
    s.connect(&rest, Port::Out, &lp);
    s.tidy();
    s
}

fn forever() -> Kind {
    Kind::Loop(Loop {
        mode: LoopMode::Forever,
        ..Loop::default()
    })
}

/// Adds named nodes with fresh ids and wires them; the starters that are
/// more than a row of steps are drawn with it.
struct Graph {
    s: Script,
}

impl Graph {
    fn new() -> Graph {
        Graph {
            s: Script::default(),
        }
    }

    /// The next free id in `s`, in the `n<number>` style of the others.
    fn next_id(s: &Script) -> String {
        let n = s
            .nodes
            .iter()
            .filter_map(|n| n.id.strip_prefix('n')?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        format!("n{}", n + 1)
    }

    fn add_to(s: &mut Script, name: &str, kind: Kind, x: f64, y: f64) -> String {
        let id = Graph::next_id(s);
        let mut node = Node::new(id.clone(), kind, x, y);
        node.name = name.into();
        s.nodes.push(node);
        id
    }

    fn add(&mut self, name: &str, kind: Kind, x: f64, y: f64) -> String {
        Graph::add_to(&mut self.s, name, kind, x, y)
    }

    fn frame(&mut self, text: &str, x: f64, y: f64, w: f64, h: f64) {
        let kind = Kind::Frame(Frame {
            text: text.into(),
            w,
            h,
        });
        self.add("", kind, x, y);
    }

    fn wire(&mut self, from: &str, port: Port, to: &str) {
        self.s.connect(from, port, to);
    }

    /// Wires `ids` one after the other through their `Out` ports.
    fn chain(&mut self, ids: &[&str]) {
        for pair in ids.windows(2) {
            self.s.connect(pair[0], Port::Out, pair[1]);
        }
    }

    fn done(mut self) -> Script {
        self.s.tidy();
        self.s
    }
}

/// Text that must be read exactly, in the window in front only: the right
/// case and the whole word, so "Star" never matches "Stars", "star", a
/// misread, or the same word on another monitor.
fn exact(text: &str, timeout_s: f64) -> TextTarget {
    TextTarget {
        text: text.into(),
        case_sensitive: true,
        fuzzy: false,
        timeout_s,
        active_window: true,
        ..TextTarget::default()
    }
}

fn sees(text: &str, timeout_s: f64) -> Condition {
    Condition {
        negate: false,
        test: Test::Text(exact(text, timeout_s)),
    }
}

fn set(var: &str, op: SetOp, value: &str) -> Kind {
    Kind::SetVar(SetVar {
        var: var.into(),
        op,
        value: value.into(),
    })
}

fn wait_for_text(text: &str, timeout_s: f64, click: bool, glide_ms: f64) -> Kind {
    Kind::DetectText(DetectText {
        target: exact(text, timeout_s),
        then: ThenClick {
            click,
            ..ThenClick::default()
        },
        common: Common {
            gap_ms: glide_ms,
            ..Common::default()
        },
    })
}

/// The width of the showcase's frames: seven columns of nodes.
const STAR_W: f64 = 6.0 * COL + 280.0;

/// The page the showcase stars.
pub const STAR_URL: &str = "https://github.com/gtjevptje/Macronaut";

/// The Run box: a dialog box (`#32770`) of Explorer. Program and class read
/// the same in every Windows version, language and theme, unlike its title
/// and its buttons.
fn run_box(timeout_s: f64) -> Condition {
    Condition {
        negate: false,
        test: Test::Window(WindowTarget {
            program: "explorer.exe".into(),
            class: "#32770".into(),
            timeout_s,
            maximized: None,
        }),
    }
}

/// The first-launch showcase. Every key goes to a window it has just
/// checked: the address only into the Run box (known by its program and
/// window kind, never by its words, so any Windows language will do),
/// Enter only while the Run box is still in front, and GitHub's page gets
/// nothing before it has been read. Every read is in the window in front
/// only. It stars once, on the exact word Star, never when it is starred
/// already and never when GitHub is signed out; whatever does not look
/// right ends the run and says why.
fn star_macronaut() -> Script {
    let mut g = Graph::new();
    // The top of each section; a section holds one to three rows of nodes.
    let row = |i: f64| match i as u8 {
        0 => 0.0,
        1 => 360.0,
        2 => 770.0,
        3 => 770.0,
        _ => 1430.0,
    };
    let col = |i: f64| i * COL;
    g.frame(
        "Star Macronaut\nA tour of what a script can do. It opens Macronaut's GitHub page, finds its way by reading \
         the screen and stars the project once: never when it is starred already, never when you are signed out. \
         Every step checks the screen first. Esc stops it at any time.",
        FRAME_X,
        -230.0,
        STAR_W,
        130.0,
    );

    // 1. Open the page, typing only into the Run box.
    g.frame(
        "1 · Open the page\nWin+R; the address goes in only once the Run box is in front, and Enter only while it \
         still is. The Run box is known by its program and kind, so any Windows language works.",
        FRAME_X,
        row(0.0) - 70.0,
        STAR_W,
        280.0,
    );
    let start = g.add("", Kind::Start, col(0.0), row(0.0));
    let open_run = g.add("open Run", key_combo(&["win", "r"]), col(1.0), row(0.0));
    let up = g.add(
        "Run box in front?",
        Kind::If(If {
            condition: run_box(3.0),
        }),
        col(2.0),
        row(0.0),
    );
    let address = g.add(
        "type the address",
        Kind::Type(TypeText {
            text: STAR_URL.into(),
            ..TypeText::default()
        }),
        col(3.0),
        row(0.0) - 20.0,
    );
    let still = g.add(
        "still in front?",
        Kind::If(If {
            condition: run_box(0.0),
        }),
        col(4.0),
        row(0.0) - 20.0,
    );
    let go = g.add("go", key("enter", 1), col(5.0), row(0.0) - 20.0);
    let no_run = g.add(
        "the Run box did not open",
        Kind::End,
        col(3.0),
        row(0.0) + 110.0,
    );
    let lost_run = g.add(
        "the Run box lost the front",
        Kind::End,
        col(5.0),
        row(0.0) + 110.0,
    );
    g.chain(&[&start, &open_run, &up]);
    g.wire(&up, Port::True, &address);
    g.wire(&up, Port::False, &no_run);
    g.chain(&[&address, &still]);
    g.wire(&still, Port::True, &go);
    g.wire(&still, Port::False, &lost_run);

    // 2. Wait for GitHub, reading the screen twice a second.
    g.frame(
        "2 · Wait for GitHub by reading the screen\nLooks for the word Fork in the window in front twice a second, \
         and counts the time in a variable.",
        FRAME_X,
        row(1.0) - 70.0,
        STAR_W,
        350.0,
    );
    let clock = g.add(
        "start the clock",
        set("waited_s", SetOp::Set, "0"),
        col(0.0),
        row(1.0),
    );
    let until = g.add(
        "until GitHub shows",
        Kind::Loop(Loop {
            mode: LoopMode::Until,
            max_iters: 40,
            condition: sees("Fork", 0.0),
            ..Loop::default()
        }),
        col(1.0),
        row(1.0),
    );
    let tick = g.add("half a second", wait(500.0), col(2.0), row(1.0));
    let count = g.add(
        "count it",
        set("waited_s", SetOp::Add, "0.5"),
        col(3.0),
        row(1.0),
    );
    let there = g.add(
        "is GitHub there?",
        Kind::If(If {
            // The loop stops at Fork or after 40 ticks (20 s): the clock
            // tells which, without reading the screen again.
            condition: Condition {
                negate: false,
                test: Test::Var {
                    name: "waited_s".into(),
                    op: CmpOp::Lt,
                    value: "20".into(),
                },
            },
        }),
        col(2.0),
        row(1.0) + 130.0,
    );
    let no_page = g.add("GitHub did not open", Kind::End, col(3.0), row(1.0) + 200.0);
    let room = g.add(
        "not resized yet",
        set("resized", SetOp::Set, "no"),
        col(0.0),
        row(1.0) + 130.0,
    );
    g.wire(&go, Port::Out, &clock);
    g.chain(&[&clock, &room, &until]);
    g.wire(&until, Port::Body, &tick);
    g.chain(&[&tick, &count, &until]);
    g.wire(&until, Port::Done, &there);
    g.wire(&there, Port::False, &no_page);

    // 3. Star it, only when signed in and not starred yet.
    g.frame(
        "3 · Star it\nNo scrolling: the buttons sit at the top of the page. Starred already: it thanks you at once. \
         Otherwise it checks you are signed in: Watch or Unwatch next to Fork (signed out shows Notifications there, \
         and it asks you to sign in). Then one click, on the exact word Star, and it checks that the star took. A \
         narrow window shows the Star button without its word: then it maximises the browser once and looks again \
         (it is put back afterwards). Each ending is kept in a variable.",
        FRAME_X,
        row(3.0) - 70.0,
        STAR_W,
        630.0,
    );
    let watch = g.add(
        "signed in? (Watch)",
        Kind::If(If {
            condition: sees("Watch", 0.0),
        }),
        col(1.0),
        row(3.0) + 90.0,
    );
    let unwatch = g.add(
        "signed in? (Unwatch)",
        Kind::If(If {
            condition: sees("Unwatch", 0.0),
        }),
        col(1.0),
        row(3.0) + 220.0,
    );
    let notifications = g.add(
        "signed out? (Notifications)",
        Kind::If(If {
            condition: sees("Notifications", 0.0),
        }),
        col(1.0),
        row(3.0) + 330.0,
    );
    let r_sign = g.add(
        "",
        set("ending", SetOp::Set, "signed out"),
        col(2.0),
        row(3.0) + 330.0,
    );
    let starred = g.add(
        "already starred?",
        Kind::If(If {
            condition: sees("Starred", 1.5),
        }),
        col(0.0),
        row(3.0) + 90.0,
    );
    let r_already = g.add(
        "",
        set("ending", SetOp::Set, "already"),
        col(1.0),
        row(3.0) + 5.0,
    );
    let click_star = g.add(
        "click Star",
        wait_for_text("Star", 3.0, true, 700.0),
        col(2.0),
        row(3.0) + 160.0,
    );
    let beat = g.add("a beat", wait(1000.0), col(3.0), row(3.0) + 160.0);
    let confirm = g.add(
        "did it take?",
        wait_for_text("Starred", 6.0, false, 0.0),
        col(4.0),
        row(3.0) + 160.0,
    );
    let r_done = g.add(
        "",
        set("ending", SetOp::Set, "starred"),
        col(5.0),
        row(3.0) + 160.0,
    );
    let r_button = g.add(
        "",
        set("ending", SetOp::Set, "no button"),
        col(3.0),
        row(3.0) + 270.0,
    );
    let r_show = g.add(
        "",
        set("ending", SetOp::Set, "no star"),
        col(5.0),
        row(3.0) + 270.0,
    );
    // Starred first: only a signed-in page shows it, so the common
    // "already" ending needs one read once GitHub is there.
    g.wire(&there, Port::True, &starred);
    g.wire(&starred, Port::True, &r_already);
    g.wire(&starred, Port::False, &watch);
    g.wire(&watch, Port::True, &click_star);
    g.wire(&watch, Port::False, &unwatch);
    g.wire(&unwatch, Port::True, &click_star);
    g.wire(&unwatch, Port::False, &notifications);
    // Only GitHub's own signed-out button says signed out; when neither
    // shows (a very narrow window), it tries: a click signed out only opens
    // GitHub's sign-in page, and the star check then reports it.
    g.wire(&notifications, Port::True, &r_sign);
    g.wire(&notifications, Port::False, &click_star);
    g.chain(&[&click_star, &beat, &confirm, &r_done]);
    // No word Star: a narrow window shows the button as a bare star. Make
    // room once (only GitHub in front, only a window that is not maximised
    // yet), then look again from the top; the end puts the window back.
    let tried = g.add(
        "made room already?",
        Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Var {
                    name: "resized".into(),
                    op: CmpOp::Eq,
                    value: "yes".into(),
                },
            },
        }),
        col(2.0),
        row(3.0) + 440.0,
    );
    let gh_room = g.add(
        "GitHub in front?",
        Kind::If(If {
            condition: sees("Fork", 0.0),
        }),
        col(3.0),
        row(3.0) + 440.0,
    );
    let narrow = g.add(
        "not maximised?",
        Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Window(WindowTarget {
                    maximized: Some(false),
                    ..WindowTarget::default()
                }),
            },
        }),
        col(4.0),
        row(3.0) + 440.0,
    );
    let grow = g.add(
        "make room",
        key_combo(&["win", "up"]),
        col(5.0),
        row(3.0) + 440.0,
    );
    let note_grow = g.add(
        "",
        set("resized", SetOp::Set, "yes"),
        col(6.0),
        row(3.0) + 440.0,
    );
    let settle = g.add("let it redraw", wait(1000.0), col(6.0), row(3.0) + 330.0);
    g.wire(&click_star, Port::Error, &tried);
    g.wire(&tried, Port::True, &r_button);
    g.wire(&tried, Port::False, &gh_room);
    g.wire(&gh_room, Port::True, &narrow);
    g.wire(&gh_room, Port::False, &r_button);
    g.wire(&narrow, Port::True, &grow);
    g.wire(&narrow, Port::False, &r_button);
    g.chain(&[&grow, &note_grow, &settle, &starred]);
    g.wire(&confirm, Port::Error, &r_show);

    // 5. Leave it as it was: close the tab it opened, then say how it went.
    g.frame(
        "4 · Leave no trace\nPuts the browser window back if it made room, then closes the GitHub tab it opened (Ctrl+W), \
         each only while GitHub is the window in front, so everything is as it was. Then it ends with what happened.",
        FRAME_X,
        row(4.0) - 70.0,
        STAR_W,
        420.0,
    );
    let gh_front = g.add(
        "GitHub still in front?",
        Kind::If(If {
            condition: sees("Fork", 2.0),
        }),
        col(3.0),
        row(4.0),
    );
    let close_tab = g.add(
        "close the tab",
        key_combo(&["ctrl", "w"]),
        col(4.0),
        row(4.0) - 30.0,
    );
    let resized = g.add(
        "did it make room?",
        Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Var {
                    name: "resized".into(),
                    op: CmpOp::Eq,
                    value: "yes".into(),
                },
            },
        }),
        col(0.0),
        row(4.0),
    );
    let gh_back = g.add(
        "GitHub in front?",
        Kind::If(If {
            condition: sees("Fork", 2.0),
        }),
        col(1.0),
        row(4.0),
    );
    let shrink = g.add(
        "put the window back",
        key_combo(&["win", "down"]),
        col(2.0),
        row(4.0) - 30.0,
    );
    for r in [&r_sign, &r_already, &r_done, &r_button, &r_show] {
        g.wire(r, Port::Out, &resized);
    }
    g.wire(&resized, Port::True, &gh_back);
    g.wire(&resized, Port::False, &gh_front);
    g.wire(&gh_back, Port::True, &shrink);
    g.wire(&gh_back, Port::False, &gh_front);
    g.chain(&[&shrink, &gh_front]);
    g.wire(&gh_front, Port::True, &close_tab);
    // How it ended: one If per ending, each with its own End.
    let endings = [
        // Starred now or before: the same thanks (the log keeps which).
        ("starred", "thanks for becoming a stargazer"),
        ("already", "thanks for becoming a stargazer"),
        (
            "signed out",
            "you are not signed in to GitHub: sign in, then run me again",
        ),
        ("no button", "no Star button in sight"),
    ];
    let mut prev: Option<String> = None;
    for (i, (value, words)) in endings.iter().enumerate() {
        let x = col(2.0 + i as f64);
        let ask = g.add(
            "",
            Kind::If(If {
                condition: Condition {
                    negate: false,
                    test: Test::Var {
                        name: "ending".into(),
                        op: CmpOp::Eq,
                        value: (*value).into(),
                    },
                },
            }),
            x,
            row(4.0) + 120.0,
        );
        let end = g.add(words, Kind::End, x, row(4.0) + 240.0);
        g.wire(&ask, Port::True, &end);
        match &prev {
            None => {
                g.wire(&close_tab, Port::Out, &ask);
                g.wire(&gh_front, Port::False, &ask);
            }
            Some(p) => g.wire(p, Port::False, &ask),
        }
        prev = Some(ask);
    }
    let last = g.add(
        "the star did not show",
        Kind::End,
        col(6.0),
        row(4.0) + 120.0,
    );
    if let Some(p) = &prev {
        g.wire(p, Port::False, &last);
    }
    g.done()
}

fn key_combo(keys: &[&str]) -> Kind {
    Kind::Key(Key {
        keys: keys.iter().map(|k| (*k).to_string()).collect(),
        mode: KeyMode::Tap,
        ..Key::default()
    })
}

/// Every starter, built, with its name.
pub fn all() -> Vec<(&'static str, Script)> {
    let built = [clicker(), idle_movement(), star_macronaut()];
    NAMES.into_iter().zip(built).collect()
}

fn has_json(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut r| {
        r.any(|e| {
            e.is_ok_and(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("json"))
            })
        })
    })
}

/// Write the starters into an empty library and return the names written;
/// the starters named in `skip` are left out (Star Macronaut, in a copy
/// that does not come from GitHub).
/// A folder that already holds any script is left alone. Never fails: a
/// library that could not be seeded is a cosmetic loss, and nothing here may
/// stop the app from opening.
pub fn seed(dir: &Path, skip: &[&str]) -> Vec<String> {
    if fs::create_dir_all(dir).is_err() || has_json(dir) {
        return Vec::new();
    }
    write_missing(dir, skip)
}

/// Write any starter the library does not have yet, never over a file of the
/// same name (that is a starter someone edited). For the "add the examples"
/// button: the only thing that makes writing into an occupied folder fine is
/// that somebody asked.
pub fn add_missing(dir: &Path, skip: &[&str]) -> Vec<String> {
    if fs::create_dir_all(dir).is_err() {
        return Vec::new();
    }
    write_missing(dir, skip)
}

fn write_missing(dir: &Path, skip: &[&str]) -> Vec<String> {
    let mut written = Vec::new();
    for (name, script) in all() {
        let path = dir.join(format!("{name}.json"));
        if skip.contains(&name) || path.exists() {
            continue;
        }
        if save_atomic(&path, &script).is_ok() {
            written.push(name.to_string());
        }
    }
    written
}

/// Seed on the first run that ever asks, and never again: `seeded` is the
/// app's stored flag, and is set whether or not anything was written, so a
/// library cleared out later does not get the starters back.
pub fn seed_once(dir: &Path, seeded: &mut bool, skip: &[&str]) -> Vec<String> {
    if *seeded {
        return Vec::new();
    }
    let written = seed(dir, skip);
    *seeded = true;
    written
}

#[cfg(test)]
mod tests;
