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
                Kind::DetectText(_) => panic!("{name} reads the screen"),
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
    let mut written = seed(&d.0);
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
    assert!(seed(&d.0).is_empty());
    assert_eq!(list(&d.0), vec!["my own script"]);
}

#[test]
fn a_deleted_starter_stays_deleted() {
    // T450
    let d = TempDir::new("once");
    let mut seeded = false;
    assert_eq!(seed_once(&d.0, &mut seeded).len(), NAMES.len());
    assert!(seeded);
    for name in NAMES {
        fs::remove_file(d.0.join(format!("{name}.json"))).expect("remove");
    }
    assert!(seed_once(&d.0, &mut seeded).is_empty());
    assert!(list(&d.0).is_empty());
}

#[test]
fn add_missing_fills_the_gaps_and_never_overwrites() {
    // T451 / T452 / T453
    let d = TempDir::new("add");
    fs::write(d.0.join("my own script.json"), "{}").expect("write");
    fs::write(d.0.join("Auto-clicker.json"), "{\"mine\": true}").expect("write");
    let added = add_missing(&d.0);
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
    assert!(add_missing(&d.0).is_empty());
}

#[test]
fn an_unwritable_library_does_not_stop_the_app() {
    // T455: the "folder" is a file.
    let d = TempDir::new("unwritable");
    let file = d.0.join("scripts");
    fs::write(&file, "not a folder").expect("write");
    assert!(seed(&file).is_empty());
    assert!(add_missing(&file).is_empty());
}

#[test]
fn a_starter_actually_runs() {
    // T459 / T460: through the interpreter with a recording executor.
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

/// The retired demo as a release wrote it: `i` is 0 for 2.5.0, 1 for 2.5.1,
/// 2 for 2.5.2.
fn shipped_demo(dir: &Path, i: usize) -> PathBuf {
    let p = dir.join(format!("{RETIRED_DEMO}.json"));
    fs::write(&p, RETIRED_DEMO_SHIPPED[i]).expect("write");
    p
}

#[test]
fn an_untouched_demo_of_any_release_is_put_away_not_deleted() {
    for (i, json) in RETIRED_DEMO_SHIPPED.iter().enumerate() {
        let d = TempDir::new("retire");
        let p = shipped_demo(&d.0, i);
        let (from, to) = archive_retired_demo(&d.0).expect("moved");
        assert_eq!(from, p);
        assert!(!p.exists(), "gone from the library");
        assert_eq!(to, d.0.join(ARCHIVE_DIR).join("Star Macronaut.json"));
        assert_eq!(fs::read_to_string(&to).unwrap(), *json);
        assert!(list(&d.0).is_empty(), "the library no longer lists it");
    }
}

#[test]
fn the_same_demo_saved_in_another_layout_is_put_away_too() {
    let d = TempDir::new("retire-layout");
    let p = d.0.join(format!("{RETIRED_DEMO}.json"));
    let s: Script = serde_json::from_str(RETIRED_DEMO_SHIPPED[2]).expect("reads");
    save_atomic(&p, &s).expect("save");
    assert!(archive_retired_demo(&d.0).is_some());
}

#[test]
fn an_edited_demo_stays_where_it_is() {
    let d = TempDir::new("retire-edited");
    let p = shipped_demo(&d.0, 2);
    let (mut s, _) = load(&p).expect("reads");
    s.nodes.pop();
    save_atomic(&p, &s).expect("save");
    assert_eq!(archive_retired_demo(&d.0), None);
    assert!(p.exists());
    // A file that does not read is left alone too.
    fs::write(&p, "not json").expect("write");
    assert_eq!(archive_retired_demo(&d.0), None);
    assert!(p.exists());
}

#[test]
fn an_older_archived_demo_is_never_overwritten() {
    let d = TempDir::new("retire-twice");
    shipped_demo(&d.0, 0);
    let (_, first) = archive_retired_demo(&d.0).expect("moved");
    shipped_demo(&d.0, 1);
    let (_, second) = archive_retired_demo(&d.0).expect("moved");
    assert_ne!(first, second);
    assert_eq!(fs::read_to_string(&first).unwrap(), RETIRED_DEMO_SHIPPED[0]);
    assert_eq!(
        fs::read_to_string(&second).unwrap(),
        RETIRED_DEMO_SHIPPED[1]
    );
    // No demo: nothing to do.
    assert_eq!(archive_retired_demo(&d.0), None);
}
