// SPDX-License-Identifier: GPL-3.0-or-later
//! The ask-once consent for sending crash reports. The dialog
//! itself is the app's; the rules and the words are here.

use std::path::Path;
use std::time::Duration;

use super::harvest::{discard, pending};
use crate::settings::SettingsStore;

/// The consent question runs this long after the window appears.
pub const SEND_DELAY: Duration = Duration::from_millis(8000);

/// Dialog title.
pub const TITLE: &str = "Send crash reports?";
/// Dialog heading.
pub const HEADING: &str = "Help fix crashes?";
/// The three body paragraphs.
pub const BODY: [&str; 3] = [
    "If Macronaut closes unexpectedly, it can send me a report about what went wrong so I can fix it.",
    "A report contains the error, the version you're running, your Windows version, and what the app was doing at the time.",
    "It never contains your scripts, what you type, what's on your screen, or your name — Windows account names are removed from file paths before anything is saved.",
];
/// The footer.
pub const FOOTER: &str = "You can change this any time in Settings.";
/// The viewer's text when nothing waits.
pub const NOTHING_WAITING: &str = "No crash reports are waiting. Nothing to send.";

/// The `crash_reports` setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consent {
    /// Not asked yet.
    Ask,
    /// Send.
    On,
    /// Never send.
    Off,
}

impl Consent {
    /// From the setting's text; anything unknown is still a question.
    pub fn from_setting(s: &str) -> Self {
        match s {
            "on" => Consent::On,
            "off" => Consent::Off,
            _ => Consent::Ask,
        }
    }
    /// The setting's text.
    pub fn as_setting(self) -> &'static str {
        match self {
            Consent::Ask => "ask",
            Consent::On => "on",
            Consent::Off => "off",
        }
    }
}

/// Whether to show the question now: only when the answer is still "ask",
/// sending is compiled in, and a report actually waits. With nothing waiting
/// the one ask is not spent.
pub fn should_ask(setting: &str, waiting: usize) -> bool {
    Consent::from_setting(setting) == Consent::Ask && waiting > 0 && super::send::enabled()
}

/// Whether to upload in the background now.
pub fn should_send(setting: &str) -> bool {
    Consent::from_setting(setting) == Consent::On && super::send::enabled()
}

/// Save the answer. Declining also deletes every waiting report.
pub fn answer(store: &SettingsStore, yes: bool, crash_dir: &Path) {
    let c = if yes { Consent::On } else { Consent::Off };
    store.update(|s| s.crash_reports = c.as_setting().to_string());
    if !yes {
        for p in pending(crash_dir) {
            discard(&p);
        }
    }
}

/// The note under the body: how many reports wait.
pub fn waiting_note(n: usize) -> String {
    if n == 1 {
        "There is 1 report waiting from a previous crash.".to_string()
    } else {
        format!("There are {n} reports waiting from a previous crash.")
    }
}

/// The viewer's heading for `n` reports.
pub fn viewer_heading(n: usize) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!(
        "{n} report{s} waiting. This is exactly what is uploaded — nothing is added on the way out."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn it_asks_once_and_only_with_something_to_send() {
        assert!(
            !should_ask("ask", 0),
            "nothing waiting: the ask is not spent"
        );
        assert!(should_ask("ask", 2));
        assert!(!should_ask("on", 2));
        assert!(!should_ask("off", 2));
        assert!(should_send("on"));
        assert!(!should_send("ask"));
        assert_eq!(Consent::from_setting("weird"), Consent::Ask);
    }

    #[test]
    fn declining_deletes_the_reports_and_both_answers_are_saved() {
        let d = TempDir::new("consent");
        let crashes = d.path().join("crashes");
        std::fs::create_dir_all(&crashes).unwrap();
        std::fs::write(crashes.join("crash-1.json"), "{}").unwrap();
        let store = SettingsStore::open(d.path().join("settings.json"));
        answer(&store, true, &crashes);
        assert_eq!(store.read(|s| s.crash_reports.clone()), "on");
        assert_eq!(pending(&crashes).len(), 1);
        answer(&store, false, &crashes);
        assert_eq!(store.read(|s| s.crash_reports.clone()), "off");
        assert!(pending(&crashes).is_empty());
    }

    #[test]
    fn the_words() {
        assert_eq!(
            waiting_note(1),
            "There is 1 report waiting from a previous crash."
        );
        assert_eq!(
            waiting_note(3),
            "There are 3 reports waiting from a previous crash."
        );
        assert!(viewer_heading(2).starts_with("2 reports waiting."));
        assert!(BODY.iter().all(|p| !p.to_lowercase().contains("macro ")));
    }
}
