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
use std::path::{Path, PathBuf};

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
/// the first launch ran. It is no longer handed out, and every copy of it is
/// put away, edited or not (the maintainer, 13 Dec 2026).
pub const RETIRED_DEMO: &str = "Star Macronaut";

/// The demo exactly as each release wrote it into a library: 2.5.0, 2.5.1
/// and 2.5.2.
#[cfg(test)]
const RETIRED_DEMO_SHIPPED: [&str; 3] = [
    include_str!("starters/retired/star-macronaut-2.5.0.json"),
    include_str!("starters/retired/star-macronaut-2.5.1.json"),
    include_str!("starters/retired/star-macronaut-2.5.2.json"),
];

/// The starters the 2.x app seeded (from 28 Aug 2026 on), as each revision
/// of it wrote them: name and 2.x file. A 2.5 copy converted them in place
/// at its first start. An unedited one is put away; one the user changed is
/// their own work and stays.
const OLD_STARTERS: [(&str, &str); 11] = [
    (
        "Auto-clicker",
        include_str!("starters/retired/2x/auto-clicker-1.json"),
    ),
    (
        "Auto-clicker",
        include_str!("starters/retired/2x/auto-clicker-2.json"),
    ),
    (
        "Click 100 times then stop",
        include_str!("starters/retired/2x/click-100-times-then-stop-1.json"),
    ),
    (
        "Click 100 times then stop",
        include_str!("starters/retired/2x/click-100-times-then-stop-2.json"),
    ),
    (
        "Click once every 30 seconds",
        include_str!("starters/retired/2x/click-once-every-30-seconds-1.json"),
    ),
    (
        "Click once every 30 seconds",
        include_str!("starters/retired/2x/click-once-every-30-seconds-2.json"),
    ),
    (
        "Example - react to the screen",
        include_str!("starters/retired/2x/example-react-to-the-screen-1.json"),
    ),
    (
        "Example - watch the screen",
        include_str!("starters/retired/2x/example-watch-the-screen-3.json"),
    ),
    (
        "Press a key 50 times",
        include_str!("starters/retired/2x/press-a-key-50-times-1.json"),
    ),
    (
        "Press a key 50 times",
        include_str!("starters/retired/2x/press-a-key-50-times-2.json"),
    ),
    (
        "Type a block of text",
        include_str!("starters/retired/2x/type-a-block-of-text-1.json"),
    ),
];

/// 2.x starters whose text talks about a paid version: that text is never
/// shipped, in the source or the exe, so only digests of them are kept
/// (the files themselves are in the private repository's
/// `private/fixtures/2x/`). Name, SHA-256 of the 2.x file (line ends as
/// `\n`), and [`script_digest`] of what the converter makes of it.
const OLD_STARTERS_HASHED: [(&str, &str, &str); 3] = [
    (
        "Example - watch the screen (Pro)",
        "8d00184a6fb154e5a5825fab141b6e72c4e8016f1e3f9eac2eaa0b61bd05ae6d",
        "cfc0a7a9b6d0a33a97a56a97662b7951cb8279093389172b0874b6a83fd13f17",
    ),
    (
        "Example - watch the screen",
        "7fd051913e0dfb784a2d4fdf5a46155f0eea53f7529afd2fab2b663ac747cc0f",
        "2ba48d07efadde5f45d0b7430649c0bcfd569f42c5f37e755c46a7e9eed52511",
    ),
    (
        "Example - watch the screen",
        "f24dcb81548ba27aecca5171947da3792e906327fbe418b68007b6e689b12997",
        "0daedcf87670e1bacf164929029e081eaec30d56a5bb335645a088ed230d5f08",
    ),
];

/// SHA-256 of `bytes`, as lowercase hex.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// SHA-256 of a 2.x file's text, line ends aside.
fn text_digest(text: &str) -> String {
    sha256_hex(text.replace("\r\n", "\n").as_bytes())
}

/// SHA-256 of a script, read as equal the way `Script == Script` is: its
/// JSON with every object's keys sorted, so the order of free-form keys
/// does not count.
fn script_digest(script: &Script) -> String {
    fn sorted(v: serde_json::Value) -> serde_json::Value {
        match v {
            serde_json::Value::Object(m) => {
                let mut pairs: Vec<_> = m.into_iter().collect();
                pairs.sort_by(|a, b| a.0.cmp(&b.0));
                serde_json::Value::Object(pairs.into_iter().map(|(k, v)| (k, sorted(v))).collect())
            }
            serde_json::Value::Array(a) => {
                serde_json::Value::Array(a.into_iter().map(sorted).collect())
            }
            other => other,
        }
    }
    let json = serde_json::to_value(script).map(sorted).unwrap_or_default();
    sha256_hex(json.to_string().as_bytes())
}

