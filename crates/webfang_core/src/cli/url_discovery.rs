//! URL discovery logic extracted from orchestrator.

use std::sync::Arc;

use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};
use tracing::warn;
use url::Url;

use crate::application::crawl_options::CrawlOptions;
use crate::application::crawler::content_sink::{
    CapturedPage, CrawlContentSink, InMemoryContentSink,
};
use crate::application::crawler::engine::{crawl_site_with_options, EngineOptions};

use crate::application::discover_urls_single_fetch;
use crate::domain::persistence::PersistenceMode;
use crate::domain::CorrelationId;
use crate::error::Result as ScraperResult;
use crate::CrawlerConfig;

/// Build the discovery progress spinner, or `None` when quiet is enabled.
fn build_discovery_progress_bar(opts: &CrawlOptions, message: &str) -> Option<ProgressBar> {
    if opts.export.quiet {
        return None;
    }
    let pb = ProgressBar::new_spinner();
    pb.set_draw_target(ProgressDrawTarget::stderr());
    pb.enable_steady_tick(std::time::Duration::from_millis(100));
    // The spinner template is a hardcoded constant; parsing cannot fail.
    #[allow(clippy::expect_used)]
    let style = ProgressStyle::default_spinner()
        .template("{spinner} {msg}")
        .expect("valid spinner template");
    pb.set_style(style);
    pb.set_message(message.to_owned());
    Some(pb)
}

/// Discover URLs with progress bar.
///
/// Returns `Err` on network/timeout errors instead of silently swallowing them.
pub async fn discover_urls(
    crawler_config: &CrawlerConfig,
    opts: &CrawlOptions,
    correlation: &CorrelationId,
) -> ScraperResult<Vec<Url>> {
    let discovery_pb = build_discovery_progress_bar(opts, "Discovering URLs...");

    let discovered_urls =
        match discover_urls_single_fetch(opts.url.as_str(), crawler_config, correlation).await {
            Ok(urls) => urls,
            Err(e) => {
                // Treat an empty sitemap as empty discovery (technical success),
                // not as a network error. Typed match on `SitemapEmpty` — string
                // matching on the display message coupled exit codes to wording
                // (stabilization-sitemap-regression). Only propagate real errors.
                if matches!(e, crate::error::ScraperError::SitemapEmpty) {
                    if let Some(pb) = discovery_pb.as_ref() {
                        pb.finish_with_message("No URLs found");
                    }
                    Vec::new()
                } else {
                    if let Some(pb) = discovery_pb.as_ref() {
                        pb.finish_with_message("Discovery failed");
                    }
                    return Err(e);
                }
            },
        };

    if let Some(pb) = discovery_pb {
        pb.finish_with_message(format!("Found {} URLs", discovered_urls.len()).to_owned());
    }

    Ok(discovered_urls)
}

/// Unified discovery output (F-14, #1232 slice 1; capture in slice 2, #1229).
/// `urls` is the ordered discovery set consumed by dry-run previews and the
/// `plan_urls` boundary. `pages` carries the bodies captured during discovery
/// when a sink is wired (slice 2); with `sink=None` it stays empty.
#[derive(Debug, Clone, Default)]
pub struct DiscoveryOutput {
    /// Ordered discovered URLs (seed handling stays in `plan_urls`).
    pub urls: Vec<Url>,
    /// Captured page bodies (empty while no sink is wired).
    pub pages: Vec<CapturedPage>,
    /// Per-page fetch failures counted by the Engine (`CrawlResult.errors`).
    /// The Engine never returns `Err` for a dead page: it counts the failure
    /// and completes `Ok` with fewer URLs, so an empty `urls` is ambiguous
    /// without it — a seed the SSRF guard refused, a genuinely linkless site,
    /// and a dead seed all look identical (#1381, #1443).
    pub errors: usize,
    /// The crawl ended early but had already collected pages (#2338).
    /// `Some(reason)` when the Engine returned `CrawlError::PartialRun`: the
    /// URLs and pages above are PARTIAL and the reason must still be reported
    /// as a failure by the caller after the output is written.
    pub truncated_by: Option<String>,
    /// The crawl-side resume decision the Engine took (#3097 / T4), or `None`
    /// when no checkpoint was consulted — discovery is where it is decided.
    pub resume: Option<crate::domain::result::ResumeStats>,
}

