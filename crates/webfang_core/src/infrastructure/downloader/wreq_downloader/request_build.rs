//! Request-send helpers for [`super::WreqDownloader`]
//! (extracted from the hub file under the file-size ratchet, #3315).

use super::*;
use std::sync::Arc;

impl WreqDownloader {
    /// Describe the effective User-Agent of a request for tracing (#503):
    /// the request-level override (403 rotation), else the pinned value,
    /// else the emulation-profile default.
    pub(super) fn effective_ua<'a>(&'a self, request_ua: Option<&'a str>) -> &'a str {
        request_ua
            .or(self.pinned_ua.as_deref())
            .unwrap_or("emulation-default")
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
        builder.send().await.map_err(|e| {
            crate::domain::error::mapping::download_failure(
                e,
                self.timeout_secs,
                FetchPhase::Connect,
                url.host_str(),
                request_started,
            )
        })
    }
}
