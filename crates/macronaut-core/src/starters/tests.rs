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

/// A 2.x starter as the 2.x app wrote it, then converted the way a 2.5
/// copy's first start does.
fn converted_old_starter(dir: &Path, name: &str, json: &str) -> PathBuf {
    let p = dir.join(format!("{name}.json"));
    fs::write(&p, json).expect("write");
    let report = crate::library::convert_folder(dir, &dir.join("originals"), 1.0);
    assert!(report.failed.is_empty(), "{name}: {:?}", report.failed);
    p
}

#[test]
fn every_star_macronaut_is_put_away_edited_or_not() {
    for (i, json) in RETIRED_DEMO_SHIPPED.iter().enumerate() {
        let d = TempDir::new("retire");
        let p = shipped_demo(&d.0, i);
        let moved = retire_old_starters(&d.0, None);
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].0, p);
        assert!(!p.exists(), "gone from the library");
        assert_eq!(
            moved[0].1,
            d.0.join(ARCHIVE_DIR).join("Star Macronaut.json")
        );
        assert_eq!(fs::read_to_string(&moved[0].1).unwrap(), *json);
        assert!(list(&d.0).is_empty(), "the library no longer lists it");
    }
    // Edited, and even one that no longer reads: it goes all the same.
    let d = TempDir::new("retire-edited");
    let p = shipped_demo(&d.0, 2);
    let (mut s, _) = load(&p).expect("reads");
    s.nodes.pop();
    save_atomic(&p, &s).expect("save");
    assert_eq!(retire_old_starters(&d.0, None).len(), 1);
    assert!(!p.exists());
    fs::write(&p, "not json").expect("write");
    assert_eq!(retire_old_starters(&d.0, None).len(), 1);
    assert!(!p.exists());
    assert_eq!(fs::read_dir(d.0.join(ARCHIVE_DIR)).unwrap().count(), 2);
}

#[test]
fn every_unedited_2x_starter_is_put_away() {
    for (name, json) in OLD_STARTERS {
        let d = TempDir::new("retire-2x");
        let p = converted_old_starter(&d.0, name, json);
        let moved = retire_old_starters(&d.0, None);
        assert_eq!(moved.len(), 1, "{name}");
        assert!(!p.exists());
        assert!(moved[0].1.starts_with(d.0.join(ARCHIVE_DIR)));
    }
}

#[test]
fn an_edited_2x_starter_stays() {
    for (name, json) in OLD_STARTERS {
        let d = TempDir::new("retire-2x-edited");
        let p = converted_old_starter(&d.0, name, json);
        let (mut s, _) = load(&p).expect("reads");
        s.nodes.pop();
        save_atomic(&p, &s).expect("save");
        assert!(retire_old_starters(&d.0, None).is_empty(), "{name}");
        assert!(p.exists());
    }
}

#[test]
fn the_current_starters_and_own_scripts_are_never_put_away() {
    let d = TempDir::new("retire-keep");
    seed(&d.0);
    let mut mine = Script::blank();
    mine.add(
        Kind::Wait(Wait {
            ms: 300.0,
            ..Default::default()
        }),
        200.0,
        0.0,
    );
    save_atomic(&d.0.join("Mine.json"), &mine).expect("save");
    let before = list(&d.0);
    assert!(retire_old_starters(&d.0, None).is_empty());
    assert_eq!(list(&d.0), before);
}

#[test]
fn an_older_archived_copy_is_never_overwritten() {
    let d = TempDir::new("retire-twice");
    shipped_demo(&d.0, 0);
    let first = retire_old_starters(&d.0, None).remove(0).1;
    shipped_demo(&d.0, 1);
    let second = retire_old_starters(&d.0, None).remove(0).1;
    assert_ne!(first, second);
    assert_eq!(fs::read_to_string(&first).unwrap(), RETIRED_DEMO_SHIPPED[0]);
    assert_eq!(
        fs::read_to_string(&second).unwrap(),
        RETIRED_DEMO_SHIPPED[1]
    );
    // Nothing left: nothing to do.
    assert!(retire_old_starters(&d.0, None).is_empty());
}

#[test]
fn a_converted_2x_starter_counts_as_unedited_by_its_original() {
    for (name, json) in OLD_STARTERS {
        let d = TempDir::new("retire-original");
        let originals = d.0.join("originals");
        let p = converted_old_starter(&d.0, name, json);
        // Today's converter would make something else of it (drift): only
        // the original and the times say it is untouched.
        let (mut s, _) = load(&p).expect("reads");
        s.nodes.pop();
        save_atomic(&p, &s).expect("save");
        assert!(retire_old_starters(&d.0, None).is_empty(), "{name}");
        assert_eq!(
            retire_old_starters(&d.0, Some(&originals)).len(),
            1,
            "{name}"
        );
        assert!(!p.exists());
    }
}

