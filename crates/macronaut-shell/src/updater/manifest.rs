// SPDX-License-Identifier: GPL-3.0-or-later
//! `update.json`.
//!
//! Unknown keys are ignored, forever: the release tool adds keys and every
//! copy in the field keeps reading new manifests. Never make a key mandatory
//! that an old manifest lacks.

use serde_json::{Map, Value};

use super::UpdateError;
use super::http::is_https;

/// Most bytes of manifest accepted.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// The prefix of the installer asset's file name.
pub const SETUP_PREFIX: &str = "Macronaut-Setup-";

/// Which asset of a release an [`UpdateInfo`] describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    /// The one-file exe, swapped over the running one.
    Portable,
    /// The Inno Setup installer, run.
    Installer,
}

/// The installer half of a release (2.3.5 and later).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerAsset {
    /// HTTPS URL.
    pub url: String,
    /// Lowercase hex SHA-256.
    pub sha256: String,
    /// Bytes; 0 means not checked.
    pub size: i64,
}

/// A validated manifest, describing one asset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    /// The release's version, trimmed.
    pub version: String,
    /// HTTPS URL of the described asset.
    pub url: String,
    /// Lowercase hex SHA-256 of the described asset.
    pub sha256: String,
    /// Bytes; 0 means not checked.
    pub size: i64,
    /// Release notes, plain text.
    pub notes: String,
    /// `YYYY-MM-DD`.
    pub published: String,
    /// The installer asset, when the release has a usable one.
    pub installer: Option<InstallerAsset>,
    /// Which asset `url`, `sha256` and `size` describe.
    pub kind: AssetKind,
}

impl UpdateInfo {
    /// The staged file name: `Macronaut-<v>.exe` or
    /// `Macronaut-Setup-<v>.exe`.
    pub fn filename(&self) -> String {
        match self.kind {
            AssetKind::Installer => format!("{SETUP_PREFIX}{}.exe", self.version),
            AssetKind::Portable => format!("Macronaut-{}.exe", self.version),
        }
    }

    /// The same release, described by its installer asset.
    pub fn as_installer(&self) -> Result<UpdateInfo, UpdateError> {
        let inst = self.installer.as_ref().ok_or(UpdateError::NoInstaller)?;
        Ok(UpdateInfo {
            url: inst.url.clone(),
            sha256: inst.sha256.clone(),
            size: inst.size,
            kind: AssetKind::Installer,
            ..self.clone()
        })
    }

    /// The asset this copy can apply: the installer when the release has one
    /// and this copy was installed by it, otherwise the portable exe.
    pub fn best_for(&self, installed_copy: bool) -> UpdateInfo {
        if installed_copy && let Ok(i) = self.as_installer() {
            return i;
        }
        self.clone()
    }
}

/// Python's `str(x)` for the few shapes a manifest value can have.
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        other => other.to_string(),
    }
}

/// Python's `str(x or "")`.
fn text_or_empty(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => py_str(other),
    }
}

