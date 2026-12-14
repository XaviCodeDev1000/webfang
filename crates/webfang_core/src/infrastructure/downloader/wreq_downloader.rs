//! Wreq-based downloader implementation.
//!
//! Wraps a shared `wreq::Client` behind `Arc` for connection pooling.
//! Extracts cookies from responses and returns [`FetchedPage`] with HTML + cookies.
//!
//! Following **own-arc-shared**: Uses `Arc<Client>` for thread-safe shared ownership
//! of the connection pool. The client is created once and shared across all requests.

use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use tokio_util::sync::CancellationToken;
use tracing::{debug, instrument, warn};
use url::Url;
use wreq::cookie::Jar;
use wreq::header::{HeaderMap, HeaderName, HeaderValue};
use wreq::Client;
use wreq_util::Profile;

use self::cookies::{extract_cookies, lowercase_headers};
use self::retry::{BackoffWait, RetryLogRecord};
use super::cause::FetchPhase;
use super::{Cookie, DownloadError, Downloader, FetchedPage};
use crate::domain::waf::{is_t2_blocking_status, waf_inspector, InspectionContext};
use crate::error::ErrorClass;
use crate::infrastructure::user_agent::UserAgentCache;

mod cookies;
pub(crate) mod dns_budget;
mod downloader_impl;
mod request_build;
mod retry;
mod scope;
mod wreq_body;

/// Estimated memory cost of a wreq client instance in bytes.
///
/// This accounts for the connection pool, TLS session cache, and internal buffers.
/// Value is approximate — real usage varies by pool size and active connections.
const WREQ_MEMORY_COST: usize = 1_024 * 1_024; // ~1 MB

/// Downloader implementation backed by `wreq` with connection pooling.
///
/// The internal `wreq::Client` is shared via `Arc` — all requests reuse the same
/// connection pool, avoiding the per-request client creation anti-pattern.
///
/// # Examples
///
/// ```ignore
/// use webfang_core::infrastructure::downloader::wreq_downloader::WreqDownloader;
/// use webfang_core::infrastructure::downloader::Downloader;
///
/// let downloader = WreqDownloader::new(30, 10, wreq_util::Profile::Chrome145, None, Vec::new(), None, None, 3, 1000, 10000, 50_000_000).unwrap();
/// let page = downloader.fetch(&"https://example.com".parse().unwrap()).await.unwrap();
/// assert_eq!(page.status, 200);
/// ```
pub struct WreqDownloader {
    client: Arc<Client>,
    timeout_secs: u64,
    /// User-Agent pinned by the operator (`--user-agent`, #503).
    ///
    /// Applied once at client-build time so every request — first fetch and
    /// all retries — carries it. When set, the 403 pool-rotation retry is
    /// disabled: the operator asked to be identified exactly as configured.
    pinned_ua: Option<String>,
    max_retries: u32,
    /// Base delay for the exponential backoff applied to retriable failures.
    backoff_base_ms: u64,
    backoff_max_ms: u64,
    /// Decompressed-body cap for page fetches (FIX-1, #1231 F-12). The read
    /// aborts mid-body once the streamed byte count exceeds this value, so
    /// memory stays bounded even against a decompression bomb with a tiny
    /// declared Content-Length.
    max_page_bytes: u64,
    /// Bypass WAF/CAPTCHA classification entirely (`--ignore-waf`, REQ-WAF-07).
    /// Set through [`WreqDownloader::with_ignore_waf`]; `false` enforces detection.
    ignore_waf: bool,
    /// How long a cookie jar lives for this stack (#3161).
    ///
    /// `Shared` and `Session` leave the client-level jar in charge — the
    /// historical behavior — while `Operation` installs a fresh jar for each
    /// [`Downloader::fetch`](crate::domain::downloader_port::Downloader::fetch)
    /// call, including that call's retries and redirect hops.
    cookie_jar_scope: crate::domain::JarScope,
    /// The operator seed (`--cookie`, #890), kept beside the client jar so an
    /// operation jar can start from the cookies that apply to ITS url.
    ///
    /// Deliberately a second handle to the SAME `Arc<Jar>` the client provider
    /// holds: only the filtered per-url copy is ever handed to a request, and
    /// the filtering rule is `application::http_client::operation_jar`, shared
    /// with the MCP facade rather than copied here.
    seed_jar: Option<Arc<Jar>>,
    /// The run's cancellation token (T7A, #3140); `retry.rs` cuts the backoff
    /// wait on it. `None` keeps the historical unbounded wait.
    cancel: Option<CancellationToken>,
    /// Test-only record of the waits this ladder REALLY scheduled (#3293).
    ///
    /// `sleep_before_retry` appends each `delay_ms` it is handed, so a test can
    /// compare the LOOP's values with the model's instead of comparing the model
    /// with itself. `#[cfg(test)]` on the field, the initializer and the push:
    /// production builds carry neither the field nor the cost.
    #[cfg(test)]
    pub(super) observed_waits_ms: std::sync::Mutex<Vec<u64>>,
}

