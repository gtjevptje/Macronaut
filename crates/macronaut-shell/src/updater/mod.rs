// SPDX-License-Identifier: GPL-3.0-or-later
//! The updater: manifest, check, download, the apply swap,
//! startup cleanup and the Store rules.
//!
//! [`apply`] is the contract released 2.x copies depend on to update into
//! this exe: its command line, exit codes and file names must not change.

pub mod apply;
pub mod check;
pub mod cleanup;
pub mod download;
pub mod http;
pub mod log;
pub mod manifest;
pub mod net;
pub mod store;

/// Anything that stops an update, with a message fit to show a person.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    /// The manifest URL answered 404.
    #[error("No releases published yet.")]
    NoReleases,
    /// Another HTTP status.
    #[error("Update check failed (HTTP {0}).")]
    HttpStatus(u16),
    /// No answer at all.
    #[error("Could not reach the update server ({0}).")]
    Unreachable(String),
    /// More than 64 KiB of manifest.
    #[error("Update manifest is implausibly large — ignoring it.")]
    ManifestTooLarge,
    /// Not JSON.
    #[error("Update manifest is not valid JSON.")]
    ManifestNotJson,
    /// JSON, but not an object.
    #[error("Update manifest is not an object.")]
    ManifestNotObject,
    /// A required key is missing.
    #[error("Update manifest is missing '{0}'.")]
    ManifestMissing(String),
    /// The version does not parse.
    #[error("Update manifest has an unreadable version: '{0}'")]
    ManifestBadVersion(String),
    /// The sha256 is not 64 lowercase hex characters.
    #[error("Update manifest has a malformed sha256.")]
    ManifestBadSha,
    /// A URL that is not HTTPS.
    #[error("Refusing a non-HTTPS {what} URL: '{url}'")]
    Insecure {
        /// What the URL was for (`asset`, `download`).
        what: String,
        /// The URL.
        url: String,
    },
    /// The installer asset was asked for but the release has none.
    #[error("This release publishes no installer.")]
    NoInstaller,
    /// The API listing has no asset of that name.
    #[error("The latest release has no '{0}' asset.")]
    NoSuchAsset(String),
    /// A Store build asked to download.
    #[error(
        "This copy is updated by the Microsoft Store; it does not download updates for itself."
    )]
    StoreDownload,
    /// A Store build asked to swap.
    #[error("This copy is updated by the Microsoft Store; it does not replace itself.")]
    StoreApply,
    /// The `updates` folder cannot be made.
    #[error("Cannot create the download folder ({0}).")]
    DownloadFolder(String),
    /// The user cancelled.
    #[error("Update download cancelled.")]
    Cancelled,
    /// More than 400 MiB.
    #[error("Update download exceeded the size limit.")]
    TooBig,
    /// The transfer failed.
    #[error("Download failed ({0}).")]
    DownloadFailed(String),
    /// The size differs from the manifest.
    #[error("Downloaded file is {actual} bytes, expected {expected}.")]
    WrongSize {
        /// Bytes on disk.
        actual: u64,
        /// Bytes the manifest promised.
        expected: i64,
    },
    /// The hash differs from the manifest.
    #[error(
        "Downloaded file failed its integrity check — it was corrupted or tampered with, and has been discarded."
    )]
    Integrity,
    /// The `.part` could not be renamed to its final name.
    #[error("Could not finalise the download ({0}).")]
    Finalise(String),
    /// The staged file is gone.
    #[error("The downloaded update is missing.")]
    StagedMissing,
    /// The signature policy refused the file.
    #[error("The downloaded update is not correctly signed.")]
    NotSigned,
    /// A development build has nothing to replace.
    #[error("This is a development build, so there is nothing to replace — rebuild it instead.")]
    Development,
    /// The target folder is not writable.
    #[error(
        "No write access to {0} — run Macronaut as administrator, or install it somewhere writable."
    )]
    NoWriteAccess(String),
    /// Starting the staged exe failed.
    #[error("Could not start the updater ({0}).")]
    UpdaterSpawn(String),
    /// Starting the installer failed.
    #[error("Could not start the installer ({0}).")]
    InstallerSpawn(String),
}

/// The text of the `Update failed` warning box when an install cannot start:
/// the error plus where to download by hand.
pub fn failure_text(e: &UpdateError) -> String {
    format!(
        "{e}\n\nYou can download the new version manually from:\n{}",
        crate::version::RELEASES_PAGE_URL
    )
}

/// Whether this exe is a development build (debug assertions on), which
/// stands in for Python's "running from source": no swap, no counting.
pub const fn is_development_build() -> bool {
    cfg!(debug_assertions)
}
