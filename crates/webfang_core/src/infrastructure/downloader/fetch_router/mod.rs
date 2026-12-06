//! Fetch router — strategy-based dispatch to the appropriate downloader.
//!
//! [`FetchRouter`] maps a [`JsStrategy`] to a concrete downloader stack and
//! implements [`Downloader`] so it can be passed as a trait object for runtime
//! dispatch and test mocking. `build_fetch_router` is the single source of
//! truth for the strategy → router mapping.
//!
//! Moved here from `application::crawler` (issue #994) because the strategy →
//! concrete-downloader mapping *is* infrastructure, not orchestration.
//! `application` now reaches it
//! through the [`DownloaderFactory`] port in [`crate::domain::downloader_factory`]
//! via [`DefaultDownloaderFactory`].
//!
//! The old `application::crawler::{FetchRouter, build_fetch_router}` paths are
//! removed without a re-export shim: a shim would keep `application` naming
//! infrastructure concretes and need its own intra-crate allowlist entry, which is
//! exactly what this slice deletes.

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::RwLock;
use url::Url;
use wreq::cookie::Jar;
use wreq_util::Profile;

use futures::future::BoxFuture;
use tokio_util::sync::CancellationToken;

use crate::domain::cookie_bridge::CookieBridge;
use crate::domain::downloader_factory::{DownloaderFactory, DownloaderSpec};
use crate::domain::downloader_port::{DownloadError, Downloader, FetchedPage};
use crate::domain::post_load_wait::PostLoadWait;
use crate::domain::JsStrategy;
use crate::infrastructure::downloader::chromiumoxide_downloader::ChromiumoxideDownloader;
use crate::infrastructure::downloader::hybrid_router::HybridRouter;
use crate::infrastructure::downloader::obscura_downloader::ObscuraDownloader;
use crate::infrastructure::downloader::resource_governor::ResourceGovernor;
use crate::infrastructure::downloader::wreq_downloader::WreqDownloader;

/// Type-erased fetch router that dispatches to the appropriate downloader
/// based on the configured [`JsStrategy`].
///
/// Implements [`Downloader`] so it can be passed as `&dyn Downloader` for
/// runtime dispatch and test mocking. Inner types are `Arc`-wrapped so the
/// router can be cheaply cloned into spawned tasks.
#[derive(Clone)]
pub enum FetchRouter {
    /// Static HTTP only (wreq). Default.
    Static(Arc<WreqDownloader>),
    /// Hybrid 3-layer: wreq → Obscura → Chromiumoxide.
    Hybrid(Arc<HybridRouter<WreqDownloader, ObscuraDownloader, ChromiumoxideDownloader>>),
    /// Chrome-direct rendering with RAM-aware concurrency gating.
    ///
    /// Bypasses the wreq → Obscura escalation and renders every page in
    /// Chromiumoxide. A dedicated [`ResourceGovernor`] checks system memory
    /// before each fetch and holds a semaphore permit for its duration,
    /// preventing OOM on large crawls. Both fields are `Arc`-wrapped so the
    /// router stays cheaply cloneable into spawned tasks.
    Full(Arc<ChromiumoxideDownloader>, Arc<ResourceGovernor>),
}

/// Build the Hybrid Layer 2 (Obscura) from the configured binary (#787).
///
/// Extracted as a named seam so tests can verify `--obscura-binary`
/// propagation without inspecting the opaque [`HybridRouter`] internals.
/// `user_agent` is the operator-pinned User-Agent (`None` = obscura's own
/// default) and `max_page_bytes` caps the child's stdout read (#2722).
fn build_obscura_layer(
    timeout_secs: u64,
    obscura_binary: &str,
    user_agent: Option<&str>,
    max_page_bytes: u64,
) -> ObscuraDownloader {
    ObscuraDownloader::new(timeout_secs, obscura_binary)
        .with_user_agent(user_agent.map(str::to_string))
        .with_max_page_bytes(max_page_bytes)
}