impl WreqDownloader {
    /// Create a new WreqDownloader with the given TLS/HTTP2 emulation profile.
    ///
    /// The client is built once and shared via `Arc` for connection pooling.
    /// Pass [`Profile::Chrome145`] for the historical default fingerprint.
    ///
    /// # Arguments
    ///
    /// * `timeout_secs` - Request timeout in seconds
    /// * `connect_timeout_secs` - Connection timeout in seconds
    /// * `tls_emulation` - TLS/HTTP2 fingerprint profile applied to the client
    /// * `user_agent` - Optional pinned User-Agent (#503). Applied at client
    ///   build time via the builder's `user_agent` API, AFTER the emulation
    ///   profile, so it wins over the profile-default UA on the wire. When
    ///   set, the 403 pool-rotation retry is disabled.
    /// * `custom_headers` - Operator headers (`--header`, #890). Applied at
    ///   client build time via `default_headers`, AFTER the emulation
    ///   profile and any pinned UA, so they replace same-named profile
    ///   defaults (case-insensitive per HTTP semantics).
    /// * `accept_language` - Optional Accept-Language value (`--accept-language`,
    ///   #890). Applied AFTER the emulation profile so it wins over the
    ///   profile-default language.
    /// * `initial_cookie_jar` - Pre-seeded wreq cookie store (`--cookie`,
    ///   #890). When provided it replaces the default empty jar, so Static
    ///   and Hybrid-L1 requests carry the operator's cookies from the first
    ///   fetch. The Chromiumoxide L3 path keeps using [`crate::domain::cookie_bridge::CookieBridge`].
    ///
    /// # Errors
    ///
    /// Returns [`DownloadError::Internal`] if the wreq client cannot be built
    /// or if a custom header name/value is not valid for HTTP.
    // 10 params: the wreq layer's full dependency set (profile, UA, operator
    // headers/cookies, retry backoff) — same pattern as build_fetch_router.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        timeout_secs: u64,
        connect_timeout_secs: u64,
        tls_emulation: Profile,
        user_agent: Option<String>,
        custom_headers: Vec<(String, String)>,
        accept_language: Option<String>,
        initial_cookie_jar: Option<Arc<Jar>>,
        max_retries: u32,
        backoff_base_ms: u64,
        backoff_max_ms: u64,
        max_page_bytes: u64,
    ) -> Result<Self, DownloadError> {
        // Canonical detector seam (Q2): same "auto" as every other subsystem.
        let pool_size = std::cmp::max(
            6,
            crate::domain::budget::detector::system_parallelism().get() - 1,
        );

        // `.emulation(profile)` installs the profile-default headers (including
        // a browser UA) via `default_headers`; a pinned UA must be set AFTER
        // it so `HeaderMap::insert` replaces the profile value (#503).
        let builder = Client::builder().emulation(tls_emulation);
        let builder = match user_agent.as_deref() {
            Some(ua) => builder.user_agent(ua),
            None => builder,
        };
        // #890: operator values are applied as client default headers AFTER
        // the emulation profile. `default_headers` replaces per header name
        // (case-insensitive — HTTP/2 names are lowercase-canonical), so user
        // supplied values win over profile defaults on the wire.
        let mut extra_headers = HeaderMap::new();
        if let Some(lang) = accept_language.as_deref() {
            let value = HeaderValue::from_str(lang).map_err(|e| {
                DownloadError::Internal(format!("invalid --accept-language value {lang:?}: {e}"))
            })?;
            extra_headers.insert(wreq::header::ACCEPT_LANGUAGE, value);
        }
        for (name, value) in &custom_headers {
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|e| {
                DownloadError::Internal(format!("invalid --header name {name:?}: {e}"))
            })?;
            let value = HeaderValue::from_str(value).map_err(|e| {
                DownloadError::Internal(format!("invalid --header value for {name}: {e}"))
            })?;
            extra_headers.insert(name, value);
        }
        let builder = if extra_headers.is_empty() {
            builder
        } else {
            // #890 observability: WHICH overrides are active (names +
            // count only — never values; cookies and fingerprint headers
            // are credentials/sensitive surface).
            debug!(
                header_names = %extra_headers.keys().map(|k| k.as_str()).collect::<Vec<_>>().join(","),
                custom_header_count = custom_headers.len(),
                accept_language_override = accept_language.is_some(),
                "operator header overrides applied to scrape client"
            );
            builder.default_headers(extra_headers)
        };
        // #890: a pre-seeded jar (`--cookie`) replaces the default empty one
        // so Static/Hybrid-L1 requests carry the operator cookies from the
        // first fetch. `cookie_store(true)` must NOT run afterwards — it
        // would swap in a fresh empty jar.
        //
        // #3161: the same handle is kept on the downloader so an OPERATION jar
        // can start from the seed cookies that apply to its own url.
        let seed_jar = initial_cookie_jar.clone();
        let builder = match initial_cookie_jar {
            Some(jar) => {
                // #890 observability: attachment event only — cookie
                // values AND counts live where the jar is seeded
                // (cli/scrape_flow.rs); cookies are credentials.
                debug!("pre-seeded operator cookie jar attached to scrape client");
                builder.cookie_provider(jar)
            },
            None => builder.cookie_store(true),
        };
        let builder = builder
            .timeout(Duration::from_secs(timeout_secs))
            .connect_timeout(Duration::from_secs(connect_timeout_secs))
            .pool_max_idle_per_host(pool_size)
            .pool_idle_timeout(Duration::from_secs(60))
            .gzip(true)
            .brotli(true);
        // SSRF guard (#703) applied through the domain `SsrfGuard` port:
        // default 10-hop limit + stops redirects that target a literal
        // forbidden IP (belt-and-suspenders). Hostname targets — including
        // every redirect hop — are enforced at connect time by the
        // validating DNS resolver the guard installs.
        let client = crate::domain::ssrf_guard::ssrf_guard()
            .secure_client(builder)
            .build()
            // LCOV_EXCL_LINE defensive: wreq-client-build — client construction fails only on invalid TLS profile, an invariant
            .map_err(|e| DownloadError::Internal(format!("failed to build wreq client: {e}")))?;

        debug!(
            pool_size = pool_size,
            timeout_secs = timeout_secs,
            connect_timeout_secs = connect_timeout_secs,
            ua = user_agent.as_deref().unwrap_or("emulation-default"),
            max_retries = max_retries,
            backoff_base_ms = backoff_base_ms,
            backoff_max_ms = backoff_max_ms,
            "WreqDownloader created"
        );

        Ok(Self {
            client: Arc::new(client),
            timeout_secs,
            pinned_ua: user_agent,
            max_retries,
            backoff_base_ms,
            backoff_max_ms,
            max_page_bytes,
            // WAF enforcement is ON by default; `--ignore-waf` opts out through
            // [`WreqDownloader::with_ignore_waf`] at construction time.
            ignore_waf: false,
            // The historical jar until a caller asks for another scope: see
            // [`WreqDownloader::with_cookie_jar_scope`].
            cookie_jar_scope: crate::domain::JarScope::Shared,
            seed_jar,
            cancel: None,
            #[cfg(test)]
            observed_waits_ms: std::sync::Mutex::new(Vec::new()),
        })
    }

    /// Opt out of WAF/CAPTCHA classification (`--ignore-waf`, REQ-WAF-07).
    ///
    /// A builder rather than a twelfth `new` parameter on purpose: a positional `bool`
    /// would have rewritten ~20 construction sites (most of them tests) to change one
    /// default, and the flag is genuinely optional behaviour, which a method name states
    /// better than an argument does.
    ///
    /// On the non-2xx path this does NOT rescue the fetch — a challenge body is never
    /// scraped as content. It changes only the classification of the failure: a plain
    /// HTTP error instead of a WAF block, same exit code (F-11).
    #[must_use]
    pub fn with_ignore_waf(mut self, ignore_waf: bool) -> Self {
        self.ignore_waf = ignore_waf;
        self
    }
}

