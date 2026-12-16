//! Request-send helpers for [`super::WreqDownloader`]
//! (extracted from the hub file under the file-size ratchet, #3315).

use super::*;
use crate::domain::error::resolution::attempt_token::{AttemptToken, CURRENT_ATTEMPT};
use std::sync::Arc;

/// Order-independent distinct-UA pick for the 403 rotation (#3490): the
/// first pool entry differing from `current`, replacing the magic-index
/// `agents.get(1)`. `None` when the pool holds no distinct entry (empty,
/// or its sole entry equals `current`) — the caller then sends NO retry
/// and fires NO rotation WARN (S6).
pub(super) fn distinct_rotated_ua<'a>(pool: &'a [String], current: &str) -> Option<&'a str> {
    pool.iter()
        .find(|a| a.as_str() != current)
        .map(String::as_str)
}

impl WreqDownloader {
    /// Describe the effective User-Agent of a request for tracing (#503):
    /// the request-level override (403 rotation), else the pinned value,
    /// else the emulation-profile default.
    pub(super) fn effective_ua<'a>(&'a self, request_ua: Option<&'a str>) -> &'a str {
        request_ua
            .or(self.pinned_ua.as_deref())
            .unwrap_or("emulation-default")
    }

    /// Pool the 403 rotation draws from (#3490): the canonical fallback
    /// pool, or the test-only override a wiremock test installs to prove
    /// shuffle / single-entry-pool semantics through the real fetch path.
    #[allow(clippy::unused_self)]
    pub(super) fn rotation_pool(&self) -> Vec<String> {
        #[cfg(test)]
        if let Some(pool) = &self.rotation_pool_override {
            return pool.clone();
        }
        UserAgentCache::fallback_agents()
    }

    #[instrument(skip(self), fields(url = %url, ua = %self.effective_ua(user_agent)))]
    pub(super) async fn send_request(
        &self,
        url: &Url,
        user_agent: Option<&str>,
        operation_jar: Option<&Arc<Jar>>,
    ) -> Result<wreq::Response, DownloadError> {
        let builder = self.client.get(url.as_str());
        let builder = match user_agent {
            Some(ua) => builder.header("User-Agent", ua),
            None => builder,
        };
        // #3161: the per-operation jar rides the REQUEST builder, so the retry
        // that re-sends this request and every redirect hop it follows carry
        // the same jar. `wreq` applies one store per request, so the client's
        // own jar is not consulted when this is set.
        let builder = match operation_jar {
            Some(jar) => builder.cookie_provider(Arc::clone(jar)),
            None => builder,
        };
        let request_started = std::time::Instant::now();
        // One token per attempt (#2825): the resolver that marks the host and
        // the classifier that reads the mark must see the SAME token, or the
        // failure cannot be attributed to the resolution. The scope covers the
        // MAPPING too: a failure mapped outside it would find no attempt.
        let token = AttemptToken::new();
        CURRENT_ATTEMPT
            .scope(token, async {
                builder.send().await.map_err(|e| {
                    // The hop's host when the failure carries one: a redirect
                    // that fails on its second hop belongs to THAT host.
                    let host = crate::domain::error::mapping::failure_host(&e, url.host_str());
                    crate::domain::error::mapping::download_failure(
                        e,
                        self.timeout_secs,
                        FetchPhase::Connect,
                        host.as_deref(),
                        request_started,
                    )
                })
            })
            .await
    }
}
