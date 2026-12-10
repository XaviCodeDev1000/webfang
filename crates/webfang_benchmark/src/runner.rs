//! In-process runner: drives the engine per [`JsStrategy`] against the Tier A
//! corpus (FR-2, design §2).
//!
//! Sequential deterministic order `[Static, Hybrid, Full]`. Each run gets a
//! fresh corpus server (fresh WAF sequence), a fresh `TempDir` trace file, and
//! a thread-scoped tracing dispatcher (`FileTraceLayer` + `Dispatch::new` +
//! `with_default`, mirroring `benches/tracing_overhead.rs`) around a
//! **current_thread** runtime. Never `set_global_default` — it is
//! once-per-process and would couple runs (ADR-B2).
//!
//! ADR-B2 escape hatch (declared up front, do NOT improvise): `with_default`
//! is thread-scoped, so spans emitted off the runtime thread never reach the
//! trace. The metrics we consume originate from engine spans polled on the
//! runtime thread; if T9's e2e smoke test shows the engine summary line
//! (`crawl completed`) missing due to off-thread emission, fall back to a tiny
//! internal `[[bin]] bench_run --strategy <s>` executed via
//! `std::process::Command` — never weaken the test.

use std::sync::Arc;

use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::layer::SubscriberExt;
use url::Url;

use crate::aggregate::{self, CrawlSummary, StrategyMetrics};
use crate::corpus::{self, CorpusManifest};
use crate::error::{BenchmarkError, Result};
use webfang_core::application::container::Container;
use webfang_core::application::crawl_site_with_options;
use webfang_core::application::crawler::EngineOptions;
use webfang_core::domain::cookie_bridge::CookieBridge;
use webfang_core::domain::downloader_factory::DownloaderSpec;
use webfang_core::domain::value_objects::CorrelationId;
use webfang_core::domain::CrawlerConfig;
use webfang_core::domain::JsStrategy;
use webfang_core::infrastructure::observability::FileTraceLayer;

/// Deterministic strategy order for every benchmark invocation.
///
/// The browser tier (`JsStrategy::Full`) is in the list ONLY in a build that
/// carries the `chromium` feature (#1796): measuring a tier the build cannot
/// execute produces a report row full of errors, not a measurement.
#[cfg(feature = "chromium")]
const STRATEGIES: [JsStrategy; 3] = [JsStrategy::Static, JsStrategy::Hybrid, JsStrategy::Full];

/// The tier set of a build WITHOUT the browser stack: the browser tier is
/// excluded because the downloader it needs cannot be constructed here.
#[cfg(not(feature = "chromium"))]
const STRATEGIES: [JsStrategy; 2] = [JsStrategy::Static, JsStrategy::Hybrid];

/// One completed strategy run: computed metrics ready for aggregation.
#[derive(Debug)]
pub struct RunOutcome {
    /// JS rendering strategy this completed run exercised.
    pub strategy: JsStrategy,
    /// Computed metrics for the run, ready for aggregation.
    pub metrics: StrategyMetrics,
    /// Engine summary lifted from this run's own JSONL trace — its presence
    /// proves the `crawl completed` line reached the file (ADR-B2/R2 tripwire).
    pub summary: CrawlSummary,
}

/// Run all strategies sequentially over the corpus and return their metrics.
///
/// Each run serves a fresh corpus (fresh WAF sequence — still deterministic by
/// construction, AC-1.1), writes its own JSONL trace under a private
/// [`tempfile::TempDir`], parses it, computes [`StrategyMetrics`] with the RAM
/// proxy captured from a mirror downloader build
/// ([`memory_cost`](webfang_core::infrastructure::downloader::Downloader::memory_cost)
/// via the [`Container`] single-graph seam), and drops the TempDir before
/// returning so absolute paths can never reach compared output.
///
/// # Errors
///
/// - [`BenchmarkError::Corpus`] if the corpus base URL is not parseable.
/// - [`BenchmarkError::Engine`] if the crawl or the RAM-proxy router build fails.
/// - Parser/compute errors propagate from [`crate::aggregate`].
pub fn run_all(manifest: &CorpusManifest) -> Result<Vec<RunOutcome>> {
    let mut outcomes = Vec::with_capacity(STRATEGIES.len());
    for &strategy in &STRATEGIES {
        outcomes.push(run_strategy(strategy, manifest, CorrelationId::new())?);
    }
    Ok(outcomes)
}

