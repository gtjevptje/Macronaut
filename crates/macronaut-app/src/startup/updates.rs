// SPDX-License-Identifier: GPL-3.0-or-later
//! The updater inside the running app: when
//! a check starts, what each answer of the worker does to the Updates card
//! (`App.updates`) and the update dialog, and "Install and restart", which
//! hands over to the downloaded exe exactly as 2.3.7 did.
//!
//! A Store copy never checks (the Store updates it); a development build
//! checks and reports but never downloads or replaces anything.

use super::Facts;
use super::worker::{DownloadTo, Job, Msg};
use crate::ui::settings::updates::{UpdateChannel, UpdateState, UpdateStatus};
use macronaut_shell::platform::{Launcher, SignatureCheck, WallClock};
use macronaut_shell::settings::Settings;
use macronaut_shell::updater::UpdateError;
use macronaut_shell::updater::apply::{REQUIRE_SIGNATURE, StartUpdate, start_update};
use macronaut_shell::updater::check::{
    auto_check_due, manifest_url, should_auto_download, worth_offering,
};
use macronaut_shell::updater::log::UpdateLog;
use macronaut_shell::updater::manifest::UpdateInfo;
use macronaut_shell::version::APP_VERSION;
use std::path::{Path, PathBuf};

/// The status line of the dialog when a development build finds a release.
pub const SOURCE_STATUS: &str =
    "Running from source, so there is nothing to replace — update with a git pull instead.";
/// The status line while the file is on its way.
pub const DOWNLOADING: &str = "Downloading…";

/// What the window knows about the update in this session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateFlow {
    /// A check or download is running (only one at a time).
    pub busy: bool,
    /// The running job goes on to download what it finds.
    pub downloading: bool,
    /// The newer release found.
    pub info: Option<UpdateInfo>,
    /// The verified file, ready to install.
    pub staged: Option<PathBuf>,
    /// Bytes downloaded and the total (0 = unknown).
    pub progress: Option<(u64, u64)>,
    /// The last failure of a check or download.
    pub error: Option<String>,
}

/// How this copy is updated.
pub fn channel(facts: &Facts) -> UpdateChannel {
    if facts.store_managed {
        UpdateChannel::Store
    } else if facts.development {
        UpdateChannel::Source
    } else {
        UpdateChannel::Direct
    }
}

fn job(
    flow: &mut UpdateFlow,
    settings: &Settings,
    facts: &Facts,
    updates_dir: &Path,
    automatic: bool,
) -> Job {
    flow.busy = true;
    let download = should_auto_download(settings, facts.development).then(|| DownloadTo {
        dir: updates_dir.to_path_buf(),
        installed_copy: facts.installed_copy,
    });
    flow.downloading = download.is_some();
    Job::Update {
        url: manifest_url(settings),
        current: APP_VERSION.to_string(),
        automatic,
        skip_version: settings.skip_version.clone(),
        download,
    }
}

/// The automatic check at 4 s: `None` unless it is on, six hours have
/// passed and this is not a Store copy. `last_update_check` is set to `now`
/// before the check (the caller saves it at once), so a crash during the
/// check does not repeat it at every start.
pub fn start_auto(
    flow: &mut UpdateFlow,
    settings: &mut Settings,
    facts: &Facts,
    updates_dir: &Path,
    now: f64,
) -> Option<Job> {
    if facts.store_managed || flow.busy || !auto_check_due(settings, now) {
        return None;
    }
    settings.last_update_check = now;
    Some(job(flow, settings, facts, updates_dir, true))
}

/// "Check now" (the card has already forgotten a skipped version and shows
/// `Checking…`). `None` while a check runs or in a Store copy.
pub fn start_manual(
    flow: &mut UpdateFlow,
    settings: &Settings,
    facts: &Facts,
    updates_dir: &Path,
) -> Option<Job> {
    if facts.store_managed || flow.busy {
        return None;
    }
    flow.error = None;
    Some(job(flow, settings, facts, updates_dir, false))
}

/// What an answer of the worker asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing more.
    None,
    /// Open the update dialog.
    OpenDialog,
    /// Save the settings now (`pending_update` changed).
    SaveSettings,
}

