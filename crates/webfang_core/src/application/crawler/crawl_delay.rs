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
//! reads only the `*` group. The operator opts in explicitly, and the
//! default honors nothing.
//!
//! # Spacing, not a burst
//!
//! State is one `Instant` per origin: the instant its NEXT request is
//! RESERVED to be released. Entering a wait reserves the slot atomically —
//! `max(now, previous + declared)` — before any await, so concurrent workers
//! on the same origin stack into consecutive slots instead of reading one
//! stale stamp and waking in one burst (#3505). The map is bounded like the
//! floor's (`DEFAULT_CRAWL_DELAY_CAPACITY`, earliest reserved release evicted
//! first) so a crawl discovering a huge number of origins cannot inflate it.
//!
//! # Determinism and cancellation
//!
//! Time is read through the [`Clock`] port, so a test injects
//! [`MockClock`](crate::domain::clock::MockClock) and advances it instead of
//! sleeping; production keeps [`SystemClock`](crate::domain::clock::SystemClock).
//!
//! A wait that never reaches its grant consumes NO spacing window: the
//! reservation is rolled back when the wait is cancelled OR dropped while the
//! reserved stamp is still the abandoned waiter's own — a later worker may
//! have stamped on top, and that stamp already accounts for the abandoned
//! window, so it is kept. The next caller is then paced from the value the map
//! held before the abandoned wait. That is the fetch guard chain's rule —
//! pacing happens before the network is touched, and an abandoned wait is a
//! skip, never a failed fetch.
//!
//! No lock guard is held across an `.await`: the reservation is one
//! synchronous read-compare-write under a single `Mutex`, released before the
//! sleep, and the rollback re-acquires it only synchronously.

#![deny(clippy::await_holding_lock)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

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
    /// Origin → the instant its next request is reserved to be released.
    ///
    /// A plain `Mutex` rather than a sharded map: the reservation is a
    /// read-compare-write that must be atomic per origin (#3505), and the
    /// guard is only ever held inside a synchronous statement.
    reservations: Mutex<HashMap<Origin, Instant>>,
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
                reservations: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Origins currently tracked. Never above the ceiling.
    ///
    /// Production does not read this: it exists so the cardinality bound is
    /// pinned by an exact count instead of a promise.
    #[cfg(test)]
    pub(crate) fn tracked_origins(&self) -> usize {
        self.shared.lock().len()
    }

    /// The cardinality ceiling this spacing was built with.
    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.shared.capacity
    }

    /// The origin's current stamp (#3505 tests): the instant its next request
    /// is reserved to be released, or `None` when the origin is untracked.
    #[cfg(test)]
    pub(crate) fn reserved_release_at(&self, origin: &Origin) -> Option<Instant> {
        self.shared.lock().get(origin).copied()
    }

    /// Wait until `origin` may be dialed again, reserving the slot `declared`
    /// after the release already on record; abandoning the wait if `cancel`
    /// fires first — and rolling the reservation back if the wait never gets
    /// granted.
    pub(crate) async fn wait(
        &self,
        origin: &Origin,
        declared: Duration,
        ctx: &PacingContext<'_>,
        cancel: &CancellationToken,
    ) -> Result<Duration, RateLimitCancelled> {
        let started = std::time::Instant::now();
        let now = self.shared.clock.now();
        // Synchronous critical section (#3505): the slot is reserved BEFORE
        // any await, and the lock is released inside `reserve`, so no guard is
        // held across the sleep below.
        let mut guard = ReservationGuard::new(
            &self.shared,
            origin,
            self.shared.reserve(origin, declared, now),
        );
        // A stamp at or before `now` means the window is already open and the
        // wait is granted at once. `declared_spacing` clamps the interval to
        // one day, so the stamp cannot leave the representable range.
        let remaining = guard
            .reservation
            .stamp
            .checked_duration_since(now)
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
                // The reserved stamp IS the release instant: a granted wait
                // keeps it and the next caller stacks from it (#3505). A
                // cancelled or dropped wait rolls back instead (the guard).
                guard.grant();
                Ok(waited)
            },
            Err(cancelled) => Err(cancelled),
        }
    }
}