/// Retry-knob override for discovery (dry-run-fail-fast).
///
/// `Operator` threads the `CrawlOptions.network` retry knobs (real-crawl
/// semantics); `FailFast` zeroes the whole bundle (preview: a single
/// attempt, zero backoff sleeps). `Default = Operator` is fail-closed: a
/// caller that forgets the override gets slow-but-correct behavior, never
/// fail-fast-by-accident.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiscoveryRetry {
    /// Real-crawl semantics: `opts.network.max_retries/backoff_*`.
    #[default]
    Operator,
    /// Preview semantics: `max_retries = 0`, backoffs zeroed.
    FailFast,
}

/// Single discovery entry behind both dry-run and the real DOM path.
///
/// Survivor is the recursive Engine path (`crawl_site` /
/// `crawl_site_with_options`), so `max_depth`, `max_pages`, robots, and
/// include/exclude patterns are honored identically in previews and crawls.
/// The sitemap branch keeps using [`discover_urls`] (source of truth from
/// XML); this function covers DOM mode only.
///
/// `persistence_mode` selects the checkpointing Engine entry exactly as the
/// legacy recursive path did. `sink` (F-05, #1229 slice 2) carries the
/// bounded in-memory capture: when `Some`, it travels as the
/// `EngineOptions::content_sink` field — no new engine entry function — and
/// the drained bodies are returned as `pages`, so the consumer reuses them
/// instead of refetching. `None` (dry-run) behaves exactly as in slice 1:
/// metadata-only discovery, empty `pages`.
///
/// Returns [`DiscoveryOutput`] with `pages` populated only while a sink is wired.
///
/// # Errors
///
/// Returns [`crate::error::ScraperError`] on network/timeout errors from the
/// Engine, exactly as the metadata-only path does.
///
/// # Run-root propagation (#1439)
///
/// `correlation` is the CLI run-root: the discovery Engine adopts it as its
/// own root, so the "run identity" event and every discovery/crawl span
/// share ONE `trace_id`. (Before #1439 the engine entry minted a second
/// root milliseconds apart, silently splitting the run in the trace.)
///
/// `retry` (dry-run-fail-fast) selects the retry bundle: `Operator` threads
/// the operator knobs for real crawls, `FailFast` zeroes them for previews.
/// There is intentionally no default argument — every caller names it, so
/// preview semantics stay visible at the call site.
pub async fn discover_urls_unified(
    crawler_config: CrawlerConfig,
    opts: &CrawlOptions,
    persistence_mode: &PersistenceMode,
    sink: Option<Arc<InMemoryContentSink>>,
    correlation: &CorrelationId,
    retry: DiscoveryRetry,
) -> ScraperResult<DiscoveryOutput> {
    let discovery_pb = build_discovery_progress_bar(opts, "Discovering URLs (recursive)...");

    // F-05 (#1229 slice 2) + #1369: the sink, the checkpoint and every
    // operator knob travel as `EngineOptions` fields through the SINGLE
    // `crawl_site_with_options` entry. Plain metadata-only discovery (no
    // sink, no checkpoint) no longer falls back to the knobless `crawl_site`
    // shim — it rides the exact same `build_discovery_engine_options` output,
    // so `--js-strategy`/`--js-wait`/chrome-binary can never silently
    // degrade on that branch again. The robots preference also rides on the
    // options (`EngineOptions::ignore_robots`): the engine enforces robots
    // through the transport policy, so without this propagation every
    // capture-only crawl would issue an extra robots.txt fetch per run (and
    // break the one-request-per-page contract the request-count test pins).
    let checkpoint = persistence_mode.checkpoint_cfg();
    let mut options = build_discovery_engine_options(
        opts,
        crawler_config.ignore_robots,
        sink.clone()
            .map(|concrete| concrete as Arc<dyn CrawlContentSink>),
        retry,
    );
    if let Some(cfg) = checkpoint {
        options.checkpoint_path = Some(cfg.dir.clone());
        options.checkpoint_interval = cfg.interval;
    }
    // #2338: a run the engine ended early (stall, unrecovered pause) still
    // carries the results it collected — intercepted BEFORE the `?` converts
    // the error, so the partial set flows to scrape/export like a complete
    // one and the caller reports the failure AFTER the output is written.
    let (result, truncated_by) = match crawl_site_with_options(crawler_config, options, correlation)
        .await
    {
        Ok(result) => (result, None),
        Err(crate::domain::CrawlError::PartialRun { message, partial }) => {
            warn!(
                collected = partial.total_pages,
                reason = %message,
                "crawl ended early — proceeding with partial results; the failure is reported after the export"
            );
            (*partial, Some(message))
        },
        Err(e) => return Err(e.into()),
    };

    let errors = result.errors;
    let urls: Vec<Url> = result.urls.into_iter().map(|d| d.url).collect();
    let count = urls.len();
    let pages: Vec<CapturedPage> = sink
        .map(|concrete| concrete.take_pages())
        .unwrap_or_default();

    if let Some(pb) = discovery_pb {
        pb.finish_with_message(format!("Found {count} URLs").to_owned());
    }

    Ok(DiscoveryOutput {
        urls,
        pages,
        errors,
        truncated_by,
        resume: result.resume,
    })
}

