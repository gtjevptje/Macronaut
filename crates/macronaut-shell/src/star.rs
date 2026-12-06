// SPDX-License-Identifier: GPL-3.0-or-later
//! The one-time star question: when it may be asked, and its
//! words. The box itself is the app's: non-modal, no icon, never at the end
//! of a run, never a sales pitch.

use std::time::Duration;

use crate::settings::{Settings, SettingsStore};
use crate::version::{ISSUES_URL, REPO_URL};

/// Asked from this launch on.
pub const ASK_FROM_LAUNCH: i64 = 3;
/// After the window is up and the recovery offer had its turn, before the
/// update check.
pub const ASK_DELAY: Duration = Duration::from_millis(1500);

/// The box title.
pub const TITLE: &str = "Enjoying Macronaut?";
/// The box text.
pub const TEXT: &str = "Macronaut is free and open source.\n\n\
If it is useful to you, a star on GitHub is what helps other people find it. \
And if something is broken or missing, say so — that is how it gets fixed.\n\n\
This is the only time Macronaut will ask.";
/// The default button.
pub const STAR_LABEL: &str = "★  Star on GitHub";
/// The second button.
pub const FEEDBACK_LABEL: &str = "Report a problem";
/// The dismiss button.
pub const LATER_LABEL: &str = "No thanks";

/// The buttons of the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Opens [`REPO_URL`].
    Star,
    /// Opens [`ISSUES_URL`].
    Report,
    /// Does nothing.
    NoThanks,
}

impl Choice {
    /// The page a button opens.
    pub fn url(self) -> Option<&'static str> {
        match self {
            Choice::Star => Some(REPO_URL),
            Choice::Report => Some(ISSUES_URL),
            Choice::NoThanks => None,
        }
    }
    /// The button's label.
    pub fn label(self) -> &'static str {
        match self {
            Choice::Star => STAR_LABEL,
            Choice::Report => FEEDBACK_LABEL,
            Choice::NoThanks => LATER_LABEL,
        }
    }
}

/// Count this launch (every start, saved at once).
pub fn note_launch(store: &SettingsStore) {
    store.update(|s| s.launch_count = s.launch_count.saturating_add(1));
}

/// Never asked, not starred already, launched at least three times, and at
/// least one run recorded.
pub fn due(s: &Settings, recorded_runs: usize) -> bool {
    !s.star_asked && !s.github_starred && s.launch_count >= ASK_FROM_LAUNCH && recorded_runs >= 1
}

/// What stands in the way at the moment of asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    /// The main window is visible.
    pub visible: bool,
    /// The main window is minimised.
    pub minimised: bool,
    /// Another question (a modal) is on screen.
    pub other_modal: bool,
}

/// At the 1.5 s mark: `true` means show the box now. `star_asked` is saved
/// *before* the box shows, so a crash while it is up still counts as asked.
/// A hidden or minimised window, or another question on screen, does not
/// spend the one ask.
pub fn try_ask(store: &SettingsStore, recorded_runs: usize, screen: Screen) -> bool {
    if !store.read(|s| due(s, recorded_runs)) {
        return false;
    }
    if !screen.visible || screen.minimised || screen.other_modal {
        return false;
    }
    store.update(|s| s.star_asked = true);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    const UP: Screen = Screen {
        visible: true,
        minimised: false,
        other_modal: false,
    };

    fn store(tag: &str) -> (TempDir, SettingsStore) {
        let d = TempDir::new(tag);
        let s = SettingsStore::open(d.path().join("settings.json"));
        (d, s)
    }

    // Spec item 71.
    #[test]
    fn not_before_launch_three_nor_before_a_run_then_once() {
        let (d, s) = store("star");
        note_launch(&s);
        note_launch(&s);
        assert!(!try_ask(&s, 5, UP), "launch 2");
        note_launch(&s);
        assert!(!try_ask(&s, 0, UP), "never ran anything");
        assert!(try_ask(&s, 1, UP));
        assert!(
            Settings::load(&d.path().join("settings.json")).star_asked,
            "saved before the box shows"
        );
        assert!(!try_ask(&s, 1, UP), "only once");
    }

    // Spec item 72.
    #[test]
    fn a_hidden_window_or_another_question_does_not_spend_the_ask() {
        let (_d, s) = store("star-hidden");
        s.update(|x| x.launch_count = 3);
        for blocked in [
            Screen {
                visible: false,
                ..UP
            },
            Screen {
                minimised: true,
                ..UP
            },
            Screen {
                other_modal: true,
                ..UP
            },
        ] {
            assert!(!try_ask(&s, 1, blocked));
            assert!(!s.read(|x| x.star_asked));
        }
        assert!(try_ask(&s, 1, UP));
    }

    // Spec item 73.
    #[test]
    fn buttons_and_words() {
        assert_eq!(
            Choice::Star.url(),
            Some("https://github.com/gtjevptje/Macronaut")
        );
        assert_eq!(
            Choice::Report.url(),
            Some("https://github.com/gtjevptje/Macronaut/issues/new/choose")
        );
        assert_eq!(Choice::NoThanks.url(), None);
        assert!(TEXT.contains("only time"));
        for word in ["price", "pro", "paid", "$", "€", "macronaut-releases"] {
            assert!(!TEXT.to_lowercase().contains(word), "{word}");
            assert!(!REPO_URL.contains("macronaut-releases"));
        }
        let fresh = Settings::default();
        assert!(!fresh.star_asked && fresh.launch_count == 0);
    }
}