#[tracing::instrument(skip_all, fields(correlation_id = %correlation_id))]
fn run_strategy(
    strategy: JsStrategy,
    manifest: &CorpusManifest,
    correlation_id: CorrelationId,
) -> Result<RunOutcome> {
    tracing::debug!(correlation_id = %correlation_id, "strategy run starting");

    // ONE current_thread runtime per run: it must outlive the corpus server
    // (wiremock tasks die with their runtime) and drive the whole crawl.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;

    let tmp = tempfile::TempDir::new()?;
    let trace_path = tmp.path().join("trace.jsonl");

    // Exact subscriber recipe mirrored from `benches/tracing_overhead.rs`.
    let layer = FileTraceLayer::new(trace_path.clone())?;
    let subscriber = tracing_subscriber::registry().with(layer);
    let dispatch = tracing::Dispatch::new(subscriber);

    // Small page budget: the corpus has `manifest.pages.len()` distinct paths.
    let max_pages = manifest.pages.len();

    let options = EngineOptions {
        js_strategy: strategy,
        ignore_robots: true,
        // `downloader_factory` is REQUIRED: the engine no longer builds its own
        // fetch downloader. Without the factory the Hybrid/Full runs would
        // silently degrade to the static fetch path and measure the wrong
        // stack. Single graph (#1149): the production factory comes from
        // the `Container`, not from naming the infrastructure concrete.
        downloader_factory: Some(Container::downloader_factory()),
        ..EngineOptions::default()
    };

    let declared_ram_cost_bytes = ram_proxy(strategy)?;

    // FRESH CORPUS PER MEASUREMENT (NFR-1): the simulated-WAF sequence is
    // stateful (403→429→200 atomic counter). Serving its own corpus instance
    // keeps every strategy's observations identical to any other run's,
    // which is what makes Tier A byte-reproducible.
    let handle = rt.block_on(corpus::serve())?;
    let seed = Url::parse(&format!("{}/", handle.base_url))
        .map_err(|source| BenchmarkError::Corpus(format!("invalid corpus base url: {source}")))?;
    let config = CrawlerConfig::builder(seed)
        .max_pages(max_pages)
        .max_depth(1)
        .concurrency(std::num::NonZeroUsize::new(2).expect("2 is non-zero"))
        .delay_ms(0)
        .build();
    let _crawl_result = tracing::dispatcher::with_default(&dispatch, || {
        // #1439: the crawl engine adopts the SAME correlation id the
        // instrumented `run_strategy` span declares, so the run-root stamped
        // into the JSONL `crawl_site` span matches the strategy-run identity
        // (the pre-fix entry minted a second root, breaking reconstruction).
        rt.block_on(crawl_site_with_options(config, options, &correlation_id))
    })
    .map_err(|error| BenchmarkError::Engine(error.to_string()))?;
    // `dispatch` dropped above ⇒ FileTraceLayer flushed its buffer to
    // disk before parsing reads the file.
    let records = aggregate::parse_file(&trace_path)?;
    let summary = aggregate::summary_of(&records, "<run trace>")?.clone();
    let metrics = aggregate::compute(&records, strategy, declared_ram_cost_bytes)?;

    drop(tmp); // aggregation done; absolute path dies here

    Ok(RunOutcome {
        strategy,
        metrics,
        summary,
    })
}

/// Capture the declared RAM cost for a strategy by building a mirror
/// downloader through the [`Container`] single-graph seam and reading
/// [`memory_cost`](webfang_core::infrastructure::downloader::Downloader::memory_cost).
/// This is a static per-downloader estimate, not a measured RSS reading. The
/// engine still does not expose the cost of the downloader it builds, so this
/// parallel construction remains the only seam that observes it without
/// touching core.
fn ram_proxy(strategy: JsStrategy) -> Result<usize> {
    let cookie_bridge = Arc::new(RwLock::new(CookieBridge::default()));
    let tls_emulation = EngineOptions::default().tls_emulation;
    let downloader = Container::build_scrape_downloader(
        &DownloaderSpec {
            strategy,
            timeout_secs: 30,
            tls_emulation,
            ignore_waf: false,
            user_agent: None,
            // #890: operator headers/cookies are wired on the scrape path
            // only; the benchmark mirror keeps profile defaults.
            custom_headers: Vec::new(),
            accept_language: None,
            initial_cookie_jar: None,
            cookie_jar_scope: webfang_core::domain::JarScope::Shared,
            max_retries: 3,
            backoff_base_ms: 1000,
            backoff_max_ms: 10000,
            // #1231: the benchmark RAM proxy mirrors the production cap.
            max_page_bytes: Some(webfang_core::domain::downloader_factory::DEFAULT_MAX_PAGE_BYTES),
            obscura_binary: "obscura".to_string(),
            // F-52-b: benchmarks measure the historical stack timing — settle
            // immediately, like production `--js-wait none`.
            post_load_wait: webfang_core::domain::PostLoadWait::None,
            // F-52-c: benchmarks never run the CLI preflight gate, so no
            // resolved binary exists — keep launcher auto-detection.
            chrome_binary: None,
        },
        cookie_bridge,
        CancellationToken::new(),
    )
    .map_err(|error| {
        BenchmarkError::Engine(format!("ram-proxy downloader build failed: {error}"))
    })?;
    Ok(downloader.memory_cost())
}
