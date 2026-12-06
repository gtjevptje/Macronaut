// SPDX-License-Identifier: GPL-3.0-or-later
//! The HTTP seam and the transport rules on top of it: HTTPS
//! only, retry a dropped connection but never an answer, and fall back to
//! the GitHub API when the web host refuses this client.

use std::io::Read;
use std::time::Duration;

use serde_json::Value;

use super::UpdateError;
use crate::platform::Sleeper;

/// Per-request timeout of update traffic.
pub const NETWORK_TIMEOUT: Duration = Duration::from_secs(15);
/// The waits between the three tries of a dropped connection.
pub const RETRY_DELAYS: [Duration; 2] = [Duration::from_millis(400), Duration::from_millis(1200)];
/// The API host used when the web host refuses.
pub const GITHUB_API: &str = "https://api.github.com";
/// Most bytes read of an API release listing.
pub const MAX_API_BYTES: u64 = 1 << 20;

/// What went wrong with one request.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HttpError {
    /// The server answered with a non-2xx status. A real answer: never
    /// retried.
    #[error("HTTP Error {0}")]
    Status(u16),
    /// The request never got an answer. `transient` marks a connection that
    /// died (reset, refused, timed out, closed early), worth another try.
    #[error("{message}")]
    Transport {
        /// Worth a retry.
        transient: bool,
        /// What happened, for the user-facing message.
        message: String,
    },
}

/// An answered request whose body has not been read yet.
pub struct Response {
    /// The `Content-Length` the server sent, if any.
    pub content_length: Option<u64>,
    /// The body.
    pub body: Box<dyn Read + Send>,
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Response")
            .field("content_length", &self.content_length)
            .finish_non_exhaustive()
    }
}

/// An HTTP client. The real one is [`super::net::UreqHttp`]; tests use
/// [`crate::fakes::FakeHttp`].
pub trait Http: Send + Sync {
    /// GET `url` with these extra headers. A non-2xx status is
    /// `Err(HttpError::Status)`. The User-Agent is the client's business.
    fn open(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<Response, HttpError>;

    /// POST `body` to `url`. Returns the status code, also for 4xx and 5xx;
    /// `Err` only when no answer came.
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        timeout: Duration,
    ) -> Result<u16, HttpError>;

    /// GET `url` and read at most `max_bytes` of the body.
    fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        max_bytes: u64,
        timeout: Duration,
    ) -> Result<Vec<u8>, HttpError> {
        let resp = self.open(url, headers, timeout)?;
        read_limited(resp.body, max_bytes)
    }
}

/// Read at most `max` bytes; a read failure is a transport failure.
pub fn read_limited(body: Box<dyn Read + Send>, max: u64) -> Result<Vec<u8>, HttpError> {
    let mut out = Vec::new();
    body.take(max)
        .read_to_end(&mut out)
        .map_err(|e| HttpError::Transport {
            transient: true,
            message: e.to_string(),
        })?;
    Ok(out)
}

/// True when `url` starts with `https://`, any case.
pub fn is_https(url: &str) -> bool {
    url.get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
}

/// Refuse a non-HTTPS URL with the user-facing message.
pub fn require_https(url: &str, what: &str) -> Result<(), UpdateError> {
    if is_https(url) {
        Ok(())
    } else {
        Err(UpdateError::Insecure {
            what: what.to_string(),
            url: url.to_string(),
        })
    }
}

/// Why a transport-level request failed: either a refused URL or what the
/// client said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GetError {
    /// The URL was not HTTPS; nothing was sent.
    Insecure(UpdateError),
    /// The request failed.
    Http(HttpError),
}

