// SPDX-License-Identifier: GPL-3.0-or-later
//! The network work of the app, off the window thread: the update check
//! and download, the usage counter, the crash-report upload. Each job
//! reports back through messages the window reads on its next frame; the
//! window owns the settings, so a job never writes them itself.
//!
//! [`run_job`] is the whole of a job and runs on any [`Http`], so the tests
//! drive it with the shell crate's fake and never reach the network.

use macronaut_shell::crash::send;
use macronaut_shell::platform::Sleeper;
use macronaut_shell::updater::UpdateError;
use macronaut_shell::updater::check::check;
use macronaut_shell::updater::download::Downloader;
use macronaut_shell::updater::http::Http;
use macronaut_shell::updater::manifest::UpdateInfo;
use macronaut_shell::usage;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

/// A download the check goes on to, when it finds something.
#[derive(Clone, Debug, PartialEq)]
pub struct DownloadTo {
    /// `<data>\updates`.
    pub dir: PathBuf,
    /// The installer took this copy in: fetch the installer asset.
    pub installed_copy: bool,
}

/// One piece of work.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    /// Look for a newer release, and download it when `download` says so.
    Update {
        /// The manifest URL (the setting's override or the built-in one).
        url: String,
        /// The running version.
        current: String,
        /// Started by the timer (errors stay silent) or by Check now.
        automatic: bool,
        /// The version the user chose to skip: found, it is not downloaded.
        skip_version: String,
        /// Where to stage a found release; `None` only reports it.
        download: Option<DownloadTo>,
    },
    /// Count this copy for the day and week.
    Usage {
        /// The counter assets still to fetch.
        assets: Vec<&'static str>,
    },
    /// Count activity events (a run, the feedback box): one GET each.
    Events {
        /// Waiting tokens, as `usage::happened` and `usage::pending` give.
        tokens: Vec<String>,
    },
    /// Send what the user wrote in the Give feedback box, once.
    Feedback {
        /// The text, address and attachments.
        feedback: macronaut_shell::crash::feedback::Feedback,
        /// Unix time, for the envelope.
        now: f64,
    },
    /// Upload the waiting crash reports.
    CrashUpload {
        /// `<data>\crashes`.
        dir: PathBuf,
        /// Unix time, for the envelope.
        now: f64,
    },
}

/// What a job reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// The check's answer.
    Checked {
        /// Started by the timer.
        automatic: bool,
        /// A newer release, none, or why the check failed.
        result: Result<Option<UpdateInfo>, UpdateError>,
    },
    /// Bytes downloaded of the total (0 = unknown).
    Progress(u64, u64),
    /// The download ended: the verified file, or why not.
    Staged(Result<PathBuf, UpdateError>),
    /// The counter assets fetched.
    Counted(Vec<&'static str>),
    /// The activity tokens counted (a final 200 each).
    EventsCounted(Vec<String>),
    /// The feedback went (`Ok`) or why not, in words for the dialog.
    FeedbackSent(Result<(), String>),
    /// Crash reports sent and still waiting.
    CrashesSent {
        /// Uploaded now.
        sent: usize,
        /// Still on disk.
        remaining: usize,
    },
}

/// Runs `job` to the end, reporting through `send`. `cancel` stops a
/// download between blocks.
pub fn run_job(
    job: &Job,
    http: &dyn Http,
    sleeper: &dyn Sleeper,
    cancel: &AtomicBool,
    send: &mut dyn FnMut(Msg),
) {
    match job {
        Job::Update {
            url,
            current,
            automatic,
            skip_version,
            download,
        } => {
            // A Store build never gets here: the caller does not start it.
            let result = check(current, false, http, sleeper, url);
            let found = result
                .as_ref()
                .ok()
                .cloned()
                .flatten()
                .filter(|i| i.version != *skip_version);
            send(Msg::Checked {
                automatic: *automatic,
                result,
            });
            if let (Some(info), Some(to)) = (found, download) {
                let d = Downloader {
                    http,
                    sleeper,
                    dest_dir: to.dir.clone(),
                    store_managed: false,
                    installed_copy: to.installed_copy,
                };
                let staged = d.download(
                    &info,
                    &mut |done, total| {
                        send(Msg::Progress(done, total));
                    },
                    &|| cancel.load(Ordering::SeqCst),
                );
                send(Msg::Staged(staged));
            }
        }
        Job::Usage { assets } => {
            let mut counted = Vec::new();
            for &name in assets {
                // One plain GET each; any answer that is not a final 2xx,
                // or no answer, leaves it unmarked for the next launch.
                if usage::send(http, sleeper, name) {
                    counted.push(name);
                }
            }
            send(Msg::Counted(counted));
        }
        Job::Events { tokens } => {
            // Like the start's counts: a failure stays waiting for the
            // next launch, no retry here.
            let counted = tokens
                .iter()
                .filter(|t| usage::send_token(http, sleeper, t))
                .cloned()
                .collect();
            send(Msg::EventsCounted(counted));
        }
        Job::Feedback { feedback, now } => {
            let scrubber = macronaut_shell::crash::scrub::Scrubber::from_env();
            let result = macronaut_shell::crash::feedback::send_feedback(
                http,
                feedback,
                &scrubber,
                send::SENTRY_DSN,
                *now,
            )
            .map_err(|e| {
                tracing::info!(error = ?e, "feedback could not be sent");
                e.to_string()
            });
            send(Msg::FeedbackSent(result));
        }
        Job::CrashUpload { dir, now } => {
            let (sent, remaining) =
                send::send_pending(http, dir, send::SENTRY_DSN, send::MAX_PER_LAUNCH, *now);
            send(Msg::CrashesSent { sent, remaining });
        }
    }
}

