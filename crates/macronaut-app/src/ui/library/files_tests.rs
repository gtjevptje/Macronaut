// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the Library's file operations, each in a temporary folder.

use super::*;
use crate::store::tests::TempDir;
use macronaut_core::script::Wait;

fn folder(t: &TempDir) -> (PathBuf, PathBuf) {
    let d = t.data();
    let scripts = d.scripts_dir();
    fs::create_dir_all(&scripts).unwrap();
    (scripts, d.deleted_dir())
}

fn wait_script(ms: f64) -> Script {
    let mut s = Script::blank();
    let w = s.add(
        Kind::Wait(Wait {
            ms,
            ..Default::default()
        }),
        250.0,
        0.0,
    );
    s.connect("n1", Port::Out, &w);
    s
}

fn put(dir: &Path, name: &str, ms: f64) {
    save_atomic(&dir.join(format!("{name}.json")), &wait_script(ms)).unwrap();
}

#[test]
fn names_windows_refuses_are_refused_in_words() {
    assert_eq!(check_name("  Farm  "), Ok("Farm".into()));
    assert_eq!(check_name("   "), Err(NameError::Empty));
    for bad in [
        "a/b",
        "a:b",
        "why?",
        "star*",
        "pipe|",
        "q\"uote",
        "tab\there",
    ] {
        assert_eq!(check_name(bad), Err(NameError::Character), "{bad}");
    }
    assert_eq!(check_name("dots."), Err(NameError::TrailingDot));
    for r in ["CON", "nul", "Com1", "LPT9", "aux.backup"] {
        assert!(matches!(check_name(r), Err(NameError::Reserved(_))), "{r}");
    }
    assert!(check_name("COM0").is_ok());
    assert!(check_name("Console").is_ok());
    assert_eq!(check_name(&"x".repeat(121)), Err(NameError::TooLong));
    assert_eq!(
        NameError::Reserved("CON".into()).to_string(),
        "“CON” is a name Windows keeps for itself. Try another."
    );
}

#[test]
fn rename_moves_the_file_and_refuses_a_clash() {
    let t = TempDir::new("rename");
    let (dir, _) = folder(&t);
    put(&dir, "Farm", 1.0);
    put(&dir, "Bank", 2.0);
    assert_eq!(
        rename(&dir, "Farm", "bank"),
        Err("There is already a script called “bank”.".into())
    );
    assert!(rename(&dir, "Farm", "Farm?").is_err());
    let p = rename(&dir, "Farm", "Wheat farm").unwrap();
    assert_eq!(p, dir.join("Wheat farm.json"));
    assert!(!dir.join("Farm.json").exists());
    assert_eq!(load(&p).unwrap().0, wait_script(1.0));
    // Only the case changes: the same file on Windows, allowed.
    let p = rename(&dir, "Wheat farm", "WHEAT FARM").unwrap();
    assert!(p.is_file());
}

#[test]
fn duplicate_finds_a_free_name() {
    let t = TempDir::new("dup");
    let (dir, _) = folder(&t);
    put(&dir, "Farm", 1.0);
    assert_eq!(duplicate(&dir, "Farm").unwrap(), "Farm copy");
    assert_eq!(duplicate(&dir, "Farm").unwrap(), "Farm copy 2");
    assert_eq!(
        macronaut_core::library::list(&dir),
        vec!["Farm", "Farm copy", "Farm copy 2"]
    );
    assert!(duplicate(&dir, "Missing").is_err());
}

#[test]
fn delete_moves_into_the_deleted_folder_and_never_over_an_older_one() {
    let t = TempDir::new("delete");
    let (dir, deleted) = folder(&t);
    put(&dir, "Farm", 1.0);
    put(&dir, "Bank", 2.0);
    assert!(delete(&dir, &deleted, &["Farm".into()], "20261206-120000").is_empty());
    put(&dir, "Farm", 3.0);
    let failed = delete(
        &dir,
        &deleted,
        &["Farm".into(), "Ghost".into()],
        "20261206-120500",
    );
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].0, "Ghost");
    assert_eq!(macronaut_core::library::list(&dir), vec!["Bank"]);
    assert_eq!(
        macronaut_core::library::list(&deleted),
        vec!["Farm", "Farm-20261206-120500"]
    );
    assert_eq!(
        load(&deleted.join("Farm.json")).unwrap().0,
        wait_script(1.0)
    );
    let stamp = stamp_now();
    assert_eq!(stamp.len(), 15, "{stamp}");
    assert_eq!(stamp.as_bytes()[8], b'-');
}

