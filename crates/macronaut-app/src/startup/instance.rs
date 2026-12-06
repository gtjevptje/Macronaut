// SPDX-License-Identifier: GPL-3.0-or-later
//! One running copy at a time. Two copies meant two global hooks on the
//! same F8, so a second launch now brings the first copy's window to the
//! front and exits 0. Apply mode and `--selftest` never get here, and a
//! development screenshot run takes no lock (it must neither block nor be
//! blocked by the copy the user is working in).

use super::launch::WindowArgs;

/// The start of the main window's title, which a second launch looks for.
pub const TITLE_PREFIX: &str = "Macronaut · ";

/// The main window's title: `Macronaut · <version>`.
pub fn window_title() -> String {
    format!("{TITLE_PREFIX}{}", macronaut_shell::version::APP_VERSION)
}

/// What a window start does about other copies.
#[derive(Debug)]
pub enum Gate<G> {
    /// Go on; hold the guard (if any) for as long as the app runs.
    Proceed(Option<G>),
    /// Another copy runs and was asked to show itself: exit 0.
    Exit,
}

/// Decides for one window start. `claim` takes the lock and returns its
/// guard, or `None` when another copy holds it; `show_first` asks that copy
/// to come to the front.
pub fn gate<G>(
    args: &WindowArgs,
    claim: impl FnOnce() -> Option<G>,
    show_first: impl FnOnce(),
) -> Gate<G> {
    if args.is_screenshot() {
        return Gate::Proceed(None);
    }
    match claim() {
        Some(g) => Gate::Proceed(Some(g)),
        None => {
            show_first();
            Gate::Exit
        }
    }
}

/// The real lock: the named mutex of `macronaut_win::process`.
pub fn claim() -> Option<macronaut_win::process::InstanceGuard> {
    use macronaut_win::process::{INSTANCE_MUTEX, Instance, single_instance};
    match single_instance(INSTANCE_MUTEX) {
        Instance::First(g) => Some(g),
        Instance::Second => None,
    }
}

/// The real "come to the front": raise the first copy's window (this
/// process may, as the user just started it) and set the show event for a
/// copy that sits in the tray with no window to find.
pub fn show_first() {
    use macronaut_win::process::{SHOW_EVENT, bring_to_front, signal_show};
    let raised = bring_to_front(TITLE_PREFIX);
    let told = signal_show(SHOW_EVENT);
    tracing::info!(
        raised,
        told,
        "another copy is running; it was asked to show itself"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::PathBuf;

    #[test]
    fn the_first_copy_runs_and_keeps_its_guard() {
        let shown = Cell::new(false);
        let g = gate(&WindowArgs::default(), || Some(7), || shown.set(true));
        assert!(matches!(g, Gate::Proceed(Some(7))));
        assert!(!shown.get());
    }

    #[test]
    fn a_second_copy_shows_the_first_and_exits() {
        let shown = Cell::new(false);
        let g = gate::<u8>(&WindowArgs::default(), || None, || shown.set(true));
        assert!(matches!(g, Gate::Exit));
        assert!(shown.get());
    }

    #[test]
    fn a_screenshot_run_takes_no_lock() {
        let args = WindowArgs {
            screenshot: Some(PathBuf::from("x.png")),
            ..Default::default()
        };
        let asked = Cell::new(false);
        let g = gate::<u8>(
            &args,
            || {
                asked.set(true);
                None
            },
            || {},
        );
        assert!(matches!(g, Gate::Proceed(None)));
        assert!(!asked.get());
    }

    #[test]
    fn the_title_is_what_a_second_launch_looks_for() {
        assert!(window_title().starts_with(TITLE_PREFIX));
        assert!(window_title().ends_with(macronaut_shell::version::APP_VERSION));
    }
}
