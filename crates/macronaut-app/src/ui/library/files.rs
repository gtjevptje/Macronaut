// SPDX-License-Identifier: GPL-3.0-or-later
//! What the Library does to the scripts folder: list it, rename, duplicate,
//! delete (into the deleted folder), import, export and merge. Every
//! function takes the folders it works on, so tests run on a temporary one.

use macronaut_core::convert::load_any;
use macronaut_core::library::{load, save_atomic, scale_regions};
use macronaut_core::script::{Kind, Port, Script};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// One script in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The name: the file stem.
    pub name: String,
    /// The file.
    pub path: PathBuf,
    /// Steps that do something; `None` when the file does not load.
    pub steps: Option<usize>,
    /// Last modified, Unix seconds.
    pub modified: f64,
}

impl Entry {
    /// The muted text at the row's right: `3 steps  ·  06 Dec 2026`, or
    /// `unreadable`.
    pub fn meta(&self) -> String {
        match self.steps {
            None => "unreadable".into(),
            Some(n) => {
                let noun = if n == 1 { "step" } else { "steps" };
                format!("{n} {noun}  ·  {}", date(self.modified))
            }
        }
    }
}

/// `dd Mon YYYY` in local time.
pub fn date(epoch: f64) -> String {
    let stamp = macronaut_shell::clock::summary_stamp(epoch);
    stamp.get(..11).unwrap_or(&stamp).to_string()
}

/// Every `.json` script in `dir`, read once. A missing folder is empty.
pub fn entries(dir: &Path) -> Vec<Entry> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    read.filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .map(|path| {
            let steps = load(&path)
                .ok()
                .map(|(s, _)| s.nodes.iter().filter(|n| n.kind.is_work()).count());
            let modified = fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0.0, |d| d.as_secs_f64());
            Entry {
                name: stem(&path),
                path,
                steps,
                modified,
            }
        })
        .collect()
}

fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// How the list is ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    /// By name, ignoring case (2.3.7's only order).
    #[default]
    Name,
    /// Most recently changed first.
    Changed,
}

/// The indices of `entries` to show: those whose name contains `query`
/// (ignoring case), in `sort` order.
pub fn view(entries: &[Entry], query: &str, sort: Sort) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut idx: Vec<usize> = (0..entries.len())
        .filter(|&i| q.is_empty() || entries[i].name.to_lowercase().contains(&q))
        .collect();
    match sort {
        Sort::Name => idx.sort_by_key(|&i| entries[i].name.to_lowercase()),
        Sort::Changed => idx.sort_by(|&a, &b| {
            entries[b]
                .modified
                .total_cmp(&entries[a].modified)
                .then_with(|| {
                    entries[a]
                        .name
                        .to_lowercase()
                        .cmp(&entries[b].name.to_lowercase())
                })
        }),
    }
    idx
}

/// The status line under the list, in 2.3.7's words.
pub fn status_line(total: usize, shown: usize, selected: usize) -> String {
    let base = if total == 0 {
        return "No saved scripts yet — save a script, or import one.".into();
    } else if shown != total {
        format!("{shown} of {total} shown")
    } else if total == 1 {
        "1 script".into()
    } else {
        format!("{total} scripts")
    };
    if selected > 0 {
        format!("{base}  ·  {selected} selected")
    } else {
        base
    }
}

/// Why a name cannot be a script's name.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum NameError {
    /// Nothing but spaces.
    #[error("A script needs a name.")]
    Empty,
    /// A character Windows does not allow in a file name.
    #[error("A name cannot contain < > : \" / \\ | ? * or control characters.")]
    Character,
    /// A name Windows keeps for devices.
    #[error("“{0}” is a name Windows keeps for itself. Try another.")]
    Reserved(String),
    /// Windows drops a trailing dot, so two names would be one file.
    #[error("A name cannot end with a dot.")]
    TrailingDot,
    /// Longer than a file name may comfortably be.
    #[error("That name is too long; keep it under 120 characters.")]
    TooLong,
    /// Another script has it already (names ignore case on Windows).
    #[error("There is already a script called “{0}”.")]
    Taken(String),
}