/// Build the [`EngineOptions`] for the recursive discovery/crawl run.
///
/// Extracted from [`discover_urls_unified`] so the propagation is unit-testable
/// (F-52 follow-up). The field this helper exists to protect is
/// [`EngineOptions::js_strategy`]: it used to come from
/// `EngineOptions::default()` (`JsStrategy::Static`), so `--js-strategy
/// full`/`hybrid` silently degraded every crawl to static rendering while the
/// scrape path (`cli/scrape_flow.rs`, which builds its router straight from
/// `CrawlOptions`) honoured them. `Engine::with_js_strategy` only *records* a
/// strategy when it cannot build a router for it, so the drop was invisible —
/// same shape as the `ignore_robots` propagation gap #1229 already fixed.
/// `retry` (dry-run-fail-fast) selects the retry bundle: `Operator` carries
/// `opts.network.max_retries/backoff_base_ms/backoff_max_ms` (at defaults
/// 3/1000/10000 = `EngineOptions::default()` = today's behavior, so the
/// real path is a no-op by construction); `FailFast` zeroes all three
/// (single attempt — with `max_retries = 0` the backoff sleeps are
/// unreachable, so zeroing is belt-and-braces documenting intent).
fn build_discovery_engine_options(
    opts: &CrawlOptions,
    ignore_robots: bool,
    content_sink: Option<Arc<dyn CrawlContentSink>>,
    retry: DiscoveryRetry,
) -> EngineOptions {
    let (max_retries, backoff_base_ms, backoff_max_ms) = match retry {
        DiscoveryRetry::Operator => (
            opts.network.max_retries,
            opts.network.backoff_base_ms,
            opts.network.backoff_max_ms,
        ),
        DiscoveryRetry::FailFast => (0, 0, 0),
    };
    EngineOptions {
        ignore_robots,
        js_strategy: opts.network.js_strategy,
        content_sink,
        max_retries,
        backoff_base_ms,
        backoff_max_ms,
        // F-52-b: carry the post-load wait mode into the engine path.
        post_load_wait: opts.network.post_load_wait,
        // F-52-c: the gate-certified Chrome binary reaches the engine path.
        chrome_binary: opts.network.chrome_binary.clone(),
        cookie_jar_scope: opts.network.cookie_jar_scope,
        // Without the factory `with_js_strategy` records the strategy but builds
        // no router, so the strategy still degrades to static (#1229 note above).
        downloader_factory: Some(crate::application::container::Container::downloader_factory()),
        ..EngineOptions::default()
    }
}

