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

/// Text that must be read exactly, in the window in front only, and only
/// while that window's title names `page`: the right case and the whole
/// word, so "Star" never matches "Stars", "star", a misread, the same word
/// on another monitor, or an old page in another window.
fn exact(text: &str, timeout_s: f64, page: &str) -> TextTarget {
    TextTarget {
        text: text.into(),
        case_sensitive: true,
        fuzzy: false,
        timeout_s,
        active_window: true,
        window_title: page.into(),
        ..TextTarget::default()
    }
}

/// Reads `text` on the project page it opened.
fn sees(text: &str, timeout_s: f64) -> Condition {
    Condition {
        negate: false,
        test: Test::Text(exact(text, timeout_s, STAR_PAGE)),
    }
}

/// Reads `text` on any GitHub page in front (its sign-in page).
fn sees_on_github(text: &str) -> Condition {
    Condition {
        negate: false,
        test: Test::Text(exact(text, 0.0, "GitHub")),
    }
}

fn set(var: &str, op: SetOp, value: &str) -> Kind {
    Kind::SetVar(SetVar {
        var: var.into(),
        op,
        value: value.into(),
    })
}

fn is(var: &str, value: &str) -> Kind {
    Kind::If(If {
        condition: Condition {
            negate: false,
            test: Test::Var {
                name: var.into(),
                op: CmpOp::Eq,
                value: value.into(),
            },
        },
    })
}

fn wait_for_text(text: &str, timeout_s: f64, click: bool, glide_ms: f64) -> Kind {
    wait_for_text_on(STAR_PAGE, text, timeout_s, click, glide_ms)
}

fn wait_for_text_on(page: &str, text: &str, timeout_s: f64, click: bool, glide_ms: f64) -> Kind {
    Kind::DetectText(DetectText {
        target: exact(text, timeout_s, page),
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

/// The page titled `title` brought to the front: any window showing it,
/// restored and raised (a browser that opens a page while Macronaut has
/// the front may not take it by itself). Only a tab the run opened can
/// carry that title, so raising it is safe.
fn opened(title: &str, timeout_s: f64) -> Kind {
    Kind::If(If {
        condition: Condition {
            negate: false,
            test: Test::Window(WindowTarget {
                title: title.into(),
                anywhere: true,
                bring_front: true,
                timeout_s,
                ..WindowTarget::default()
            }),
        },
    })
}

/// The project page in front: its title names it. `maximized` asks for a
/// size as well. Looks ten times a second, and never reads the screen.
fn page_in_front(timeout_s: f64, maximized: Option<bool>) -> Kind {
    Kind::If(If {
        condition: Condition {
            negate: false,
            test: Test::Window(WindowTarget {
                title: STAR_PAGE.into(),
                timeout_s,
                maximized,
                ..WindowTarget::default()
            }),
        },
    })
}

/// The width of the showcase's frames: seven columns of nodes.
const STAR_W: f64 = 7.0 * COL + 280.0;

/// The showcase's step that waits on GitHub's sign-in page: while the run is
/// in it, the app shows a small note asking to sign in.
pub const SIGN_IN_WAIT: &str = "wait for your sign-in";
/// The showcase's step right after that wait: the note goes away.
pub const SIGN_IN_BACK: &str = "back on the page?";
/// The note the app shows while the showcase waits for a sign-in.
pub const SIGN_IN_NOTE: &str = "Sign in to GitHub (or create a free account). Macronaut stars it as soon as \
you are back on the project page. Esc stops.";
/// How long the showcase waits for a sign-in, in seconds.
const SIGN_IN_S: f64 = 300.0;
/// How long the showcase waits for the browser to show the page (a browser
/// that was closed may take a while to start).
const PAGE_OPEN_S: f64 = 30.0;
/// How long it waits for the page's buttons once the title is there.
const PAGE_LOAD_S: f64 = 15.0;
/// The glide to the Star button, in milliseconds: long enough to see.
const GLIDE_MS: f64 = 300.0;

/// The page the showcase stars.
pub const STAR_URL: &str = "https://github.com/gtjevptje/Macronaut";
/// How the project page's window title names it: GitHub titles it
/// "owner/name: description" (sometimes after "GitHub - "); the colon
/// tells it from the project's other pages and from a tab still loading,
/// which shows its address.
pub const STAR_PAGE: &str = "gtjevptje/Macronaut:";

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
            ..WindowTarget::default()
        }),
    }
}

