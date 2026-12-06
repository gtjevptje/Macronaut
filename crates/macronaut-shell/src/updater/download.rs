// SPDX-License-Identifier: GPL-3.0-or-later
//! Download and verify: stream to `<final>.part`, check size and
//! SHA-256 against the manifest, then rename. A file that fails is never
//! kept, so nothing half-downloaded can look whole.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::UpdateError;
use super::http::{GetError, Http, NETWORK_TIMEOUT, open_asset};
use super::manifest::UpdateInfo;
use crate::platform::Sleeper;

/// Most bytes of one asset.
pub const MAX_ASSET_BYTES: u64 = 400 * 1024 * 1024;
/// Bytes per read, and so per progress report.
pub const BLOCK: usize = 256 * 1024;

/// Lowercase hex SHA-256 of a file.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(buf.get(..n).unwrap_or_default());
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// `Ok` only when `path` matches the manifest's size (when non-zero) and
/// SHA-256.
pub fn verify(path: &Path, info: &UpdateInfo) -> Result<(), UpdateError> {
    let io = |e: std::io::Error| UpdateError::DownloadFailed(e.to_string());
    let actual = fs::metadata(path).map_err(io)?.len();
    if info.size != 0 && i64::try_from(actual).ok() != Some(info.size) {
        return Err(UpdateError::WrongSize {
            actual,
            expected: info.size,
        });
    }
    if sha256_file(path).map_err(io)? != info.sha256 {
        return Err(UpdateError::Integrity);
    }
    Ok(())
}

fn quiet_remove(p: &Path) {
    if let Err(e) = fs::remove_file(p)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(error = %e, path = %p.display(), "could not delete");
    }
}

/// What a download needs from the running copy.
pub struct Downloader<'a> {
    /// The HTTP client.
    pub http: &'a dyn Http,
    /// Waits between retries.
    pub sleeper: &'a dyn Sleeper,
    /// `~/.macronaut/updates`.
    pub dest_dir: PathBuf,
    /// A Store build refuses to download.
    pub store_managed: bool,
    /// This copy was installed by the installer (picks the asset).
    pub installed_copy: bool,
}

impl Downloader<'_> {
    /// Fetch the asset this copy can apply and return the verified file.
    ///
    /// `progress(done, total)` is called per block (total 0 = unknown);
    /// `cancelled()` is polled per block. An already-staged file that still
    /// verifies is returned without downloading.
    pub fn download(
        &self,
        info: &UpdateInfo,
        progress: &mut dyn FnMut(u64, u64),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<PathBuf, UpdateError> {
        if self.store_managed {
            return Err(UpdateError::StoreDownload);
        }
        // Chosen here, not by the UI: which asset this copy can install is a
        // fact about the running build, and the staged name, the hash and the
        // progress total must all describe the same file.
        let info = info.best_for(self.installed_copy);
        fs::create_dir_all(&self.dest_dir)
            .map_err(|e| UpdateError::DownloadFolder(e.to_string()))?;
        let final_path = self.dest_dir.join(info.filename());
        let part = self.dest_dir.join(format!("{}.part", info.filename()));

        if final_path.exists() {
            match verify(&final_path, &info) {
                Ok(()) => return Ok(final_path),
                Err(_) => quiet_remove(&final_path),
            }
        }

        let result = self.stream(&info, &part, progress, cancelled);
        if let Err(e) = result {
            quiet_remove(&part);
            return Err(e);
        }
        if let Err(e) = verify(&part, &info) {
            quiet_remove(&part);
            return Err(e);
        }
        if let Err(e) = fs::rename(&part, &final_path) {
            quiet_remove(&part);
            return Err(UpdateError::Finalise(e.to_string()));
        }
        Ok(final_path)
    }

    fn stream(
        &self,
        info: &UpdateInfo,
        part: &Path,
        progress: &mut dyn FnMut(u64, u64),
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), UpdateError> {
        let failed = |e: String| UpdateError::DownloadFailed(e);
        let resp = open_asset(self.http, self.sleeper, &info.url, NETWORK_TIMEOUT).map_err(
            |e| match e {
                GetError::Insecure(u) => u,
                GetError::Http(h) => failed(h.to_string()),
            },
        )?;
        let mut file = File::create(part).map_err(|e| failed(e.to_string()))?;
        let total = u64::try_from(info.size)
            .ok()
            .filter(|&n| n > 0)
            .or(resp.content_length)
            .unwrap_or(0);
        let mut body = resp.body;
        let mut buf = vec![0u8; BLOCK];
        let mut done: u64 = 0;
        loop {
            if cancelled() {
                return Err(UpdateError::Cancelled);
            }
            let n = read_block(&mut body, &mut buf).map_err(|e| failed(e.to_string()))?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > MAX_ASSET_BYTES {
                return Err(UpdateError::TooBig);
            }
            file.write_all(buf.get(..n).unwrap_or_default())
                .map_err(|e| failed(e.to_string()))?;
            progress(done, total);
        }
        file.flush().map_err(|e| failed(e.to_string()))?;
        Ok(())
    }
}