impl WreqDownloader {
    /// Consume a successful response into a [`FetchedPage`].
    async fn build_page(
        &self,
        response: wreq::Response,
        url: &Url,
    ) -> Result<FetchedPage, DownloadError> {
        let status = response.status().as_u16();

        // Extract cookies before consuming the response body
        let cookies = extract_cookies(url, &response);

        // Extract the final URL after redirects
        let final_url = Url::parse(&response.uri().to_string())
            .map_err(|e| DownloadError::InvalidUrl(e.to_string()))?;

        // Capture response headers (lowercased keys) before consuming the body.
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_ascii_lowercase(),
                    value.to_str().unwrap_or_default().to_string(),
                )
            })
            .collect();

        let html = self.read_body_capped(response).await?;

        debug!(
            "Fetched {} ({} bytes, {} cookies)",
            final_url,
            html.len(),
            cookies.len()
        );

        Ok(FetchedPage {
            url: final_url,
            html,
            status,
            headers,
            cookies,
        })
    }

    #[instrument(
        skip(self),
        fields(
            url = %url,
            // D5: stable identity of the shared pooled `Client` (Arc inner ptr).
            // Constant across fetches => observable proof of connection-pool reuse
            // (no silent re-handshake per request). See MAPA item 7.
            client_id = %format!("{:p}", Arc::as_ptr(&self.client))
        )
    )]
    // The attempt loop carries the ladder, the 403 rotation and the body read
    // in the order they must run. #2823 added the resolver branch to an
    // already ~90-line flow; splitting it would hide that order.
    #[allow(clippy::too_many_lines)]
    async fn fetch_inner(&self, url: &Url) -> Result<FetchedPage, DownloadError> {
        // T15 (#3196): the last gate before a socket exists. A fetch whose
        // caller cancelled (an MCP `notifications/cancelled`) starts no
        // request at all; the one already in flight is the one that drains.
        if self.cancel_observed() {
            return Err(DownloadError::Cancelled);
        }
        debug!("Fetching URL: {}", url);

        let mut last_status: u16 = 0;
        let mut last_error: Option<DownloadError> = None;
        let (mut last_attempt, mut signal, mut verdict, mut logging_verdict) =
            (0, None, None, None);
        let _ = (&verdict, &logging_verdict);
        let mut ua_rotated = false;
        let mut cancelled_in_backoff = false;
        // ONE jar per operation (#3161): minted before the first attempt so the
        // retry ladder and the redirect hops below all share it.
        let operation_jar = self.operation_jar(url);

        for attempt in 0..=self.max_retries {
            last_attempt = attempt;
            ua_rotated = false;
            let response = match self
                .send_request_on_dns_budget(url, operation_jar.as_ref())
                .await
            {
                Ok(res) => res,
                Err(dl_err) => {
                    // Single classification rule (FIX-1, #1236): retry
                    // everything the domain classifier deems transient, surface
                    // PermanentFatal immediately. Request timeouts are
                    // TransientBackoff (F-08, #1231): the most common transient
                    // failure in crawling (slow-not-dead peer), and the
                    // configured timeout still caps EACH attempt, so the retry
                    // budget of `max_retries` x `timeout_secs` is exactly what
                    // the operator asked for. Builder-class invalid requests
                    // (unsupported scheme, malformed URL) map to InvalidUrl ->
                    // PermanentFatal and fail after a single attempt (F-09,
                    // #1236); mid-body transients (Io::ConnectionReset /
                    // UnexpectedEof) stay retriable (#649 mid-body transient
                    // fix).
                    if matches!(dl_err.classify(), ErrorClass::PermanentFatal) {
                        self.log_attempt_outcome(url, attempt, None, "permanent_error", false);
                        return Err(dl_err);
                    }
                    // #2823: a resolution failure that reaches here has already
                    // spent its OWN budget. It is our resolver, never the site
                    // refusing us, so it is returned instead of consuming the
                    // site-rejection ladder — that is the whole point of the
                    // separate budget.
                    if crate::domain::error::mapping::is_resolution_failure(&dl_err) {
                        self.log_attempt_outcome(url, attempt, None, "resolution_error", false);
                        return Err(dl_err);
                    }
                    // The "retrying" event only fires when a retry will
                    // actually happen: on the last attempt the loop ends and
                    // the stored error surfaces without a wasted backoff, and
                    // a cancelled wait (T7A, #3140) breaks the ladder before
                    // the event claims a retry that never runs.
                    let will_retry = attempt < self.max_retries;
                    if will_retry {
                        let delay_ms = self.backoff_delay_ms(attempt);
                        if matches!(
                            self.sleep_before_retry(attempt, delay_ms).await,
                            BackoffWait::Cancelled
                        ) {
                            last_error = Some(dl_err);
                            cancelled_in_backoff = true;
                            break;
                        }
                        self.log_transport_retry(url, attempt, delay_ms, &dl_err);
                    }
                    last_error = Some(dl_err);
                    continue;
                },
            };

            last_status = response.status().as_u16();
            last_error = None;

            if response.status().is_success() {
                self.log_attempt_outcome(
                    url,
                    attempt,
                    Some(response.status().as_u16()),
                    "success",
                    false,
                );
                return self.build_page(response, url).await;
            }

            // ── WAF inspection on non-2xx responses (F-11) ─────────────────────────
            //
            // The tiered inspector used to see only successful responses, so the ordinary
            // Cloudflare shape — 403/503 carrying `cf-mitigated: challenge` — surfaced as a
            // generic HTTP error and `--ignore-waf` looked inert on it. The engine is
            // already status-aware (T1 Challenge blocks at any status, T2 Fingerprint needs
            // a WAF status — see `domain::waf`), so this was purely a missing call site,
            // not a detection gap.
            //
            // Placement matters: it runs BEFORE the rotated-UA request and before the
            // 429/5xx backoff, so a confirmed challenge costs zero retries. A WAF challenge
            // does not clear by rotating a User-Agent, and #1236's amplification lesson says
            // a request that cannot succeed should not be repeated.
            //
            // Retry-After is captured BEFORE anything reads the body: `read_body_snippet`
            // consumes the response, and the 429 branch below still needs the server's
            // requested delay or #1231's backoff silently degrades.
            (signal, verdict, logging_verdict) =
                self.retry_after_pair(last_status, url, &response, attempt);

            if !self.ignore_waf {
                let headers = lowercase_headers(response.headers());
                let ctx = InspectionContext::from_lowercase_headers(last_status, &headers, false);

                // Phase 1 — headers only, no read at all. Control headers such as
                // `cf-mitigated` are T2 evidence and block on their own even with an empty
                // body (RES-01), which is exactly how a mitigating edge answers.
                let verdict = waf_inspector().inspect("", &ctx);
                let verdict = if verdict.is_blocked || !is_t2_blocking_status(ctx.status) {
                    verdict
                } else {
                    // Phase 2 — T1 marker prose, but only on a status a WAF actually
                    // answers with. T2 never blocks outside that set, so a plain 404 would
                    // pay a body read for a verdict that cannot change; a 404 serving
                    // challenge prose stays unclassified by design, and is reported as the
                    // HTTP error it is.
                    let snippet = self
                        .read_waf_snippet(response, url, attempt, last_status)
                        .await?;
                    waf_inspector().inspect(&snippet, &ctx)
                };

                if verdict.is_blocked {
                    let chain = verdict.evidence_chain();
                    warn!(
                        url = %url,
                        status = last_status,
                        evidences = verdict.evidences.len(),
                        "WAF/CAPTCHA challenge detected on a non-2xx response"
                    );
                    self.log_attempt_outcome(url, attempt, Some(last_status), "waf_blocked", false);
                    return Err(DownloadError::WafChallenge(chain));
                }
            }

            // 403: one implicit retry with rotated User-Agent (mirrors HttpClient).
            // Pinned UA (#503): the operator asked to be identified exactly as
            // configured, so pool rotation is skipped and the 403 falls through
            // to normal terminal-error handling.
            //
            // IMPORTANT: The rotated-UA retry MUST capture its response and status
            // so the unified retry loop can correctly handle 429/5xx that the
            // rotated attempt may return. The old helper `retry_with_rotated_ua`
            // discarded the non-2xx response, causing 403→429→200 sequences to
            // fail because the 429 was silently consumed.
            if last_status == 403 && attempt == 0 && self.pinned_ua.is_none() {
                let agents = UserAgentCache::fallback_agents();
                let rotated_ua = agents.get(1).map(String::as_str);
                warn!(url = %url, status = last_status, "403 Forbidden — retrying with rotated User-Agent");
                ua_rotated = true;
                match self
                    .send_request(url, rotated_ua, operation_jar.as_ref())
                    .await
                {
                    Ok(res) if res.status().is_success() => {
                        self.log_attempt_outcome(
                            url,
                            attempt,
                            Some(res.status().as_u16()),
                            "success",
                            ua_rotated,
                        );
                        return self.build_page(res, url).await;
                    },
                    Ok(res) => {
                        // Rotated retry returned non-2xx (e.g., a second
                        // 403, 429, 500). The rotation CONSUMES the attempt:
                        // fall through to the unified 429/5xx-or-terminal
                        // handling below instead of `continue`-ing back to
                        // the loop top. A bare `continue` re-enters the loop
                        // and fires another default-UA request for the same
                        // failure (#1430: always-403 cost 3 requests —
                        // default, rotated, default — instead of 2,
                        // amplification against WAFs), and skips the backoff
                        // sleep a rotated 429/5xx owes. The `attempt == 0`
                        // guard above stays the single "no rotation spent
                        // yet" gate — no parallel flag.
                        last_status = res.status().as_u16();
                        (signal, verdict, logging_verdict) =
                            self.retry_after_pair(last_status, url, &res, attempt);
                    },
                    Err(e) => {
                        self.log_attempt_outcome(url, attempt, None, "transport_error", ua_rotated);
                        return Err(e);
                    },
                }
            }

            // Unified retry for 429 (rate limit) and 5xx (server error, #649).
            if last_status == 429 || (500..=599).contains(&last_status) {
                // The delay is `WreqDownloader::status_retry_delay_ms`'s rule, not
                // an inline max: #3293 makes that the ONE observable place a wait
                // is decided, so a test can add up a page's scheduled sleeps and
                // compare them with the engine's bound without sleeping at all.
                let delay_ms = self.status_retry_delay_ms(
                    attempt,
                    if last_status == 429 {
                        verdict.as_ref().and_then(|v| v.honored_ms())
                    } else {
                        None
                    },
                );
                // The wait is cut when the run is shutting down (T7A, #3140):
                // break the ladder and conclude with `Cancelled` (#3467) — the
                // post-loop mapping reports the cancellation, never
                // `Http{last_status}`, so the gate is not taught and no
                // transient attempt is spent. The warn sits INSIDE the retry
                // gate and after the wait, so it never claims a retry that
                // will not run: the final attempt has no next request, and a
                // cancelled wait has no next attempt either (AGENTS.md: "WARN
                // only when a retry actually happened").
                if attempt < self.max_retries {
                    if matches!(
                        self.sleep_before_retry(attempt, delay_ms).await,
                        BackoffWait::Cancelled
                    ) {
                        cancelled_in_backoff = true;
                        break;
                    }
                    self.log_retry(
                        url,
                        attempt,
                        &RetryLogRecord {
                            status: last_status,
                            delay_ms,
                            verdict_delay: verdict.as_ref(),
                            verdict_logging: logging_verdict.as_ref(),
                            ua_rotated,
                        },
                    );
                }
                continue;
            }

            // Terminal error (4xx and anything else non-retriable).
            self.log_attempt_outcome(url, attempt, Some(last_status), "terminal", ua_rotated);
            return Err(DownloadError::Http {
                status: last_status,
                message: format!("HTTP {last_status}"),
                retry_after_ms: None,
            });
        }

        // Retries exhausted — surface the LAST observed status, not a hardcoded
        // one (#649 Bug 5): a run that started at 429 and ended at 500 must
        // report 500.
        let (outcome, status) =
            Self::exhausted_outcome(cancelled_in_backoff, last_error.is_some(), last_status);
        self.log_attempt_outcome(url, last_attempt, status, outcome, ua_rotated);
        // #3467: a wait cut by the run's cancellation token is NOT an
        // exhaustion — the server's instruction was never waited out
        // and no attempt concluded. Surfacing the last Http/transport
        // error here taught the per-host gate the honored wait and
        // spent a crawl `transient_attempts` count for an operator
        // cancellation (owner semantics, #3467). The cancelled wait
        // returns [`DownloadError::Cancelled`]; only a REAL expiry of
        // the ladder (the wait elapsed, every attempt spent) reaches
        // `exhausted_error` below.
        if cancelled_in_backoff {
            return Err(DownloadError::Cancelled);
        }
        Err(self.exhausted_error(last_error, last_status, signal))
    }
}

#[cfg(test)]
mod test_modules;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod wiremock_fetch_tests;