/// GET with the retry rule: up to three tries for a dropped connection
/// (waiting 0.4 s, then 1.2 s), no retry for an HTTP status or a failure
/// that is not transient.
pub fn get_retrying(
    http: &dyn Http,
    sleeper: &dyn Sleeper,
    url: &str,
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<Response, GetError> {
    require_https(url, "download").map_err(GetError::Insecure)?;
    for delay in RETRY_DELAYS {
        match http.open(url, headers, timeout) {
            Ok(r) => return Ok(r),
            Err(HttpError::Transport {
                transient: true,
                message,
            }) => {
                tracing::debug!(%url, %message, "dropped connection; retrying");
                sleeper.sleep(delay);
            }
            Err(e) => return Err(GetError::Http(e)),
        }
    }
    http.open(url, headers, timeout).map_err(GetError::Http)
}

/// The file name a release-asset URL ends in (query string cut off).
pub fn asset_name(url: &str) -> &str {
    let no_query = url.split('?').next().unwrap_or(url);
    let trimmed = no_query.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// `owner/repo` out of a `https://github.com/<owner>/<repo>/releases/…` URL.
pub fn repo_from_url(url: &str) -> Option<String> {
    const HEAD: &str = "https://github.com/";
    let head = url.get(..HEAD.len())?;
    if !head.eq_ignore_ascii_case(HEAD) {
        return None;
    }
    let rest = url.get(HEAD.len()..)?;
    let mut parts = rest.splitn(4, '/');
    let owner = parts.next().filter(|s| !s.is_empty())?;
    let repo = parts.next().filter(|s| !s.is_empty())?;
    let releases = parts.next()?;
    // The pattern needs a '/' after "releases", so a fourth part must exist.
    parts.next()?;
    if !releases.eq_ignore_ascii_case("releases") {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

/// The API URL that serves the latest release's asset `name`.
pub fn api_asset_url(
    http: &dyn Http,
    sleeper: &dyn Sleeper,
    name: &str,
    repo: &str,
    timeout: Duration,
) -> Result<String, UpdateError> {
    let api = format!("{GITHUB_API}/repos/{repo}/releases/latest");
    let resp = get_retrying(
        http,
        sleeper,
        &api,
        &[("Accept", "application/vnd.github+json")],
        timeout,
    )
    .map_err(|e| match e {
        GetError::Insecure(u) => u,
        GetError::Http(h) => UpdateError::Unreachable(h.to_string()),
    })?;
    let raw = read_limited(resp.body, MAX_API_BYTES + 1)
        .map_err(|e| UpdateError::Unreachable(e.to_string()))?;
    let data: Value = serde_json::from_slice(&raw).map_err(|_| UpdateError::ManifestNotJson)?;
    let assets = data
        .get("assets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for a in assets {
        let a_name = match a.get("name") {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
        if a_name == name {
            let url = a
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            require_https(&url, "asset")?;
            return Ok(url);
        }
    }
    Err(UpdateError::NoSuchAsset(name.to_string()))
}

/// Open a release asset, over the API if the web host will not answer.
///
/// An HTTP status is a real answer and is returned as is. A transport
/// failure on a github.com release URL tries the API route; if that fails
/// too, the original error is returned, because it describes the route the
/// user was meant to take.
pub fn open_asset(
    http: &dyn Http,
    sleeper: &dyn Sleeper,
    url: &str,
    timeout: Duration,
) -> Result<Response, GetError> {
    let first = match get_retrying(http, sleeper, url, &[], timeout) {
        Ok(r) => return Ok(r),
        Err(GetError::Http(HttpError::Transport { transient, message })) => {
            HttpError::Transport { transient, message }
        }
        Err(other) => return Err(other),
    };
    let Some(repo) = repo_from_url(url) else {
        return Err(GetError::Http(first));
    };
    let fallback = api_asset_url(http, sleeper, asset_name(url), &repo, timeout)
        .ok()
        .and_then(|api_url| {
            get_retrying(
                http,
                sleeper,
                &api_url,
                &[("Accept", "application/octet-stream")],
                timeout,
            )
            .ok()
        });
    match fallback {
        Some(r) => {
            tracing::info!(%url, "web host refused; served by the API instead");
            Ok(r)
        }
        None => Err(GetError::Http(first)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeHttp, FakeReply, FakeSleeper};

    const URL: &str = "https://github.com/o/r/releases/latest/download/update.json";
    const API: &str = "https://api.github.com/repos/o/r/releases/latest";

    // Spec item 15.
    #[test]
    fn https_is_enforced_on_fetch() {
        let http = FakeHttp::new();
        let s = FakeSleeper::default();
        let e = get_retrying(&http, &s, "http://example.com/x", &[], NETWORK_TIMEOUT).unwrap_err();
        assert!(matches!(e, GetError::Insecure(ref u) if u.to_string().contains("HTTPS")));
        assert!(http.calls().is_empty(), "nothing was sent");
        assert!(is_https("HTTPS://x"));
    }

    // Spec item 16.
    #[test]
    fn a_reset_connection_is_retried_not_reported() {
        let http = FakeHttp::new();
        http.on(URL, FakeReply::reset())
            .on(URL, FakeReply::ok("{}"));
        let s = FakeSleeper::default();
        assert!(get_retrying(&http, &s, URL, &[], NETWORK_TIMEOUT).is_ok());
        assert_eq!(http.count(URL), 2);
        assert_eq!(s.sleeps(), vec![Duration::from_millis(400)]);
    }

    #[test]
    fn a_refusal_is_not_retried() {
        let http = FakeHttp::new();
        http.on(URL, FakeReply::status(403));
        let s = FakeSleeper::default();
        let e = get_retrying(&http, &s, URL, &[], NETWORK_TIMEOUT).unwrap_err();
        assert_eq!(e, GetError::Http(HttpError::Status(403)));
        assert_eq!(http.count(URL), 1);
    }

    #[test]
    fn an_unreachable_host_still_gives_up() {
        let http = FakeHttp::new();
        http.on(URL, FakeReply::reset());
        let s = FakeSleeper::default();
        assert!(get_retrying(&http, &s, URL, &[], NETWORK_TIMEOUT).is_err());
        assert_eq!(http.count(URL), 3, "three tries in total");
        assert_eq!(s.slept(), Duration::from_millis(1600));
    }

    #[test]
    fn asset_names_and_repos_come_out_of_urls() {
        assert_eq!(
            asset_name("https://x/a/b/Macronaut.exe?x=1"),
            "Macronaut.exe"
        );
        assert_eq!(asset_name(URL), "update.json");
        assert_eq!(repo_from_url(URL).as_deref(), Some("o/r"));
        assert_eq!(
            repo_from_url("HTTPS://GitHub.com/A/B/Releases/x").as_deref(),
            Some("A/B")
        );
        assert_eq!(repo_from_url("https://github.com/o/r/archive/x"), None);
        assert_eq!(repo_from_url("https://example.com/o/r/releases/x"), None);
    }

    // Spec item 17.
    #[test]
    fn the_manifest_falls_back_to_the_api_when_the_web_host_refuses() {
        let http = FakeHttp::new();
        http.on(URL, FakeReply::unreachable());
        http.on(
            API,
            FakeReply::ok(
                r#"{"assets":[{"name":"update.json","url":"https://api.github.com/assets/1"}]}"#,
            ),
        );
        http.on("https://api.github.com/assets/1", FakeReply::ok("BYTES"));
        let s = FakeSleeper::default();
        let r = open_asset(&http, &s, URL, NETWORK_TIMEOUT).unwrap();
        assert_eq!(read_limited(r.body, 100).unwrap(), b"BYTES");
        let last = http.calls().pop().unwrap();
        assert_eq!(
            last.headers,
            vec![("Accept".to_string(), "application/octet-stream".to_string())]
        );
    }

    #[test]
    fn the_original_error_survives_a_failed_fallback() {
        let http = FakeHttp::new();
        http.on(URL, FakeReply::unreachable());
        http.on(API, FakeReply::status(500));
        let s = FakeSleeper::default();
        let e = open_asset(&http, &s, URL, NETWORK_TIMEOUT).unwrap_err();
        assert_eq!(
            e,
            GetError::Http(HttpError::Transport {
                transient: false,
                message: "host not found".into()
            })
        );
    }

    #[test]
    fn an_http_status_never_takes_the_fallback() {
        let http = FakeHttp::new();
        http.on(URL, FakeReply::status(404));
        let s = FakeSleeper::default();
        let e = open_asset(&http, &s, URL, NETWORK_TIMEOUT).unwrap_err();
        assert_eq!(e, GetError::Http(HttpError::Status(404)));
        assert_eq!(http.count(API), 0);
    }

    // Spec item 18.
    #[test]
    fn an_asset_url_from_the_api_must_also_be_https() {
        let http = FakeHttp::new();
        http.on(
            API,
            FakeReply::ok(r#"{"assets":[{"name":"x.exe","url":"http://evil/x"}]}"#),
        );
        let s = FakeSleeper::default();
        let e = api_asset_url(&http, &s, "x.exe", "o/r", NETWORK_TIMEOUT).unwrap_err();
        assert!(e.to_string().contains("non-HTTPS asset"), "{e}");
    }

    #[test]
    fn an_https_asset_url_from_the_api_is_accepted() {
        let http = FakeHttp::new();
        http.on(
            API,
            FakeReply::ok(r#"{"assets":[{"name":"x.exe","url":"https://ok/x"}]}"#),
        );
        let s = FakeSleeper::default();
        assert_eq!(
            api_asset_url(&http, &s, "x.exe", "o/r", NETWORK_TIMEOUT).unwrap(),
            "https://ok/x"
        );
    }

    #[test]
    fn a_release_without_the_asset_says_so() {
        let http = FakeHttp::new();
        http.on(API, FakeReply::ok(r#"{"assets":[]}"#));
        let s = FakeSleeper::default();
        let e = api_asset_url(&http, &s, "x.exe", "o/r", NETWORK_TIMEOUT).unwrap_err();
        assert_eq!(e.to_string(), "The latest release has no 'x.exe' asset.");
    }
}