/// Applies one message of an update job.
pub fn on_msg(
    flow: &mut UpdateFlow,
    state: &mut UpdateState,
    settings: &mut Settings,
    msg: Msg,
) -> Effect {
    match msg {
        Msg::Checked { automatic, result } => {
            let found = match result {
                Ok(Some(info)) if !automatic || worth_offering(&info, settings) => info,
                Ok(_) => {
                    flow.busy = false;
                    state.status = if automatic {
                        UpdateStatus::Idle
                    } else {
                        UpdateStatus::UpToDate
                    };
                    return Effect::None;
                }
                Err(e) => {
                    flow.busy = false;
                    if automatic {
                        // Offline users are never nagged at start-up.
                        tracing::info!(error = %e, "startup update check failed (not shown)");
                    } else {
                        flow.error = Some(e.to_string());
                        state.status = UpdateStatus::Failed {
                            message: e.to_string(),
                        };
                    }
                    return Effect::None;
                }
            };
            state.status = UpdateStatus::Available {
                version: found.version.clone(),
            };
            flow.info = Some(found);
            if flow.downloading {
                state.status = UpdateStatus::Downloading { percent: 0 };
            } else {
                flow.busy = false;
            }
            if automatic {
                Effect::OpenDialog
            } else {
                Effect::None
            }
        }
        Msg::Progress(done, total) => {
            flow.progress = Some((done, total));
            let percent = done
                .saturating_mul(100)
                .checked_div(total)
                .map_or(0, |p| p.min(100) as u8);
            state.status = UpdateStatus::Downloading { percent };
            Effect::None
        }
        Msg::Staged(Ok(path)) => {
            flow.busy = false;
            flow.staged = Some(path);
            flow.progress = None;
            state.status = UpdateStatus::Ready;
            if let Some(info) = &flow.info {
                settings.pending_update = info.version.clone();
            }
            Effect::SaveSettings
        }
        Msg::Staged(Err(e)) => {
            flow.busy = false;
            flow.progress = None;
            flow.error = Some(e.to_string());
            state.status = UpdateStatus::Failed {
                message: e.to_string(),
            };
            Effect::None
        }
        Msg::Counted(_)
        | Msg::EventsCounted(_)
        | Msg::CrashesSent { .. }
        | Msg::FeedbackSent(_) => Effect::None,
    }
}

/// The dialog's status line for the current state.
pub fn dialog_status(flow: &UpdateFlow, facts: &Facts) -> String {
    if let Some(e) = &flow.error {
        return e.clone();
    }
    if facts.development {
        return SOURCE_STATUS.into();
    }
    if flow.staged.is_some() {
        return "Downloaded and verified — ready to install.".into();
    }
    if flow.busy {
        return DOWNLOADING.into();
    }
    String::new()
}

/// What Install and restart needs besides the flow.
pub struct InstallEnv<'a> {
    /// Starts the staged exe or the installer.
    pub launcher: &'a dyn Launcher,
    /// The Authenticode check.
    pub signature: &'a dyn SignatureCheck,
    /// `update.log`.
    pub log: &'a UpdateLog,
    /// Stamps the log.
    pub clock: &'a dyn WallClock,
}

/// Hands over to the staged file: the exe in apply mode with
/// `--apply-update --target <this exe> --pid <this pid> --relaunch`, or the
/// installer with its silent flags. On `Ok` the caller quits at once (the
/// new exe waits for this pid to end); on `Err` it shows the message.
pub fn install(flow: &UpdateFlow, facts: &Facts, env: &InstallEnv<'_>) -> Result<(), UpdateError> {
    let staged = flow.staged.as_deref().ok_or(UpdateError::StagedMissing)?;
    let Some(exe) = facts.exe.as_deref() else {
        return Err(UpdateError::UpdaterSpawn(
            "the running program's path is unknown".into(),
        ));
    };
    start_update(&StartUpdate {
        staged,
        own_exe: exe,
        own_pid: facts.pid,
        relaunch: true,
        store_managed: facts.store_managed,
        development: facts.development,
        launcher: env.launcher,
        signature: env.signature,
        require_signature: REQUIRE_SIGNATURE,
        log: env.log,
        clock: env.clock,
    })
}

#[cfg(test)]
#[path = "updates_tests.rs"]
mod tests;
