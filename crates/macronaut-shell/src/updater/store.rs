// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether this copy is a Store build. A Store build never asks
//! GitHub, never downloads and never swaps itself: the Store does that.

use std::path::Path;

use crate::platform::PackageIdentity;

/// A file of this name beside the exe marks a Store build (its content is
/// not read).
pub const STORE_MARKER: &str = "macronaut.store";

/// True for a Store build: a release build with the marker beside `exe`, or
/// one running with a package identity. A development build never is.
pub fn store_managed(
    exe: Option<&Path>,
    development: bool,
    identity: &dyn PackageIdentity,
) -> bool {
    if development {
        return false;
    }
    let marker = exe
        .and_then(Path::parent)
        .is_some_and(|dir| dir.join(STORE_MARKER).exists());
    marker || identity.has_package_identity()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeIdentity;
    use crate::testutil::TempDir;

    // Spec item 31.
    #[test]
    fn store_detection() {
        let d = TempDir::new("store");
        let exe = d.path().join("Macronaut.exe");
        assert!(
            !store_managed(Some(&exe), false, &FakeIdentity(false)),
            "ordinary build"
        );
        std::fs::write(d.path().join(STORE_MARKER), "").unwrap();
        assert!(
            store_managed(Some(&exe), false, &FakeIdentity(false)),
            "the marker makes one"
        );
        assert!(
            !store_managed(Some(&exe), true, &FakeIdentity(false)),
            "ignored in development"
        );
        let other = TempDir::new("store2");
        let exe2 = other.path().join("Macronaut.exe");
        assert!(
            store_managed(Some(&exe2), false, &FakeIdentity(true)),
            "a package identity makes one"
        );
        assert!(!store_managed(None, false, &FakeIdentity(false)));
    }
}
