//! Opt-in robots.txt `Crawl-delay` spacing (#3138, T12 slice T2).
//!
//! The crawl already paces with two mechanisms: the run's global token bucket
//! ([`SharedRateLimiter`](crate::application::rate_limiter::SharedRateLimiter))
//! and the per-origin floor added by T1
//! ([`PerOriginFloor`](super::origin_floor::PerOriginFloor)). Both apply ONE
//! homogeneous delay to every origin. `Crawl-delay` is the opposite: the SITE
//! declares it, it differs per host, and most sites declare nothing.
//!
//! [`RobotsRules::crawl_delay_secs`](crate::infrastructure::crawler::robots_utils::RobotsRules)
//! has been parsed and cached for a long time and had NO production consumer —
//! the politeness feature was half-built at the wiring, not at the parsing.
//! This module is the consumer, behind an explicit opt-in
//! ([`CrawlDelayPolicy::new`] is driven by
//! [`CrawlerConfig::honor_crawl_delay`](crate::domain::CrawlerConfig::honor_crawl_delay),
//! default OFF).
//!
//! # Why opt-in, and never a silent default
//!
//! [`parse_crawl_delay`](crate::infrastructure::crawler::robots_utils::parse_crawl_delay)
//! reads only the `*` group now, but the directive itself is unreliable in the
//! wild: publishers commonly attach it to a foreign group (`User-agent:
//! Bingbot`), and Google — the largest source of robots.txt — does not support
//! it at all. Applying it silently would throttle a crawl on somebody else's
//! politeness budget, so the operator opts in and the default honors nothing.
//!
//! # Spacing, not a burst
//!
//! State is one `Instant` per origin: the moment the previous request to that
//! origin was RELEASED. The next request waits `declared` from that instant.
//! The map is bounded like the floor's (`DEFAULT_CRAWL_DELAY_CAPACITY`,
//! least-recently-released evicted first) so a crawl discovering a huge number
//! of origins cannot inflate it.
//!
//! # Determinism and cancellation
//!
//! Time is read through the [`Clock`] port, so a test injects
//! [`MockClock`](crate::domain::clock::MockClock) and advances it instead of
//! sleeping; production keeps [`SystemClock`](crate::domain::clock::SystemClock).
//!
//! A cancelled wait consumes NO spacing window: the release instant is written
//! only after a wait is GRANTED, so a shutdown while parked on an origin's
//! delay leaves the origin's state exactly as it was and the next caller is
//! paced from the ORIGINAL release, not from the abandoned wait. That is the
//! fetch guard chain's rule — pacing happens before the network is touched, and
//! a cancelled wait is a skip, never a failed fetch.
//!
//! No lock guard is held across an `.await`: the DashMap read copies the
//! `Instant` and releases the shard guard before the sleep.

#![deny(clippy::await_holding_lock)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use dashmap::DashMap;
use tokio_util::sync::CancellationToken;

use super::origin_floor::Origin;
use crate::application::rate_limiter::{record_pacing_wait, PacingContext, RateLimitCancelled};
use crate::domain::clock::Clock;
use crate::domain::crawler_port::RobotsPort;

/// `scope` of every wait this module publishes (#3138 T2).
///
/// The event is the shared `http.rate_limit.wait` operation; `scope` separates
/// "the site's declared `Crawl-delay` paced this page" from the run's global
/// budget and from the per-origin floor in the JSONL.
pub(crate) const CRAWL_DELAY_SCOPE: &str = "crawl_delay";

/// How many origins the spacing map tracks before evicting the coldest.
///
/// Same reasoning as the per-origin floor's ceiling: the number of origins a
/// crawl touches is a function of the web, not of the configuration, so the
/// map carries its own bound. See `CrawlDelaySpacing::tracked_origins`.
pub(crate) const DEFAULT_CRAWL_DELAY_CAPACITY: usize = 1024;

/// Where a declared `Crawl-delay` comes from.
///
/// Production adapts the domain robots port ([`RobotsCrawlDelay`]); a test
/// injects a counter, which is what makes "the opt-in is off, so the directive
/// is not even READ" an observable fact instead of a promise.
pub(crate) trait CrawlDelaySource: Send + Sync {
    /// The site's declared `Crawl-delay` for `origin`, in seconds.
    fn crawl_delay_secs(&self, origin: &str) -> Option<f64>;
}

