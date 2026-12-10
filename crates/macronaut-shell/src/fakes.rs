// SPDX-License-Identifier: GPL-3.0-or-later
//! Recording fakes for every trait in [`crate::platform`] and for
//! [`crate::updater::http::Http`].
//!
//! Public so the app's and the FFI crate's tests can drive the shell the same
//! way this crate's own tests do. None of them touches the network, a real
//! process or the real data folder.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::platform::{
    Launcher, Notifier, PackageIdentity, ProcessProbe, RealFs, SignatureCheck, SignatureStatus,
    Sleeper, SwapFs, WallClock,
};
use crate::updater::http::{Http, HttpError, Response};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // A poisoned fake only means another test thread panicked; the data is
    // still what that thread left, which is what a test wants to see.
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A process table: the pids in it are alive.
#[derive(Debug, Default)]
pub struct FakeProbe {
    alive: Mutex<HashSet<u32>>,
    asked: AtomicUsize,
    /// When set, a pid dies after it has been asked about this many times.
    dies_after: Mutex<Option<usize>>,
}

impl FakeProbe {
    /// No process is alive.
    pub fn none_alive() -> Self {
        Self::default()
    }
    /// These pids are alive.
    pub fn alive(pids: &[u32]) -> Self {
        let p = Self::default();
        lock(&p.alive).extend(pids.iter().copied());
        p
    }
    /// Every pid stays alive until it has been asked about `n` times in total.
    pub fn dies_after(self, n: usize) -> Self {
        *lock(&self.dies_after) = Some(n);
        self
    }
    /// How often a liveness question was asked.
    pub fn times_asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl ProcessProbe for FakeProbe {
    fn is_alive(&self, pid: u32) -> bool {
        let n = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(limit) = *lock(&self.dies_after)
            && n > limit
        {
            return false;
        }
        lock(&self.alive).contains(&pid)
    }
}

/// Records every message box instead of showing it.
#[derive(Debug, Default)]
pub struct RecordingNotifier {
    shown: Mutex<Vec<(String, String)>>,
}

impl RecordingNotifier {
    /// Every `(title, message)` shown so far.
    pub fn shown(&self) -> Vec<(String, String)> {
        lock(&self.shown).clone()
    }
}

impl Notifier for RecordingNotifier {
    fn error(&self, title: &str, message: &str) {
        lock(&self.shown).push((title.to_string(), message.to_string()));
    }
}

/// A monotonic clock that only moves when something sleeps.
#[derive(Debug, Default)]
pub struct FakeSleeper {
    now: Mutex<Duration>,
    sleeps: Mutex<Vec<Duration>>,
}

impl FakeSleeper {
    /// Every sleep asked for, in order.
    pub fn sleeps(&self) -> Vec<Duration> {
        lock(&self.sleeps).clone()
    }
    /// Total time slept.
    pub fn slept(&self) -> Duration {
        *lock(&self.now)
    }
}

impl Sleeper for FakeSleeper {
    fn monotonic(&self) -> Duration {
        *lock(&self.now)
    }
    fn sleep(&self, d: Duration) {
        *lock(&self.now) += d;
        lock(&self.sleeps).push(d);
    }
}

/// A settable wall clock.
#[derive(Debug, Default)]
pub struct FakeClock {
    now: Mutex<f64>,
}

impl FakeClock {
    /// A clock showing `epoch`.
    pub fn at(epoch: f64) -> Self {
        FakeClock {
            now: Mutex::new(epoch),
        }
    }
    /// Move the clock by `secs`.
    pub fn advance(&self, secs: f64) {
        *lock(&self.now) += secs;
    }
}

impl WallClock for FakeClock {
    fn now(&self) -> f64 {
        *lock(&self.now)
    }
}

/// One recorded start of a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spawned {
    /// The program.
    pub exe: PathBuf,
    /// Its arguments.
    pub args: Vec<OsString>,
    /// Whether it was put in its own process group.
    pub new_group: bool,
}

/// Records program starts instead of making them.
#[derive(Debug, Default)]
pub struct RecordingLauncher {
    spawned: Mutex<Vec<Spawned>>,
    fail: Mutex<bool>,
}

