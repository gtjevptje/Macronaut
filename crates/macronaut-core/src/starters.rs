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
pub const NAMES: [&str; 2] = ["Auto-clicker", "Idle movement"];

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
    let lp = add_to(&mut s, "keep moving", forever(), 2.0 * COL, ROW_Y);
    let fwd = add_to(
        &mut s,
        "step forward",
        key_hold("w", 300.0),
        3.0 * COL,
        ROW_Y,
    );
    let back = add_to(&mut s, "step back", key_hold("s", 300.0), 4.0 * COL, ROW_Y);
    let rest = add_to(&mut s, "half a minute", wait(30_000.0), 5.0 * COL, ROW_Y);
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

/// Adds a named node with a fresh id; the starters that are more than a
/// row of steps are drawn with it.
fn add_to(s: &mut Script, name: &str, kind: Kind, x: f64, y: f64) -> String {
    let id = next_id(s);
    let mut node = Node::new(id.clone(), kind, x, y);
    node.name = name.into();
    s.nodes.push(node);
    id
}

/// Every starter, built, with its name.
pub fn all() -> Vec<(&'static str, Script)> {
    let built = [clicker(), idle_movement()];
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

/// Write the starters into an empty library and return the names written.
/// A folder that already holds any script is left alone. Never fails: a
/// library that could not be seeded is a cosmetic loss, and nothing here may
/// stop the app from opening.
pub fn seed(dir: &Path) -> Vec<String> {
    if fs::create_dir_all(dir).is_err() || has_json(dir) {
        return Vec::new();
    }
    write_missing(dir)
}

/// Write any starter the library does not have yet, never over a file of the
/// same name (that is a starter someone edited). For the "add the examples"
/// button: the only thing that makes writing into an occupied folder fine is
/// that somebody asked.
pub fn add_missing(dir: &Path) -> Vec<String> {
    if fs::create_dir_all(dir).is_err() {
        return Vec::new();
    }
    write_missing(dir)
}

fn write_missing(dir: &Path) -> Vec<String> {
    let mut written = Vec::new();
    for (name, script) in all() {
        let path = dir.join(format!("{name}.json"));
        if path.exists() {
            continue;
        }
        if save_atomic(&path, &script).is_ok() {
            written.push(name.to_string());
        }
    }
    written
}

/// The library name of the Star Macronaut demo that 2.5.0-2.5.2 seeded and
/// the first launch ran. It is no longer handed out (the maintainer, 13 Dec 2026).
pub const RETIRED_DEMO: &str = "Star Macronaut";

/// The demo exactly as each release wrote it into a library: 2.5.0 and 2.5.1
/// (their seeds) and 2.5.2 (its seed, and what it brought older untouched
/// copies up to).
const RETIRED_DEMO_SHIPPED: [&str; 3] = [
    include_str!("starters/retired/star-macronaut-2.5.0.json"),
    include_str!("starters/retired/star-macronaut-2.5.1.json"),
    include_str!("starters/retired/star-macronaut-2.5.2.json"),
];

/// The folder in the library where the retired demo is put away. The
/// library lists only the scripts directly in its folder, so it is out of
/// sight there but never gone.
pub const ARCHIVE_DIR: &str = "_archief";

/// Puts an untouched Star Macronaut demo away: when the library's
/// `Star Macronaut.json` is a script one of 2.5.0-2.5.2 shipped (the same
/// script, whatever its layout on disk), it is moved into `_archief\`
/// (beside any older one, never over it). A copy the user edited, a
/// missing one or one that does not read stays as it is. Returns where the
/// demo was and where it went. Never fails, never deletes.
pub fn archive_retired_demo(dir: &Path) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let path = dir.join(format!("{RETIRED_DEMO}.json"));
    if !path.is_file() {
        return None;
    }
    let (have, _) = crate::library::load(&path).ok()?;
    let shipped = RETIRED_DEMO_SHIPPED
        .iter()
        .filter_map(|j| serde_json::from_str::<Script>(j).ok());
    if !shipped.into_iter().any(|old| old == have) {
        return None;
    }
    let archive = dir.join(ARCHIVE_DIR);
    fs::create_dir_all(&archive).ok()?;
    let mut to = archive.join(format!("{RETIRED_DEMO}.json"));
    let mut n = 2;
    while to.exists() {
        to = archive.join(format!("{RETIRED_DEMO} ({n}).json"));
        n += 1;
    }
    fs::rename(&path, &to).ok()?;
    Some((path, to))
}

/// Seed on the first run that ever asks, and never again: `seeded` is the
/// app's stored flag, and is set whether or not anything was written, so a
/// library cleared out later does not get the starters back.
pub fn seed_once(dir: &Path, seeded: &mut bool) -> Vec<String> {
    if *seeded {
        return Vec::new();
    }
    let written = seed(dir);
    *seeded = true;
    written
}

#[cfg(test)]
mod tests;