/// The slot a waiter reserved: the stamp it wrote, and the stamp the map held
/// before it — what a wait that never gets granted rolls back to.
struct Reservation {
    /// The stamp this waiter wrote: `max(now, previous + declared)`.
    stamp: Instant,
    /// The stamp held before this waiter's, `None` when the origin was
    /// untracked: rollback restores this value, or removes the entry.
    previous: Option<Instant>,
}

/// Rolls a reservation back when a wait ends WITHOUT reaching its grant —
/// cancelled by the token OR dropped mid-sleep (a `tokio::time::timeout`
/// probe). A granted wait calls [`ReservationGuard::grant`] and the reserved
/// stamp survives as the release instant.
struct ReservationGuard<'a> {
    shared: &'a Shared,
    origin: &'a Origin,
    reservation: Reservation,
    granted: bool,
}

impl<'a> ReservationGuard<'a> {
    fn new(shared: &'a Shared, origin: &'a Origin, reservation: Reservation) -> Self {
        Self {
            shared,
            origin,
            reservation,
            granted: false,
        }
    }

    /// Mark the wait as granted: the reserved stamp survives the guard.
    fn grant(&mut self) {
        self.granted = true;
    }
}

impl Drop for ReservationGuard<'_> {
    fn drop(&mut self) {
        if !self.granted {
            self.shared
                .release_reservation(self.origin, &self.reservation);
        }
    }
}

impl Shared {
    /// The reservation map, with a poisoned lock recovered: the instants
    /// written before a poison are still valid, so the run keeps going
    /// (AGENTS.md mutex rule — never `.lock().expect()`).
    fn lock(&self) -> MutexGuard<'_, HashMap<Origin, Instant>> {
        self.reservations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Reserve the origin's next release slot BEFORE any await (#3505):
    /// atomically stamp `max(now, previous + declared)` and hand back the
    /// reservation, so a wait that never gets granted can roll it back.
    fn reserve(&self, origin: &Origin, declared: Duration, now: Instant) -> Reservation {
        let mut reservations = self.lock();
        let previous = reservations.get(origin).copied();
        // `checked_add` keeps the stamp total even for an absurd directive;
        // the fallback to `now` opens the window instead of parking the run.
        let stamp = previous
            .map(|prev| prev.checked_add(declared).unwrap_or(now).max(now))
            .unwrap_or(now);
        reservations.insert(origin.clone(), stamp);
        drop(reservations);
        self.enforce_capacity();
        Reservation { stamp, previous }
    }

    /// Roll a reservation back, but ONLY while the map still holds the
    /// abandoned waiter's own stamp: a later worker may have stamped on top,
    /// and that stamp already accounts for the abandoned window (#3505).
    fn release_reservation(&self, origin: &Origin, reservation: &Reservation) {
        let mut reservations = self.lock();
        let still_ours = reservations
            .get(origin)
            .is_some_and(|current| *current == reservation.stamp);
        if !still_ours {
            return;
        }
        match reservation.previous {
            Some(previous) => {
                reservations.insert(origin.clone(), previous);
            },
            None => {
                reservations.remove(origin);
            },
        }
    }

    /// Evict the origins whose reserved release lies earliest until the map
    /// is back under its ceiling.
    ///
    /// An evicted origin loses its spacing state and may be dialed immediately
    /// again: the bound loosens pacing for the origins that have sat idle the
    /// longest, never for the hot ones this mechanism exists to protect — an
    /// actively waited origin keeps re-stamping its slot to the present, while
    /// an abandoned one's stamp falls behind. That trade is stated here rather
    /// than discovered in production.
    fn enforce_capacity(&self) {
        let mut reservations = self.lock();
        let mut evicted = 0usize;
        while reservations.len() > self.capacity {
            let victim = reservations
                .iter()
                .min_by_key(|(_, stamp)| *stamp)
                .map(|(origin, _)| origin.clone());
            let Some(victim) = victim else {
                break;
            };
            reservations.remove(&victim);
            evicted += 1;
        }
        if evicted > 0 {
            tracing::debug!(
                evicted,
                tracked = reservations.len(),
                capacity = self.capacity,
                "crawl-delay spacing reached its cardinality bound"
            );
        }
    }
}

#[cfg(test)]
#[path = "crawl_delay_tests.rs"]
mod tests;
