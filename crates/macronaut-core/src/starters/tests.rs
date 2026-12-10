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
    // Only Star, on the project page.
    let words: Vec<(&str, &str)> = clicks
        .iter()
        .map(|d| (d.target.text.as_str(), d.target.window_title.as_str()))
        .collect();
    assert_eq!(words, [("Star", STAR_PAGE)]);
    for d in clicks {
        let t = &d.target;
        assert!(t.case_sensitive && !t.fuzzy && t.active_window);
    }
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
    // Ctrl+W on its own tab and, for a window too narrow to show the button
    // words, maximising it and putting it back. Never a key on GitHub's
    // sign-in page, where someone may be typing a password.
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
    /// The names of every step entered, in order.
    entered: Vec<String>,
    /// How many times it read the screen (each read is one OCR pass).
    reads: usize,
    /// The fixed waits it sat through, in milliseconds.
    waits_ms: f64,
    /// Things it must never do, each time it did one.
    harm: Vec<String>,
    /// The `ending` variable as last set.
    ending: Option<String>,
}

/// The pretend screen's mark for "Win+R brings the Run box to the front".
const RUN: &str = "<run box opens>";
/// The mark for "another window takes the front while the address is
/// typed".
const STEAL: &str = "<something takes the front>";
/// The mark for someone switching to another window while the page loads.
const AWAY: &str = "<you switch away while it loads>";
/// The mark for the Run box being in front.
const RUN_UP: &str = "<run box>";
/// The mark for a browser window too narrow for the word on the Star
/// button: GitHub shows a bare star.
const NARROW: &str = "<narrow window>";
/// The mark for a maximised browser window.
const MAXED: &str = "<maximised>";
/// The mark for a window wide enough for the word Star but too narrow for
/// the header's other words: Watch, Unwatch and Notifications show as bare
/// icons until the window is maximised.
const ICONS: &str = "<header icons only>";
/// The mark for a browser signed out of GitHub: clicking Star opens
/// GitHub's sign-in page instead of starring.
const SIGNED_OUT: &str = "<signed out>";
/// What GitHub's sign-in page shows.
const LOGIN: [&str; 2] = ["Sign in to GitHub", "Username or email address"];
/// The mark for someone who signs in on GitHub's sign-in page: GitHub
/// sends them back to the project page, signed in.
const SIGNS_IN: &str = "<signs in>";
/// The mark for someone who leaves the sign-in page for the project page
/// without signing in.
const COMES_BACK_SIGNED_OUT: &str = "<comes back signed out>";
/// The mark for the window in front being titled with the project page.
const FRONT: &str = "<project page in front>";
/// The mark for a window somewhere showing the project page it opened.
const PROJECT_OPENED: &str = "<project page open>";
/// The mark for the address typed being the project page's.
const TYPED_PROJECT: &str = "<typed the project address>";
/// A project page you had open before the run, in front of its own
/// window (not the window in front): the run brings it forward and uses
/// it. It shows what GitHub shows.
const OLD_PAGE: &str = "<your project page in another window>";
/// The mark for that page being the window in front.
const OLD_FRONT: &str = "<your page is in front>";
/// The mark for a browser that opens the page behind another window.
const BEHIND: &str = "<opens behind>";
/// The mark for Windows refusing to bring that page forward.
const STUCK: &str = "<will not come forward>";
/// The mark for another window taking the front between reading Star and
/// clicking it (the engine then does not click).
const SWITCH: &str = "<another window takes the front before the click>";
/// The mark for one misread: the first read of Starred misses it.
const MISREAD: &str = "<Starred misread once>";

/// The words GitHub's page buttons show; Ctrl+W takes them away.
const PAGE_WORDS: [&str; 7] = [
    "Fork",
    "Star",
    "Starred",
    "Sign in",
    "Watch",
    "Unwatch",
    "Notifications",
];

fn has(sc: &[String], w: &str) -> bool {
    sc.iter().any(|x| x == w)
}

/// Whether the pretend screen shows `text`: a narrow window hides the
/// Star button's word.
fn shows(sc: &[String], text: &str) -> bool {
    let hidden = (matches!(text, "Star" | "Starred") && has(sc, NARROW))
        || (matches!(text, "Watch" | "Unwatch" | "Notifications") && has(sc, ICONS));
    // Code sits on every page of the project once it is drawn (the tab
    // and, on the project page, the green button).
    !hidden && (has(sc, text) || (text == "Code" && has(sc, "Fork")))
}

/// Whether the window in front has a title a read bound to `title` may
/// read: the project page, or for "GitHub" any GitHub page.
fn title_ok(sc: &[String], title: &str) -> bool {
    match title {
        "" => true,
        "GitHub" => has(sc, FRONT) || has(sc, LOGIN[0]),
        _ => has(sc, FRONT),
    }
}

/// Runs the showcase on a pretend screen holding `words`. Win+R brings the
/// Run box when [`RUN`] is there; Enter in it opens GitHub's words when
/// `github` is given; clicking Star turns it into Starred; Ctrl+W takes
/// GitHub's words away.
fn tour(words: &[&str], github: &[&str]) -> Tour {
    tour_of(&showcase(), words, github)
}

