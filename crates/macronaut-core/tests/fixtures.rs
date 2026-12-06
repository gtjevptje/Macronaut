// SPDX-License-Identifier: GPL-3.0-or-later
//! Real files written by Macronaut 2.x: the shipped examples, the two
//! worked examples, and the Macronaut 2.x starters. Each `*.trace.json`
//! beside them records what the Macronaut 2.x interpreter did with that file (detect
//! steps failing, every other step succeeding, every sensor saying no).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use macronaut_core::convert::load_any;
use macronaut_core::exec::Status;
use macronaut_core::interp::{Event, Interpreter};
use macronaut_core::script::{Kind, Script};
use macronaut_core::starters;
use macronaut_core::testing::FakeExecutor;
use serde_json::Value as J;
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

/// (script file, its trace) for every fixture.
fn pairs() -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    for dir in [fixtures(), fixtures().join("starters")] {
        for e in fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if name.ends_with(".json") && !name.ends_with(".trace.json") {
                let trace = dir.join(name.replace(".json", ".trace.json"));
                out.push((p, trace));
            }
        }
    }
    out.sort();
    out
}

fn convert(path: &Path) -> Script {
    let text = fs::read_to_string(path).unwrap();
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let (s, converted) = load_any(&text, &name).unwrap_or_else(|e| panic!("{e}"));
    assert!(converted, "{name} is a Macronaut 2.x file");
    s
}

#[test]
fn every_fixture_converts_and_round_trips() {
    let all = pairs();
    assert!(all.len() >= 11, "fixtures missing: {all:?}");
    for (p, _) in all {
        let s = convert(&p);
        let text = serde_json::to_string_pretty(&s).unwrap();
        let (back, converted) = load_any(&text, "again.json").unwrap();
        assert!(!converted);
        assert_eq!(back, s, "{}", p.display());
    }
}

#[test]
fn every_fixture_runs_the_same_steps_as_it_did_in_2x() {
    let mut compared = 0;
    for (p, trace) in pairs() {
        let s = convert(&p);
        let want: J = serde_json::from_str(&fs::read_to_string(&trace).unwrap()).unwrap();
        let mut ex = FakeExecutor::new().with_budget(100_000);
        let mut log = Vec::new();
        let status = Interpreter::new(&s, &mut ex)
            .with_log(|e| log.push(e.clone()))
            .run();
        let actions: Vec<(String, bool, String)> = log
            .iter()
            .filter_map(|e| match e {
                Event::Action { id, ok, desc, .. } => Some((id.clone(), *ok, desc.clone())),
                _ => None,
            })
            .collect();
        let want_actions: Vec<(String, bool, String)> = want["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                (
                    a[0].as_str().unwrap().into(),
                    a[1].as_bool().unwrap(),
                    a[2].as_str().unwrap().into(),
                )
            })
            .collect();
        assert_eq!(actions, want_actions, "{}", p.display());
        assert_eq!(
            status.as_str(),
            want["status"].as_str().unwrap(),
            "{}",
            p.display()
        );
        compared += 1;
    }
    assert!(compared >= 11);
}

#[test]
fn the_rust_starters_are_the_2x_starters() {
    // The remaster keeps one of the six 2.x starters as it was.
    for (name, built) in starters::all() {
        let p = fixtures().join("starters").join(format!("{name}.json"));
        if !p.is_file() {
            continue;
        }
        let mut converted = convert(&p);
        converted.meta.clear();
        // The one sentence reworded since 2.x: the app looks at the screen
        // and reacts to it.
        for n in &mut converted.nodes {
            if let Kind::Frame(f) = &mut n.kind {
                f.text = f
                    .text
                    .replace("to watch for something", "to look for something");
            }
        }
        assert_eq!(converted, built, "{name}");
    }
}

#[test]
fn the_example_that_stops_on_a_failed_detect_says_so() {
    // RickRoll's first step looks for an image that is not there, with no
    // plan for failing: Macronaut 2.x and this engine both end it as an error.
    let s = convert(&fixtures().join("RickRoll.json"));
    let mut ex = FakeExecutor::new();
    assert_eq!(Interpreter::new(&s, &mut ex).run(), Status::Error);
}