/// The name, trimmed, if Windows accepts it as a file name.
pub fn check_name(name: &str) -> Result<String, NameError> {
    let n = name.trim();
    if n.is_empty() {
        return Err(NameError::Empty);
    }
    if n.chars().any(|c| {
        matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
    }) {
        return Err(NameError::Character);
    }
    if n.ends_with('.') {
        return Err(NameError::TrailingDot);
    }
    if n.chars().count() > 120 {
        return Err(NameError::TooLong);
    }
    let base = n.split('.').next().unwrap_or(n).trim().to_ascii_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && base.len() == 4
            && base.as_bytes()[3].is_ascii_digit()
            && base.as_bytes()[3] != b'0');
    if reserved {
        return Err(NameError::Reserved(n.to_string()));
    }
    Ok(n.to_string())
}

/// Whether `dir` holds a script called `name` (ignoring case), other than
/// `except`.
fn taken(dir: &Path, name: &str, except: Option<&str>) -> bool {
    let lower = name.to_lowercase();
    macronaut_core::library::list(dir).iter().any(|n| {
        let n = n.to_lowercase();
        n == lower && except.is_none_or(|e| e.to_lowercase() != n)
    })
}

/// A name not used in `dir`: `base`, else `base 2`, `base 3`, ...
pub fn free_name(dir: &Path, base: &str) -> String {
    if !taken(dir, base, None) {
        return base.to_string();
    }
    (2u32..)
        .map(|k| format!("{base} {k}"))
        .find(|n| !taken(dir, n, None))
        .unwrap_or_else(|| base.to_string())
}

/// Renames the script `old` to `new` in `dir`. Returns the new file, or
/// the reason in words. A change of case only is allowed (it is the same
/// file on Windows).
pub fn rename(dir: &Path, old: &str, new: &str) -> Result<PathBuf, String> {
    let new = check_name(new).map_err(|e| e.to_string())?;
    if taken(dir, &new, Some(old)) {
        return Err(NameError::Taken(new).to_string());
    }
    let from = dir.join(format!("{old}.json"));
    let to = dir.join(format!("{new}.json"));
    fs::rename(&from, &to).map_err(|e| format!("“{old}” could not be renamed: {e}"))?;
    Ok(to)
}

/// Copies the script `name` to `<name> copy` (or `copy 2`, ...). Returns
/// the copy's name.
pub fn duplicate(dir: &Path, name: &str) -> std::io::Result<String> {
    let copy = free_name(dir, &format!("{name} copy"));
    fs::copy(
        dir.join(format!("{name}.json")),
        dir.join(format!("{copy}.json")),
    )?;
    Ok(copy)
}

/// Moves each named script from `dir` into `deleted`. A name already in
/// `deleted` gets `-<stamp>` (`YYYYMMDD-HHMMSS`) added. Returns the
/// scripts that could not be moved, with the reason.
pub fn delete(dir: &Path, deleted: &Path, names: &[String], stamp: &str) -> Vec<(String, String)> {
    let mut failed = Vec::new();
    if let Err(e) = fs::create_dir_all(deleted) {
        return names.iter().map(|n| (n.clone(), e.to_string())).collect();
    }
    for name in names {
        let from = dir.join(format!("{name}.json"));
        let mut to = deleted.join(format!("{name}.json"));
        if to.exists() {
            to = deleted.join(format!("{name}-{stamp}.json"));
        }
        if let Err(e) = fs::rename(&from, &to) {
            failed.push((name.clone(), e.to_string()));
        }
    }
    failed
}

/// The stamp a clashing deleted file gets, for the local time now.
pub fn stamp_now() -> String {
    let plain = macronaut_shell::clock::plain_naive(macronaut_shell::clock::now_naive());
    plain.replace(['-', ':'], "").replace(' ', "-")
}

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    /// The names the scripts got in the library.
    pub added: Vec<String>,
    /// Files that are not scripts, with the reason.
    pub failed: Vec<(String, String)>,
}