/// Adapter from the robots.txt port (parse + per-origin cache owner) to the
/// [`CrawlDelaySource`] seam.
pub(crate) struct RobotsCrawlDelay {
    /// The same port that vets links, so the value comes from the cache the
    /// robots.txt probe already filled — no second fetch, no second parse.
    pub(crate) robots: Arc<dyn RobotsPort>,
}

impl CrawlDelaySource for RobotsCrawlDelay {
    fn crawl_delay_secs(&self, origin: &str) -> Option<f64> {
        self.robots.crawl_delay_secs(origin)
    }
}

/// The run's `Crawl-delay` policy: the opt-in switch plus its spacing state.
///
/// `spacing == None` is the OFF state and it is structural, not a flag checked
/// inside each wait: with no spacing state there is no map to consult, and the
/// declared value is never requested from the source at all.
#[derive(Clone)]
pub(crate) struct CrawlDelayPolicy {
    /// `Some` only when the operator opted in.
    spacing: Option<CrawlDelaySpacing>,
    /// Where the declared value is read from — untouched while off.
    source: Arc<dyn CrawlDelaySource>,
}

impl CrawlDelayPolicy {
    /// Build the policy from the run's opt-in
    /// ([`CrawlerConfig::honor_crawl_delay`](crate::domain::CrawlerConfig::honor_crawl_delay)),
    /// the injected clock, and the declared-value source.
    pub(crate) fn new(
        enabled: bool,
        clock: Arc<dyn Clock>,
        source: Arc<dyn CrawlDelaySource>,
    ) -> Self {
        Self {
            spacing: enabled.then(|| CrawlDelaySpacing::new(clock)),
            source,
        }
    }

    /// Wait until `origin` may be dialed again under the site's own
    /// `Crawl-delay`, abandoning the wait if `cancel` fires first.
    ///
    /// Returns the measured wait: `Duration::ZERO` when the policy is off, when
    /// the origin declares no usable directive, or when the declared interval
    /// has already elapsed.
    ///
    /// # Errors
    ///
    /// Returns [`RateLimitCancelled`] when the cancellation token fires before
    /// the wait is granted — and having consumed NO spacing window.
    pub(crate) async fn wait(
        &self,
        origin: &Origin,
        ctx: &PacingContext<'_>,
        cancel: &CancellationToken,
    ) -> Result<Duration, RateLimitCancelled> {
        let Some(spacing) = self.spacing.as_ref() else {
            return Ok(Duration::ZERO);
        };
        let Some(declared) = self
            .source
            .crawl_delay_secs(&origin.to_string())
            .and_then(declared_spacing)
        else {
            return Ok(Duration::ZERO);
        };
        spacing.wait(origin, declared, ctx, cancel).await
    }
}

/// Ceiling for a declared `Crawl-delay`, in seconds (one day).
///
/// A directive above this is not a politeness hint but a stop signal, and
/// honoring it literally would park a worker for the rest of the run. The clamp
/// also keeps the release arithmetic total.
pub(crate) const MAX_CRAWL_DELAY_SECS: f64 = 86_400.0;

/// Turn a parsed `Crawl-delay` (seconds, from untrusted content) into a spacing
/// interval.
///
/// `None` for values that cannot be a wait: not finite (NaN, infinite),
/// non-positive, or beyond what a `Duration` can express. `try_from_secs_f64`
/// is what makes this total — the panicking constructor would let a broken
/// directive take the whole run down. Values above [`MAX_CRAWL_DELAY_SECS`]
/// clamp to it.
pub(crate) fn declared_spacing(secs: f64) -> Option<Duration> {
    if !secs.is_finite() || secs <= 0.0 {
        return None;
    }
    Duration::try_from_secs_f64(secs.min(MAX_CRAWL_DELAY_SECS)).ok()
}

/// Per-origin `Crawl-delay` spacing — one release instant per origin.
///
/// Cheap to clone (one `Arc`): every worker of a run shares the SAME map, so
/// one request's release is visible to every other request for that origin.
#[derive(Clone)]
pub(crate) struct CrawlDelaySpacing {
    shared: Arc<Shared>,
}

struct Shared {
    /// Injected time source: `MockClock` in tests, `SystemClock` in production.
    clock: Arc<dyn Clock>,
    /// Cardinality ceiling; see `CrawlDelaySpacing::tracked_origins`.
    capacity: usize,
    /// Origin → the instant its previous request was released.
    released_at: DashMap<Origin, Instant>,
}

