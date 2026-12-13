//! Crawl task execution — per-page fetch, pipeline, and link extraction.
//!
//! Extracted from `engine.rs` (strangler fig, issue #439). Holds the free
//! functions spawned per discovered URL by `Engine::run()`:
//! `run_crawl_task` (the per-page worker, consuming `Arc<CrawlTaskCtx>`) and
//! `handle_crawl_result` (task-completion bookkeeping over the shared
//! counters).

use std::sync::Arc;
use std::time::Duration;

use tracing::{debug, instrument, warn};
use url::Url;

use super::crawl_delay::CRAWL_DELAY_SCOPE;
use super::crawl_task_ctx::CrawlTaskCtx;
use super::origin_floor::{Origin, ORIGIN_FLOOR_SCOPE};
use crate::application::pipeline::{ScrapedItem, StageOutcome};
use crate::application::rate_limiter::PacingContext;
use crate::application::url_filter::is_allowed;
use crate::domain::crawler_port::{RobotsDecision, UrlSource};
use crate::domain::url_validation::is_internal_link;
use crate::domain::{CorrelationId, CrawlError, CrawlErrorCategory, DiscoveredUrl};
use crate::infrastructure::observability::{log_classified_error, log_scrape_error_with_cause};

mod errors;
mod fetch;
mod sessions;

pub(crate) use errors::is_terminal_settled;
pub(crate) use errors::{handle_crawl_result, is_cancellation};
use fetch::{fetch_page, ingest_cookies};
use sessions::{acquire_session, report_session_success};

// The #[path] test modules glob `use super::*`; the intra-crate lint only
// excludes cfg(test) regions of the SAME file (rule B36 — structural test
// regions, `scripts/check_intra_crate_direction.sh`), so the concrete test
// queue is imported here, not in the test sibling.
#[cfg(test)]
use crate::infrastructure::crawler::UrlQueue;

/// Execute a single crawl task using shared context.
///
/// Extracted from the inline async block in `Engine::run()` to reduce
/// the per-spawn clone surface from 18 individual `Arc::clone()` calls
/// to a single `Arc<CrawlTaskCtx>` clone.
pub(crate) async fn run_crawl_task(
    ctx: Arc<CrawlTaskCtx>,
    discovered_url: DiscoveredUrl,
) -> Result<(), CrawlError> {
    // Per-page identity minted BEFORE the pacing wait (#1610, OBS-H2). The
    // wait used to happen with no identity at all, so it belonged to no span
    // and could not be joined back to the page it delayed; minting here makes
    // the wait attributable AND lets the `crawl_page` span carry the wait it
    // absorbed (`rate_limit_wait_ms`).
    let page_correlation = ctx.correlation_id.child();
    let url_str = discovered_url.url.as_str();

    // #3138: the PER-ORIGIN floor is waited on FIRST, before the run's global
    // bucket and before anything is dialed. Order matters twice over: the
    // fetch guard chain requires pacing before the network is touched, and a
    // worker parked on its host's floor must not hold a global permit the rest
    // of the crawl could have spent meanwhile.
    let floor_wait = match Origin::of(&discovered_url.url) {
        Some(origin) => {
            let floor_ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE)
                .with_url(url_str)
                .with_correlation(&page_correlation);
            match ctx
                .origin_floor
                .until_ready_or_cancel_observed(&origin, &floor_ctx, &ctx.cancel_token)
                .await
            {
                Ok(waited) => waited,
                Err(_cancelled) => {
                    debug!(
                        origin = %origin,
                        "Per-origin politeness wait cancelled by engine shutdown — page skipped, nothing dialed"
                    );
                    return Err(CrawlError::Cancelled);
                },
            }
        },
        // No tuple origin (an opaque scheme such as `file:`): nothing to pace.
        None => Duration::ZERO,
    };

    // #3138 T2: the SITE's own `Crawl-delay`, honored only when the operator
    // opted in. Same ordering rule as the floor: per-origin politeness is paid
    // BEFORE the run's global permit is taken, and a cancelled wait is a skip.
    let crawl_delay_wait =
        wait_for_crawl_delay(&ctx, &discovered_url.url, &page_correlation).await?;

    let wait_ctx = PacingContext::bare("crawl_discovery")
        .with_url(url_str)
        .with_correlation(&page_correlation);
    let wait = match ctx
        .rate_limiter
        .until_ready_or_cancel_observed(&wait_ctx, &ctx.cancel_token)
        .await
    {
        Ok(waited) => waited,
        Err(_cancelled) => {
            debug!("Rate limit wait cancelled by engine shutdown");
            return Err(CrawlError::Cancelled);
        },
    };

    // The span reports what this page REALLY paid in pacing: every wait
    // (origin floor, crawl-delay, global bucket).
    run_crawl_task_inner(
        ctx,
        discovered_url,
        page_correlation,
        floor_wait
            .saturating_add(crawl_delay_wait)
            .saturating_add(wait),
    )
    .await
}