/// Fill `buf` as far as the body allows; 0 means the end.
fn read_block(body: &mut dyn Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        let Some(rest) = buf.get_mut(filled..) else {
            break;
        };
        match body.read(rest) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeHttp, FakeReply, FakeSleeper};
    use crate::testutil::TempDir;
    use crate::updater::manifest::{AssetKind, InstallerAsset};

    fn sha_hex(b: &[u8]) -> String {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    }

    fn info_for(bytes: &[u8]) -> UpdateInfo {
        UpdateInfo {
            version: "9.9.9".into(),
            url: "https://x/Macronaut.exe".into(),
            sha256: sha_hex(bytes),
            size: bytes.len() as i64,
            notes: String::new(),
            published: String::new(),
            installer: None,
            kind: AssetKind::Portable,
        }
    }

    // Spec item 13.
    #[test]
    fn verify_accepts_a_match_and_rejects_hash_or_size() {
        let d = TempDir::new("verify");
        let p = d.path().join("f.exe");
        fs::write(&p, b"NEW BUILD").unwrap();
        let good = info_for(b"NEW BUILD");
        assert!(verify(&p, &good).is_ok());
        let mut bad_hash = good.clone();
        bad_hash.sha256 = sha_hex(b"other");
        assert_eq!(verify(&p, &bad_hash).unwrap_err(), UpdateError::Integrity);
        let mut bad_size = good.clone();
        bad_size.size = 3;
        assert_eq!(
            verify(&p, &bad_size).unwrap_err().to_string(),
            "Downloaded file is 9 bytes, expected 3."
        );
        let mut no_size = good;
        no_size.size = 0;
        assert!(verify(&p, &no_size).is_ok(), "size 0 is not checked");
    }

    fn downloader<'a>(http: &'a FakeHttp, s: &'a FakeSleeper, dir: &Path) -> Downloader<'a> {
        Downloader {
            http,
            sleeper: s,
            dest_dir: dir.to_path_buf(),
            store_managed: false,
            installed_copy: false,
        }
    }

    // Spec item 14.
    #[test]
    fn a_download_that_fails_verification_leaves_no_file() {
        let d = TempDir::new("dl-bad");
        let http = FakeHttp::new();
        http.on("https://x/Macronaut.exe", FakeReply::ok("TAMPERED!"));
        let s = FakeSleeper::default();
        let e = downloader(&http, &s, d.path())
            .download(&info_for(b"NEW BUILD"), &mut |_, _| {}, &|| false)
            .unwrap_err();
        assert_eq!(e, UpdateError::Integrity);
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_download_succeeds_and_is_named_by_version() {
        let d = TempDir::new("dl-ok");
        let http = FakeHttp::new();
        http.on("https://x/Macronaut.exe", FakeReply::ok("NEW BUILD"));
        let s = FakeSleeper::default();
        let mut seen = Vec::new();
        let p = downloader(&http, &s, d.path())
            .download(
                &info_for(b"NEW BUILD"),
                &mut |a, b| seen.push((a, b)),
                &|| false,
            )
            .unwrap();
        assert_eq!(p.file_name().unwrap(), "Macronaut-9.9.9.exe");
        assert_eq!(fs::read(&p).unwrap(), b"NEW BUILD");
        assert_eq!(seen, vec![(9, 9)]);
        // A second call re-verifies the staged file and does not download.
        downloader(&http, &s, d.path())
            .download(&info_for(b"NEW BUILD"), &mut |_, _| {}, &|| false)
            .unwrap();
        assert_eq!(http.count("https://x/Macronaut.exe"), 1);
    }

    #[test]
    fn a_cancel_leaves_nothing() {
        let d = TempDir::new("dl-cancel");
        let http = FakeHttp::new();
        http.on("https://x/Macronaut.exe", FakeReply::ok("NEW BUILD"));
        let s = FakeSleeper::default();
        let e = downloader(&http, &s, d.path())
            .download(&info_for(b"NEW BUILD"), &mut |_, _| {}, &|| true)
            .unwrap_err();
        assert_eq!(e.to_string(), "Update download cancelled.");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_store_build_refuses_to_download() {
        let d = TempDir::new("dl-store");
        let http = FakeHttp::new();
        let s = FakeSleeper::default();
        let mut dl = downloader(&http, &s, d.path());
        dl.store_managed = true;
        assert_eq!(
            dl.download(&info_for(b"x"), &mut |_, _| {}, &|| false)
                .unwrap_err(),
            UpdateError::StoreDownload
        );
        assert!(http.calls().is_empty());
    }

    // Spec item 38: the download picks the asset this install can apply.
    #[test]
    fn an_installed_copy_downloads_the_installer() {
        let d = TempDir::new("dl-inst");
        let http = FakeHttp::new();
        http.on(
            "https://x/Macronaut-Setup-9.9.9.exe",
            FakeReply::ok("SETUP"),
        );
        let s = FakeSleeper::default();
        let mut info = info_for(b"NEW BUILD");
        info.installer = Some(InstallerAsset {
            url: "https://x/Macronaut-Setup-9.9.9.exe".into(),
            sha256: sha_hex(b"SETUP"),
            size: 5,
        });
        let mut dl = downloader(&http, &s, d.path());
        dl.installed_copy = true;
        let p = dl.download(&info, &mut |_, _| {}, &|| false).unwrap();
        assert_eq!(p.file_name().unwrap(), "Macronaut-Setup-9.9.9.exe");
    }
}