impl RecordingLauncher {
    /// A launcher whose every start fails.
    pub fn failing() -> Self {
        let l = Self::default();
        *lock(&l.fail) = true;
        l
    }
    /// Every start asked for.
    pub fn spawned(&self) -> Vec<Spawned> {
        lock(&self.spawned).clone()
    }
}

impl Launcher for RecordingLauncher {
    fn spawn_detached(&self, exe: &Path, args: &[OsString], new_group: bool) -> io::Result<()> {
        lock(&self.spawned).push(Spawned {
            exe: exe.to_path_buf(),
            args: args.to_vec(),
            new_group,
        });
        if *lock(&self.fail) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "fake launch failure",
            ));
        }
        Ok(())
    }
}

/// A fixed package-identity answer.
#[derive(Debug, Default, Clone, Copy)]
pub struct FakeIdentity(pub bool);

impl PackageIdentity for FakeIdentity {
    fn has_package_identity(&self) -> bool {
        self.0
    }
}

/// A fixed signature verdict.
#[derive(Debug, Clone)]
pub struct FakeSignature(pub SignatureStatus);

impl FakeSignature {
    /// Every file is unsigned.
    pub fn unsigned() -> Self {
        FakeSignature(SignatureStatus {
            trusted: false,
            reason: "not signed".into(),
        })
    }
    /// Every file is signed and trusted.
    pub fn trusted() -> Self {
        FakeSignature(SignatureStatus {
            trusted: true,
            reason: "signed".into(),
        })
    }
}

impl SignatureCheck for FakeSignature {
    fn status(&self, _path: &Path) -> SignatureStatus {
        self.0.clone()
    }
}

/// Which swap operation a [`FailingFs`] should break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsOp {
    /// [`SwapFs::rename`].
    Rename,
    /// [`SwapFs::copy`].
    Copy,
}

/// The real file system, except that chosen calls fail.
///
/// `fail(op, n)` makes the `n`-th call (1-based) of that operation fail; all
/// other calls do the real thing on real files.
#[derive(Debug, Default)]
pub struct FailingFs {
    fail: Mutex<Vec<(FsOp, usize)>>,
    renames: AtomicUsize,
    copies: AtomicUsize,
}

impl FailingFs {
    /// Make the `n`-th call of `op` fail.
    pub fn fail(self, op: FsOp, n: usize) -> Self {
        lock(&self.fail).push((op, n));
        self
    }
    fn should_fail(&self, op: FsOp, n: usize) -> bool {
        lock(&self.fail).iter().any(|&(o, k)| o == op && k == n)
    }
}

impl SwapFs for FailingFs {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let n = self.renames.fetch_add(1, Ordering::SeqCst) + 1;
        if self.should_fail(FsOp::Rename, n) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the file is locked",
            ));
        }
        RealFs.rename(from, to)
    }
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        let n = self.copies.fetch_add(1, Ordering::SeqCst) + 1;
        if self.should_fail(FsOp::Copy, n) {
            return Err(io::Error::other("disk full"));
        }
        RealFs.copy(from, to)
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        RealFs.remove_file(path)
    }
    fn exists(&self, path: &Path) -> bool {
        RealFs.exists(path)
    }
}

/// One canned answer of [`FakeHttp`].
#[derive(Clone, Debug)]
pub enum FakeReply {
    /// A 2xx answer with this body; `content_length` is what the server
    /// claims, which may differ from the body on purpose.
    Body {
        /// The bytes served.
        body: Vec<u8>,
        /// The `Content-Length` header, if any.
        content_length: Option<u64>,
    },
    /// The request fails like this.
    Fail(HttpError),
    /// The server answers 3xx to this URL; the client follows it, like the
    /// real one does (ureq follows up to 10 redirects of a GET).
    Redirect(String),
}

