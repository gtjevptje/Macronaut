// SPDX-License-Identifier: GPL-3.0-or-later
//! The running version, the update repository, and version comparison
//!.

use std::cmp::Ordering;

/// The product name.
pub const APP_NAME: &str = "Macronaut";

/// The running version, from the workspace `Cargo.toml`.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The repository every update check asks, as a macro so the URLs below can
/// be built at compile time from the one spelling.
macro_rules! update_repo {
    () => {
        "gtjevptje/macronaut-releases"
    };
}

/// Where released copies look for updates. Permanent: every copy already in
/// the field asks this name (GitHub redirects it to the renamed repository),
/// so it must never change and that repository name must never be recreated.
pub const UPDATE_REPO: &str = update_repo!();

/// The manifest every copy downloads.
pub const UPDATE_MANIFEST_URL: &str = concat!(
    "https://github.com/",
    update_repo!(),
    "/releases/latest/download/update.json"
);

/// The page a person is sent to when an update cannot be applied for them.
pub const RELEASES_PAGE_URL: &str =
    concat!("https://github.com/", update_repo!(), "/releases/latest");

/// The project's page under the name people see (star, issues, source).
pub const REPO_URL: &str = "https://github.com/gtjevptje/Macronaut";

/// Where "Report a problem" goes.
pub const ISSUES_URL: &str = "https://github.com/gtjevptje/Macronaut/issues/new/choose";

/// The project's mailbox: Settings > About and SECURITY.md. Never a
/// person's own address.
macro_rules! contact_email {
    () => {
        "macronaut.app@gmail.com"
    };
}

/// The project's mailbox.
pub const CONTACT_EMAIL: &str = contact_email!();

/// The same, as a link the mail program opens.
pub const CONTACT_MAILTO: &str = concat!("mailto:", contact_email!());

/// Settings > About > Source code.
pub const SOURCE_URL: &str = REPO_URL;

/// The User-Agent of every update and counter request.
pub const USER_AGENT: &str = concat!("Macronaut/", env!("CARGO_PKG_VERSION"), " (+auto-updater)");

/// One dot-separated part of a pre-release suffix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrePart {
    /// All ASCII digits.
    Num(u64),
    /// Anything else (also the empty string).
    Text(String),
}

/// A parsed version: the numeric core and an optional pre-release suffix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    /// The numbers, padded to at least three (`2.1` is `2.1.0`); more than
    /// three are kept.
    pub nums: Vec<i64>,
    /// The parts after the first `-`; `None` for a final release.
    pub pre: Option<Vec<PrePart>>,
}

/// Python's `int()` on one core part: surrounding whitespace, an optional
/// sign, ASCII digits with single underscores between them.
fn py_int(s: &str) -> Option<i64> {
    let t = s.trim();
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'+') => (false, &t[1..]),
        Some(b'-') => (true, &t[1..]),
        _ => (false, t),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
        || !digits.bytes().all(|b| b.is_ascii_digit() || b == b'_')
    {
        return None;
    }
    let clean: String = digits.chars().filter(|&c| c != '_').collect();
    let v: i64 = clean.parse().ok()?;
    Some(if neg { -v } else { v })
}

/// Parse a version string: whitespace trimmed, every leading `v`/`V`
/// dropped, split once on `-` into core and pre-release. `None` when the core
/// is not all integers or the string is empty.
pub fn parse(v: &str) -> Option<Version> {
    let s = v.trim().trim_start_matches(['v', 'V']);
    if s.is_empty() {
        return None;
    }
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, p),
        None => (s, ""),
    };
    let mut nums = core.split('.').map(py_int).collect::<Option<Vec<i64>>>()?;
    while nums.len() < 3 {
        nums.push(0);
    }
    let pre = if pre.is_empty() {
        None
    } else {
        Some(
            pre.split('.')
                .map(|p| {
                    if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) {
                        p.parse()
                            .map(PrePart::Num)
                            .unwrap_or(PrePart::Text(p.to_string()))
                    } else {
                        PrePart::Text(p.to_string())
                    }
                })
                .collect(),
        )
    };
    Some(Version { nums, pre })
}

