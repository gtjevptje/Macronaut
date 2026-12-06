// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::exec::Status;
use crate::interp::{Event, Interpreter};
use crate::library::{list, load};
use crate::testing::FakeExecutor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> TempDir {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "macronaut-starters-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).expect("temp dir");
        TempDir(p)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Every starter as the library would hand it back: saved and loaded.
fn reloaded() -> Vec<(&'static str, Script)> {
    let d = TempDir::new("reload");
    all()
        .into_iter()
        .map(|(name, s)| {
            let p = d.0.join(format!("{name}.json"));
            save_atomic(&p, &s).expect("save");
            let (back, converted) = load(&p).expect("load");
            assert!(!converted);
            assert_eq!(back, s, "{name} changed on a save and load");
            (name, back)
        })
        .collect()
}

fn frames(s: &Script) -> Vec<&Frame> {
    s.nodes
        .iter()
        .filter_map(|n| match &n.kind {
            Kind::Frame(f) => Some(f),
            _ => None,
        })
        .collect()
}

#[test]
fn a_starter_has_something_to_run() {
    // T437
    for (name, s) in reloaded() {
        assert!(s.has_work(), "{name}");
    }
}

fn showcase() -> Script {
    all()
        .into_iter()
        .find(|(n, _)| *n == STAR_MACRONAUT)
        .map(|(_, s)| s)
        .expect("showcase")
}

#[test]
fn the_showcase_clicks_only_the_exact_word_star() {
    // Its one click must never land on "Starred" (that takes a star away)
    // or on a near miss: case and whole word must match.
    let s = showcase();
    let clicks: Vec<&DetectText> = s
        .nodes
        .iter()
        .filter_map(|n| match &n.kind {
            Kind::DetectText(d) if d.then.click => Some(d),
            Kind::Click(_) | Kind::AutoClick(_) | Kind::Drag(_) => {
                panic!("{} clicks without reading the screen", n.id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(clicks.len(), 1);
    let t = &clicks[0].target;
    assert_eq!(t.text, "Star");
    assert!(t.case_sensitive && !t.fuzzy && t.active_window);
}

/// The wires into `id`, with the node each comes from.
fn before<'a>(s: &'a Script, id: &str) -> Vec<(&'a Node, Port)> {
    s.wires
        .iter()
        .filter(|w| w.to == id)
        .filter_map(|w| s.node(&w.from).map(|n| (n, w.port)))
        .collect()
}

/// Whether `n` is an If that checks which window is in front: by its
/// program, or by reading only that window.
fn checks_the_front(n: &Node) -> bool {
    match &n.kind {
        Kind::If(i) => match &i.condition.test {
            Test::Window(_) => true,
            Test::Text(t) => t.active_window,
            _ => false,
        },
        _ => false,
    }
}

#[test]
fn the_showcase_checks_the_window_in_front_before_every_key_that_could_harm() {
    // Typing, Enter and closing a tab land in whatever window is in front,
    // so each comes only by the yes of a check of that window; and every
    // read, condition or step, is of that window only.
    let s = showcase();
    let mut guarded = 0;
    for n in &s.nodes {
        let risky = match &n.kind {
            Kind::Type(_) => true,
            Kind::Key(k) => k.keys != ["win", "r"],
            _ => false,
        };
        if !risky {
            continue;
        }
        let from = before(&s, &n.id);
        assert!(!from.is_empty(), "{}", n.name);
        assert!(
            from.iter()
                .all(|(p, port)| checks_the_front(p) && *port == Port::True),
            "{} is not guarded",
            n.name
        );
        guarded += 1;
    }
    assert_eq!(
        guarded, 5,
        "the address, Enter, making room, putting the window back and closing the tab"
    );
    for n in &s.nodes {
        let target = match &n.kind {
            Kind::DetectText(d) => Some(&d.target),
            Kind::If(i) => match &i.condition.test {
                Test::Text(t) => Some(t),
                _ => None,
            },
            Kind::Loop(l) => match &l.condition.test {
                Test::Text(t) => Some(t),
                _ => None,
            },
            _ => None,
        };
        if let Some(t) = target {
            assert!(t.active_window, "{} reads the whole screen", n.name);
        }
    }
}

#[test]
fn the_showcase_knows_the_run_box_without_reading_its_words() {
    // Its title and buttons change with the Windows language; its program
    // and window kind do not.
    let s = showcase();
    let windows: Vec<&WindowTarget> = s
        .nodes
        .iter()
        .filter_map(|n| match &n.kind {
            Kind::If(i) => match &i.condition.test {
                Test::Window(w) if !w.program.is_empty() => Some(w),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(windows.len(), 2);
    for w in windows {
        assert_eq!(
            (w.program.as_str(), w.class.as_str()),
            ("explorer.exe", "#32770")
        );
    }
}

#[test]
fn the_showcase_leaves_the_screen_as_it_found_it() {
    // No scrolling, no other windows: besides the Run box the keys are
    // Ctrl+W on its own tab and, for a window too narrow to show the word
    // Star, maximising it and putting it back.
    let s = showcase();
    for n in &s.nodes {
        if let Kind::Key(k) = &n.kind {
            let keys: Vec<&str> = k.keys.iter().map(String::as_str).collect();
            assert!(
                matches!(
                    keys.as_slice(),
                    ["win", "r"] | ["enter"] | ["ctrl", "w"] | ["win", "up"] | ["win", "down"]
                ),
                "{}: {keys:?}",
                n.name
            );
        }
    }
}

#[test]
fn a_go_to_lands_on_exactly_one_node() {
    // Two nodes with the target's name would make the jump a guess.
    for (name, s) in all() {
        for n in &s.nodes {
            if let Kind::Goto(g) = &n.kind {
                let hits = s.nodes.iter().filter(|m| m.name == g.target).count();
                assert_eq!(hits, 1, "{name}: {}", g.target);
            }
        }
    }
}

#[test]
fn every_starter_is_wired_on_ports_that_exist_and_strands_nothing() {
    // T441 / T442
    for (_, s) in all() {
        wired_and_reached(&s);
    }
}

fn wired_and_reached(s: &Script) {
    for w in &s.wires {
        let ports = s.node(&w.from).map(|n| n.kind.ports()).unwrap_or(&[]);
        assert!(ports.contains(&w.port), "{w:?}");
    }
    let mut reached = vec![s.start().map(|n| n.id.clone()).expect("start")];
    let mut i = 0;
    while let Some(id) = reached.get(i).cloned() {
        let mut next: Vec<String> = s
            .wires
            .iter()
            .filter(|w| w.from == id)
            .map(|w| w.to.clone())
            .collect();
        // A Go to reaches the node that carries its target's name.
        if let Some(Kind::Goto(g)) = s.node(&id).map(|n| &n.kind) {
            next.extend(
                s.nodes
                    .iter()
                    .filter(|n| n.name == g.target)
                    .map(|n| n.id.clone()),
            );
        }
        for to in next {
            if !reached.contains(&to) {
                reached.push(to);
            }
        }
        i += 1;
    }
    let stranded: Vec<_> = s
        .nodes
        .iter()
        .filter(|n| !matches!(n.kind, Kind::Frame(_)) && !reached.contains(&n.id))
        .map(|n| &n.id)
        .collect();
    assert!(stranded.is_empty(), "{stranded:?}");
}

/// What a showcase run did on a pretend screen.
#[derive(Debug)]
struct Tour {
    /// The texts it clicked.
    clicks: Vec<String>,
    /// The names of the steps that sent keys, in order.
    acted: Vec<String>,
    /// The name of the End it stopped at.
    end: String,
    /// What was left on screen.
    left: Vec<String>,
}

/// The pretend screen's mark for "Win+R brings the Run box to the front".
const RUN: &str = "<run box opens>";
/// The mark for "another window takes the front while the address is
/// typed".
const STEAL: &str = "<something takes the front>";
/// The mark for the Run box being in front.
const RUN_UP: &str = "<run box>";
/// The mark for a browser window too narrow for the word on the Star
/// button: GitHub shows a bare star.
const NARROW: &str = "<narrow window>";
/// The mark for a maximised browser window.
const MAXED: &str = "<maximised>";

/// Whether the pretend screen shows `text`: a narrow window hides the
/// Star button's word.
fn shows(sc: &[String], text: &str) -> bool {
    let hidden = matches!(text, "Star" | "Starred") && sc.iter().any(|w| w == NARROW);
    !hidden && sc.iter().any(|w| w == text)
}

/// Runs the showcase on a pretend screen holding `words`. Win+R brings the
/// Run box when [`RUN`] is there; Enter in it opens GitHub's words when
/// `github` is given; clicking Star turns it into Starred; Ctrl+W takes
/// GitHub's words away.
fn tour(words: &[&str], github: &[&str]) -> Tour {
    use std::cell::RefCell;
    use std::rc::Rc;
    let s = showcase();
    let screen: Rc<RefCell<Vec<String>>> =
        Rc::new(RefCell::new(words.iter().map(|w| w.to_string()).collect()));
    let page: Vec<String> = github.iter().map(|w| w.to_string()).collect();
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let acted = Rc::new(RefCell::new(Vec::new()));
    let (seen, act_screen, act_clicked, act_log) = (
        screen.clone(),
        screen.clone(),
        clicked.clone(),
        acted.clone(),
    );
    let mut ex = FakeExecutor::new()
        .sensing(move |c, _| {
            let sc = seen.borrow();
            Ok(match &c.test {
                Test::Text(t) => shows(&sc, &t.text),
                Test::Window(w) if w.maximized == Some(false) => {
                    sc.iter().any(|x| x == "Fork") && !sc.iter().any(|x| x == MAXED)
                }
                Test::Window(w) => w.program == "explorer.exe" && sc.iter().any(|x| x == RUN_UP),
                Test::Var { .. } => unreachable!("the interpreter answers these"),
                _ => false,
            })
        })
        .acting(move |n, _| {
            let mut sc = act_screen.borrow_mut();
            match &n.kind {
                Kind::DetectText(d) => {
                    let found = shows(&sc, &d.target.text);
                    if found && d.then.click {
                        act_clicked.borrow_mut().push(d.target.text.clone());
                        if d.target.text == "Star" {
                            sc.retain(|w| w != "Star");
                            sc.push("Starred".into());
                        }
                    }
                    Ok(found)
                }
                Kind::Type(_) => {
                    act_log.borrow_mut().push(n.name.clone());
                    if sc.iter().any(|w| w == STEAL) {
                        sc.retain(|w| w != RUN_UP);
                    }
                    Ok(true)
                }
                Kind::Key(k) => {
                    act_log.borrow_mut().push(n.name.clone());
                    let keys: Vec<&str> = k.keys.iter().map(String::as_str).collect();
                    match keys.as_slice() {
                        ["win", "r"] if sc.iter().any(|w| w == RUN) => sc.push(RUN_UP.into()),
                        ["enter"] if sc.iter().any(|w| w == RUN_UP) => {
                            sc.retain(|w| w != RUN_UP);
                            sc.extend(page.iter().cloned());
                        }
                        ["win", "up"] => {
                            sc.retain(|w| w != NARROW);
                            sc.push(MAXED.into());
                        }
                        ["win", "down"] => {
                            sc.retain(|w| w != MAXED);
                            sc.push(NARROW.into());
                        }
                        ["ctrl", "w"] => {
                            sc.retain(|w| {
                                ![
                                    "Fork",
                                    "Star",
                                    "Starred",
                                    "Sign in",
                                    "Watch",
                                    "Unwatch",
                                    "Notifications",
                                ]
                                .contains(&w.as_str())
                            });
                        }
                        _ => {}
                    }
                    Ok(true)
                }
                _ => Ok(true),
            }
        });
    let mut last = String::new();
    let st = Interpreter::new(&s, &mut ex)
        .with_log(|e| {
            if let Event::NodeEnter { id, .. } = e {
                last = id.clone();
            }
        })
        .run();
    assert_eq!(st, Status::Done);
    let end = s.node(&last).map(|n| n.name.clone()).unwrap_or_default();
    let (clicks, acted) = (clicked.borrow().clone(), acted.borrow().clone());
    let left = screen.borrow().clone();
    Tour {
        clicks,
        acted,
        end,
        left,
    }
}

/// What GitHub shows to someone signed in who has not starred yet.
const PAGE: [&str; 3] = ["Watch", "Fork", "Star"];

fn github_gone(t: &Tour) -> bool {
    let page = [
        "Watch",
        "Unwatch",
        "Notifications",
        "Fork",
        "Star",
        "Starred",
    ];
    !t.left.iter().any(|w| page.contains(&w.as_str()))
}

#[test]
fn the_showcase_stars_once_and_closes_the_tab_again() {
    let t = tour(&[RUN], &PAGE);
    assert_eq!(t.clicks, ["Star"]);
    assert_eq!(t.end, "thanks for becoming a stargazer");
    assert_eq!(t.acted.last().map(String::as_str), Some("close the tab"));
    assert!(github_gone(&t), "{:?}", t.left);
}

#[test]
fn the_showcase_never_unstars() {
    let t = tour(&[RUN], &["Unwatch", "Fork", "Starred"]);
    assert!(t.clicks.is_empty());
    assert_eq!(t.end, "thanks for becoming a stargazer");
    assert!(github_gone(&t), "{:?}", t.left);
}

#[test]
fn signed_out_it_clicks_nothing_and_asks_to_sign_in() {
    let t = tour(&[RUN], &["Notifications", "Fork", "Star", "Sign in"]);
    assert!(t.clicks.is_empty());
    assert_eq!(
        t.end,
        "you are not signed in to GitHub: sign in, then run me again"
    );
    assert!(github_gone(&t), "{:?}", t.left);
}

#[test]
fn a_sign_in_button_elsewhere_does_not_make_a_signed_in_user_signed_out() {
    // The browser's own account button reads "Sign in" too: being signed in
    // is told by GitHub's Watch button, not by those words.
    let t = tour(&[RUN, "Sign in"], &PAGE);
    assert_eq!(t.clicks, ["Star"]);
    assert_eq!(t.end, "thanks for becoming a stargazer");
}

#[test]
fn without_any_sign_it_tries_rather_than_calling_a_user_signed_out() {
    let t = tour(&[RUN], &["Fork", "Star"]);
    assert_eq!(t.clicks, ["Star"]);
    assert_eq!(t.end, "thanks for becoming a stargazer");
}

#[test]
fn the_showcase_types_nothing_where_there_is_no_run_box() {
    let t = tour(&[], &PAGE);
    assert_eq!(t.end, "the Run box did not open");
    assert_eq!(t.acted, ["open Run"]);
}

#[test]
fn enter_never_goes_to_a_window_that_took_the_front() {
    let t = tour(&[RUN, STEAL], &PAGE);
    assert_eq!(t.end, "the Run box lost the front");
    assert_eq!(t.acted, ["open Run", "type the address"]);
}

#[test]
fn the_showcase_says_what_went_wrong() {
    let t = tour(&[RUN], &[]);
    assert_eq!(t.end, "GitHub did not open");
    assert!(
        !t.acted.iter().any(|a| a == "close the tab"),
        "{:?}",
        t.acted
    );
    let t = tour(&[RUN], &["Watch", "Fork"]);
    assert_eq!(t.end, "no Star button in sight");
    assert!(github_gone(&t), "{:?}", t.left);
}

#[test]
fn a_starter_needs_nothing_filled_in() {
    // T443
    for (name, s) in all() {
        for n in &s.nodes {
            match &n.kind {
                Kind::AutoClick(a) => assert!(!a.use_fixed && a.image_path.is_empty(), "{name}"),
                Kind::DetectImage(_) | Kind::DetectPixel(_) => {
                    panic!("{name} needs a picture of this screen")
                }
                Kind::DetectText(_) => assert_eq!(name, STAR_MACRONAUT),
                Kind::Click(_) | Kind::Move(_) | Kind::Drag(_) => {
                    panic!("{name} pins a coordinate")
                }
                _ => {}
            }
        }
    }
}

#[test]
fn a_starter_that_never_stops_says_how_to_stop_it() {
    // T444
    let mut checked = 0;
    for (name, s) in all() {
        let unbounded = s.nodes.iter().any(|n| match &n.kind {
            Kind::AutoClick(a) => a.click_limit == 0 && a.stop_after_secs == 0.0,
            Kind::Loop(l) => l.mode == LoopMode::Forever,
            _ => false,
        });
        if !unbounded {
            continue;
        }
        checked += 1;
        let notes: String = frames(&s).iter().map(|f| f.text.to_lowercase()).collect();
        assert!(notes.contains("esc") && notes.contains("f8"), "{name}");
    }
    assert_eq!(checked, 2);
}

#[test]
fn a_starter_explains_itself_on_the_canvas() {
    // T445
    for (name, s) in all() {
        let f = frames(&s);
        assert!(!f.is_empty(), "{name}");
        assert!(f.iter().all(|f| !f.title().is_empty()), "{name}");
        assert!(f[0].body().chars().count() > 80, "{name}");
    }
}

#[test]
fn the_seeded_files_are_the_names_the_library_shows() {
    // T447
    for name in NAMES {
        assert_eq!(name.trim(), name);
        assert!(!name.chars().any(|c| "<>:\"/\\|?*".contains(c)), "{name}");
    }
}

#[test]
fn seeding_writes_every_starter_into_an_empty_library() {
    // T448
    let d = TempDir::new("seed");
    let mut written = seed(&d.0, &[]);
    written.sort();
    let mut want: Vec<String> = NAMES.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(written, want);
    assert_eq!(list(&d.0), want);
}

#[test]
fn seeding_keeps_its_hands_off_a_library_someone_is_using() {
    // T449
    let d = TempDir::new("busy");
    fs::write(d.0.join("my own script.json"), "{}").expect("write");
    assert!(seed(&d.0, &[]).is_empty());
    assert_eq!(list(&d.0), vec!["my own script"]);
}

#[test]
fn a_deleted_starter_stays_deleted() {
    // T450
    let d = TempDir::new("once");
    let mut seeded = false;
    assert_eq!(seed_once(&d.0, &mut seeded, &[]).len(), NAMES.len());
    assert!(seeded);
    for name in NAMES {
        fs::remove_file(d.0.join(format!("{name}.json"))).expect("remove");
    }
    assert!(seed_once(&d.0, &mut seeded, &[]).is_empty());
    assert!(list(&d.0).is_empty());
}

#[test]
fn add_missing_fills_the_gaps_and_never_overwrites() {
    // T451 / T452 / T453
    let d = TempDir::new("add");
    fs::write(d.0.join("my own script.json"), "{}").expect("write");
    fs::write(d.0.join("Auto-clicker.json"), "{\"mine\": true}").expect("write");
    let added = add_missing(&d.0, &[]);
    assert_eq!(added.len(), NAMES.len() - 1);
    assert!(!added.iter().any(|n| n == "Auto-clicker"));
    assert_eq!(
        fs::read_to_string(d.0.join("Auto-clicker.json")).expect("read"),
        "{\"mine\": true}"
    );
    assert_eq!(
        fs::read_to_string(d.0.join("my own script.json")).expect("read"),
        "{}"
    );
    assert!(add_missing(&d.0, &[]).is_empty());
}

#[test]
fn an_unwritable_library_does_not_stop_the_app() {
    // T455: the "folder" is a file.
    let d = TempDir::new("unwritable");
    let file = d.0.join("scripts");
    fs::write(&file, "not a folder").expect("write");
    assert!(seed(&file, &[]).is_empty());
    assert!(add_missing(&file, &[]).is_empty());
}

#[test]
fn a_starter_actually_runs() {
    // T459 / T460: through the interpreter with a recording executor. Detect
    // steps find nothing, so the showcase finds no GitHub and says so.
    for (name, s) in reloaded() {
        let mut ex = FakeExecutor::new().with_budget(10_000);
        let mut log = Vec::new();
        let st = Interpreter::new(&s, &mut ex)
            .with_log(|e| log.push(e.clone()))
            .run();
        assert!(
            matches!(st, Status::Done | Status::Stopped),
            "{name}: {st:?}"
        );
        let bad: Vec<_> = log
            .iter()
            .filter(|e| matches!(e, Event::Error { .. } | Event::Abort { .. }))
            .collect();
        assert!(bad.is_empty(), "{name}: {bad:?}");
        assert!(!ex.acted.is_empty(), "{name} did nothing");
    }
}

/// Where `port` of the node named `from` leads, by name.
fn next_of(s: &Script, from: &str, port: Port) -> String {
    let id = s
        .nodes
        .iter()
        .find(|n| n.name == from)
        .map(|n| n.id.clone())
        .unwrap_or_default();
    s.wires
        .iter()
        .find(|w| w.from == id && w.port == port)
        .and_then(|w| s.node(&w.to))
        .map(|n| n.name.clone())
        .unwrap_or_default()
}

#[test]
fn starred_already_ends_after_one_read_and_one_front_check() {
    let s = star_macronaut();
    // The loop's end is told by the clock, not by reading the screen again.
    let there = s.nodes.iter().find(|n| n.name == "is GitHub there?");
    assert!(
        matches!(there.map(|n| &n.kind), Some(Kind::If(i)) if matches!(i.condition.test, Test::Var { .. }))
    );
    assert_eq!(
        next_of(&s, "is GitHub there?", Port::True),
        "already starred?"
    );
    let set_already = s
        .wires
        .iter()
        .find(|w| {
            s.node(&w.from)
                .is_some_and(|n| n.name == "already starred?")
                && w.port == Port::True
        })
        .and_then(|w| s.node(&w.to))
        .map(|n| n.id.clone())
        .unwrap_or_default();
    let after: Vec<String> = s
        .wires
        .iter()
        .filter(|w| w.from == set_already)
        .filter_map(|w| s.node(&w.to).map(|n| n.name.clone()))
        .collect();
    assert_eq!(after, ["did it make room?"]);
}

#[test]
fn a_narrow_window_is_maximised_once_and_put_back() {
    // Too narrow for the word Star: maximise, star, restore, close the tab.
    let mut page = PAGE.to_vec();
    page.push(NARROW);
    let t = tour(&[RUN], &page);
    assert_eq!(t.clicks, ["Star"]);
    assert_eq!(t.end, "thanks for becoming a stargazer");
    let keys: Vec<&str> = t.acted.iter().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "open Run",
            "type the address",
            "go",
            "make room",
            "put the window back",
            "close the tab"
        ]
    );
    assert!(t.left.iter().any(|w| w == NARROW), "{:?}", t.left);
    assert!(!t.left.iter().any(|w| w == MAXED), "{:?}", t.left);
    assert!(github_gone(&t), "{:?}", t.left);
}

#[test]
fn starred_in_a_narrow_window_is_seen_after_making_room() {
    let t = tour(&[RUN], &["Unwatch", "Fork", "Starred", NARROW]);
    assert!(t.clicks.is_empty());
    assert_eq!(t.end, "thanks for becoming a stargazer");
    assert!(t.acted.iter().any(|a| a == "put the window back"));
    assert!(!t.left.iter().any(|w| w == MAXED), "{:?}", t.left);
}

#[test]
fn a_maximised_window_without_the_word_star_is_not_resized() {
    // Nothing more to gain: no key, it says the button was not in sight.
    let t = tour(&[RUN], &["Watch", "Fork", NARROW, MAXED]);
    assert!(t.clicks.is_empty());
    assert!(!t.acted.iter().any(|a| a == "make room"));
    assert!(!t.acted.iter().any(|a| a == "put the window back"));
    assert_eq!(t.end, "no Star button in sight");
}

#[test]
fn a_skipped_starter_is_never_written() {
    let d = TempDir::new("skip");
    let written = seed(&d.0, &[STAR_MACRONAUT]);
    assert_eq!(written.len(), NAMES.len() - 1);
    assert!(!written.iter().any(|n| n == STAR_MACRONAUT));
    assert!(add_missing(&d.0, &[STAR_MACRONAUT]).is_empty());
    assert_eq!(add_missing(&d.0, &[]), [STAR_MACRONAUT]);
}