impl CrawlDelaySpacing {
    /// Spacing with the default cardinality ceiling.
    pub(crate) fn new(clock: Arc<dyn Clock>) -> Self {
        Self::with_capacity(clock, DEFAULT_CRAWL_DELAY_CAPACITY)
    }

    /// [`Self::new`] with an explicit cardinality ceiling.
    ///
    /// The ceiling is clamped to 1: a bound of zero would evict the origin
    /// being waited for, i.e. "no spacing" wearing a bound.
    pub(crate) fn with_capacity(clock: Arc<dyn Clock>, capacity: usize) -> Self {
        Self {
            shared: Arc::new(Shared {
                clock,
                capacity: capacity.max(1),
                released_at: DashMap::new(),
            }),
        }
    }

    /// Origins currently tracked. Never above the ceiling.
    ///
    /// Production does not read this: it exists so the cardinality bound is
    /// pinned by an exact count instead of a promise.
    #[cfg(test)]
    pub(crate) fn tracked_origins(&self) -> usize {
        self.shared.released_at.len()
    }

    /// The cardinality ceiling this spacing was built with.
    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.shared.capacity
    }

    /// Wait until `origin` may be dialed again, `declared` after its previous
    /// release; abandoning the wait if `cancel` fires first.
    pub(crate) async fn wait(
        &self,
        origin: &Origin,
        declared: Duration,
        ctx: &PacingContext<'_>,
        cancel: &CancellationToken,
    ) -> Result<Duration, RateLimitCancelled> {
        let started = std::time::Instant::now();
        let now = self.shared.clock.now();
        // Synchronous critical section: the shard guard is released at the end
        // of this statement, and only the copied `Instant` travels into the
        // sleep below.
        let last_release = self
            .shared
            .released_at
            .get(origin)
            .map(|entry| *entry.value());
        // `declared_spacing` clamps the interval to one day, so the addition
        // cannot leave the representable range; the fallback keeps it total
        // without an `unwrap`.
        let remaining = last_release
            .map(|last| last.checked_add(declared).unwrap_or(now))
            .and_then(|ready_at| ready_at.checked_duration_since(now))
            .filter(|left| !left.is_zero());
        let result = match remaining {
            Some(left) => {
                tokio::select! {
                    () = tokio::time::sleep(left) => Ok(()),
                    () = cancel.cancelled() => Err(RateLimitCancelled),
                }
            },
            None => Ok(()),
        };
        let waited = started.elapsed();
        record_pacing_wait(
            ctx,
            waited,
            match result {
                Ok(()) => "granted",
                Err(_) => "cancelled",
            },
        );
        match result {
            Ok(()) => {
                // The window is spent ONLY by a granted wait: a cancelled one
                // leaves the origin's previous release untouched, so the next
                // caller is paced from it instead of from the abandoned wait.
                self.shared.record_release(origin);
                Ok(waited)
            },
            Err(cancelled) => Err(cancelled),
        }
    }
}

impl Shared {
    /// Stamp the origin's release and keep the map under its ceiling.
    fn record_release(&self, origin: &Origin) {
        self.released_at.insert(origin.clone(), self.clock.now());
        self.enforce_capacity();
    }

    /// Evict least-recently-released origins until the map is back under the
    /// ceiling.
    ///
    /// An evicted origin loses its spacing state and may be dialed immediately
    /// again: the bound loosens pacing for the coldest origins, never for the
    /// hot ones this mechanism exists to protect. That trade is stated here
    /// rather than discovered in production.
    fn enforce_capacity(&self) {
        let mut evicted = 0usize;
        while self.released_at.len() > self.capacity {
            // The victim is resolved BEFORE the removal: holding a read guard
            // while taking the write lock for the same shard can deadlock.
            let victim = self
                .released_at
                .iter()
                .min_by_key(|entry| *entry.value())
                .map(|entry| entry.key().clone());
            let Some(victim) = victim else {
                break;
            };
            self.released_at.remove(&victim);
            evicted += 1;
        }
        if evicted > 0 {
            tracing::debug!(
                evicted,
                tracked = self.released_at.len(),
                capacity = self.capacity,
                "crawl-delay spacing reached its cardinality bound"
            );
        }
    }
}

#[cfg(test)]
#[path = "crawl_delay_tests.rs"]
mod tests;