/// Python's `int(x or 0)`, anything unparseable being 0.
fn size_of(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| {
                n.as_f64()
                    .filter(|f| f.is_finite())
                    .map(|f| f.trunc() as i64)
            })
            .unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn valid_sha(sha: &str) -> bool {
    sha.len() == 64 && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn parse_installer(block: Option<&Value>) -> Option<InstallerAsset> {
    // A malformed block is ignored, never fatal: the portable asset beside it
    // is valid, and refusing the whole manifest over an optional extra would
    // stop every update, including the one that fixes it.
    let b = block?.as_object()?;
    let url = text_or_empty(b.get("url")).trim().to_string();
    let sha = text_or_empty(b.get("sha256")).trim().to_lowercase();
    if !is_https(&url) || !valid_sha(&sha) {
        return None;
    }
    Some(InstallerAsset {
        url,
        sha256: sha,
        size: size_of(b.get("size")),
    })
}

/// Validate a manifest object.
pub fn parse_manifest(data: &Map<String, Value>) -> Result<UpdateInfo, UpdateError> {
    let required = |k: &str| {
        data.get(k)
            .map(py_str)
            .ok_or_else(|| UpdateError::ManifestMissing(k.to_string()))
    };
    let version = required("version")?.trim().to_string();
    let url = required("url")?.trim().to_string();
    let sha = required("sha256")?.trim().to_lowercase();
    if crate::version::parse(&version).is_none() {
        return Err(UpdateError::ManifestBadVersion(version));
    }
    if !is_https(&url) {
        return Err(UpdateError::Insecure {
            what: "asset".into(),
            url,
        });
    }
    if !valid_sha(&sha) {
        return Err(UpdateError::ManifestBadSha);
    }
    Ok(UpdateInfo {
        version,
        url,
        sha256: sha,
        size: size_of(data.get("size")),
        notes: text_or_empty(data.get("notes")),
        published: text_or_empty(data.get("published")),
        installer: parse_installer(data.get("installer")),
        kind: AssetKind::Portable,
    })
}

/// The manifest object out of a fetched body (at most
/// [`MAX_MANIFEST_BYTES`] + 1 bytes read).
pub fn manifest_object(raw: &[u8]) -> Result<Map<String, Value>, UpdateError> {
    if raw.len() > MAX_MANIFEST_BYTES {
        return Err(UpdateError::ManifestTooLarge);
    }
    let text = std::str::from_utf8(raw).map_err(|_| UpdateError::ManifestNotJson)?;
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err(UpdateError::ManifestNotObject),
        Err(_) => Err(UpdateError::ManifestNotJson),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn good() -> Map<String, Value> {
        json!({
            "version": "2.5.0",
            "url": "https://github.com/gtjevptje/macronaut-releases/releases/download/v2.5.0/Macronaut.exe",
            "sha256": SHA.to_uppercase(),
            "size": 1234,
            "notes": "Fixed things",
            "published": "2026-12-06",
            "mandatory": false,
            "anything_new": {"x": 1},
        })
        .as_object()
        .cloned()
        .unwrap()
    }

    // Spec item 6.
    #[test]
    fn parse_manifest_happy_path() {
        let i = parse_manifest(&good()).unwrap();
        assert_eq!(i.version, "2.5.0");
        assert_eq!(i.sha256, SHA, "lowercased");
        assert_eq!(i.size, 1234);
        assert_eq!(i.filename(), "Macronaut-2.5.0.exe");
        assert_eq!(i.kind, AssetKind::Portable);
        assert!(i.installer.is_none());
    }

    // Spec item 7.
    #[test]
    fn parse_manifest_requires_fields() {
        for k in ["version", "url", "sha256"] {
            let mut m = good();
            m.remove(k);
            assert_eq!(
                parse_manifest(&m).unwrap_err().to_string(),
                format!("Update manifest is missing '{k}'.")
            );
        }
    }

    // Spec item 8.
    #[test]
    fn parse_manifest_rejects_http_url() {
        let mut m = good();
        m.insert("url".into(), json!("http://github.com/x/Macronaut.exe"));
        let e = parse_manifest(&m).unwrap_err().to_string();
        assert!(e.contains("HTTPS"), "{e}");
        assert_eq!(
            e,
            "Refusing a non-HTTPS asset URL: 'http://github.com/x/Macronaut.exe'"
        );
    }

    // Spec item 9.
    #[test]
    fn parse_manifest_rejects_bad_sha() {
        for bad in ["", "abc", &"g".repeat(64), &"a".repeat(63)] {
            let mut m = good();
            m.insert("sha256".into(), json!(bad));
            assert_eq!(
                parse_manifest(&m).unwrap_err(),
                UpdateError::ManifestBadSha,
                "{bad}"
            );
        }
    }

    // Spec item 10.
    #[test]
    fn parse_manifest_rejects_bad_version() {
        let mut m = good();
        m.insert("version".into(), json!("not-a-version"));
        assert_eq!(
            parse_manifest(&m).unwrap_err().to_string(),
            "Update manifest has an unreadable version: 'not-a-version'"
        );
    }

    // Spec item 11.
    #[test]
    fn parse_manifest_tolerates_bad_size() {
        for (v, want) in [
            (json!("huge"), 0),
            (json!(null), 0),
            (json!("77"), 77),
            (json!(12.9), 12),
            (json!([1]), 0),
        ] {
            let mut m = good();
            m.insert("size".into(), v);
            assert_eq!(parse_manifest(&m).unwrap().size, want);
        }
    }

    // Spec item 33.
    #[test]
    fn installer_blocks_are_read_and_broken_ones_ignored() {
        let mut m = good();
        m.insert(
            "installer".into(),
            json!({"url": "https://x/Macronaut-Setup-2.5.0.exe", "sha256": SHA, "size": "9"}),
        );
        let i = parse_manifest(&m).unwrap();
        let inst = i.installer.clone().unwrap();
        assert_eq!(inst.size, 9);
        let as_inst = i.as_installer().unwrap();
        assert_eq!(as_inst.filename(), "Macronaut-Setup-2.5.0.exe");
        assert_eq!(as_inst.url, inst.url);

        for broken in [
            json!("nope"),
            json!({"url": "http://x/y.exe", "sha256": SHA}),
            json!({"url": "https://x/y.exe", "sha256": "short"}),
            json!({"sha256": SHA}),
            json!([]),
        ] {
            let mut m = good();
            m.insert("installer".into(), broken);
            assert!(parse_manifest(&m).unwrap().installer.is_none());
        }
    }

    // Spec item 34.
    #[test]
    fn the_asset_follows_the_shape_of_the_install() {
        let mut m = good();
        m.insert(
            "installer".into(),
            json!({"url": "https://x/Macronaut-Setup-2.5.0.exe", "sha256": SHA}),
        );
        let i = parse_manifest(&m).unwrap();
        assert_eq!(i.best_for(false).kind, AssetKind::Portable);
        assert_eq!(i.best_for(true).kind, AssetKind::Installer);
        let plain = parse_manifest(&good()).unwrap();
        assert_eq!(plain.best_for(true).kind, AssetKind::Portable, "falls back");
        assert_eq!(plain.as_installer().unwrap_err(), UpdateError::NoInstaller);
    }

    #[test]
    fn the_body_must_be_a_small_json_object() {
        assert_eq!(
            manifest_object(b"[1]").unwrap_err(),
            UpdateError::ManifestNotObject
        );
        assert_eq!(
            manifest_object(b"{oops").unwrap_err(),
            UpdateError::ManifestNotJson
        );
        assert_eq!(
            manifest_object(&[0xff, 0xfe]).unwrap_err(),
            UpdateError::ManifestNotJson
        );
        let big = vec![b' '; MAX_MANIFEST_BYTES + 1];
        assert_eq!(
            manifest_object(&big).unwrap_err(),
            UpdateError::ManifestTooLarge
        );
        assert!(manifest_object(br#"{"a":1}"#).is_ok());
    }
}