#[test]
fn import_numbers_a_clash_converts_old_files_and_skips_junk() {
    let t = TempDir::new("import");
    let (dir, _) = folder(&t);
    put(&dir, "Farm", 1.0);
    let outside = t.data().root().join("outside");
    fs::create_dir_all(&outside).unwrap();
    put(&outside, "Farm", 9.0);
    fs::write(
        outside.join("Old.json"),
        r#"{"version": 2, "nodes": [{"id": "a", "type": "start"},
           {"id": "b", "type": "action", "data": {"step": {"kind": "wait_image",
            "data": {"region": [10, 10, 100, 50]}}}}],
           "edges": [{"src": "a", "dst": "b"}]}"#,
    )
    .unwrap();
    fs::write(outside.join("notes.json"), "[1, 2]").unwrap();
    let files = vec![
        outside.join("Farm.json"),
        outside.join("Old.json"),
        outside.join("notes.json"),
    ];
    let r = import(&dir, &files, 2.0);
    assert_eq!(r.added, vec!["Farm 2", "Old"]);
    assert_eq!(r.failed.len(), 1);
    assert_eq!(r.failed[0].0, "notes.json");
    assert_eq!(load(&dir.join("Farm.json")).unwrap().0, wait_script(1.0));
    assert_eq!(load(&dir.join("Farm 2.json")).unwrap().0, wait_script(9.0));
    let (old, converted) = load(&dir.join("Old.json")).unwrap();
    assert!(!converted, "stored in the current format");
    let region = old.nodes.iter().find_map(|n| match &n.kind {
        Kind::DetectImage(d) => d.target.region,
        _ => None,
    });
    assert_eq!(region, Some([20, 20, 200, 100]));
}

#[test]
fn export_copies_the_file_byte_for_byte() {
    let t = TempDir::new("export");
    let (dir, _) = folder(&t);
    put(&dir, "Farm", 1.0);
    let target = t.data().root().join("Farm copy for a friend.json");
    export(&dir, "Farm", &target).unwrap();
    assert_eq!(
        fs::read(&target).unwrap(),
        fs::read(dir.join("Farm.json")).unwrap()
    );
    assert!(export(&dir, "Missing", &target).is_err());
}

#[test]
fn the_list_filters_sorts_and_counts() {
    let e = |name: &str, modified: f64| Entry {
        name: name.into(),
        path: PathBuf::new(),
        steps: Some(1),
        modified,
    };
    let list = vec![e("beta", 3.0), e("Alpha", 1.0), e("gamma", 2.0)];
    assert_eq!(view(&list, "", Sort::Name), vec![1, 0, 2]);
    assert_eq!(view(&list, "", Sort::Changed), vec![0, 2, 1]);
    assert_eq!(view(&list, "AM", Sort::Name), vec![2]);
    assert_eq!(
        status_line(0, 0, 0),
        "No saved scripts yet — save a script, or import one."
    );
    assert_eq!(status_line(1, 1, 0), "1 script");
    assert_eq!(status_line(3, 3, 2), "3 scripts  ·  2 selected");
    assert_eq!(status_line(3, 1, 0), "1 of 3 shown");
    let unread = Entry {
        steps: None,
        ..e("x", 0.0)
    };
    assert_eq!(unread.meta(), "unreadable");
    assert!(e("x", 1_796_558_400.0).meta().starts_with("1 step  ·  "));
}

#[test]
fn the_delete_question_reads_like_2_3_7() {
    let deleted = Path::new(r"C:\Users\x\.macronaut\_deleted");
    let (title, text) = delete_question(&["Farm".into()], &[], deleted);
    assert_eq!(title, "Delete script");
    assert_eq!(
        text,
        "Delete “Farm”?\n\nThey are moved to C:\\Users\\x\\.macronaut\\_deleted, so you can still get them back."
    );
    let many: Vec<String> = (1..=10).map(|i| format!("s{i}")).collect();
    let (title, text) = delete_question(&many, &["F13".into(), "F14".into()], deleted);
    assert_eq!(title, "Delete scripts");
    assert!(text.starts_with("Delete 10 scripts?\n\n  •  s1\n"));
    assert!(text.contains("\n  …and 2 more"));
    assert!(
        text.contains("F13, F14 would no longer launch anything. The binding will be cleared.")
    );
}

#[test]
fn merging_appends_the_action_steps_in_order() {
    let a = wait_script(1.0);
    let b = wait_script(2.0);
    let m = merge(&[a, b]).unwrap();
    let steps = action_steps(&m);
    assert_eq!(steps.len(), 2);
    assert!(matches!(&steps[1], Kind::Wait(w) if w.ms == 2.0));
    assert!(merge(&[Script::blank()]).is_none());
}