/// Build the [`FetchRouter`] for a given JavaScript rendering strategy.
///
/// Single source of truth for the strategy → router mapping, reached only
/// through [`DefaultDownloaderFactory`] — which itself is reached through the
/// [`Container`](crate::application::container::Container) single-graph seam
/// (`downloader_factory` / `build_scrape_downloader`, #1149) by every
/// non-engine call site, and injected into the crawl `Engine` as the domain
/// [`DownloaderFactory`](crate::domain::downloader_factory::DownloaderFactory) port.
/// `timeout_secs` drives the wreq request timeout (connect timeout is clamped
/// to 10s); `tls_emulation` is the TLS/HTTP2 fingerprint profile applied to the
/// wreq layer; `cookie_bridge` is shared with the Chromiumoxide layer for
/// cookie injection; `ignore_waf` bypasses WAF classification on the hybrid
/// spa-detection path (REQ-WAF-07); `user_agent` pins the User-Agent on the
/// wreq layer (Static and Hybrid L1) and on the Hybrid Layer 2 obscura
/// invocation so `--user-agent` reaches every wire — `None` keeps the
/// emulation-default + 403-rotation behavior on L1 and obscura's own default
/// on L2 (#503, #2722 H5);
/// `cancel_token` is injected into the Full strategy's
/// [`ResourceGovernor`] so permit waits abort on shutdown (#509) — pass an
/// inert token where no cancellation policy exists; `obscura_binary` is the
/// Hybrid Layer 2 binary — a path is invoked as given, a bare name is
/// resolved from `PATH` (defaults to `obscura`, wired to Layer 2 #787).
///
/// # Errors
///
/// * `user_agent` - optional pinned User-Agent (#503)
/// * `custom_headers` - operator headers (`--header`, #890) applied to the wreq
///   layer after the emulation profile so user values win
/// * `accept_language` - optional Accept-Language override (`--accept-language`, #890)
/// * `initial_cookie_jar` - pre-seeded wreq cookie store (`--cookie`, #890) shared
///   by the Static and Hybrid-L1 layers; the Chromiumoxide L3 layer keeps using
///   [`crate::domain::cookie_bridge::CookieBridge`]
/// * `cookie_jar_scope` - how long that jar lives (#3161): `Shared`/`Session`
///   keep the client-level jar above, `Operation` gives each fetch its own.
///
/// Returns [`DownloadError::Internal`] if the wreq client cannot be built.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_fetch_router(
    strategy: &JsStrategy,
    timeout_secs: u64,
    tls_emulation: Profile,
    cookie_bridge: Arc<RwLock<CookieBridge>>,
    ignore_waf: bool,
    user_agent: Option<String>,
    custom_headers: Vec<(String, String)>,
    accept_language: Option<String>,
    initial_cookie_jar: Option<Arc<Jar>>,
    cookie_jar_scope: crate::domain::JarScope,
    cancel_token: CancellationToken,
    max_retries: u32,
    backoff_base_ms: u64,
    backoff_max_ms: u64,
    obscura_binary: &str,
    max_page_bytes: u64,
    // F-52-b (#1277): post-load settle mode for the chromium path.
    post_load_wait: PostLoadWait,
    // F-52-c (#1278): gate-certified Chrome binary (None = auto-detect).
    chrome_binary: Option<PathBuf>,
) -> Result<FetchRouter, DownloadError> {
    let connect_timeout = timeout_secs.min(10);
    Ok(match strategy {
        JsStrategy::Static => FetchRouter::Static(Arc::new(
            WreqDownloader::new(
                timeout_secs,
                connect_timeout,
                tls_emulation,
                user_agent,
                custom_headers,
                accept_language,
                initial_cookie_jar,
                max_retries,
                backoff_base_ms,
                backoff_max_ms,
                max_page_bytes,
            )?
            .with_cookie_jar_scope(cookie_jar_scope)
            .with_ignore_waf(ignore_waf)
            // T7A (#3140): the retry backoff inside the wreq layer is cut
            // when the run shuts down — a SIGINT during a 429 backoff used
            // to be observed and ignored while the ladder kept its budget.
            .with_cancel_token(cancel_token.clone()),
        )),
        JsStrategy::Hybrid => {
            let l2 = build_obscura_layer(
                timeout_secs,
                obscura_binary,
                user_agent.as_deref(),
                max_page_bytes,
            );
            let l1 = WreqDownloader::new(
                timeout_secs,
                connect_timeout,
                tls_emulation,
                user_agent,
                custom_headers,
                accept_language,
                initial_cookie_jar,
                max_retries,
                backoff_base_ms,
                backoff_max_ms,
                max_page_bytes,
            )?
            .with_cookie_jar_scope(cookie_jar_scope)
            .with_ignore_waf(ignore_waf)
            // T7A (#3140): same backoff cut for the Hybrid L1 ladder; the
            // token is cloned because the Hybrid governor below still needs
            // the original.
            .with_cancel_token(cancel_token.clone());
            let l3 = ChromiumoxideDownloader::new(
                cookie_bridge,
                post_load_wait,
                timeout_secs,
                chrome_binary.clone(),
            );
            // #1009: share the engine's cancellation token with the Hybrid
            // governor so permit waits abort on shutdown (parity with the Full
            // strategy, see #509).
            FetchRouter::Hybrid(Arc::new(HybridRouter::new(
                l1,
                l2,
                l3,
                ignore_waf,
                cancel_token,
            )))
        },
        // Full renders every page directly in Chrome (no wreq → Obscura
        // escalation) and gates concurrency on system RAM via its own
        // ResourceGovernor to prevent OOM on large crawls. The governor
        // shares the engine's cancellation token so permit waits abort on
        // shutdown (#509).
        JsStrategy::Full => {
            let dl = ChromiumoxideDownloader::new(
                cookie_bridge,
                post_load_wait,
                timeout_secs,
                chrome_binary,
            );
            let governor = ResourceGovernor::with_cancel_token(cancel_token);
            FetchRouter::Full(Arc::new(dl), Arc::new(governor))
        },
    })
}