fn tour_of(s: &Script, words: &[&str], github: &[&str]) -> Tour {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    let screen: Rc<RefCell<Vec<String>>> =
        Rc::new(RefCell::new(words.iter().map(|w| w.to_string()).collect()));
    let page: Vec<String> = github.iter().map(|w| w.to_string()).collect();
    let page_seen = page.clone();
    let clicked = Rc::new(RefCell::new(Vec::new()));
    let acted = Rc::new(RefCell::new(Vec::new()));
    let harm = Rc::new(RefCell::new(Vec::new()));
    let ocr = Rc::new(Cell::new(0usize));
    let misread = Rc::new(Cell::new(words.contains(&MISREAD)));
    let waited = Rc::new(Cell::new(0.0f64));
    let (seen, act_screen, act_clicked, act_log, act_harm, key_harm) = (
        screen.clone(),
        screen.clone(),
        clicked.clone(),
        acted.clone(),
        harm.clone(),
        harm.clone(),
    );
    let (ocr_sense, ocr_act, waited_act, misread_act) =
        (ocr.clone(), ocr.clone(), waited.clone(), misread.clone());
    let mut ex = FakeExecutor::new()
        .sensing(move |c, _| {
            let mut sc = seen.borrow_mut();
            Ok(match &c.test {
                Test::Text(t) => {
                    if !title_ok(&sc, &t.window_title) {
                        // The engine reads nothing in another window.
                        return Ok(false);
                    }
                    ocr_sense.set(ocr_sense.get() + 1);
                    if t.text == "Code" && has(&sc, AWAY) {
                        sc.retain(|w| w != FRONT && w != AWAY);
                        return Ok(false);
                    }
                    if t.text == "Starred" && misread.get() {
                        misread.set(false);
                        return Ok(false);
                    }
                    shows(&sc, &t.text)
                }
                Test::Window(w) if w.bring_front => {
                    // A project page is brought forward: the tab it opened,
                    // else yours; unless Windows refuses.
                    assert_eq!(w.title, STAR_PAGE);
                    if has(&sc, FRONT) {
                        return Ok(true);
                    }
                    let mine = has(&sc, PROJECT_OPENED);
                    if !(mine || has(&sc, OLD_PAGE)) || has(&sc, STUCK) {
                        return Ok(false);
                    }
                    sc.retain(|x| !PAGE_WORDS.contains(&x.as_str()));
                    sc.extend(page_seen.iter().cloned());
                    sc.push(FRONT.into());
                    if !mine {
                        sc.push(OLD_FRONT.into());
                    }
                    true
                }
                Test::Window(w) if w.anywhere => {
                    assert_eq!(w.title, STAR_PAGE, "only its own two pages");
                    has(&sc, OLD_PAGE) || has(&sc, PROJECT_OPENED)
                }
                Test::Window(w) if !w.title.is_empty() => {
                    // The long wait on the sign-in page: someone signs in
                    // (or comes back without), and GitHub sends them back.
                    let leaves = has(&sc, SIGNS_IN) || has(&sc, COMES_BACK_SIGNED_OUT);
                    if w.timeout_s >= 60.0 && has(&sc, LOGIN[0]) && leaves {
                        let signed_in = has(&sc, SIGNS_IN);
                        sc.retain(|w| {
                            !LOGIN.contains(&w.as_str())
                                && w != SIGNS_IN
                                && w != COMES_BACK_SIGNED_OUT
                        });
                        sc.push(FRONT.into());
                        if signed_in {
                            sc.retain(|w| w != SIGNED_OUT);
                            sc.extend(["Watch", "Fork", "Star"].map(String::from));
                        } else {
                            sc.extend(["Notifications", "Fork", "Star"].map(String::from));
                        }
                    }
                    has(&sc, FRONT)
                        && match w.maximized {
                            None => true,
                            Some(m) => has(&sc, MAXED) == m,
                        }
                }
                Test::Window(w) => w.program == "explorer.exe" && has(&sc, RUN_UP),
                Test::Var { .. } => unreachable!("the interpreter answers these"),
                _ => false,
            })
        })
        .acting(move |n, _| {
            let mut sc = act_screen.borrow_mut();
            match &n.kind {
                Kind::Wait(w) => {
                    waited_act.set(waited_act.get() + w.ms);
                    Ok(true)
                }
                Kind::DetectText(d) => {
                    if !title_ok(&sc, &d.target.window_title) {
                        return Ok(false);
                    }
                    ocr_act.set(ocr_act.get() + 1);
                    if d.target.text == "Starred" && misread_act.get() {
                        misread_act.set(false);
                        return Ok(false);
                    }
                    let found = shows(&sc, &d.target.text);
                    if found && d.then.click {
                        if has(&sc, SWITCH) && d.target.text == "Star" {
                            // The engine sees another window in front by
                            // the click, and does not click.
                            sc.retain(|w| w != SWITCH && w != FRONT);
                            sc.retain(|w| !PAGE_WORDS.contains(&w.as_str()));
                            return Ok(false);
                        }
                        if has(&sc, "Starred") {
                            act_harm
                                .borrow_mut()
                                .push("clicked on a starred page".into());
                        }
                        if !has(&sc, FRONT) {
                            act_harm
                                .borrow_mut()
                                .push("clicked outside the page it opened".into());
                        }
                        act_clicked.borrow_mut().push(d.target.text.clone());
                        if d.target.text == "Star" && has(&sc, SIGNED_OUT) {
                            // Signed out: the click opens the sign-in page.
                            let gone: Vec<String> = page.clone();
                            sc.retain(|w| (!gone.contains(w) || w.starts_with('<')) && w != FRONT);
                            sc.extend(LOGIN.iter().map(|w| w.to_string()));
                        } else if d.target.text == "Star" {
                            sc.retain(|w| w != "Star");
                            sc.push("Starred".into());
                        }
                    }
                    Ok(found)
                }
                Kind::Type(t) => {
                    act_log.borrow_mut().push(n.name.clone());
                    if t.text == STAR_URL {
                        sc.push(TYPED_PROJECT.into());
                    }
                    if !has(&sc, RUN_UP) {
                        key_harm
                            .borrow_mut()
                            .push("typed outside the Run box".into());
                    }
                    if has(&sc, STEAL) {
                        sc.retain(|w| w != RUN_UP);
                    }
                    Ok(true)
                }
                Kind::Key(k) => {
                    act_log.borrow_mut().push(n.name.clone());
                    let keys: Vec<&str> = k.keys.iter().map(String::as_str).collect();
                    if !matches!(keys.as_slice(), ["win", "r"] | ["enter"]) && !has(&sc, FRONT) {
                        key_harm
                            .borrow_mut()
                            .push(format!("{keys:?} outside the project page"));
                    }
                    match keys.as_slice() {
                        ["win", "r"] if has(&sc, RUN) => sc.push(RUN_UP.into()),
                        ["enter"] if !has(&sc, RUN_UP) => {
                            key_harm
                                .borrow_mut()
                                .push("Enter outside the Run box".into());
                        }
                        ["enter"] => {
                            sc.retain(|w| w != RUN_UP);
                            assert!(has(&sc, TYPED_PROJECT), "only its address");
                            sc.retain(|w| w != TYPED_PROJECT);
                            if page.is_empty() {
                            } else if has(&sc, BEHIND) {
                                sc.push(PROJECT_OPENED.into());
                            } else {
                                // Its tab in front: yours, if any, is
                                // behind it now.
                                sc.retain(|w| {
                                    !PAGE_WORDS.contains(&w.as_str())
                                        && w != FRONT
                                        && w != OLD_FRONT
                                });
                                sc.extend(page.iter().cloned());
                                sc.extend([FRONT, PROJECT_OPENED].map(String::from));
                            }
                        }
                        ["win", "up"] => {
                            // Remember which narrow kind it was, to put back.
                            let was = if has(&sc, ICONS) { ICONS } else { NARROW };
                            sc.retain(|w| w != NARROW && w != ICONS);
                            sc.push(MAXED.into());
                            sc.push(format!("<was {was}>"));
                        }
                        ["win", "down"] => {
                            let was = if has(&sc, &format!("<was {ICONS}>")) {
                                ICONS
                            } else {
                                NARROW
                            };
                            sc.retain(|w| w != MAXED && !w.starts_with("<was "));
                            sc.push(was.into());
                        }
                        ["ctrl", "w"] => {
                            if has(&sc, OLD_FRONT) {
                                key_harm.borrow_mut().push("closed your page".into());
                            }
                            sc.retain(|w| {
                                !PAGE_WORDS.contains(&w.as_str())
                                    && w != FRONT
                                    && w != PROJECT_OPENED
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
    let mut entered = Vec::new();
    let mut ending = None;
    let st = Interpreter::new(s, &mut ex)
        .with_log(|e| match e {
            Event::NodeEnter { id, .. } => {
                last = id.clone();
                entered.push(s.node(id).map(|n| n.name.clone()).unwrap_or_default());
            }
            Event::SetVar { name, value } if name == "ending" => {
                ending = Some(value.to_string());
            }
            _ => {}
        })
        .run();
    assert_eq!(st, Status::Done);
    let end_node = s.node(&last);
    assert!(
        end_node.is_some_and(|n| matches!(n.kind, Kind::End) && !n.name.is_empty()),
        "it stopped at {last}, not at a named End"
    );
    let end = end_node.map(|n| n.name.clone()).unwrap_or_default();
    let (clicks, acted) = (clicked.borrow().clone(), acted.borrow().clone());
    let left = screen.borrow().clone();
    let harm = harm.borrow().clone();
    Tour {
        clicks,
        acted,
        end,
        left,
        entered,
        reads: ocr.get(),
        waits_ms: waited.get(),
        harm,
        ending,
    }
}

/// The cost of the common runs, for the report: steps, screen reads and
/// fixed waits. `cargo test -p macronaut-core measure_showcase -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn measure_showcase() {
    for (what, words, page) in [
        ("signed in, stars", vec![RUN], PAGE.to_vec()),
        (
            "starred already",
            vec![RUN],
            vec!["Unwatch", "Fork", "Starred"],
        ),
        (
            "narrow window",
            vec![RUN],
            vec!["Watch", "Fork", "Star", NARROW],
        ),
        (
            "signed out, signs in",
            vec![RUN],
            vec!["Notifications", "Fork", "Star", MAXED, SIGNED_OUT, SIGNS_IN],
        ),
    ] {
        let t = tour(&words, &page);
        println!(
            "{what}: {} steps, {} reads, {} ms fixed waits -> {}",
            t.entered.len(),
            t.reads,
            t.waits_ms,
            t.end
        );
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
fn signed_out_it_opens_the_sign_in_page_and_waits_for_the_user() {
    // Signed out is not a dead end: the Star click opens GitHub's sign-in
    // page, which sends you back after signing in. Nobody signs in here:
    // after the wait it asks to sign in, and the sign-in page stays open,
    // with no key sent to it (someone may be typing a password).
    let t = tour(
        &[RUN],
        &["Notifications", "Fork", "Star", "Sign in", SIGNED_OUT],
    );
    assert_eq!(t.clicks, ["Star"]);
    assert_eq!(
        t.end,
        "you are not signed in to GitHub: sign in, then run me again"
    );
    assert!(t.entered.iter().any(|n| n == SIGN_IN_WAIT));
    assert_eq!(t.acted, ["open Run", "type the address", "go"]);
    assert!(t.left.iter().any(|w| w == LOGIN[0]), "{:?}", t.left);
}

#[test]
fn the_wait_for_a_sign_in_lasts_five_minutes() {
    // One title wait, ten times a second: back on the page, it goes on at
    // once, with no read of the screen while someone types a password.
    let s = showcase();
    let wait = s
        .nodes
        .iter()
        .find(|n| n.name == SIGN_IN_WAIT)
        .expect("the wait");
    let Kind::If(i) = &wait.kind else {
        panic!("the wait is an If")
    };
    let Test::Window(w) = &i.condition.test else {
        panic!("the wait looks at the window in front")
    };
    assert_eq!(w.title, STAR_PAGE);
    assert!(!w.anywhere);
    assert_eq!(w.timeout_s, 300.0);
}

#[test]
fn signed_in_after_a_wait_it_stars_and_closes_the_tab() {
    let t = tour(
        &[RUN],
        &["Notifications", "Fork", "Star", MAXED, SIGNED_OUT, SIGNS_IN],
    );
    assert_eq!(t.clicks, ["Star", "Star"]);
    assert_eq!(t.end, "thanks for becoming a stargazer");
    assert_eq!(t.acted.last().map(String::as_str), Some("close the tab"));
    assert!(github_gone(&t), "{:?}", t.left);
    // The note is up only while it waits.
    let on = t.entered.iter().position(|n| n == SIGN_IN_WAIT).unwrap();
    let off = t.entered.iter().position(|n| n == SIGN_IN_BACK).unwrap();
    assert!(on < off);
}

#[test]
fn back_on_the_page_still_signed_out_it_waits_only_once() {
    let t = tour(
        &[RUN],
        &[
            "Notifications",
            "Fork",
            "Star",
            MAXED,
            SIGNED_OUT,
            COMES_BACK_SIGNED_OUT,
        ],
    );
    assert_eq!(t.clicks, ["Star", "Star"]);
    assert_eq!(
        t.end,
        "you are not signed in to GitHub: sign in, then run me again"
    );
    let first = t.entered.iter().position(|n| n == SIGN_IN_WAIT).unwrap();
    let back = t.entered.iter().position(|n| n == SIGN_IN_BACK).unwrap();
    assert!(
        !t.entered[back..].iter().any(|n| n == SIGN_IN_WAIT),
        "a second wait after {first}: {:?}",
        t.entered
    );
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
fn it_never_waits_on_fork_which_github_greys_out_for_the_owner() {
    // The maintainer's trial, 9 Dec: on his own project Fork is greyed out, and
    // the reader misses it. The page is known by Code instead.
    let s = showcase();
    for n in &s.nodes {
        let text = match &n.kind {
            Kind::If(i) => match &i.condition.test {
                Test::Text(t) => t.text.as_str(),
                _ => continue,
            },
            Kind::DetectText(d) => d.target.text.as_str(),
            _ => continue,
        };
        assert_ne!(text, "Fork", "{}", n.name);
    }
}

#[test]
fn it_brings_the_page_forward_by_its_title() {
    let s = showcase();
    for name in ["your page in front?", "page in front?"] {
        let Kind::If(i) = &named(&s, name).kind else {
            panic!("{name}");
        };
        let Test::Window(w) = &i.condition.test else {
            panic!("{name}");
        };
        assert!(
            w.anywhere && w.bring_front && w.title == STAR_PAGE,
            "{name}"
        );
    }
}

#[test]
fn switching_away_while_it_loads_says_so() {
    // The maintainer's trial, 8 Dec: he went to another window while the page
    // loaded, and it said "did not load". It lost the front, and says that.
    let t = tour(&[RUN, AWAY], &PAGE);
    assert_eq!(t.end, "the GitHub page lost the front");
    assert!(t.clicks.is_empty());
    assert!(
        !t.acted.iter().any(|a| a == "close the tab"),
        "{:?}",
        t.acted
    );
}

#[test]
fn the_showcase_says_what_went_wrong() {
    let t = tour(&[RUN], &[]);
    assert_eq!(t.end, "GitHub did not open");
    // The title shows, but not the page (GitHub changed, or it is slow).
    let t = tour(&[RUN], &["<a page without its buttons>"]);
    assert_eq!(t.end, "the GitHub page did not load");
    assert!(t.clicks.is_empty());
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

#[test]
fn starred_already_ends_after_two_reads_and_no_key() {
    // The title says the project page is in front (no read); Fork that it
    // is drawn, Starred that it is starred: two reads, and the tab is closed.
    let t = tour(&[RUN], &["Unwatch", "Fork", "Starred"]);
    assert_eq!(t.reads, 2, "{:?}", t.entered);
    assert_eq!(t.ending.as_deref(), Some("already"));
    assert_eq!(
        t.acted,
        ["open Run", "type the address", "go", "close the tab"]
    );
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

#[test]
fn the_poznan_run_signed_out_with_header_icons_now_asks_to_sign_in() {
    // Sentry 166180099 (2.5.0): Fork was read, but Starred, Watch, Unwatch
    // and Notifications were not (a window narrow enough for GitHub to draw
    // its header buttons as icons), so it clicked Star while signed out.
    // Now it makes room first, reads Notifications, opens the sign-in page
    // and waits; nobody signs in, so it asks to sign in.
    let t = tour(
        &[RUN],
        &["Notifications", "Fork", "Star", ICONS, SIGNED_OUT],
    );
    assert_eq!(t.clicks, ["Star"]);
    assert_eq!(
        t.end,
        "you are not signed in to GitHub: sign in, then run me again"
    );
    let keys: Vec<&str> = t.acted.iter().map(String::as_str).collect();
    assert_eq!(keys, ["open Run", "type the address", "go", "make room"]);
    assert!(t.entered.iter().any(|n| n == SIGN_IN_WAIT));
    assert!(t.left.iter().any(|w| w == LOGIN[0]), "{:?}", t.left);
}

#[test]
fn the_poznan_log_exactly_ends_on_sign_in_not_on_a_missing_star() {
    // The same run where making room changes nothing (the window is
    // maximised already): it clicks Star, GitHub opens its sign-in page and
    // Fork is gone. That is "sign in", never "the star did not show": it
    // waits on the sign-in page, then asks to sign in and leaves it open.
    let t = tour(
        &[RUN],
        &["Notifications", "Fork", "Star", ICONS, MAXED, SIGNED_OUT],
    );
    assert_eq!(t.clicks, ["Star"]);
    assert_eq!(
        t.end,
        "you are not signed in to GitHub: sign in, then run me again"
    );
    assert_eq!(t.acted, ["open Run", "type the address", "go"]);
    assert!(t.entered.iter().any(|n| n == SIGN_IN_WAIT));
    assert!(t.left.iter().any(|w| w == LOGIN[0]), "{:?}", t.left);
}

#[test]
fn the_poznan_user_signing_in_gets_the_star() {
    let t = tour(
        &[RUN],
        &[
            "Notifications",
            "Fork",
            "Star",
            ICONS,
            MAXED,
            SIGNED_OUT,
            SIGNS_IN,
        ],
    );
    assert_eq!(t.clicks, ["Star", "Star"]);
    assert_eq!(t.end, "thanks for becoming a stargazer");
    assert!(github_gone(&t), "{:?}", t.left);
}

#[test]
fn header_icons_alone_make_room_once_then_star() {
    // Signed in, but Watch shows as an icon: make room, read Watch, star.
    let t = tour(&[RUN], &["Watch", "Fork", "Star", ICONS]);
    assert_eq!(t.clicks, ["Star"]);
    assert_eq!(t.end, "thanks for becoming a stargazer");
    assert_eq!(t.acted.iter().filter(|a| *a == "make room").count(), 1);
    assert!(t.acted.iter().any(|a| a == "put the window back"));
    assert!(github_gone(&t), "{:?}", t.left);
}

/// The library file of the showcase.
fn star_file(dir: &Path) -> PathBuf {
    dir.join(format!("{STAR_MACRONAUT}.json"))
}

fn built_star() -> Script {
    all()
        .into_iter()
        .find(|(n, _)| *n == STAR_MACRONAUT)
        .map(|(_, s)| s)
        .unwrap()
}

#[test]
fn the_shipped_2_5_0_showcase_is_not_the_current_one() {
    let old: Script = serde_json::from_str(STAR_2_5_0).unwrap();
    assert_ne!(old, built_star());
}

#[test]
fn an_untouched_2_5_0_showcase_is_replaced_by_the_current_one() {
    let d = TempDir::new("refresh-untouched");
    fs::write(star_file(&d.0), STAR_2_5_0).unwrap();
    assert!(refresh_star(&d.0));
    let (now, _) = load(&star_file(&d.0)).unwrap();
    assert_eq!(now, built_star());
    // Once current, nothing more to do.
    assert!(!refresh_star(&d.0));
}

#[test]
fn an_untouched_copy_saved_in_another_layout_is_replaced_too() {
    // The same flow written compactly (or with Windows line ends) is still
    // untouched: the comparison is of the script, not of the bytes.
    let d = TempDir::new("refresh-layout");
    let v: serde_json::Value = serde_json::from_str(STAR_2_5_0).unwrap();
    fs::write(star_file(&d.0), serde_json::to_string(&v).unwrap()).unwrap();
    assert!(refresh_star(&d.0));
    assert_eq!(load(&star_file(&d.0)).unwrap().0, built_star());
}

#[test]
fn an_edited_showcase_stays_as_it_is() {
    let d = TempDir::new("refresh-edited");
    let edited = STAR_2_5_0.replacen("\"click Star\"", "\"click my Star\"", 1);
    assert_ne!(edited, STAR_2_5_0, "the edit must land");
    fs::write(star_file(&d.0), &edited).unwrap();
    assert!(!refresh_star(&d.0));
    assert_eq!(fs::read_to_string(star_file(&d.0)).unwrap(), edited);
}

#[test]
fn a_missing_showcase_stays_missing() {
    let d = TempDir::new("refresh-missing");
    assert!(!refresh_star(&d.0));
    assert!(!star_file(&d.0).exists());
}

#[test]
fn a_broken_showcase_file_stays_as_it_is() {
    let d = TempDir::new("refresh-broken");
    fs::write(star_file(&d.0), "{ not json").unwrap();
    assert!(!refresh_star(&d.0));
    assert_eq!(fs::read_to_string(star_file(&d.0)).unwrap(), "{ not json");
}

/// The node of the showcase named `name`.
fn named<'a>(s: &'a Script, name: &str) -> &'a Node {
    s.nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap_or_else(|| panic!("no step {name}"))
}

#[test]
fn starring_now_sleeps_no_fixed_time() {
    // The maintainer, 8 Dec 2026: faster. After the click, "did it take?" waits
    // for Starred by itself: a fixed beat before it only adds a second.
    let s = showcase();
    let t = tour(&[RUN], &PAGE);
    assert_eq!(t.end, "thanks for becoming a stargazer");
    let sleeps: Vec<&String> = t
        .entered
        .iter()
        .filter(|name| {
            s.nodes
                .iter()
                .any(|n| &n.name == *name && matches!(n.kind, Kind::Wait(_)))
        })
        .collect();
    assert!(sleeps.is_empty(), "{sleeps:?}");
}

#[test]
fn a_page_that_is_not_starred_costs_one_short_read() {
    // Every new user's page answers "no" here, after the whole time-out:
    // GitHub is already there (Fork was read), so one read is enough, with
    // no time-out at all (0 looks once). A miss is caught by the second
    // read right before the click.
    let s = showcase();
    let Kind::If(i) = &named(&s, "already starred?").kind else {
        panic!("an If");
    };
    let Test::Text(t) = &i.condition.test else {
        panic!("a text test");
    };
    assert_eq!(t.text, "Starred");
    assert_eq!(t.timeout_s, 0.0);
}

#[test]
fn the_address_is_typed_quickly_into_the_run_box() {
    // The Run box is a plain Windows field: it takes 100 characters a
    // second, three times the safe pace that games need.
    let s = showcase();
    let Kind::Type(t) = &named(&s, "type the address").kind else {
        panic!("a Type step");
    };
    assert_eq!(t.text, STAR_URL);
    assert!(t.speed_cps >= 100.0, "{}", t.speed_cps);
}

#[test]
fn with_no_project_page_open_it_goes_straight_to_it() {
    // The maintainer, 8 Dec: "why its taking so long and pressing unneeded
    // things". With no project page open, it opens one and goes straight
    // to Star.
    let t = tour(&[RUN], &PAGE);
    assert_eq!(t.clicks, ["Star"]);
    assert!(t.harm.is_empty(), "{:?}", t.harm);
    assert_eq!(t.acted[..3], ["open Run", "type the address", "go"]);
    assert_eq!(t.end, "thanks for becoming a stargazer");
}

// ── The page it reads and clicks is the one it opened ──────────────────

#[test]
fn a_project_page_you_have_open_is_used_as_it_is() {
    // The maintainer, 10 Dec: with the page open, it should use that page. It
    // brings it forward and stars there: no Win+R, no detour, and your tab
    // stays open.
    let t = tour(&[RUN, OLD_PAGE], &PAGE);
    assert_eq!(t.clicks, ["Star"]);
    assert!(t.acted.is_empty(), "{:?}", t.acted);
    assert!(t.harm.is_empty(), "{:?}", t.harm);
    assert_eq!(t.end, "thanks for becoming a stargazer");
    assert!(t.left.iter().any(|w| w == "Starred"), "{:?}", t.left);
    // Starred already there: thanks, no click.
    let t = tour(&[RUN, OLD_PAGE], &["Unwatch", "Fork", "Starred"]);
    assert!(t.clicks.is_empty() && t.acted.is_empty(), "{t:?}");
    assert_eq!(t.end, "thanks for becoming a stargazer");
}

#[test]
fn a_page_of_yours_that_will_not_come_forward_makes_it_open_one() {
    let t = tour(&[RUN, OLD_PAGE, STUCK], &PAGE);
    assert_eq!(t.clicks, ["Star"]);
    assert!(t.harm.is_empty(), "{:?}", t.harm);
    assert_eq!(t.acted[..3], ["open Run", "type the address", "go"]);
    assert_eq!(t.end, "thanks for becoming a stargazer");
}

#[test]
fn it_types_only_the_project_address() {
    let s = showcase();
    let typed: Vec<&str> = s
        .nodes
        .iter()
        .filter_map(|n| match &n.kind {
            Kind::Type(t) => Some(t.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(typed, [STAR_URL]);
    // The page title a read is bound to, as GitHub writes it.
    let t = |title: &str, name: &str| crate::script::title_names(title, name);
    let root = "gtjevptje/Macronaut: Free and open-source auto clicker - Opera";
    let sg = "Stargazers · gtjevptje/Macronaut - Google Chrome";
    assert!(t(root, STAR_PAGE) && !t(sg, STAR_PAGE));
    // A loading tab shows its address: not the page yet.
    assert!(!t("github.com/gtjevptje/Macronaut - Opera", STAR_PAGE));
}

#[test]
fn a_page_that_opens_behind_another_window_is_brought_forward() {
    // The maintainer's trial, 9 Dec: the browser came forward only once he
    // clicked. The run brings the page it opened forward itself.
    let t = tour(&[RUN, BEHIND], &PAGE);
    assert_eq!(t.clicks, ["Star"]);
    assert!(t.harm.is_empty(), "{:?}", t.harm);
    assert_eq!(t.end, "thanks for becoming a stargazer");
}

#[test]
fn a_page_that_will_not_come_forward_gets_no_key_and_no_click() {
    let t = tour(&[RUN, BEHIND, STUCK], &PAGE);
    assert!(t.clicks.is_empty());
    assert!(t.harm.is_empty(), "{:?}", t.harm);
    assert_eq!(t.acted, ["open Run", "type the address", "go"]);
    assert_eq!(t.end, "GitHub opened behind another window");
}

#[test]
fn a_window_that_takes_the_front_before_the_click_gets_no_click_and_no_key() {
    let t = tour(&[RUN, SWITCH], &PAGE);
    assert!(t.clicks.is_empty());
    assert!(t.harm.is_empty(), "{:?}", t.harm);
    assert_eq!(t.acted, ["open Run", "type the address", "go"]);
    assert_eq!(t.end, "the GitHub page lost the front");
}

#[test]
fn one_misread_of_starred_never_becomes_a_click() {
    // The first read misses Starred (a misread, a page half drawn); the
    // second, right before the click, sees it: no click.
    let t = tour(&[RUN, MISREAD], &["Unwatch", "Fork", "Starred"]);
    assert!(t.clicks.is_empty());
    assert_eq!(t.ending.as_deref(), Some("already"));
    assert_eq!(t.end, "thanks for becoming a stargazer");
}

#[test]
fn right_before_the_click_it_reads_starred_once_more() {
    let s = showcase();
    let click = s
        .nodes
        .iter()
        .find(|n| matches!(&n.kind, Kind::DetectText(d) if d.then.click && d.target.text == "Star"))
        .expect("the click");
    let from = before(&s, &click.id);
    assert!(!from.is_empty());
    for (n, port) in from {
        assert_eq!(port, Port::False, "{}", n.name);
        assert!(
            matches!(&n.kind, Kind::If(i) if matches!(&i.condition.test, Test::Text(t) if t.text == "Starred")),
            "{} comes right before the click",
            n.name
        );
    }
}

#[test]
fn every_read_is_bound_to_the_page_it_opened() {
    // The sign-in page is GitHub's own and has its own title; every other
    // read needs the project page in front.
    let s = showcase();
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
            assert!(t.active_window, "{}", n.name);
            let want = if LOGIN.contains(&t.text.as_str()) {
                "GitHub"
            } else {
                STAR_PAGE
            };
            assert_eq!(t.window_title, want, "{}", n.name);
        }
    }
    assert!(crate::script::title_names(
        "GitHub - gtjevptje/Macronaut: Free auto clicker - Google Chrome",
        STAR_PAGE
    ));
}

// ── Nothing can hang; every way ends named ────────────────────────────

#[test]
fn every_wait_of_the_showcase_has_an_end() {
    // A Detect step with no time-out waits for ever, a loop without a
    // count too; every wait here is bounded, the longest the sign-in.
    let s = showcase();
    let bounded = |t: f64, n: &Node| {
        assert!(
            t.is_finite() && (0.0..=300.0).contains(&t),
            "{}: {t}",
            n.name
        );
    };
    for n in &s.nodes {
        match &n.kind {
            Kind::DetectText(d) => {
                assert!(d.target.timeout_s > 0.0, "{} waits for ever", n.name);
                bounded(d.target.timeout_s, n);
            }
            Kind::If(i) => match &i.condition.test {
                Test::Text(t) => bounded(t.timeout_s, n),
                Test::Window(w) => bounded(w.timeout_s, n),
                _ => {}
            },
            Kind::Loop(l) => assert!(l.max_iters > 0, "{} loops for ever", n.name),
            Kind::Wait(w) => assert!(w.ms <= 1000.0, "{}: {} ms", n.name, w.ms),
            Kind::AutoClick(_) => panic!("{} clicks blindly", n.name),
            _ => {}
        }
    }
}

#[test]
fn every_screen_it_can_meet_ends_named_and_does_no_harm() {
    // Every mix of what the screen and GitHub can show: it always stops at
    // a named End, clicks only the word Star, never on a starred page or
    // outside the page it opened, and sends no key where it must not.
    let marks = [
        RUN, STEAL, OLD_PAGE, BEHIND, STUCK, SWITCH, MISREAD, NARROW, MAXED, ICONS,
    ];
    let pages: [&[&str]; 7] = [
        &[],
        &["<no buttons>"],
        &PAGE,
        &["Unwatch", "Fork", "Starred"],
        &["Notifications", "Fork", "Star", SIGNED_OUT],
        &["Notifications", "Fork", "Star", SIGNED_OUT, SIGNS_IN],
        &["Fork"],
    ];
    let mut runs = 0;
    for bits in 0u32..(1 << marks.len()) {
        let words: Vec<&str> = marks
            .iter()
            .enumerate()
            .filter(|(i, _)| bits & (1 << i) != 0)
            .map(|(_, m)| *m)
            .collect();
        for page in pages {
            let t = tour(&words, page);
            assert!(t.harm.is_empty(), "{words:?} {page:?}: {:?}", t.harm);
            assert!(t.clicks.iter().all(|c| c == "Star"), "{:?}", t.clicks);
            let stars = t.clicks.iter().filter(|c| *c == "Star").count();
            assert!(stars <= 2, "{words:?} {page:?}: {:?}", t.clicks);
            if page.contains(&"Starred") {
                assert!(!t.clicks.iter().any(|c| c == "Star"), "{words:?} {page:?}");
            }
            runs += 1;
        }
    }
    assert_eq!(runs, 1024 * 7);
}

// ── Quick ─────────────────────────────────────────────────────────────

#[test]
fn the_common_runs_cost_a_handful_of_reads_and_no_fixed_wait() {
    // Measured before (2.5.1): 6 reads to star, 3 when starred already,
    // 11 and 1 s of fixed waits in a narrow window, 16 and 3.5 s signed
    // out. Waiting for GitHub is a title wait now: no read until it is
    // there. With your page open, the same reads and no keys.
    let t = tour(&[RUN], &PAGE);
    assert_eq!((t.reads, t.waits_ms), (6, 0.0), "{:?}", t.entered);
    let t = tour(&[RUN, OLD_PAGE], &PAGE);
    assert_eq!((t.reads, t.waits_ms), (6, 0.0), "{:?}", t.entered);
    let t = tour(&[RUN], &["Watch", "Fork", "Star", NARROW]);
    assert!(
        t.reads <= 11 && t.waits_ms <= 300.0,
        "{} {}",
        t.reads,
        t.waits_ms
    );
    let t = tour(
        &[RUN],
        &["Notifications", "Fork", "Star", MAXED, SIGNED_OUT, SIGNS_IN],
    );
    assert!(
        t.reads <= 16 && t.waits_ms == 0.0,
        "{} {}",
        t.reads,
        t.waits_ms
    );
}

#[test]
fn the_glide_to_star_is_short() {
    let s = showcase();
    for n in &s.nodes {
        if let Kind::DetectText(d) = &n.kind
            && d.then.click
        {
            assert!(d.common.gap_ms <= 300.0, "{}", d.common.gap_ms);
        }
    }
}

#[test]
fn an_untouched_2_5_1_showcase_is_replaced_by_the_current_one() {
    let d = TempDir::new("refresh251");
    fs::write(star_file(&d.0), STAR_2_5_1).unwrap();
    assert!(refresh_star(&d.0));
    let (now, _) = load(&star_file(&d.0)).unwrap();
    assert_eq!(now, built_star());
}