/// The first-launch showcase. A project page already in front in some
/// window is used as it is, brought to the front; otherwise it opens the
/// page itself. Every read and the click need the window in front to be
/// that page (its title names it), the same window from the read to the
/// click. Every key goes to a window it has just checked: the address only
/// into the Run box (known by its program and window kind, never by its
/// words, so any Windows language will do), Enter only while the Run box is
/// still in front, and Ctrl+W only to a tab it opened. It stars once, on
/// the exact word Star, after reading twice that it is not starred, never
/// when GitHub is signed out; whatever does not look right ends the run
/// without a click and says why.
fn star_macronaut() -> Script {
    let mut g = Graph::new();
    // The top of each section; a section holds one to three rows of nodes.
    let row = |i: f64| match i as u8 {
        0 => 0.0,
        1 => 400.0,
        2 => 810.0,
        3 => 810.0,
        _ => 1580.0,
    };
    let col = |i: f64| i * COL;
    g.frame(
        "Star Macronaut\nA tour of what a script can do. It opens Macronaut's GitHub page, finds its way by reading \
         the screen and stars the project once: never when it is starred already, never when you are signed out. \
         Every step checks the screen first. Esc stops it at any time.",
        FRAME_X,
        -570.0,
        STAR_W,
        130.0,
    );

    // 1. Open the page, typing only into the Run box.
    g.frame(
        "1 · Open the page\nA Macronaut page you have open in front of a window is used as it is. Otherwise it \
         opens one: Win+R; the address goes in only once the Run box is in front, and Enter only while it still \
         is. The Run box is known by its program and kind, so any Windows language works.",
        FRAME_X,
        row(0.0) - 410.0,
        STAR_W,
        660.0,
    );
    let start = g.add("", Kind::Start, col(0.0), row(0.0));
    let room = g.add(
        "not resized yet",
        set("resized", SetOp::Set, "no"),
        col(1.0),
        row(0.0) - 280.0,
    );
    let no_wait = g.add(
        "no sign-in wait yet",
        set("signin", SetOp::Set, "no"),
        col(2.0),
        row(0.0) - 280.0,
    );
    let open_before = g.add(
        "your page open?",
        Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Window(WindowTarget {
                    title: STAR_PAGE.into(),
                    anywhere: true,
                    ..WindowTarget::default()
                }),
            },
        }),
        col(3.0),
        row(0.0) - 280.0,
    );
    let yours = g.add(
        "use your page",
        set("own_tab", SetOp::Set, "no"),
        col(4.0),
        row(0.0) - 280.0,
    );
    let mine = g.add(
        "open one",
        set("own_tab", SetOp::Set, "yes"),
        col(1.0),
        row(0.0) - 130.0,
    );
    let open_run = g.add("open Run", key_combo(&["win", "r"]), col(2.0), row(0.0));
    let up = g.add(
        "Run box in front?",
        Kind::If(If {
            condition: run_box(3.0),
        }),
        col(3.0),
        row(0.0),
    );
    let address = g.add(
        "type the address",
        Kind::Type(TypeText {
            text: STAR_URL.into(),
            // The Run box is a plain Windows field: three times the safe
            // pace games need, about 0.4 s for the address.
            speed_cps: 100.0,
            ..TypeText::default()
        }),
        col(4.0),
        row(0.0) - 20.0,
    );
    let still = g.add(
        "still in front?",
        Kind::If(If {
            condition: run_box(0.0),
        }),
        col(5.0),
        row(0.0) - 20.0,
    );
    let go = g.add("go", key("enter", 1), col(6.0), row(0.0) - 20.0);
    let no_run = g.add(
        "the Run box did not open",
        Kind::End,
        col(4.0),
        row(0.0) + 130.0,
    );
    let lost_run = g.add(
        "the Run box lost the front",
        Kind::End,
        col(6.0),
        row(0.0) + 130.0,
    );
    g.chain(&[&start, &room, &no_wait, &open_before]);
    g.wire(&open_before, Port::True, &yours);
    g.wire(&open_before, Port::False, &mine);
    g.chain(&[&mine, &open_run, &up]);
    g.wire(&up, Port::True, &address);
    g.wire(&up, Port::False, &no_run);
    g.chain(&[&address, &still]);
    g.wire(&still, Port::True, &go);
    g.wire(&still, Port::False, &lost_run);

    // 2. Wait for GitHub: its title first (cheap, ten times a second), then
    // its buttons.
    g.frame(
        "2 · Wait for GitHub\nWaits until a window is titled as the project page, ten times a second, and brings it \
         to the front. Then it reads the screen until the word Code shows (Fork is greyed out on your own \
         projects). A page that will not come forward gets nothing.",
        FRAME_X,
        row(1.0) - 70.0,
        STAR_W,
        330.0,
    );
    let your_front = g.add(
        "your page in front?",
        opened(STAR_PAGE, 3.0),
        col(5.0),
        row(0.0) - 280.0,
    );
    let in_front = g.add(
        "page in front?",
        opened(STAR_PAGE, PAGE_OPEN_S),
        col(0.0),
        row(1.0),
    );
    let loaded = g.add(
        "page loaded?",
        Kind::If(If {
            condition: sees("Code", PAGE_LOAD_S),
        }),
        col(3.0),
        row(1.0),
    );
    let behind_q = g.add(
        "opened behind?",
        Kind::If(If {
            condition: Condition {
                negate: false,
                test: Test::Window(WindowTarget {
                    title: STAR_PAGE.into(),
                    anywhere: true,
                    ..WindowTarget::default()
                }),
            },
        }),
        col(0.0),
        row(1.0) + 130.0,
    );
    let behind = g.add(
        "GitHub opened behind another window",
        Kind::End,
        col(1.0),
        row(1.0) + 200.0,
    );
    let no_page = g.add("GitHub did not open", Kind::End, col(0.0), row(1.0) + 200.0);
    let not_loaded = g.add(
        "the GitHub page did not load",
        Kind::End,
        col(2.0),
        row(1.0) + 130.0,
    );
    g.wire(&yours, Port::Out, &your_front);
    g.wire(&your_front, Port::True, &loaded);
    // Yours will not come forward: open one instead.
    g.wire(&your_front, Port::False, &mine);
    g.wire(&go, Port::Out, &in_front);
    g.wire(&in_front, Port::True, &loaded);
    g.wire(&in_front, Port::False, &behind_q);
    g.wire(&behind_q, Port::True, &behind);
    g.wire(&behind_q, Port::False, &no_page);
    // Code never showed: still the page in front means it did not load;
    // another window in front means it lost the front.
    let still_page = g.add(
        "still the page in front?",
        page_in_front(0.0, None),
        col(3.0),
        row(1.0) + 130.0,
    );
    let lost_load = g.add(
        "the GitHub page lost the front",
        Kind::End,
        col(4.0),
        row(1.0) + 200.0,
    );
    g.wire(&loaded, Port::False, &still_page);
    g.wire(&still_page, Port::True, &not_loaded);
    g.wire(&still_page, Port::False, &lost_load);

    // 3. Star it, only when signed in and not starred yet.
    g.frame(
        "3 · Star it\nNo scrolling: the buttons sit at the top of the page. Starred already: it thanks you at once. \
         Otherwise it checks you are signed in: Watch or Unwatch next to Fork (signed out shows Notifications there, \
         and it asks you to sign in). It reads once more that the page is not starred, then one click, on the exact \
         word Star, only in the window it read, and it checks that the star took. A narrow window hides the button \
         words: when Watch, Unwatch and Notifications all miss, or the Star button shows without its word, it \
         maximises the browser once and looks again (it is put back afterwards). Signed out, the click opens \
         GitHub's sign-in page: it waits there up to 5 minutes, sends no key, and stars once you are back on the \
         project page. Each ending is kept in a variable.",
        FRAME_X,
        row(3.0) - 70.0,
        STAR_W,
        730.0,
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
            // Code was read: the page is drawn, Starred with it. One read.
            condition: sees("Starred", 0.0),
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
    let recheck = g.add(
        "still not starred?",
        Kind::If(If {
            // A second read right before the click: one misread of
            // Starred must never become a click that takes the star away.
            condition: sees("Starred", 0.0),
        }),
        col(2.0),
        row(3.0) + 90.0,
    );
    let click_star = g.add(
        "click Star",
        wait_for_text("Star", 3.0, true, GLIDE_MS),
        col(3.0),
        row(3.0) + 160.0,
    );
    let confirm = g.add(
        "did it take?",
        wait_for_text("Starred", 3.0, false, 0.0),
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
    let r_lost = g.add(
        "",
        set("ending", SetOp::Set, "lost"),
        col(4.0),
        row(3.0) + 330.0,
    );
    // Starred first: only a signed-in page shows it, so the common
    // "already" ending needs one read once GitHub is there.
    g.wire(&loaded, Port::True, &starred);
    g.wire(&starred, Port::True, &r_already);
    g.wire(&starred, Port::False, &watch);
    g.wire(&watch, Port::True, &recheck);
    g.wire(&watch, Port::False, &unwatch);
    g.wire(&unwatch, Port::True, &recheck);
    g.wire(&unwatch, Port::False, &notifications);
    // Only GitHub's own signed-out button (or its sign-in page, below) says
    // signed out: the browser's own "Sign in" never does.
    // Signed out: the Star click opens GitHub's sign-in page, which sends
    // you back here after signing in; the wait below takes it from there.
    g.wire(&notifications, Port::True, &recheck);
    g.wire(&recheck, Port::True, &r_already);
    g.wire(&recheck, Port::False, &click_star);
    // No Watch, Unwatch or Notifications: a narrow window shows those
    // buttons as bare icons. Make room once and read the header again;
    // already maximised (or made room), it tries the click.
    let tried_signs = g.add(
        "made room for the words?",
        is("resized", "yes"),
        col(0.0),
        row(3.0) + 330.0,
    );
    let narrow_signs = g.add(
        "not maximised? ",
        page_in_front(0.0, Some(false)),
        col(0.0),
        row(3.0) + 440.0,
    );
    g.wire(&notifications, Port::False, &tried_signs);
    g.wire(&tried_signs, Port::True, &recheck);
    g.wire(&tried_signs, Port::False, &narrow_signs);
    g.wire(&narrow_signs, Port::False, &recheck);
    // "did it take?" waits for Starred by itself: no fixed beat first.
    g.chain(&[&click_star, &confirm, &r_done]);
    // Signed out: the click opened GitHub's sign-in page. Wait there (once)
    // for the project page to come back, sending no key: someone may be
    // typing a password. Back, it reads the page again from the top.
    let login = g.add(
        "sign-in page?",
        Kind::If(If {
            condition: sees_on_github("Sign in to GitHub"),
        }),
        col(3.0),
        row(3.0) + 550.0,
    );
    let login_form = g.add(
        "sign-in form?",
        Kind::If(If {
            condition: sees_on_github("Username or email address"),
        }),
        col(4.0),
        row(3.0) + 550.0,
    );
    let first_wait = g.add(
        "first sign-in page?",
        is("signin", "no"),
        col(5.0),
        row(3.0) + 550.0,
    );
    let signin_mark = g.add(
        "waited once",
        set("signin", SetOp::Set, "yes"),
        col(6.0),
        row(3.0) + 550.0,
    );
    let signin_wait = g.add(
        SIGN_IN_WAIT,
        page_in_front(SIGN_IN_S, None),
        col(7.0),
        row(3.0) + 550.0,
    );
    let signin_back = g.add(
        SIGN_IN_BACK,
        Kind::If(If {
            condition: sees("Code", PAGE_LOAD_S),
        }),
        col(7.0),
        row(3.0) + 330.0,
    );
    // The star did not show, and it is not the sign-in page: the page is
    // still in front (the click did not take) or it lost the front.
    let still_page = g.add(
        "page still in front?",
        page_in_front(0.0, None),
        col(5.0),
        row(3.0) + 440.0,
    );
    g.wire(&confirm, Port::Error, &login);
    g.wire(&login, Port::True, &first_wait);
    g.wire(&login, Port::False, &login_form);
    g.wire(&login_form, Port::True, &first_wait);
    g.wire(&login_form, Port::False, &still_page);
    g.wire(&still_page, Port::True, &r_show);
    g.wire(&still_page, Port::False, &r_lost);
    g.wire(&first_wait, Port::True, &signin_mark);
    g.wire(&first_wait, Port::False, &r_sign);
    g.chain(&[&signin_mark, &signin_wait]);
    g.wire(&signin_wait, Port::True, &signin_back);
    g.wire(&signin_wait, Port::False, &r_sign);
    g.wire(&signin_back, Port::True, &starred);
    g.wire(&signin_back, Port::False, &r_sign);
    // No word Star: a narrow window shows the button as a bare star. Make
    // room once (only GitHub in front, only a window that is not maximised
    // yet), then look again from the top; the end puts the window back.
    let tried = g.add(
        "made room already?",
        is("resized", "yes"),
        col(2.0),
        row(3.0) + 440.0,
    );
    let gh_room = g.add(
        "GitHub in front? ",
        page_in_front(0.0, None),
        col(3.0),
        row(3.0) + 440.0,
    );
    let narrow = g.add(
        "not maximised?",
        page_in_front(0.0, Some(false)),
        col(4.0),
        row(3.0) + 440.0,
    );
    let grow = g.add(
        "make room",
        key_combo(&["win", "up"]),
        col(5.0),
        row(3.0) + 650.0,
    );
    let note_grow = g.add(
        "",
        set("resized", SetOp::Set, "yes"),
        col(6.0),
        row(3.0) + 650.0,
    );
    // Event-driven: on as soon as Windows says it is maximised, then a
    // moment for the page to lay itself out again.
    let maxed = g.add(
        "maximised?",
        page_in_front(2.0, Some(true)),
        col(6.0),
        row(3.0) + 440.0,
    );
    let settle = g.add("let it redraw", wait(300.0), col(6.0), row(3.0) + 330.0);
    g.wire(&click_star, Port::Error, &tried);
    g.wire(&tried, Port::True, &r_button);
    g.wire(&tried, Port::False, &gh_room);
    g.wire(&gh_room, Port::True, &narrow);
    g.wire(&gh_room, Port::False, &r_lost);
    g.wire(&narrow, Port::True, &grow);
    g.wire(&narrow, Port::False, &r_button);
    g.wire(&narrow_signs, Port::True, &grow);
    g.chain(&[&grow, &note_grow, &maxed]);
    g.wire(&maxed, Port::True, &settle);
    g.wire(&maxed, Port::False, &settle);
    g.wire(&settle, Port::Out, &starred);

    // 4. Leave it as it was: close the tab it opened, then say how it went.
    g.frame(
        "4 · Leave no trace\nPuts the browser window back if it made room, then closes the GitHub tab if it opened it \
         (Ctrl+W; a page you had open stays), each only while that page is the window in front, so everything is \
         as it was. Then it ends with what \
         happened.",
        FRAME_X,
        row(4.0) - 70.0,
        STAR_W,
        420.0,
    );
    let gh_front = g.add(
        "GitHub still in front?",
        page_in_front(1.0, None),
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
        is("resized", "yes"),
        col(0.0),
        row(4.0),
    );
    let gh_back = g.add(
        "GitHub in front?",
        page_in_front(1.0, None),
        col(1.0),
        row(4.0),
    );
    let shrink = g.add(
        "put the window back",
        key_combo(&["win", "down"]),
        col(2.0),
        row(4.0) - 30.0,
    );
    for r in [&r_sign, &r_already, &r_done, &r_button, &r_show, &r_lost] {
        g.wire(r, Port::Out, &resized);
    }
    // Your own page stays open; only a tab it opened is closed.
    let own_q = g.add(
        "its own tab?",
        is("own_tab", "yes"),
        col(3.0),
        row(4.0) + 130.0,
    );
    g.wire(&resized, Port::True, &gh_back);
    g.wire(&resized, Port::False, &own_q);
    g.wire(&gh_back, Port::True, &shrink);
    g.wire(&gh_back, Port::False, &own_q);
    g.chain(&[&shrink, &own_q]);
    g.wire(&own_q, Port::True, &gh_front);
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
        ("lost", "the GitHub page lost the front"),
    ];
    let mut prev: Option<String> = None;
    for (i, (value, words)) in endings.iter().enumerate() {
        let x = col(1.0 + i as f64);
        let ask = g.add("", is("ending", value), x, row(4.0) + 120.0);
        let end = g.add(words, Kind::End, x, row(4.0) + 240.0);
        g.wire(&ask, Port::True, &end);
        match &prev {
            None => {
                g.wire(&close_tab, Port::Out, &ask);
                g.wire(&gh_front, Port::False, &ask);
                g.wire(&own_q, Port::False, &ask);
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

/// The showcase exactly as 2.5.0 wrote it into a library.
const STAR_2_5_0: &str = include_str!("starters/star-macronaut-2.5.0.json");
/// The showcase exactly as 2.5.1 wrote it into a library.
const STAR_2_5_1: &str = include_str!("starters/star-macronaut-2.5.1.json");

/// Bring an untouched older showcase in the library up to this version's:
/// when the library's Star Macronaut is a flow 2.5.0 or 2.5.1 shipped (the
/// same script, whatever its layout), it is replaced by the built one. A copy the
/// user edited, a missing one or one that does not read stays as it is.
/// Returns whether it replaced the file. Never fails.
pub fn refresh_star(dir: &Path) -> bool {
    let path = dir.join(format!("{STAR_MACRONAUT}.json"));
    if !path.is_file() {
        return false;
    }
    let Ok((have, _)) = crate::library::load(&path) else {
        return false;
    };
    let shipped = [STAR_2_5_0, STAR_2_5_1]
        .iter()
        .filter_map(|j| serde_json::from_str::<Script>(j).ok());
    if !shipped.into_iter().any(|old| old == have) {
        return false;
    }
    let Some((_, built)) = all().into_iter().find(|(n, _)| *n == STAR_MACRONAUT) else {
        return false;
    };
    built != have && save_atomic(&path, &built).is_ok()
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
