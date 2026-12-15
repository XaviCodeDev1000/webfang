//! Scrape-phase politeness wiring: global token bucket (#P4-4), per-origin
//! floor (#3506) and the site's declared `Crawl-delay` (#3506).
//!
//! The scrape phase once depended on the run's GLOBAL token bucket alone.
//! The bucket bounds the machine's whole budget, but its burst tier lets N
//! same-origin URLs through in one window — the burst of #3506, since
//! concurrency is the scrape path's default, not its edge. Discovery paces
//! with three stages (per-origin floor -> crawl-delay -> global bucket);
//! this module mirrors the two per-origin stages on the scrape path.
//!
//! Order on the scrape path, and why it differs from discovery: the declared
//! `Crawl-delay` value is only readable AFTER the robots probe for the origin
//! filled the port's cache, so the crawl-delay wait sits after the robots
//! check — the only placement with zero extra fetches. The floor needs no
//! robots data and rides beside the global bucket, before any socket opens.
//! Both waits keep the fetch guard chain's order: pacing BEFORE the dial, a
//! cancelled wait is a skip (nothing fetched, no window consumed).
//!
//! Every OFF state is structural, not a flag checked inside each wait: no
//! pacing asked for builds no bucket, the floor clamps a zero period to the
//! 1 ms governor floor, and the crawl-delay policy with no opt-in never
//! requests the directive from the robots port at all.

use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use url::Url;

use crate::application::crawl_options::CrawlOptions;
use crate::application::crawler::crawl_delay::{
    CrawlDelayPolicy, RobotsCrawlDelay, CRAWL_DELAY_SCOPE,
};
use crate::application::crawler::origin_floor::{Origin, PerOriginFloor, ORIGIN_FLOOR_SCOPE};
use crate::application::progress_observer::ProgressObserver;
use crate::application::rate_limiter::{
    PacingContext, RateLimitCancelled, RateLimiterConfig, SharedRateLimiter,
};
use crate::domain::clock::SystemClock;
use crate::domain::crawler_port::{RobotsDecision, RobotsPort};
use crate::domain::CorrelationId;

/// Build the token bucket that gates the scrape phase (#P4-4).
///
/// `--delay-ms` reached the crawl Engine's discovery limiter but never the
/// scrape path, so a direct scrape ignored it entirely and a crawl's
/// scrape-phase re-fetches ran free. The bucket is built from the SAME two
/// inputs `Engine::run` uses — `delay_ms` as the refill period and the
/// budget model's independent burst tier (`rate_limiter_config`,
/// engine.rs:152) — so discovery and scrape share one cadence policy.
///
/// `delay_ms == 0` AND `jitter_ms == 0` returns `None`: no bucket is
/// allocated and the per-URL path performs no await, which keeps an
/// unthrottled run identical to the pre-fix behavior (zero overhead, zero
/// drift in the existing suites). A jitter on its own IS a pacing request,
/// so it wires the bucket even with a zero delay (#2610).
///
/// A construction failure degrades to `None` with a WARN, mirroring the
/// `Container` precedent (`container.rs:608`). It is unreachable in
/// practice: `SharedRateLimiter::new` rejects only a zero period (clamped
/// to 1 ms) or zero burst (`BurstPermits` is `NonZeroU32`).
pub(super) fn build_scrape_rate_limiter(opts: &CrawlOptions) -> Option<SharedRateLimiter> {
    // A zero delay means "no pacing" — but only when the operator asked for
    // no pacing. A jitter on its own IS a pacing request, so the limiter is
    // built even with a zero base delay (#2610): the gate then spaces the
    // requests by `U[0, jitter_ms]` over the clamped 1 ms floor, exactly
    // like the crawl path's `delay_ms.max(1)`. Without this, the same
    // `--delay-ms 0 --jitter-ms N` would mean "no pacing" here and "paced"
    // on the crawl path.
    if opts.network.delay_ms == 0 && opts.network.jitter_ms == 0 {
        return None;
    }
    let budget = crate::domain::budget::BudgetModel::build(
        opts.budget_overrides,
        &crate::domain::budget::detector::SystemDetector,
    );
    let burst = budget.burst().get();
    match SharedRateLimiter::new(
        &RateLimiterConfig::new(opts.network.delay_ms, burst).with_jitter(opts.network.jitter_ms),
    ) {
        Ok(limiter) => {
            tracing::info!(
                delay_ms = opts.network.delay_ms,
                jitter_ms = opts.network.jitter_ms,
                burst,
                "scrape rate limiter wired"
            );
            Some(limiter)
        },
        Err(e) => {
            tracing::warn!(
            error = %e,
            delay_ms = opts.network.delay_ms,
            "scrape rate limiter unavailable — continuing unthrottled"
            );
            None
        },
    }
}