/// Recursively discover URLs by running the real crawl Engine (BFS).
///
/// The default (non-interactive, non-sitemap) DOM crawl path previously called
/// `discover_urls_single_fetch`, which performs a SINGLE fetch and one round of link
/// extraction — so `--max-depth` was silently ignored and every crawl behaved
/// like depth 1 (bug #651). This routes discovery through
/// [`crawl_site_with_options`], the same recursive engine the batch and MCP
/// paths use, so `max_depth`,
/// `max_pages`, robots, and include/exclude patterns are all honored.
///
/// The Engine returns a metadata-only `CrawlResult` (the set of fetched URLs);
/// the rich content extraction and on-disk export stay in the CLI's existing
/// `scrape_phase` / `export_phase`, which consume this URL list exactly as the
/// old single-level discovery produced it — so output location and format are
/// unchanged.
///
/// `persistence_mode` is the unified control-plane from slice 5c:
/// when the mode enables checkpointing (`Checkpoint` or `Full` — only via
/// an explicit `--resume`/`--state-dir` opt-in, F-01), the checkpoint pair
/// rides on the options so the scoped
/// `crawl_checkpoint_<seed-hash>.json`
/// is created and the interval flows from the mode (not hardcoded).
/// `Disabled` and `Resume` keep `checkpoint_path: None` — the no-checkpoint
/// option set (#1369: a single explicit entry, no knobless fallback).
///
/// SSRF guard (#1369): with the knobless branch gone, plain discovery rides the
/// factory-wired options and pays the full guard chain of the AGENTS.md
/// fetch-guard order — seed entry validation plus the dial-time SSRF resolver
/// on every request, the same policy the scrape path pins (#1355, #1251).
/// Seeds resolving to loopback or private ranges are refused by design: the
/// entry guard cuts literal IPs before any socket opens and the run completes
/// Ok with zero discovered URLs. The operator hatch for trusted local targets
/// remains the documented `WEBFANG_DISABLE_SSRF_ENTRY_GUARD` /
/// `WEBFANG_DISABLE_SSRF_RESOLVER` env pair (#1334 pattern), off by default.
///
/// Compatibility shim over [`discover_urls_unified`] (F-14, #1232): keeps the
/// `Vec<Url>` call shape while the orchestrator migrates to the unified output.
/// The shim keeps real-crawl semantics by passing
/// [`DiscoveryRetry::default()`] (`Operator`) — its signature is unchanged.
///
/// `correlation` (#1439) is the caller's run-root, forwarded verbatim to the
/// unified entry — the shim never mints an identity of its own.
pub async fn discover_urls_recursive(
    crawler_config: CrawlerConfig,
    opts: &CrawlOptions,
    persistence_mode: &PersistenceMode,
    correlation: &CorrelationId,
) -> ScraperResult<Vec<Url>> {
    let output = discover_urls_unified(
        crawler_config,
        opts,
        persistence_mode,
        None,
        correlation,
        DiscoveryRetry::default(),
    )
    .await?;
    Ok(output.urls)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::domain::JsStrategy;

    /// F-52 follow-up: the recursive crawl path must carry the operator's
    /// `--js-strategy` onto the Engine. Before the fix `js_strategy` came from
    /// `EngineOptions::default()` (Static), so `--js-strategy full` rendered
    /// nothing on crawls while the scrape path honoured it — and
    /// `Engine::with_js_strategy` only *records* an unbuilt strategy, so the
    /// drop produced no warning and no non-zero exit.
    #[test]
    fn discovery_engine_options_propagate_js_strategy() {
        for strategy in [JsStrategy::Static, JsStrategy::Hybrid, JsStrategy::Full] {
            let mut opts = CrawlOptions::default();
            opts.network.js_strategy = strategy;
            let built = build_discovery_engine_options(&opts, true, None, DiscoveryRetry::Operator);
            assert_eq!(
                built.js_strategy, strategy,
                "--js-strategy {strategy} must reach EngineOptions"
            );
            // The router is only built when a factory is present; without it a
            // propagated strategy still degrades to static.
            assert!(
                built.downloader_factory.is_some(),
                "--js-strategy {strategy} needs a downloader factory to render"
            );
        }
    }

    /// The robots preference (#1229) must survive the F-52 extraction.
    #[test]
    fn discovery_engine_options_propagate_ignore_robots_and_sink() {
        let opts = CrawlOptions::default();
        let sink = Arc::new(InMemoryContentSink::default());
        let built = build_discovery_engine_options(
            &opts,
            true,
            Some(sink as Arc<dyn CrawlContentSink>),
            DiscoveryRetry::Operator,
        );
        assert!(built.ignore_robots);
        assert!(built.content_sink.is_some());
    }

    /// F-52-b (#1277): the `--js-wait` mode must reach the engine path —
    /// same propagation guarantee as `--js-strategy` above, or crawls
    /// silently settle differently from scrapes.
    #[test]
    fn discovery_engine_options_propagate_post_load_wait() {
        use crate::domain::post_load_wait::PostLoadWait;

        for mode in [
            PostLoadWait::Idle,
            PostLoadWait::Fixed(750),
            PostLoadWait::None,
        ] {
            let mut opts = CrawlOptions::default();
            opts.network.post_load_wait = mode;
            let built = build_discovery_engine_options(&opts, true, None, DiscoveryRetry::Operator);
            assert_eq!(
                built.post_load_wait, mode,
                "--js-wait {mode} must reach EngineOptions"
            );
        }
    }

    /// dry-run-fail-fast: `Operator` threads the operator retry knobs into
    /// the engine. At defaults this MUST equal today's hardcoded values
    /// (`EngineOptions::default()` = 3/1000/10000), so the real path is a
    /// no-op by construction (fail-closed proof).
    #[test]
    fn discovery_engine_options_propagate_discovery_retry_operator() {
        let opts = CrawlOptions::default();
        let built = build_discovery_engine_options(&opts, true, None, DiscoveryRetry::Operator);
        assert_eq!(
            built.max_retries, 3,
            "default max_retries must thread through"
        );
        assert_eq!(
            built.backoff_base_ms, 1000,
            "default backoff base must thread through"
        );
        assert_eq!(
            built.backoff_max_ms, 10000,
            "default backoff max must thread through"
        );
    }

    /// dry-run-fail-fast: `FailFast` zeroes the whole bundle regardless of
    /// the operator knobs — single attempt, zero backoff sleeps.
    #[test]
    fn discovery_engine_options_propagate_discovery_retry_failfast() {
        let opts = CrawlOptions::default();
        let built = build_discovery_engine_options(&opts, true, None, DiscoveryRetry::FailFast);
        assert_eq!(built.max_retries, 0, "fail-fast must attempt exactly once");
        assert_eq!(
            built.backoff_base_ms, 0,
            "fail-fast must sleep zero backoff"
        );
        assert_eq!(built.backoff_max_ms, 0, "fail-fast must sleep zero backoff");
    }

    /// dry-run-fail-fast triangulation: fail-fast dominates custom operator
    /// knobs — a non-default `--max-retries` must not leak into previews.
    #[test]
    fn discovery_engine_options_propagate_discovery_retry_custom_network_failfast() {
        let mut opts = CrawlOptions::default();
        opts.network.max_retries = 7;
        opts.network.backoff_base_ms = 250;
        opts.network.backoff_max_ms = 5000;
        let built = build_discovery_engine_options(&opts, true, None, DiscoveryRetry::FailFast);
        assert_eq!(
            built.max_retries, 0,
            "fail-fast dominates custom max_retries"
        );
        assert_eq!(
            built.backoff_base_ms, 0,
            "fail-fast dominates custom backoff base"
        );
        assert_eq!(
            built.backoff_max_ms, 0,
            "fail-fast dominates custom backoff max"
        );
    }

    // T-2.1: discover_urls returns Result (compile-time + runtime verification)
    #[cfg_attr(
        miri,
        ignore = "btls/wreq FFI (BoringSSL TLS_method) not supported by Miri"
    )]
    #[tokio::test]
    async fn discover_urls_returns_result_type() {
        let seed_url = url::Url::parse("https://localhost:1").unwrap();
        let config = CrawlerConfig::builder(seed_url).build();
        let opts = CrawlOptions {
            url: crate::domain::ValidUrl::parse("https://localhost:1").unwrap(),
            ..Default::default()
        };

        let result = discover_urls(&config, &opts, &CorrelationId::new()).await;
        // Should return Err for unreachable host, proving Result return type
        assert!(result.is_err(), "Expected Err for unreachable host");
    }

    /// Shared in-flight gauge + six-node star topology (seed + 5 leaves)
    /// for the R2-1 diagnostic: counts every request and the high-water
    /// mark of concurrent responses so the scheduler bound derived from
    /// the operator override is observable end to end.
    struct SixNodeGauge {
        inflight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        max_inflight: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        total_requests: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        seed_uri: String,
    }

    impl Clone for SixNodeGauge {
        fn clone(&self) -> Self {
            use std::sync::Arc;
            Self {
                inflight: Arc::clone(&self.inflight),
                max_inflight: Arc::clone(&self.max_inflight),
                total_requests: Arc::clone(&self.total_requests),
                seed_uri: self.seed_uri.clone(),
            }
        }
    }

    impl wiremock::Respond for SixNodeGauge {
        fn respond(&self, request: &wiremock::Request) -> wiremock::ResponseTemplate {
            use std::sync::atomic::Ordering as AtomicOrdering;
            let current = self.inflight.fetch_add(1, AtomicOrdering::SeqCst) + 1;
            self.max_inflight.fetch_max(current, AtomicOrdering::SeqCst);
            self.total_requests.fetch_add(1, AtomicOrdering::SeqCst);
            // Force overlap when the scheduler bound allows parallel
            // fetches, so an over-broad bound is observed by the gauge.
            std::thread::sleep(std::time::Duration::from_millis(30));
            self.inflight.fetch_sub(1, AtomicOrdering::SeqCst);
            if request.url.path() == "/" {
                let links: String = (0..5)
                    .map(|i| format!(r#"<a href="{}/p{i}">n{i}</a>"#, self.seed_uri))
                    .collect();
                wiremock::ResponseTemplate::new(200)
                    .set_body_string(format!("<html><body>{links}</body></html>"))
            } else {
                wiremock::ResponseTemplate::new(200)
                    .set_body_string("<html><body>leaf</body></html>")
            }
        }
    }

    /// Six-node diagnostic (bug R2-1): recursive URL discovery runs the
    /// real crawl Engine through the options seam, so an operator `crawl = 1`
    /// override carried on the discovery config must reach it — six nodes
    /// fetched strictly one at a time instead of the auto tier table.
    ///
    /// #1369 note: the plain branch now rides `build_discovery_engine_options`
    /// (factory wired), so the fetch goes through the production router and
    /// its resolver-level SSRF guard — the wiremock loopback needs the same
    /// entry+resolver bypass the capture tests use.
    #[cfg(not(miri))] // wiremock + wreq use btls-sys FFI (unsupported by Miri)
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn recursive_discovery_enforces_concurrency_override_six_node_diagnostic() {
        use crate::domain::budget::tiers::{BurstPermits, CrawlConcurrency};
        use crate::domain::budget::BudgetOverrides;
        use crate::domain::ssrf_guard::{DISABLE_ENTRY_GUARD_ENV, DISABLE_VALIDATING_RESOLVER_ENV};
        use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

        let _env = webfang_test_utils::EnvGuard::with(&[
            (DISABLE_ENTRY_GUARD_ENV, "1"),
            (DISABLE_VALIDATING_RESOLVER_ENV, "1"),
        ]);
        let server = wiremock::MockServer::start().await;
        let gauge = SixNodeGauge {
            inflight: std::sync::Arc::new(AtomicUsize::new(0)),
            max_inflight: std::sync::Arc::new(AtomicUsize::new(0)),
            total_requests: std::sync::Arc::new(AtomicUsize::new(0)),
            seed_uri: server.uri(),
        };
        wiremock::Mock::given(wiremock::matchers::any())
            .respond_with(gauge.clone())
            .mount(&server)
            .await;

        let seed_url = crate::domain::ValidUrl::parse(&format!("{}/", server.uri())).unwrap();
        let config = CrawlerConfig::builder(seed_url.as_url().clone())
            .max_depth(1)
            .max_pages(10)
            .concurrency(std::num::NonZeroUsize::new(16).expect("16 is non-zero")) // configured value must be beaten by the override
            .timeout_secs(5)
            .ignore_robots(true)
            .budget_overrides(BudgetOverrides {
                crawl: CrawlConcurrency::new(1).ok(),
                rate_burst: BurstPermits::new(4).ok(),
                ..BudgetOverrides::default()
            })
            .build();
        let mut opts = CrawlOptions {
            url: seed_url,
            ..Default::default()
        };
        opts.export.quiet = true;
        let discovered = discover_urls_recursive(
            config,
            &opts,
            &PersistenceMode::Disabled,
            &CorrelationId::new(),
        )
        .await
        .expect("six-node discovery must succeed");

        assert_eq!(
            discovered.len(),
            6,
            "seed + 5 discovered leaves must all be found"
        );
        assert_eq!(
            gauge.max_inflight.load(AtomicOrdering::SeqCst),
            1,
            "override crawl=1 must cap concurrent fetches at 1 through recursive discovery"
        );
    }
}