/// Copies script files into `dir`. A name already in use gets a number
/// (`Farm 2`), so nothing in the library is replaced. A 2.x file is
/// converted on the way in, its regions scaled by `region_scale`; a
/// current file is copied byte for byte.
pub fn import(dir: &Path, files: &[PathBuf], region_scale: f64) -> Imported {
    let mut out = Imported::default();
    for file in files {
        let shown = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = match fs::read(file).map(|b| String::from_utf8_lossy(&b).into_owned()) {
            Ok(t) => t,
            Err(e) => {
                out.failed.push((shown, e.to_string()));
                continue;
            }
        };
        let (mut script, converted) = match load_any(&text, &shown) {
            Ok(r) => r,
            Err(e) => {
                out.failed.push((shown, e.to_string()));
                continue;
            }
        };
        let base = check_name(&stem(file)).unwrap_or_else(|_| "Imported script".into());
        let name = free_name(dir, &base);
        let target = dir.join(format!("{name}.json"));
        let written = if converted {
            scale_regions(&mut script, region_scale);
            save_atomic(&target, &script).map_err(|e| e.to_string())
        } else {
            fs::create_dir_all(dir)
                .and_then(|()| fs::write(&target, text.as_bytes()))
                .map_err(|e| e.to_string())
        };
        match written {
            Ok(()) => out.added.push(name),
            Err(e) => out.failed.push((shown, e)),
        }
    }
    out
}

/// Copies the script `name` out of `dir` to `target`.
pub fn export(dir: &Path, name: &str, target: &Path) -> std::io::Result<()> {
    fs::copy(dir.join(format!("{name}.json")), target).map(|_| ())
}

/// The action steps of a script in run order: from Start along the first
/// wired port of each node, every node visited once.
pub fn action_steps(script: &Script) -> Vec<Kind> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut at = script.start().map(|n| n.id.clone());
    while let Some(id) = at {
        if !seen.insert(id.clone()) {
            break;
        }
        let Some(node) = script.node(&id) else { break };
        if node.kind.is_action() {
            out.push(node.kind.clone());
        }
        at = node
            .kind
            .ports()
            .iter()
            .chain(std::iter::once(&Port::Out))
            .find_map(|p| script.target(&id, *p).map(str::to_string));
    }
    out
}

/// The scripts' action steps end to end as one script, laid out 14 to a
/// row; `None` when there are no action steps at all.
pub fn merge(scripts: &[Script]) -> Option<Script> {
    let steps: Vec<Kind> = scripts.iter().flat_map(action_steps).collect();
    if steps.is_empty() {
        return None;
    }
    let mut s = Script::blank();
    let mut prev = s.nodes.first().map(|n| n.id.clone())?;
    for (i, kind) in steps.into_iter().enumerate() {
        let (col, row) = ((i + 1) % 14, (i + 1) / 14);
        let id = s.add(kind, col as f64 * 234.0, row as f64 * 104.0);
        s.connect(&prev, Port::Out, &id);
        prev = id;
    }
    Some(s)
}

/// The delete confirmation, in 2.3.7's words: the title and the text.
/// `bound` lists the launcher keys (as shown) that point at a script being
/// deleted.
pub fn delete_question(names: &[String], bound: &[String], deleted: &Path) -> (String, String) {
    let title = if names.len() == 1 {
        "Delete script"
    } else {
        "Delete scripts"
    };
    let mut text = match names {
        [one] => format!("Delete “{one}”?"),
        _ => format!("Delete {} scripts?", names.len()),
    };
    if names.len() > 1 {
        text.push('\n');
        for n in names.iter().take(8) {
            text.push_str(&format!("\n  •  {n}"));
        }
        if names.len() > 8 {
            text.push_str(&format!("\n  …and {} more", names.len() - 8));
        }
    }
    if !bound.is_empty() {
        text.push_str(&format!(
            "\n\n{} would no longer launch anything. The binding will be cleared.",
            bound.join(", ")
        ));
    }
    text.push_str(&format!(
        "\n\nThey are moved to {}, so you can still get them back.",
        deleted.display()
    ));
    (title.into(), text)
}

#[cfg(test)]
#[path = "files_tests.rs"]
mod tests;