/// Build the per-origin politeness pair (#3506): the floor and the declared
/// `Crawl-delay` policy.
///
/// The declared value's source is the SAME robots port that vets links (one
/// fetch, one parse, one cache) — which is why the caller passes the port's
/// `Arc` here and keeps using it for the robots check itself.
pub(super) fn build_scrape_politeness(
    opts: &CrawlOptions,
    robots_fetcher: Arc<dyn RobotsPort>,
) -> (PerOriginFloor, CrawlDelayPolicy) {
    let origin_floor = PerOriginFloor::new(opts.network.delay_ms);
    let crawl_delay = CrawlDelayPolicy::new(
        opts.crawl.honor_crawl_delay,
        Arc::new(SystemClock),
        Arc::new(RobotsCrawlDelay {
            robots: robots_fetcher,
        }),
    );
    tracing::info!(
        honor_crawl_delay = opts.crawl.honor_crawl_delay,
        delay_ms = opts.network.delay_ms,
        "scrape politeness stages wired: per-origin floor + declared Crawl-delay"
    );
    (origin_floor, crawl_delay)
}

/// Wait the per-origin floor for `url` (#3506).
///
/// Discovery's first pacing stage, now honored on the scrape path. `ZERO`
/// (and no await of consequence) when the URL has no tuple origin — an
/// opaque scheme such as `file:` declares nothing and paces nothing.
///
/// # Errors
///
/// Returns [`RateLimitCancelled`] when the shutdown token fires first: the
/// floor consumed no token and the caller reports a skip (#509).
pub(super) async fn wait_origin_floor(
    floor: &PerOriginFloor,
    url: &Url,
    correlation: &CorrelationId,
    cancel: &CancellationToken,
) -> Result<Duration, RateLimitCancelled> {
    let Some(origin) = Origin::of(url) else {
        return Ok(Duration::ZERO);
    };
    let floor_ctx = pacing_ctx(ORIGIN_FLOOR_SCOPE, url, correlation);
    floor
        .until_ready_or_cancel_observed(&origin, &floor_ctx, cancel)
        .await
}

/// Robots.txt enforcement for one URL — skip disallowed URLs unless
/// `--ignore-robots`. `Ok(None)` means scraping may proceed; `Ok(Some(()))`
/// means the URL is disallowed (skipped, not a failure); `Err` is a hard
/// robots failure. #1329 names the cause; the entry guard already rejected
/// literal-IP seeds, so a `PolicyRefused` here is defensive, not a robots skip.
pub(super) async fn enforce_robots(
    robots: &dyn RobotsPort,
    ignore_robots: bool,
    url: &Url,
    observer: &dyn ProgressObserver,
) -> Result<bool, crate::error::ScraperError> {
    if ignore_robots {
        return Ok(true);
    }
    let url_str = url.as_str();
    let domain = url.host_str().unwrap_or("unknown");
    match robots.is_allowed(url_str, domain).await {
        RobotsDecision::Allowed => Ok(true),
        RobotsDecision::RulesDenied => {
            info!("Blocked by robots.txt: {}", url_str);
            observer.on_robots_blocked(url_str).await;
            Ok(false)
        },
        RobotsDecision::Unreachable { retry_in } => {
            // D4 (#3137): a transient service failure with its OWN error — never a WAF label, never a silent skip. The window rides the error's Display.
            warn!(url = %url_str, "robots_txt_unreachable_failing_closed");
            Err(crate::error::ScraperError::robots_unreachable(
                crate::domain::crawler_port::origin_key(url_str, domain),
                retry_in.as_secs(),
            ))
        },
        RobotsDecision::PolicyRefused(forbidden) => {
            Err(crate::error::ScraperError::Network(Box::new(forbidden)))
        },
    }
}

/// Wait the site's declared `Crawl-delay` for `url` (#3506).
///
/// Called AFTER the robots probe filled the origin's rules — the only
/// placement with zero extra fetches. The policy itself is the OFF state:
/// without the opt-in it returns `ZERO` without requesting the directive.
///
/// # Errors
///
/// Returns [`RateLimitCancelled`] when the shutdown token fires first: the
/// origin's spacing window is left unconsumed and nothing was dialed.
pub(super) async fn wait_declared_crawl_delay(
    policy: &CrawlDelayPolicy,
    url: &Url,
    correlation: &CorrelationId,
    cancel: &CancellationToken,
) -> Result<Duration, RateLimitCancelled> {
    let Some(origin) = Origin::of(url) else {
        return Ok(Duration::ZERO);
    };
    let delay_ctx = pacing_ctx(CRAWL_DELAY_SCOPE, url, correlation);
    policy.wait(&origin, &delay_ctx, cancel).await
}

