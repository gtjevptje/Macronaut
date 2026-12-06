// SPDX-License-Identifier: GPL-3.0-or-later
//! The scripts folder: saving without ever leaving a half-written file,
//! loading with messages a person can act on, and converting a folder of
//! old scripts to the current format with a byte-for-byte backup first.

use crate::convert::{LoadError, load_any};
use crate::script::{Kind, Region, Script, Test};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

/// Why a script could not be saved. The file that was there before is
/// untouched whenever this is returned.
#[derive(Debug, Error)]
pub enum SaveError {
    /// The script could not be turned into JSON.
    #[error("the script could not be written as JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// The disk said no: full, locked, read-only, or the folder is missing.
    #[error("the file could not be written: {0}")]
    Io(#[from] io::Error),
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `script` to `path` atomically: the JSON goes to a temporary file in
/// the same folder (a rename is only atomic on one volume), is flushed to
/// disk, and is then renamed over the target. On any failure the temporary
/// file is removed and the previous file is exactly as it was.
pub fn save_atomic(path: &Path, script: &Script) -> Result<(), SaveError> {
    let mut text = serde_json::to_string_pretty(script)?;
    text.push('\n');
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&dir)?;
    let (tmp, mut file) = create_temp(&dir)?;
    let written = (|| -> io::Result<()> {
        file.write_all(text.as_bytes())?;
        file.flush()?;
        // The bytes must be on disk before the rename, or a crash can leave
        // the rename done and the content not.
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if let Err(e) = written {
        // The handle is closed by now (dropped above, or with the closure), so
        // the removal can succeed on Windows too.
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

fn create_temp(dir: &Path) -> io::Result<(PathBuf, fs::File)> {
    loop {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let p = dir.join(format!(".script-{}-{n}.tmp", std::process::id()));
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(f) => return Ok((p, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Load a script file in any format. Returns the script and whether it was
/// converted from an old format (the file itself is not changed).
pub fn load(path: &Path) -> Result<(Script, bool), LoadError> {
    let file = display_name(path);
    let bytes = fs::read(path).map_err(|e| LoadError::Unreadable {
        file: file.clone(),
        detail: e.to_string(),
    })?;
    let text = String::from_utf8(bytes).map_err(|_| LoadError::Unreadable {
        file: file.clone(),
        detail: "it is not UTF-8 text".into(),
    })?;
    load_any(&text, &file)
}

fn is_json(p: &Path) -> bool {
    p.is_file()
        && p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

fn json_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| is_json(p))
        .collect();
    v.sort();
    Ok(v)
}

fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The scripts in a folder, by name (the file stem), sorted. A folder that
/// does not exist holds no scripts.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = json_files(dir)
        .map(|v| v.iter().map(|p| stem(p)).collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// What `convert_folder` did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConvertReport {
    /// Scripts rewritten in the current format (their originals are in the
    /// backup folder).
    pub converted: Vec<String>,
    /// Scripts that were already in the current format.
    pub already_new: usize,
    /// Scripts left untouched because they could not be converted, with the
    /// reason in words.
    pub failed: Vec<(String, String)>,
}

/// Multiplies every screen region a script stores by `scale`, rounding to
/// whole pixels: the search areas of Detect steps and of If and Loop
/// conditions, and an Auto-click's click region. Old files stored regions
/// in logical pixels; the current format keeps physical pixels, so a
/// converted script is scaled by the primary monitor's scale. A scale that
/// is not a positive finite number changes nothing.
pub fn scale_regions(script: &mut Script, scale: f64) {
    if !scale.is_finite() || scale <= 0.0 || scale == 1.0 {
        return;
    }
    let fix = |r: &mut Region| {
        for v in r.iter_mut() {
            *v = (f64::from(*v) * scale).round() as i32;
        }
    };
    let fix_test = |t: &mut Test| match t {
        Test::Image(i) => i.region.as_mut().map_or((), fix),
        Test::Text(x) => x.region.as_mut().map_or((), fix),
        _ => (),
    };
    for node in &mut script.nodes {
        match &mut node.kind {
            Kind::DetectImage(d) => d.target.region.as_mut().map_or((), fix),
            Kind::DetectText(d) => d.target.region.as_mut().map_or((), fix),
            Kind::AutoClick(a) => fix(&mut a.region),
            Kind::If(i) => fix_test(&mut i.condition.test),
            Kind::Loop(l) => fix_test(&mut l.condition.test),
            _ => (),
        }
    }
}

/// Convert every old-format script in `scripts_dir` to the current format.
/// Each original is first copied byte for byte into `backup_dir` (never over
/// an existing backup: a second copy gets `-2`, `-3`, ...), then the new file
/// is written in place atomically, its screen regions multiplied by
/// `region_scale` (see [`scale_regions`]). A file that fails is left as it
/// was. Running it again converts nothing.
pub fn convert_folder(scripts_dir: &Path, backup_dir: &Path, region_scale: f64) -> ConvertReport {
    let mut report = ConvertReport::default();
    let files = match json_files(scripts_dir) {
        Ok(f) => f,
        Err(e) => {
            report
                .failed
                .push((display_name(scripts_dir), e.to_string()));
            return report;
        }
    };
    for path in files {
        let name = stem(&path);
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                report.failed.push((name, e.to_string()));
                continue;
            }
        };
        let parsed = match String::from_utf8(bytes.clone()) {
            Ok(t) => load_any(&t, &display_name(&path)),
            Err(_) => Err(LoadError::Unreadable {
                file: display_name(&path),
                detail: "it is not UTF-8 text".into(),
            }),
        };
        match parsed {
            Err(e) => report.failed.push((name, e.to_string())),
            Ok((_, false)) => report.already_new += 1,
            Ok((mut script, true)) => {
                scale_regions(&mut script, region_scale);
                if let Err(e) = backup(&path, &bytes, backup_dir) {
                    report.failed.push((
                        name,
                        format!("the backup could not be made, so it was left as it was: {e}"),
                    ));
                    continue;
                }
                match save_atomic(&path, &script) {
                    Ok(()) => report.converted.push(name),
                    Err(e) => report.failed.push((name, e.to_string())),
                }
            }
        }
    }
    report
}

fn backup(path: &Path, bytes: &[u8], backup_dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(backup_dir)?;
    let base = stem(path);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_else(|| "json".into());
    let mut k = 1u64;
    loop {
        let name = if k == 1 {
            format!("{base}.{ext}")
        } else {
            format!("{base}-{k}.{ext}")
        };
        let target = backup_dir.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(mut f) => {
                let res = f.write_all(bytes).and_then(|_| f.sync_all());
                if let Err(e) = res {
                    drop(f);
                    let _ = fs::remove_file(&target);
                    return Err(e);
                }
                return Ok(target);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => k += 1,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{Kind, Wait};

    /// A fresh folder under the system temp dir, removed when dropped.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> TempDir {
            static N: AtomicU64 = AtomicU64::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir()
                .join(format!("macronaut-core-{tag}-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).expect("temp dir");
            TempDir(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tmp_files(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .map(|r| {
                r.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.ends_with(".tmp"))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn sample() -> Script {
        let mut s = Script::blank();
        let w = s.add(
            Kind::Wait(Wait {
                ms: 5.0,
                ..Default::default()
            }),
            250.0,
            40.0,
        );
        s.connect("n1", crate::script::Port::Out, &w);
        s
    }

    #[test]
    fn saving_round_trips_and_creates_a_missing_folder() {
        // T1 / T12
        let d = TempDir::new("save");
        let p = d.path().join("deeper").join("a.json");
        save_atomic(&p, &sample()).expect("save");
        assert_eq!(load(&p).expect("load"), (sample(), false));
        let text = fs::read_to_string(&p).expect("read");
        assert!(
            text.contains("\n  \"format\": \"macronaut-script\""),
            "pretty, two-space indent"
        );
        assert!(tmp_files(&d.path().join("deeper")).is_empty());
    }

    #[test]
    fn a_failed_save_leaves_the_previous_script_and_no_temporary_file() {
        // T10 / T11: the target is a folder, so the rename over it fails.
        let d = TempDir::new("fail");
        let p = d.path().join("x.json");
        fs::create_dir_all(p.join("inside")).expect("dir");
        assert!(save_atomic(&p, &sample()).is_err());
        assert!(p.join("inside").is_dir());
        assert!(tmp_files(d.path()).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_destination_does_not_empty_the_script() {
        // T15: another program holds the file open with no sharing.
        use std::os::windows::fs::OpenOptionsExt;
        let d = TempDir::new("lock");
        let p = d.path().join("x.json");
        fs::write(&p, "old content").expect("write");
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&p)
            .expect("lock");
        assert!(save_atomic(&p, &sample()).is_err());
        drop(lock);
        assert_eq!(fs::read_to_string(&p).expect("read"), "old content");
        assert!(tmp_files(d.path()).is_empty());
    }

    #[test]
    fn a_missing_or_non_utf8_file_is_refused_by_name() {
        let d = TempDir::new("bad");
        let e = load(&d.path().join("nope.json")).expect_err("missing");
        assert!(e.to_string().contains("“nope.json”"));
        let p = d.path().join("bin.json");
        fs::write(&p, [0xff, 0xfe, 0x00]).expect("write");
        assert!(
            load(&p)
                .expect_err("binary")
                .to_string()
                .contains("not UTF-8")
        );
    }

    #[test]
    fn the_library_lists_json_stems_sorted() {
        let d = TempDir::new("list");
        for n in ["b.json", "a.JSON", "c.txt"] {
            fs::write(d.path().join(n), "{}").expect("write");
        }
        fs::create_dir_all(d.path().join("backup.json")).expect("dir");
        assert_eq!(list(d.path()), vec!["a", "b"]);
        assert!(list(&d.path().join("missing")).is_empty());
    }

    #[test]
    fn converting_a_folder_backs_up_first_and_converts_once() {
        let d = TempDir::new("conv");
        let scripts = d.path().join("scripts");
        let backups = d.path().join("backup");
        fs::create_dir_all(&scripts).expect("dir");
        let old = "{\"version\": 1, \"steps\": [{\"kind\": \"wait\", \"data\": {\"ms\": 5}}]}";
        fs::write(scripts.join("old.json"), old).expect("write");
        fs::write(scripts.join("broken.json"), "{\"nodes\": [").expect("write");
        save_atomic(&scripts.join("new.json"), &sample()).expect("save");
        // A backup of that name is already there from an earlier run.
        fs::create_dir_all(&backups).expect("dir");
        fs::write(backups.join("old.json"), "earlier").expect("write");

        let r = convert_folder(&scripts, &backups, 1.0);
        assert_eq!(r.converted, vec!["old"]);
        assert_eq!(r.already_new, 1);
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].0, "broken");
        assert!(r.failed[0].1.contains("cut short"));
        assert_eq!(
            fs::read_to_string(backups.join("old.json")).expect("read"),
            "earlier"
        );
        assert_eq!(
            fs::read_to_string(backups.join("old-2.json")).expect("read"),
            old
        );
        assert_eq!(
            fs::read_to_string(scripts.join("broken.json")).expect("read"),
            "{\"nodes\": ["
        );
        let (s, converted) = load(&scripts.join("old.json")).expect("load");
        assert!(!converted);
        assert_eq!(s.nodes.len(), 3);

        let again = convert_folder(&scripts, &backups, 1.0);
        assert!(again.converted.is_empty());
        assert_eq!(again.already_new, 2);
        assert_eq!(list(&backups), vec!["old", "old-2"]);
    }

    #[test]
    fn a_converted_script_has_its_regions_scaled_and_a_current_one_does_not() {
        let d = TempDir::new("scale");
        let scripts = d.path().join("scripts");
        fs::create_dir_all(&scripts).expect("dir");
        let old = r#"{"version": 2, "nodes": [
            {"id": "a", "type": "start", "x": 0, "y": 0},
            {"id": "b", "type": "action", "x": 200, "y": 0, "data": {"step": {"kind": "wait_image",
             "data": {"image_path": "x.png", "region": [10, 20, 300, 101]}}}},
            {"id": "c", "type": "if", "x": 400, "y": 0,
             "data": {"condition": {"type": "text", "text": "go", "region": [1, 2, 3, 4]}}}
        ], "edges": [{"src": "a", "dst": "b"}, {"src": "b", "dst": "c"}]}"#;
        fs::write(scripts.join("old.json"), old).expect("write");
        let mut current = Script::blank();
        current.add(
            Kind::DetectImage(crate::script::DetectImage {
                target: crate::script::ImageTarget {
                    region: Some([10, 10, 10, 10]),
                    ..Default::default()
                },
                ..Default::default()
            }),
            200.0,
            0.0,
        );
        save_atomic(&scripts.join("new.json"), &current).expect("save");

        let r = convert_folder(&scripts, &d.path().join("backup"), 1.5);
        assert_eq!(r.converted, vec!["old"]);
        let (s, _) = load(&scripts.join("old.json")).expect("load");
        let regions: Vec<Region> = s
            .nodes
            .iter()
            .filter_map(|n| match &n.kind {
                Kind::DetectImage(d) => d.target.region,
                Kind::If(i) => match &i.condition.test {
                    Test::Text(t) => t.region,
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(regions, vec![[15, 30, 450, 152], [2, 3, 5, 6]]);
        let (n, _) = load(&scripts.join("new.json")).expect("load");
        assert_eq!(n, current, "a script already in the format is not scaled");
    }

    #[test]
    fn a_scale_of_one_or_nonsense_changes_nothing() {
        let mut s = Script::blank();
        s.add(
            Kind::AutoClick(crate::script::AutoClick::default()),
            0.0,
            0.0,
        );
        let before = s.clone();
        for k in [1.0, 0.0, -2.0, f64::NAN, f64::INFINITY] {
            scale_regions(&mut s, k);
            assert_eq!(s, before, "scale {k}");
        }
        scale_regions(&mut s, 2.0);
        let Kind::AutoClick(a) = &s.nodes[1].kind else {
            unreachable!("the second node is the auto-click")
        };
        assert_eq!(a.region, [0, 0, 3840, 2160]);
    }
}
