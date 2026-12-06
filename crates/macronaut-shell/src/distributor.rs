// SPDX-License-Identifier: GPL-3.0-or-later
//! Where this copy came from, so the welcome and the star prompts fit it:
//! starring Macronaut on GitHub only makes sense in a copy from GitHub.
//!
//! The tag is set when a copy is built: `MACRONAUT_DISTRIBUTOR=<name>`
//! (`github`, `microsoft-store`, or any other distributor's name). A build
//! without it is a GitHub copy. A copy Windows reports as installed from the
//! Microsoft Store counts as one, whatever its tag.

/// The tag this copy was built with, if any.
pub const BUILD_TAG: Option<&str> = option_env!("MACRONAUT_DISTRIBUTOR");

/// Who handed this copy out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Distributor {
    /// GitHub releases (and every build without a tag).
    GitHub,
    /// The Microsoft Store.
    MicrosoftStore,
    /// Any other distributor, by its tag, lower case.
    Other(String),
}

impl Distributor {
    /// The distributor a tag names; no tag or an empty one is GitHub.
    pub fn from_tag(tag: Option<&str>) -> Distributor {
        let tag = tag.unwrap_or("").trim().to_ascii_lowercase();
        match tag.as_str() {
            "" | "github" => Distributor::GitHub,
            "microsoft-store" | "msstore" | "store" => Distributor::MicrosoftStore,
            _ => Distributor::Other(tag),
        }
    }

    /// This copy: the Store when Windows says the Store manages it,
    /// otherwise the build's tag.
    pub fn this_copy(store_managed: bool) -> Distributor {
        if store_managed {
            Distributor::MicrosoftStore
        } else {
            Distributor::from_tag(BUILD_TAG)
        }
    }

    /// Whether this copy shows the GitHub star prompts: the welcome that
    /// runs Star Macronaut, the star question and the Star Macronaut
    /// example.
    pub fn stars_on_github(&self) -> bool {
        *self == Distributor::GitHub
    }
}

impl Default for Distributor {
    /// The build's own distributor.
    fn default() -> Self {
        Distributor::from_tag(BUILD_TAG)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tag_names_the_distributor() {
        assert_eq!(Distributor::from_tag(None), Distributor::GitHub);
        assert_eq!(Distributor::from_tag(Some(" GitHub ")), Distributor::GitHub);
        assert_eq!(
            Distributor::from_tag(Some("microsoft-store")),
            Distributor::MicrosoftStore
        );
        assert_eq!(
            Distributor::from_tag(Some("Softpedia")),
            Distributor::Other("softpedia".into())
        );
    }

    #[test]
    fn only_github_copies_ask_for_a_star() {
        assert!(Distributor::GitHub.stars_on_github());
        assert!(!Distributor::MicrosoftStore.stars_on_github());
        assert!(!Distributor::Other("chocolatey".into()).stars_on_github());
        // The Store's word wins over any tag.
        assert_eq!(Distributor::this_copy(true), Distributor::MicrosoftStore);
    }
}