impl FakeReply {
    /// A body with a truthful `Content-Length`.
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        let body = body.into();
        let n = body.len() as u64;
        FakeReply::Body {
            body,
            content_length: Some(n),
        }
    }
    /// An HTTP status error.
    pub fn status(code: u16) -> Self {
        FakeReply::Fail(HttpError::Status(code))
    }
    /// A redirect to `to`, followed by the client.
    pub fn redirect(to: &str) -> Self {
        FakeReply::Redirect(to.to_string())
    }
    /// A dropped connection, which is worth a retry.
    pub fn reset() -> Self {
        FakeReply::Fail(HttpError::Transport {
            transient: true,
            message: "Remote end closed connection without response".into(),
        })
    }
    /// A transport failure that is not worth a retry.
    pub fn unreachable() -> Self {
        FakeReply::Fail(HttpError::Transport {
            transient: false,
            message: "host not found".into(),
        })
    }
}

/// One request [`FakeHttp`] saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeCall {
    /// `GET` or `POST`.
    pub method: &'static str,
    /// The URL.
    pub url: String,
    /// The extra headers sent.
    pub headers: Vec<(String, String)>,
    /// The body of a POST.
    pub body: Vec<u8>,
}

/// An HTTP client with canned answers per URL.
///
/// Answers queued for a URL are used in order; the last one repeats. A URL
/// with no answer fails as unreachable, so a test can never wander onto the
/// network by accident.
#[derive(Debug, Default)]
pub struct FakeHttp {
    gets: Mutex<HashMap<String, VecDeque<FakeReply>>>,
    posts: Mutex<HashMap<String, VecDeque<Result<u16, HttpError>>>>,
    calls: Mutex<Vec<FakeCall>>,
}

impl FakeHttp {
    /// An empty fake.
    pub fn new() -> Self {
        Self::default()
    }
    /// Queue an answer for a GET of `url`.
    pub fn on(&self, url: &str, reply: FakeReply) -> &Self {
        lock(&self.gets)
            .entry(url.to_string())
            .or_default()
            .push_back(reply);
        self
    }
    /// Queue an answer for a POST to `url`.
    pub fn on_post(&self, url: &str, reply: Result<u16, HttpError>) -> &Self {
        lock(&self.posts)
            .entry(url.to_string())
            .or_default()
            .push_back(reply);
        self
    }
    /// Every request so far.
    pub fn calls(&self) -> Vec<FakeCall> {
        lock(&self.calls).clone()
    }
    /// How many requests went to `url`.
    pub fn count(&self, url: &str) -> usize {
        lock(&self.calls).iter().filter(|c| c.url == url).count()
    }

    fn next<T: Clone>(map: &Mutex<HashMap<String, VecDeque<T>>>, url: &str) -> Option<T> {
        let mut m = lock(map);
        let q = m.get_mut(url)?;
        if q.len() > 1 {
            q.pop_front()
        } else {
            q.front().cloned()
        }
    }

    fn record(&self, method: &'static str, url: &str, headers: &[(&str, &str)], body: &[u8]) {
        lock(&self.calls).push(FakeCall {
            method,
            url: url.to_string(),
            headers: headers
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
            body: body.to_vec(),
        });
    }
}

impl Http for FakeHttp {
    fn open(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        _timeout: Duration,
    ) -> Result<Response, HttpError> {
        self.record("GET", url, headers, &[]);
        let mut url = url.to_string();
        let mut reply = Self::next(&self.gets, &url);
        for _ in 0..10 {
            let Some(FakeReply::Redirect(to)) = reply else {
                break;
            };
            reply = Self::next(&self.gets, &to);
            url = to;
        }
        match reply {
            Some(FakeReply::Body {
                body,
                content_length,
            }) => Ok(Response {
                content_length,
                body: Box::new(io::Cursor::new(body)),
            }),
            Some(FakeReply::Fail(e)) => Err(e),
            // Still redirecting after ten hops: the client gives up.
            Some(FakeReply::Redirect(_)) => Err(HttpError::Status(302)),
            None => Err(HttpError::Transport {
                transient: false,
                message: format!("no fake answer for {url}"),
            }),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        _timeout: Duration,
    ) -> Result<u16, HttpError> {
        self.record("POST", url, headers, body);
        Self::next(&self.posts, url).unwrap_or_else(|| {
            Err(HttpError::Transport {
                transient: false,
                message: format!("no fake answer for {url}"),
            })
        })
    }
}