/// The opt-in `Crawl-delay` wait for one page (#3138 T2).
///
/// A wait abandoned by engine shutdown is a SKIP, not a failed fetch: the
/// worker reports [`CrawlError::Cancelled`], nothing is dialed, and the
/// origin's spacing window is left unconsumed (the fetch guard chain's rule —
/// pacing happens BEFORE the network is touched).
async fn wait_for_crawl_delay(
    ctx: &CrawlTaskCtx,
    url: &Url,
    correlation: &CorrelationId,
) -> Result<Duration, CrawlError> {
    let Some(origin) = Origin::of(url) else {
        // No tuple origin (an opaque scheme): the site declares nothing.
        return Ok(Duration::ZERO);
    };
    let pacing = PacingContext::bare(CRAWL_DELAY_SCOPE)
        .with_url(url.as_str())
        .with_correlation(correlation);
    match ctx
        .crawl_delay
        .wait(&origin, &pacing, &ctx.cancel_token)
        .await
    {
        Ok(waited) => Ok(waited),
        Err(_cancelled) => {
            debug!(
                origin = %origin,
                "Crawl-delay wait cancelled by engine shutdown — page skipped, nothing dialed"
            );
            Err(CrawlError::Cancelled)
        },
    }
}

/// Inner implementation of [`run_crawl_task`] — carries the per-page
/// `crawl_page` span (#519).
///
/// The `#[instrument]` span declares the per-page identity (`correlation_id`,
/// `trace_id`) AT CREATION time (#501), and the outcome it can only know at
/// the end (`outcome`, `error_class`, `http_status`) is declared `Empty` and
/// filled in with `Span::record` — the FileTraceLayer merges late records into
/// the same snapshot (`on_record`, #1610). The instrumented span lifecycle is
/// async-safe: no `enter()` guard crosses an `.await` (#519).
#[instrument(
    name = "crawl_page",
    skip(ctx, page_correlation, discovered_url, rate_limit_wait_ms),
    fields(
        correlation_id = %page_correlation,
        trace_id = %page_correlation.trace_id(),
        url = %discovered_url.url,
        depth = discovered_url.depth,
        rate_limit_wait_ms = rate_limit_wait_ms.as_millis() as u64,
        outcome = tracing::field::Empty,
        http_status = tracing::field::Empty,
        error_class = tracing::field::Empty
    )
)]
async fn run_crawl_task_inner(
    ctx: Arc<CrawlTaskCtx>,
    discovered_url: DiscoveredUrl,
    page_correlation: CorrelationId,
    rate_limit_wait_ms: Duration,
) -> Result<(), CrawlError> {
    let url_str = discovered_url.url.as_str().to_string();
    let url_depth = discovered_url.depth;

    // Acquire a per-domain session when the pool is enabled. `Err(())` means
    // the pool had no available session for this domain — skip the URL.
    let session_id = match acquire_session(&ctx, &url_str) {
        Ok(id) => id,
        Err(()) => {
            record_page_outcome("session_unavailable", None, None);
            return Ok(());
        },
    };

    debug!("Crawling: {} (depth={})", url_str, url_depth);

    let parsed_url =
        url::Url::parse(&url_str).map_err(|e| CrawlError::Internal(format!("invalid URL: {e}")))?;

    // T15 (#3196): THE pre-fetch gate. The pacing wait above races a token
    // that fires between the grant and here, and a caller-owned authority (an
    // MCP client's `notifications/cancelled`) can fire at any point between
    // two pages — either way the next request must not start. This is a
    // cooperative stop, never an abort: the page already in flight drains.
    if ctx.cancel_token.is_cancelled() {
        debug!("Fetch skipped: the run's cancellation token fired before the next fetch");
        record_page_outcome("cancelled", None, None);
        return Err(CrawlError::Cancelled);
    }

    let outcome = match fetch_page(&ctx, &parsed_url, &url_str, &page_correlation).await {
        Ok(outcome) => outcome,
        Err(e) => {
            record_page_outcome("error", None, Some(e.classify()));
            return Err(e);
        },
    };
    // The HTTP status travels on the SPAN too (#1610, OBS-P2-4): the outcome
    // was previously only derivable by joining separate events.
    tracing::Span::current().record("http_status", u64::from(outcome.status));

    // Crash-injection: fetch completed, nothing processed yet (batch path).
    crate::cli::crash_points::hit(crate::cli::crash_points::MID_FETCH);
    // The post-redirect URL is where the content actually lives. It drives
    // output keying, deduplication, relative-link resolution, and the recorded
    // result, so aliases collapse onto one document instead of producing
    // duplicate content (#651, Bug 3).
    let final_url = outcome.final_url.clone();
    let response = outcome.body;
    let fetched_cookies = outcome.cookies;

    ingest_cookies(&ctx, &fetched_cookies).await;
    report_session_success(&ctx, &url_str, session_id);

    ctx.pages_crawled
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);

    capture_content(&ctx, final_url.as_str(), &response);

    // Crash-injection: fetched + spooled; clean/validate/extraction not run.
    crate::cli::crash_points::hit(crate::cli::crash_points::POST_FETCH_PRE_EXTRACT);
    if !run_pipeline(&ctx, final_url.as_str(), &response, outcome.status).await {
        record_page_outcome("pipeline_skipped", None, None);
        return Ok(());
    }

    let mut result_url = discovered_url.clone();
    result_url.url = final_url.clone();
    if let Err(e) = ctx.collector.send_result(result_url).await {
        debug!("Failed to send result: {}", e);
    }

    extract_and_queue_links(&ctx, &response, final_url.as_str(), url_depth, &final_url).await;

    record_page_outcome("ok", Some(outcome.status), None);
    Ok(())
}