/// Shared shape of both waits' pacing context: one scope, the target URL and
/// the correlation id — the only differences between the floor and the
/// declared Crawl-delay wait are the scope and the port they ride.
fn pacing_ctx<'a>(
    scope: &'static str,
    url: &'a Url,
    correlation: &'a CorrelationId,
) -> PacingContext<'a> {
    PacingContext::bare(scope)
        .with_url(url.as_str())
        .with_correlation(correlation)
}

#[cfg(test)]
mod wait_tests {
    use super::*;
    use crate::application::crawler::crawl_delay::CrawlDelayPolicy;
    use crate::domain::clock::MockClock;

    /// Stub source that always declares, so the OFF state is not what makes
    /// the wait return early.
    struct AlwaysDeclares;

    impl crate::application::crawler::crawl_delay::CrawlDelaySource for AlwaysDeclares {
        fn crawl_delay_secs(&self, _origin: &str) -> Option<f64> {
            Some(5.0)
        }
    }

    /// A wait parked on a pending spacing window whose shutdown token fires
    /// returns `RateLimitCancelled` — and the caller maps that error to a
    /// SKIP (never a block, never a failure). The token is tripped between
    /// two same-origin requests so the second one HAS a window to abandon:
    /// a fresh origin grants immediately, which is the first assertion below.
    #[tokio::test]
    async fn a_parked_wait_cancelled_mid_window_is_cancelled_not_granted() {
        let clock = Arc::new(MockClock::new(std::time::Instant::now()));
        let policy = CrawlDelayPolicy::new(true, clock.clone(), Arc::new(AlwaysDeclares));
        let url = Url::parse("https://cancelled.example.com/page").expect("valid URL");
        let correlation = CorrelationId::new();
        let cancel = CancellationToken::new();

        let first = wait_declared_crawl_delay(&policy, &url, &correlation, &cancel)
            .await
            .expect("a fresh origin has nothing to wait from");
        assert!(first < Duration::from_secs(1), "first grant: {first:?}");

        // Half the declared spacing paid on the injected clock, then the run
        // is asked to stop: the remainder must be abandoned, not slept.
        clock.advance(Duration::from_secs(2));
        cancel.cancel();

        let outcome = wait_declared_crawl_delay(&policy, &url, &correlation, &cancel).await;

        assert!(
            outcome.is_err(),
            "a wait abandoned mid-window must be cancelled, got {outcome:?}"
        );
    }

    /// Same policy with a live token: the wait GRANTS (measured, not zero),
    /// which is what makes the cancelled case above meaningful.
    #[tokio::test]
    async fn a_live_declared_wait_grants_after_the_declared_spacing() {
        let clock = Arc::new(MockClock::new(std::time::Instant::now()));
        let policy = CrawlDelayPolicy::new(true, clock.clone(), Arc::new(AlwaysDeclares));
        let url = Url::parse("https://live.example.com/page").expect("valid URL");
        let correlation = CorrelationId::new();
        let cancel = CancellationToken::new();

        let first = wait_declared_crawl_delay(&policy, &url, &correlation, &cancel)
            .await
            .expect("first wait grants");
        assert!(
            first < Duration::from_secs(1),
            "a fresh origin has no previous release to wait from, got {first:?}"
        );

        // Advance the injected clock by less than the declared spacing: the
        // second caller must still park for the remainder (from the stamp the
        // first caller reserved).
        clock.advance(Duration::from_secs(2));
        let second = wait_declared_crawl_delay(&policy, &url, &correlation, &cancel)
            .await
            .expect("second wait grants");
        // Lower bound, never exact equality on a real sleep: the declared 5s
        // spacing is paid from the first release, so the parked caller waits
        // the remaining ~3s. A real sleep never pays LESS than asked (an
        // upper slack bound absorbs runner overhead).
        assert!(
            second >= Duration::from_millis(2900),
            "the declared 5s spacing must be paid from the first release, got {second:?}"
        );
        assert!(
            second < Duration::from_secs(4),
            "the wait must not exceed the declared spacing's remainder, got {second:?}"
        );
    }
}
