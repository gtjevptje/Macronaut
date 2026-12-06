// SPDX-License-Identifier: GPL-3.0-or-later
//! Test helpers: a self-deleting temporary folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A fresh folder under the system temp folder, removed on drop.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// A new empty folder whose name starts with `tag`.
    pub fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir()
            .join("macronaut-shell-unit")
            .join(format!(
                "{tag}-{}-{n}-{}",
                std::process::id(),
                crate::platform::now_epoch().to_bits()
            ));
        std::fs::create_dir_all(&path).unwrap();
        TempDir { path }
    }
    /// The folder.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
