// SPDX-License-Identifier: GPL-3.0-or-later
//! The real [`Http`] client: `ureq` over rustls. Compiled always, called by
//! no test: the test suite never reaches the network.

use std::time::Duration;

use super::http::{Http, HttpError, Response};

/// Most redirects one GET follows.
pub const MAX_REDIRECTS: u32 = 10;

/// `ureq` with HTTPS only and the Macronaut User-Agent.
#[derive(Debug, Clone)]
pub struct UreqHttp {
    user_agent: String,
}

impl UreqHttp {
    /// A client sending `user_agent` (normally [`crate::version::USER_AGENT`]).
    pub fn new(user_agent: impl Into<String>) -> Self {
        UreqHttp {
            user_agent: user_agent.into(),
        }
    }

    fn agent(&self, timeout: Duration) -> ureq::Agent {
        // Per operation, like a socket timeout: a 100 MB download may take
        // longer than 15 s in total, but no single read may stall that long.
        ureq::Agent::config_builder()
            .https_only(true)
            // Follow a GET's redirects (GitHub's asset CDN, the counter
            // endpoint's 302 to googleusercontent.com); each hop is HTTPS.
            .max_redirects(MAX_REDIRECTS)
            .http_status_as_error(false)
            .user_agent(self.user_agent.as_str())
            .timeout_resolve(Some(timeout))
            .timeout_connect(Some(timeout))
            .timeout_send_request(Some(timeout))
            .timeout_send_body(Some(timeout))
            .timeout_recv_response(Some(timeout))
            .timeout_per_read(Some(timeout))
            .build()
            .into()
    }
}

impl Default for UreqHttp {
    fn default() -> Self {
        UreqHttp::new(crate::version::USER_AGENT)
    }
}

/// Sort a `ureq` failure into a transient one (worth a retry) or not.
fn transport(e: ureq::Error) -> HttpError {
    let transient = match &e {
        ureq::Error::Timeout(_) | ureq::Error::ConnectionFailed | ureq::Error::BodyStalled => true,
        ureq::Error::Io(io) => matches!(
            io.kind(),
            std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::TimedOut
                | std::io::ErrorKind::UnexpectedEof
                | std::io::ErrorKind::BrokenPipe
        ),
        // A response cut short is the "remote disconnected" case.
        ureq::Error::Protocol(_) => true,
        _ => false,
    };
    HttpError::Transport {
        transient,
        message: e.to_string(),
    }
}

impl Http for UreqHttp {
    fn open(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<Response, HttpError> {
        let mut req = self.agent(timeout).get(url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.call().map_err(transport)?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(HttpError::Status(status));
        }
        let content_length = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok());
        Ok(Response {
            content_length,
            body: Box::new(resp.into_body().into_reader()),
        })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        timeout: Duration,
    ) -> Result<u16, HttpError> {
        let mut req = self.agent(timeout).post(url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.send(body).map_err(transport)?;
        Ok(resp.status().as_u16())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_follows_redirects_over_https_only() {
        let agent = UreqHttp::default().agent(Duration::from_secs(1));
        assert_eq!(agent.config().max_redirects(), MAX_REDIRECTS);
        assert!(agent.config().https_only());
    }
}
