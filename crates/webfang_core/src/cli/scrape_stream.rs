//! The scrape phase's bounded-concurrency stream (#653, #3506).
//!
//! One responsibility: run the prepared URL list through `buffer_unordered`
//! with the run's concurrency bound and return each element keyed by its
//! original position, so the caller restores input order for deterministic
//! output. The pacing order inside each element — global bucket, per-origin
//! floor, robots check, declared `Crawl-delay`, then the fetch — is the
//! fetch guard chain's order; the per-origin stages live in
//! [`super::scrape_politeness`].

use futures::stream::StreamExt;
use tokio_util::sync::CancellationToken;
use tracing::info;
use url::Url;

use super::{scrape_politeness, ScrapeContext, ScrapeOutcome};
use crate::application::container::Container;
use crate::application::crawl_options::CrawlOptions;
use crate::application::progress_observer::ProgressObserver;
use crate::application::rate_limiter::PacingContext;
use crate::domain::CorrelationId;

/// Scrape-path `buffer_unordered` bound.
///
/// Derives from the budget model's Operation.crawl tier built from the run's
/// operator overrides plus the given hardware detector (task 2.5a); the
/// enforcement mechanism (`buffer_unordered`) is unchanged.
pub(super) fn scrape_concurrency(
    opts: &CrawlOptions,
    detector: &dyn crate::domain::budget::detector::HardwareDetector,
) -> usize {
    // Single budget point (#1149): the CLI scrape bound reads the same
    // Operation.crawl tier the Engine tiers derive from.
    Container::scrape_concurrency(opts, detector)
}

/// Run every URL through the bounded-concurrency pipeline.
///
/// Concurrency bound (#653): the previous sequential loop made concurrency a
/// no-op on the default scrape path. `buffer_unordered` keeps at most
/// `concurrency` fetches in flight; the enumerated index restores the
/// original URL order afterwards so output stays deterministic. The bound
/// derives from the budget model's Operation.crawl tier (task 2.5a) — the
/// NonZero tier type guarantees ≥ 1, so no `.max(1)` guard is needed.
///
/// A URL that never started (shutdown before or during a pacing wait) comes
/// back as `None`; a URL that ran comes back with its outcome.
pub(super) async fn run_scrape_stream(
    urls: Vec<Url>,
    ctx: &ScrapeContext<'_>,
    opts: &CrawlOptions,
    observer: &dyn ProgressObserver,
    root_correlation: &CorrelationId,
    cancel: &CancellationToken,
) -> Vec<(usize, Option<ScrapeOutcome>)> {
    let concurrency = scrape_concurrency(opts, &crate::domain::budget::detector::SystemDetector);
    info!(
        concurrency,
        urls = urls.len(),
        "scraping with bounded concurrency"
    );

    let ordered: Vec<(usize, Option<ScrapeOutcome>)> =
        futures::stream::iter(urls.into_iter().enumerate())
            .map(|(index, url)| {
                async move {
                    // Shutdown (#653): stop starting new pages, but let the ones
                    // already in flight finish so their content still reaches
                    // the export phase.
                    if cancel.is_cancelled() {
                        return (index, None);
                    }
                    // #P4-4: take a token BEFORE any socket opens for this
                    // URL. Governor consumes the permit at grant time, so
                    // waiting after the fetch would space nothing. A wait
                    // abandoned by shutdown is a skip, not a failure (#509).
                    //
                    // #1610 (OBS-H2): the per-page identity is minted BEFORE
                    // the wait, so the pacing event carries the same
                    // correlation as the page it delayed instead of floating
                    // free between the batch and the first page span.
                    let page_correlation = root_correlation.child();
                    if let Some(limiter) = ctx.rate_limiter.as_ref() {
                        let wait_ctx = PacingContext::bare("cli_scrape")
                            .with_url(url.as_str())
                            .with_correlation(&page_correlation);
                        if limiter
                            .until_ready_or_cancel_observed(&wait_ctx, cancel)
                            .await
                            .is_err()
                        {
                            return (index, None);
                        }
                    }
                    // #3506: the per-origin floor rides after the run's global
                    // bucket and before any socket opens; a cancelled wait is
                    // a skip, not a failure (#509).
                    if scrape_politeness::wait_origin_floor(
                        &ctx.origin_floor,
                        &url,
                        &page_correlation,
                        cancel,
                    )
                    .await
                    .is_err()
                    {
                        return (index, None);
                    }
                    let outcome = super::scrape_one_url(
                        &url,
                        ctx,
                        opts,
                        observer,
                        &page_correlation,
                        root_correlation,
                        cancel,
                    )
                    .await;
                    (index, Some((url, outcome)))
                }
            })
            .buffer_unordered(concurrency)
            .collect()
            .await;

    ordered
}