/// Record how a `crawl_page` ended on its own span (#1610, OBS-P2-4).
///
/// `#[instrument]` can only see arguments, so the outcome is declared `Empty`
/// and filled in here. Without it the span closed as a bare "it took N ms"
/// and every answer to "did this page work" had to be reassembled from
/// neighbouring events.
fn record_page_outcome(
    outcome: &'static str,
    http_status: Option<u16>,
    error_class: Option<crate::error::ErrorClass>,
) {
    let span = tracing::Span::current();
    span.record("outcome", outcome);
    if let Some(status) = http_status {
        span.record("http_status", u64::from(status));
    }
    if let Some(class) = error_class {
        // `display` wraps the Display impl as a tracing Value; the JSONL
        // spells the class exactly as the error events do. The value is passed
        // WITHOUT a borrow: `Span::record` is generic over `Q: Value`, and the
        // strict gate denies `needless_borrows_for_generic_args`.
        span.record("error_class", tracing::field::display(class));
    }
}

/// Capture a fetched page body into the run's content sink, if one is
/// attached.
fn capture_content(ctx: &CrawlTaskCtx, url_str: &str, response: &str) {
    let Some(ref sink) = ctx.content_sink else {
        return;
    };
    sink.capture(url_str, response);
}

/// Run the content pipeline if configured. Returns `true` when processing
/// should continue (no pipeline, or `Continue`); `false` when the item was
/// filtered, rejected, or failed (the caller should stop processing this page).
async fn run_pipeline(ctx: &CrawlTaskCtx, url_str: &str, response: &str, status_code: u16) -> bool {
    let Some(ref pipeline) = ctx.pipeline else {
        return true;
    };
    let item = ScrapedItem {
        url: url_str.to_string(),
        raw_html: response.to_string(),
        text_content: None,
        metadata: std::collections::HashMap::new(),
        status_code,
        embeddings: None,
    };
    match pipeline.execute_pipeline(item).await {
        StageOutcome::Continue(_) => true,
        StageOutcome::Filtered { reason } => {
            debug!(url = %url_str, reason = %reason, "pipeline filtered item");
            false
        },
        StageOutcome::Rejected { reason } => {
            warn!(url = %url_str, reason = %reason, "pipeline rejected item");
            false
        },
        StageOutcome::Failed { class } => {
            // #865: the ErrorClass travels as a structured tracing field
            // (never string-formatted into the message) so per-class
            // runner policy is observable. Control flow is unchanged:
            // observability only, retry wiring is deferred (matrix L151).
            log_classified_error(
                &class,
                class,
                url_str,
                "pipeline",
                Some(&ctx.correlation_id),
                "pipeline failed",
            );
            false
        },
    }
}