impl Downloader for FetchRouter {
    fn fetch<'a>(&'a self, url: &'a Url) -> BoxFuture<'a, Result<FetchedPage, DownloadError>> {
        // SSRF entry guard (F-06 + F-32, #1217): reject literal-IP targets
        // BEFORE any downloader layer opens a socket. One shared choke-point
        // check for every strategy arm (Static / Hybrid / Full) and every
        // caller (CLI seeds, crawl-engine-discovered URLs): `InvalidUrl` is
        // `PermanentFatal`, so no retry or L2/L3 escalation re-dials.
        if let Err(rejection) = crate::domain::ssrf_guard::reject_forbidden_literal_url(url) {
            return Box::pin(async move { Err(DownloadError::InvalidUrl(rejection.to_string())) });
        }
        match self {
            Self::Static(dl) => dl.fetch(url),
            Self::Hybrid(dl) => dl.fetch(url),
            Self::Full(dl, governor) => Box::pin(async move {
                // S17: consume the COUNT, not only the Err case. At the warning
                // threshold the governor halves the free permits, so `Ok(0)` is
                // a denial — acquiring then would block on a permit that was
                // never granted.
                let permits = governor.check_resources().map_err(DownloadError::from)?;
                if permits == 0 {
                    return Err(DownloadError::from(
                        super::resource_governor::ResourceError::Insufficient(
                            "no fetch permits available".to_string(),
                        ),
                    ));
                }
                let _permit = governor.acquire().await?;
                dl.fetch(url).await
            }),
        }
    }

    fn supports_interactions(&self) -> bool {
        match self {
            Self::Static(dl) => dl.supports_interactions(),
            Self::Hybrid(dl) => dl.supports_interactions(),
            Self::Full(dl, _) => dl.supports_interactions(),
        }
    }

    fn memory_cost(&self) -> usize {
        match self {
            Self::Static(dl) => dl.memory_cost(),
            Self::Hybrid(dl) => dl.memory_cost(),
            Self::Full(dl, _) => dl.memory_cost(),
        }
    }
}

/// Production [`DownloaderFactory`] that builds the concrete [`FetchRouter`].
///
/// This is the only place the strategy → downloader-stack mapping is turned
/// into an object the `application` layer can hold, so it is the single
/// injection point that keeps `application::crawler` free of infrastructure
/// downloader concretes. It is stateless, so a
/// unit struct is enough; callers share one `Arc` across the process.
///
/// # Errors
///
/// Propagates `build_fetch_router`'s [`DownloadError::Internal`] when the
/// wreq client cannot be constructed.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultDownloaderFactory;

impl DownloaderFactory for DefaultDownloaderFactory {
    fn build(
        &self,
        spec: &DownloaderSpec,
        cookie_bridge: Arc<RwLock<CookieBridge>>,
        cancel_token: CancellationToken,
    ) -> Result<Arc<dyn Downloader>, DownloadError> {
        let router = build_fetch_router(
            &spec.strategy,
            spec.timeout_secs,
            spec.tls_emulation,
            cookie_bridge,
            spec.ignore_waf,
            spec.user_agent.clone(),
            spec.custom_headers.clone(),
            spec.accept_language.clone(),
            spec.initial_cookie_jar.clone(),
            // #3161: how long that jar lives for this stack.
            spec.cookie_jar_scope,
            cancel_token,
            spec.max_retries,
            spec.backoff_base_ms,
            spec.backoff_max_ms,
            &spec.obscura_binary,
            spec.max_page_bytes
                .unwrap_or(crate::domain::downloader_factory::DEFAULT_MAX_PAGE_BYTES),
            // F-52-b: settle mode from the spec.
            spec.post_load_wait,
            // F-52-c: the gate-certified binary (None on paths that never
            // ran the CLI preflight gate).
            spec.chrome_binary.clone(),
        )?;
        Ok(Arc::new(router))
    }
}

#[cfg(test)]
mod router_tests;