#[test]
fn a_converted_starter_saved_later_or_with_another_original_stays() {
    let (name, json) = OLD_STARTERS[0];
    // Saved again long after the conversion.
    let d = TempDir::new("retire-original-late");
    let originals = d.0.join("originals");
    let p = converted_old_starter(&d.0, name, json);
    let (mut s, _) = load(&p).expect("reads");
    s.nodes.pop();
    save_atomic(&p, &s).expect("save");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&p)
        .and_then(|f| f.set_modified(later))
        .expect("touch");
    assert!(retire_old_starters(&d.0, Some(&originals)).is_empty());
    // An original that is not a 2.x starter.
    let d = TempDir::new("retire-original-own");
    let originals = d.0.join("originals");
    let own = json.replace("Ten clicks a second", "Five clicks a second");
    assert_ne!(own, json);
    let p = converted_old_starter(&d.0, name, &own);
    assert!(retire_old_starters(&d.0, Some(&originals)).is_empty());
    assert!(p.exists());
}

/// The 2.x starters kept only as digests, read from the private
/// repository's `private/fixtures/2x/` (absent from the public tree, where
/// this test has nothing to check). File for each entry of
/// `OLD_STARTERS_HASHED`, in order.
fn hashed_fixtures() -> Option<Vec<(&'static str, String)>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../private/fixtures/2x");
    let files = [
        "example-watch-the-screen-pro-1.json",
        "example-watch-the-screen-1.json",
        "example-watch-the-screen-2.json",
    ];
    let mut out = Vec::new();
    for ((name, _, _), file) in OLD_STARTERS_HASHED.iter().zip(files) {
        out.push((*name, fs::read_to_string(dir.join(file)).ok()?));
    }
    Some(out)
}

#[test]
fn the_hashed_2x_starters_match_their_digests() {
    for (name, text, script) in OLD_STARTERS_HASHED {
        assert_eq!(text.len(), 64, "{name}");
        assert_eq!(script.len(), 64, "{name}");
        assert!(
            text.bytes()
                .chain(script.bytes())
                .all(|b| b.is_ascii_hexdigit())
        );
    }
    let Some(fixtures) = hashed_fixtures() else {
        return;
    };
    for ((name, json), (_, text, script)) in fixtures.iter().zip(OLD_STARTERS_HASHED) {
        assert_eq!(text_digest(json), text, "{name}: text");
        let (s, _) = crate::convert::load_any(json, name).expect("reads");
        assert_eq!(script_digest(&s), script, "{name}: script");
    }
}

#[test]
fn an_unedited_hashed_2x_starter_is_put_away_and_an_edited_one_stays() {
    let Some(fixtures) = hashed_fixtures() else {
        return;
    };
    for (name, json) in fixtures {
        let d = TempDir::new("retire-hashed");
        let p = converted_old_starter(&d.0, name, &json);
        assert_eq!(retire_old_starters(&d.0, None).len(), 1, "{name}");
        assert!(!p.exists());

        let d = TempDir::new("retire-hashed-edited");
        let p = converted_old_starter(&d.0, name, &json);
        let (mut s, _) = load(&p).expect("reads");
        s.nodes.pop();
        save_atomic(&p, &s).expect("save");
        assert!(retire_old_starters(&d.0, None).is_empty(), "{name}");
        // Still put away by its 2.x original, written by the converter.
        assert_eq!(
            retire_old_starters(&d.0, Some(&d.0.join("originals"))).len(),
            1,
            "{name}"
        );
    }
}

#[test]
fn script_digest_ignores_the_order_of_free_form_keys() {
    let mut a = Script::default();
    a.meta.insert("x".into(), 1.into());
    a.meta.insert("y".into(), 2.into());
    let mut b = Script::default();
    b.meta.insert("y".into(), 2.into());
    b.meta.insert("x".into(), 1.into());
    assert_eq!(a, b);
    assert_eq!(script_digest(&a), script_digest(&b));
}

#[test]
#[ignore = "prints the digests for OLD_STARTERS_HASHED"]
fn print_hashed_digests() {
    for (name, json) in hashed_fixtures().expect("private fixtures") {
        let (s, _) = crate::convert::load_any(&json, name).expect("reads");
        println!("{name}\t{}\t{}", text_digest(&json), script_digest(&s));
    }
}