/// The folder in the library where retired scripts are put away. The
/// library lists only the scripts directly in its folder, so they are out
/// of sight there but never gone.
pub const ARCHIVE_DIR: &str = "_archief";

/// Puts the scripts Macronaut no longer hands out away in `_archief\`, so
/// the library holds the user's own scripts and the current starters:
/// every `Star Macronaut.json`, and each 2.x starter that is still the
/// script a 2.x release wrote (the same script after conversion, whatever
/// its layout on disk). An edited 2.x starter, or one that does not read,
/// stays. When `originals` (the converter's backup folder) holds a 2.x
/// starter under that name, and the converted file was not written again
/// after the conversion, it counts as unedited too, whatever today's
/// converter makes of it. Nothing is deleted or written over: a name
/// already in `_archief` gets a number. Returns where each one was and
/// where it went.
pub fn retire_old_starters(dir: &Path, originals: Option<&Path>) -> Vec<(PathBuf, PathBuf)> {
    let mut moved = Vec::new();
    let star = dir.join(format!("{RETIRED_DEMO}.json"));
    if star.is_file()
        && let Some(to) = put_away(dir, &star, RETIRED_DEMO)
    {
        moved.push((star, to));
    }
    let mut names: Vec<&str> = OLD_STARTERS
        .iter()
        .map(|(n, _)| *n)
        .chain(OLD_STARTERS_HASHED.iter().map(|(n, _, _)| *n))
        .collect();
    names.sort_unstable();
    names.dedup();
    for name in names {
        let path = dir.join(format!("{name}.json"));
        if !path.is_file() {
            continue;
        }
        let Ok((have, _)) = crate::library::load(&path) else {
            continue;
        };
        let untouched = OLD_STARTERS
            .iter()
            .filter(|(n, _)| *n == name)
            .filter_map(|(_, json)| crate::convert::load_any(json, name).ok())
            .any(|(old, _)| old == have)
            || {
                let digest = script_digest(&have);
                OLD_STARTERS_HASHED
                    .iter()
                    .any(|(n, _, d)| *n == name && *d == digest)
            }
            || originals.is_some_and(|o| converted_untouched(&path, o, name));
        if untouched && let Some(to) = put_away(dir, &path, name) {
            moved.push((path, to));
        }
    }
    moved
}

/// How long after its backup the converter's own write of a file can land.
const CONVERT_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

/// `path` is a 2.x starter the converter turned into the new format and
/// nobody saved since: a backup named `name.json` or `name-<k>.json` in
/// `originals` is one of the 2.x files (line ends aside), and `path` was
/// last written within [`CONVERT_WINDOW`] after it.
fn converted_untouched(path: &Path, originals: &Path, name: &str) -> bool {
    let Ok(written) = fs::metadata(path).and_then(|m| m.modified()) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(originals) else {
        return false;
    };
    let plain = |t: &str| t.replace("\r\n", "\n");
    entries.flatten().any(|e| {
        let file = e.file_name().to_string_lossy().into_owned();
        let Some(stem) = file.strip_suffix(".json") else {
            return false;
        };
        let ours = stem == name
            || stem
                .strip_prefix(name)
                .and_then(|r| r.strip_prefix('-'))
                .is_some_and(|k| k.parse::<u64>().is_ok());
        let in_window = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|b| written.duration_since(b).is_ok_and(|d| d <= CONVERT_WINDOW));
        ours && in_window
            && fs::read_to_string(e.path()).is_ok_and(|t| {
                let t = plain(&t);
                let digest = text_digest(&t);
                OLD_STARTERS
                    .iter()
                    .any(|(n, json)| *n == name && plain(json) == t)
                    || OLD_STARTERS_HASHED
                        .iter()
                        .any(|(n, d, _)| *n == name && *d == digest)
            })
    })
}

/// Moves `path` into `dir\_archief\` as `name.json`, or `name (2).json`
/// and so on beside older ones. `None` when it could not be moved.
fn put_away(dir: &Path, path: &Path, name: &str) -> Option<PathBuf> {
    let archive = dir.join(ARCHIVE_DIR);
    fs::create_dir_all(&archive).ok()?;
    let mut to = archive.join(format!("{name}.json"));
    let mut n = 2;
    while to.exists() {
        to = archive.join(format!("{name} ({n}).json"));
        n += 1;
    }
    fs::rename(path, &to).ok()?;
    Some(to)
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
