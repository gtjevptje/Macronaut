// SPDX-License-Identifier: GPL-3.0-or-later
//! Taking the user's name out of anything a report keeps.
//!
//! Every path in a stack trace runs through `C:\Users\<name>`, and the
//! Windows account name is very often a real person's name. It carries no
//! diagnostic value, so it is never written to disk at all.

/// Replaces the home path and the account name.
#[derive(Clone, Debug, Default)]
pub struct Scrubber {
    home: Option<String>,
    names: Vec<String>,
}

impl Scrubber {
    /// From the environment: the home folder ([`crate::paths::home_dir`]) and
    /// `USERNAME` / `USER`.
    pub fn from_env() -> Self {
        let home = crate::paths::home_dir().map(|h| h.to_string_lossy().into_owned());
        let names = ["USERNAME", "USER"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .collect();
        Scrubber::new(home, names)
    }

    /// With an explicit home path and account names.
    pub fn new(home: Option<String>, names: Vec<String>) -> Self {
        Scrubber {
            home: home.filter(|h| !h.is_empty()),
            // A one- or two-letter name would shred every unrelated word that
            // happens to contain those letters.
            names: names
                .into_iter()
                .filter(|n| n.chars().count() >= 3)
                .collect(),
        }
    }

    /// `text` with the home path (as is, forward-slashed and lowercased)
    /// replaced by `%HOME%` and the account names by `%USER%`.
    pub fn scrub(&self, text: &str) -> String {
        let mut out = text.to_string();
        if let Some(home) = &self.home {
            out = out.replace(home.as_str(), "%HOME%");
            out = out.replace(&home.replace('\\', "/"), "%HOME%");
            out = out.replace(&home.to_lowercase(), "%HOME%");
        }
        for n in &self.names {
            out = out.replace(n.as_str(), "%USER%");
        }
        out
    }

    /// [`Self::scrub`] for JSON text, where every backslash of the home
    /// path is written twice.
    pub fn scrub_json(&self, text: &str) -> String {
        let mut out = text.to_string();
        if let Some(home) = &self.home {
            let escaped = home.replace('\\', "\\\\");
            out = out.replace(&escaped, "%HOME%");
            out = out.replace(&escaped.to_lowercase(), "%HOME%");
        }
        self.scrub(&out)
    }
}

/// The first `n` characters of `s`.
pub fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Spec item 50.
    #[test]
    fn the_users_name_never_reaches_a_report() {
        let s = Scrubber::new(Some(r"C:\Users\Gerrit".into()), vec!["Gerrit".into()]);
        let t = s.scrub(
            r#"File "C:\Users\Gerrit\x.py" and c:\users\gerrit\y and C:/Users/Gerrit/z, Gerrit"#,
        );
        assert!(!t.to_lowercase().contains("gerrit"), "{t}");
        assert!(t.contains("%HOME%\\x.py"));
        assert!(t.ends_with("%USER%"));
    }

    #[test]
    fn a_short_username_is_not_used_to_shred_unrelated_words() {
        let s = Scrubber::new(None, vec!["ab".into()]);
        assert_eq!(s.scrub("table about"), "table about");
    }

    #[test]
    fn json_text_loses_the_escaped_home_path_too() {
        let s = Scrubber::new(Some(r"C:\Users\Gerrit".into()), vec!["Gerrit".into()]);
        let t = s.scrub_json(r#"{"image":"C:\\Users\\Gerrit\\a.png"}"#);
        assert_eq!(t, r#"{"image":"%HOME%\\a.png"}"#);
    }

    #[test]
    fn cut_counts_characters() {
        assert_eq!(cut("héllo", 2), "hé");
    }
}