/// Extract links from the page and enqueue internal, allowed, robots-permitted
/// links for further crawling (subject to the configured max depth).
async fn extract_and_queue_links(
    ctx: &CrawlTaskCtx,
    response: &str,
    url_str: &str,
    url_depth: u8,
    parent_url: &Url,
) {
    if url_depth >= ctx.config.max_depth {
        return;
    }
    match ctx
        .link_extractor
        .extract_links(response, url_str, ctx.config.dedup_query_policy)
    {
        Ok(links) => {
            for link in links {
                if let Ok(parsed_link) = Url::parse(&link) {
                    if let Some(seed_domain) = ctx.config.seed_url.host_str() {
                        let link_domain = parsed_link.host_str().unwrap_or("");
                        // Enqueue-time dedup is owned by the queue's `seen` set
                        // inside `push_prioritized`. The `visited` set is marked
                        // only at dispatch time (`CrawlScheduler::record_visit`),
                        // so a freshly discovered link must NOT be pre-marked
                        // here: doing so made `next_url` discard it as already
                        // visited, silently dropping every internal link (#479).
                        if is_internal_link(&link, seed_domain)
                            && is_allowed(&link, &ctx.config)
                            && (ctx.ignore_robots || robots_admits(ctx, &link, link_domain).await)
                        {
                            let new_discovered =
                                DiscoveredUrl::html(parsed_link, url_depth + 1, parent_url.clone());
                            ctx.queue
                                .push_prioritized(new_discovered, UrlSource::Link)
                                .await;
                        }
                    }
                }
            }
        },
        Err(e) => {
            log_scrape_error_with_cause(
                &e,
                url_str,
                "extract_links",
                Some(&ctx.correlation_id),
                "failed to extract links from page",
            );
            ctx.error_count
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            ctx.error_breakdown[CrawlErrorCategory::Extraction.index()]
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        },
    }
}

/// The link-vetting contract for one discovered link (D4, #3137).
///
/// `Allowed` queues the link; `RulesDenied` / `PolicyRefused` skip it
/// (unchanged semantics). An `Unreachable` origin FAILS CLOSED: the link is
/// NOT queued — queueing it would fetch an unvetted page — and the defer is
/// counted on the run counter the crawl summary reports, with a WARN naming
/// the retry window. The defer is a measurement, not an error: robots-unable
/// is not a page failure, so it stays outside the error breakdown.
async fn robots_admits(ctx: &CrawlTaskCtx, link: &str, domain: &str) -> bool {
    match ctx.robots_checker.check_robots(link, domain).await {
        RobotsDecision::Allowed => true,
        RobotsDecision::Unreachable { retry_in } => {
            warn!(
                url = %link,
                retry_in_secs = retry_in.as_secs(),
                "robots_unreachable_link_deferred"
            );
            ctx.robots_unreachable
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            false
        },
        RobotsDecision::RulesDenied | RobotsDecision::PolicyRefused(_) => false,
    }
}

#[cfg(test)]
#[path = "crawl_task_support_tests.rs"]
mod tests_support;

#[cfg(test)]
#[path = "crawl_task_gate_tests.rs"]
mod crawl_task_gate_tests;
#[cfg(test)]
#[path = "crawl_task_fixture_tests.rs"]
mod tests_fixtures;

#[cfg(test)]
#[path = "crawl_task_fetch_tests.rs"]
mod tests_fetch;

#[cfg(test)]
#[path = "crawl_task_pipeline_tests.rs"]
mod tests_pipeline;

#[cfg(test)]
#[path = "crawl_task_errors_tests.rs"]
mod tests_errors;