impl Version {
    /// Order two versions the way the Python tuples ordered. `None` when the
    /// comparison reaches a number against text in the pre-release parts,
    /// which Python could not order either.
    pub fn compare(&self, other: &Version) -> Option<Ordering> {
        match self.nums.cmp(&other.nums) {
            Ordering::Equal => {}
            o => return Some(o),
        }
        match (&self.pre, &other.pre) {
            (None, None) => Some(Ordering::Equal),
            (None, Some(_)) => Some(Ordering::Greater),
            (Some(_), None) => Some(Ordering::Less),
            (Some(a), Some(b)) => {
                for (x, y) in a.iter().zip(b.iter()) {
                    let o = match (x, y) {
                        (PrePart::Num(p), PrePart::Num(q)) => p.cmp(q),
                        (PrePart::Text(p), PrePart::Text(q)) => p.cmp(q),
                        _ => return None,
                    };
                    if o != Ordering::Equal {
                        return Some(o);
                    }
                }
                Some(a.len().cmp(&b.len()))
            }
        }
    }

    /// `MAJOR.MINOR.PATCH` for the Windows version resource.
    pub fn triple(&self) -> (i64, i64, i64) {
        let n = |i: usize| self.nums.get(i).copied().unwrap_or(0);
        (n(0), n(1), n(2))
    }
}

/// True only when `candidate` is strictly newer than `current`. Unparseable
/// on either side, or an unorderable pre-release, is never newer: an updater
/// must not offer what it cannot understand.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse(candidate), parse(current)) {
        (Some(a), Some(b)) => a.compare(&b) == Some(Ordering::Greater),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nums(v: &str) -> Vec<i64> {
        parse(v).unwrap().nums
    }

    #[test]
    fn the_update_repo_never_changes() {
        assert_eq!(UPDATE_REPO, "gtjevptje/macronaut-releases");
        assert_eq!(
            UPDATE_MANIFEST_URL,
            "https://github.com/gtjevptje/macronaut-releases/releases/latest/download/update.json"
        );
        assert_eq!(
            RELEASES_PAGE_URL,
            "https://github.com/gtjevptje/macronaut-releases/releases/latest"
        );
        assert_eq!(ISSUES_URL, format!("{REPO_URL}/issues/new/choose"));
        assert_eq!(
            USER_AGENT,
            format!("Macronaut/{APP_VERSION} (+auto-updater)")
        );
    }

    // Spec item 1.
    #[test]
    fn parse_accepts_v_prefix_and_pads() {
        assert_eq!(nums("v2.1"), vec![2, 1, 0]);
        assert_eq!(nums("2.1.0"), vec![2, 1, 0]);
        assert_eq!(nums("  V2 "), vec![2, 0, 0]);
        assert_eq!(nums("vv2.1"), vec![2, 1, 0]);
        assert_eq!(nums("2.5.0.1"), vec![2, 5, 0, 1]);
        assert_eq!(nums("2. 1.0"), vec![2, 1, 0], "Python int() trims");
        assert_eq!(
            nums("1_0.0"),
            vec![10, 0, 0],
            "Python int() takes underscores"
        );
    }

    // Spec item 2.
    #[test]
    fn parse_rejects_junk() {
        for junk in ["", "abc", "2.x.1", "v", "  ", "2..1", "2.-1", "_1.0"] {
            assert!(parse(junk).is_none(), "{junk:?}");
        }
    }

    // Spec item 3.
    #[test]
    fn is_newer_basic_ordering() {
        assert!(is_newer("2.0.1", "2.0.0"));
        assert!(is_newer("2.1.0", "2.0.9"));
        assert!(is_newer("3.0.0", "2.9.9"));
        assert!(!is_newer("2.0.0", "2.0.0"));
        assert!(!is_newer("2.0", "2.0.0"));
        assert!(!is_newer("1.9.9", "2.0.0"));
        assert!(is_newer("2.5.0", "2.3.7"));
        assert!(is_newer("2.5.0.1", "2.5.0"), "a longer tuple is larger");
    }

    // Spec item 4.
    #[test]
    fn prerelease_sorts_below_final() {
        assert!(is_newer("2.1.0", "2.1.0-beta.1"));
        assert!(!is_newer("2.1.0-beta.1", "2.1.0"));
        assert!(is_newer("2.1.0-beta.2", "2.1.0-beta.1"));
        assert!(is_newer("2.1.0-beta.1.1", "2.1.0-beta.1"));
    }

    // Spec item 5.
    #[test]
    fn is_newer_rejects_unparseable() {
        assert!(!is_newer("abc", "2.0.0"));
        assert!(!is_newer("2.0.0", "abc"));
        assert!(!is_newer("", ""));
    }

    #[test]
    fn number_against_text_is_never_newer() {
        assert!(!is_newer("2.1.0-1", "2.1.0-beta"));
        assert!(!is_newer("2.1.0-beta", "2.1.0-1"));
        // Decided before the parts are reached: the core differs.
        assert!(is_newer("2.2.0-1", "2.1.0-beta"));
    }
}