/// Starts jobs on threads of their own with the real HTTP client.
#[derive(Clone)]
pub struct Spawner {
    tx: Sender<Msg>,
    http: Arc<dyn Http>,
    wake: Option<egui::Context>,
    /// Set on quit: a download in progress stops at its next block.
    pub cancel: Arc<AtomicBool>,
}

impl Spawner {
    /// Jobs report to `tx`; `wake` gets a repaint per message so the window
    /// reads it at once.
    pub fn new(tx: Sender<Msg>, http: Arc<dyn Http>, wake: Option<egui::Context>) -> Self {
        Spawner {
            tx,
            http,
            wake,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Run `job` on a new thread.
    pub fn spawn(&self, job: Job) {
        let me = self.clone();
        let started = std::thread::Builder::new()
            .name("macronaut-net".into())
            .spawn(move || {
                let sleeper = macronaut_shell::platform::SystemSleeper::new();
                let mut send = |m: Msg| {
                    // The window may be gone already; nothing to tell then.
                    let _ = me.tx.send(m);
                    if let Some(ctx) = &me.wake {
                        ctx.request_repaint();
                    }
                };
                run_job(&job, me.http.as_ref(), &sleeper, &me.cancel, &mut send);
            });
        if let Err(e) = started {
            tracing::warn!(error = %e, "a background job could not start");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macronaut_shell::fakes::{FakeHttp, FakeReply, FakeSleeper};
    use macronaut_shell::updater::download::sha256_file;

    const URL: &str = "https://example.test/update.json";

    fn run(job: &Job, http: &FakeHttp) -> Vec<Msg> {
        let mut out = Vec::new();
        run_job(
            job,
            http,
            &FakeSleeper::default(),
            &AtomicBool::new(false),
            &mut |m| out.push(m),
        );
        out
    }

    #[test]
    fn feedback_is_sent_once_and_its_answer_reported() {
        let sentry = "https://o4511846076579840.ingest.de.sentry.io/api/4511846183338064/envelope/";
        let job = Job::Feedback {
            feedback: macronaut_shell::crash::feedback::Feedback {
                message: "hi".into(),
                ..Default::default()
            },
            now: 0.0,
        };
        let http = FakeHttp::new();
        http.on_post(sentry, Ok(200));
        assert_eq!(run(&job, &http), [Msg::FeedbackSent(Ok(()))]);
        assert_eq!(http.count(sentry), 1);
        let http = FakeHttp::new();
        http.on_post(sentry, Ok(503));
        let msgs = run(&job, &http);
        assert!(matches!(&msgs[..], [Msg::FeedbackSent(Err(e))] if e.contains("503")));
        assert_eq!(
            http.count(sentry),
            1,
            "no retry: the dialog offers Try again"
        );
    }

    #[test]
    fn a_check_without_a_download_only_reports() {
        let http = FakeHttp::new();
        http.on(URL, FakeReply::status(404));
        let job = Job::Update {
            url: URL.into(),
            current: "2.5.0".into(),
            automatic: false,
            skip_version: String::new(),
            download: None,
        };
        assert_eq!(
            run(&job, &http),
            [Msg::Checked {
                automatic: false,
                result: Err(UpdateError::NoReleases)
            }]
        );
    }

    #[test]
    fn the_counter_marks_only_what_it_fetched() {
        let http = FakeHttp::new();
        http.on(&usage::count_url(usage::DAY_ASSET), FakeReply::ok("ok"));
        http.on(&usage::count_url(usage::WEEK_ASSET), FakeReply::status(500));
        let job = Job::Usage {
            assets: vec![usage::DAY_ASSET, usage::WEEK_ASSET],
        };
        assert_eq!(run(&job, &http), [Msg::Counted(vec![usage::DAY_ASSET])]);
        let url = usage::count_url(usage::DAY_ASSET);
        assert_eq!(url, format!("{}?e=day", usage::COUNTER_URL));
    }

    #[test]
    fn a_found_release_is_downloaded_verified_and_reported_in_order() {
        let dir = std::env::temp_dir().join(format!("mn-worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let body = vec![7u8; 300 * 1024];
        let probe = dir.join("probe.bin");
        std::fs::write(&probe, &body).unwrap();
        let sha = sha256_file(&probe).unwrap();
        let asset = "https://example.test/Macronaut.exe";
        http_manifest_and_asset(asset, &sha, &body, |http| {
            let job = Job::Update {
                url: URL.into(),
                current: "2.5.0".into(),
                automatic: true,
                skip_version: "8.0.0".into(),
                download: Some(DownloadTo {
                    dir: dir.join("updates"),
                    installed_copy: false,
                }),
            };
            let msgs = run(&job, http);
            assert!(
                matches!(&msgs[0], Msg::Checked { automatic: true, result: Ok(Some(i)) } if i.version == "9.0.0")
            );
            assert!(matches!(msgs[1], Msg::Progress(262_144, 307_200)));
            assert!(
                matches!(msgs.last(), Some(Msg::Staged(Ok(p))) if p.ends_with("Macronaut-9.0.0.exe"))
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn http_manifest_and_asset(asset: &str, sha: &str, body: &[u8], f: impl FnOnce(&FakeHttp)) {
        let http = FakeHttp::new();
        let manifest = serde_json::json!({
            "version": "9.0.0", "url": asset, "sha256": sha, "size": body.len(),
        });
        http.on(URL, FakeReply::ok(manifest.to_string()));
        http.on(asset, FakeReply::ok(body.to_vec()));
        f(&http);
    }
}
