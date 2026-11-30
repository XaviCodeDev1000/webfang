//! Per-origin politeness floor (#3138, T12 slice T1).
//!
//! The crawl's global token bucket
//! ([`SharedRateLimiter`](crate::application::rate_limiter::SharedRateLimiter))
//! bounds the machine's WHOLE network budget: every worker draws from one
//! bucket, so a traversal spread over many hosts is paced exactly like a busy
//! single host. This module adds the missing key — one governor bucket per HTTP
//! origin — and every crawl worker waits on its origin's bucket before it dials.
//!
//! # A floor, not a `Crawl-delay`
//!
//! `governor` applies ONE [`Quota`] to every key, and this floor does the same:
//! every origin gets the same quota (`delay_ms` period, burst 1). `Crawl-delay`
//! is heterogeneous — a different value per host, and the site declares it — so
//! honoring robots.txt's value is a separate, OPT-IN slice (T2), never a silent
//! default. Nothing here reads robots.txt.
//!
//! # Why not `governor`'s keyed store
//!
//! A keyed `RateLimiter` is bounded only by `retain_recent`, which drops
//! entries indistinguishable from a fresh one: it bounds INACTIVITY, not
//! cardinality, and `shrink_to_fit` never evicts. A crawl that discovers 100k
//! origins inside one delay window inflates that map no matter how long it
//! runs, and the keyed limiter exposes no eviction (`state` is private;
//! `len`/`retain_recent` are the only housekeeping reachable from outside).
//! This module therefore owns its map: one DIRECT (unkeyed) bucket per origin,
//! the same homogeneous quota for all of them, plus a cardinality bound this
//! crate can pin by test (S8b). `PerOriginFloor::tracked_origins` never
//! exceeds `PerOriginFloor::capacity`.
//!
//! Eviction is least-recently-used: the origins that disappear are the ones no
//! worker is asking about. An evicted origin gets a fresh burst next time, so
//! the bound silently loosens pacing for the coldest origins — never for the hot
//! ones the floor is meant to protect. That trade is the price of a hard
//! ceiling, stated here rather than discovered in production.
//!
//! # Pacing happens BEFORE the dial, and a cancelled wait is a skip
//!
//! [`run_crawl_task`](super::crawl_task) awaits this floor before it fetches the
//! page, which is the fetch guard chain's ordering rule: nothing is dialed while
//! its origin is still being paced. Cancellation is awaited with
//! `tokio::select!` and the governor future is DROPPED when the token wins, so a
//! cancelled wait consumes no token and the worker reports a skip, never a
//! failed fetch.
//!
//! No lock guard is held across an `.await`: `Shared::bucket_for`'s
//! critical section is synchronous and returns an `Arc` handle, and the wait
//! borrows that handle.

#![deny(clippy::await_holding_lock)]

use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use dashmap::mapref::entry::Entry;
use dashmap::DashMap;
use governor::{Quota, RateLimiter as GovernorLimiter};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::application::rate_limiter::{
    record_pacing_wait, CrawlRateLimiter, GovernorClock, PacingContext, RateLimitCancelled,
};

/// `scope` of every wait this floor publishes (#3138).
///
/// The event is the shared `http.rate_limit.wait` operation
/// ([`crate::application::rate_limiter::RATE_LIMIT_WAIT_OPERATION`]); `scope`
/// is what separates "the run's global budget paced this page" from "this
/// origin's own floor paced it" in the JSONL.
pub(crate) const ORIGIN_FLOOR_SCOPE: &str = "crawl_origin_floor";

/// How many origins the floor tracks before it evicts the least recently used.
///
/// A crawl's fetched pages cannot exceed `max_pages`, but that cap is operator
/// configuration and can be arbitrarily large, so the store carries its own
/// ceiling: 1024 origins is more than a polite traversal touches, and the map's
/// worst case stays bounded instead of being a function of how many hosts the
/// web happens to name. See `PerOriginFloor::tracked_origins`.
pub(crate) const DEFAULT_ORIGIN_CAPACITY: usize = 1024;

/// One HTTP origin — scheme, host and port — the key of the politeness floor.
///
/// Canonicalized by the `url` crate, so `https://example.com`,
/// `https://example.com:443` and `https://EXAMPLE.com/a` are ONE key: pacing
/// must not be escapable by spelling the host differently.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Origin(url::Origin);

impl Origin {
    /// The origin of `url`, or `None` when the URL has no tuple origin
    /// (opaque schemes such as `file:` or `data:`) — there is nothing to pace.
    pub(crate) fn of(url: &Url) -> Option<Self> {
        let origin = url.origin();
        origin.is_tuple().then_some(Self(origin))
    }
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.ascii_serialization())
    }
}

/// One origin's bucket plus the eviction bookkeeping.
struct Bucket {
    /// The origin's own governor bucket — the same quota as every other origin.
    limiter: CrawlRateLimiter,
    /// Monotonic access stamp; the smallest one is evicted first.
    last_used: AtomicU64,
}

impl Bucket {
    fn touch(&self, tick: u64) {
        // `fetch_max`: concurrent workers may stamp out of order, and a
        // regression would make a hot origin look evictable.
        self.last_used.fetch_max(tick, Ordering::Relaxed);
    }
}

/// Shared per-origin politeness floor for one crawl run.
///
/// Cheap to clone (holds one `Arc`): every worker of a run shares the SAME map,
/// so an origin's spend is visible to all of them.
#[derive(Clone)]
pub(crate) struct PerOriginFloor {
    shared: Arc<Shared>,
}

impl PerOriginFloor {
    /// Build the floor for a run that paces each origin one request per
    /// `period_ms`.
    ///
    /// A zero period means "no delay between requests" — `governor` rejects it,
    /// so it is clamped to the 1ms floor the global bucket also uses: the floor
    /// stays valid and imposes no perceptible spacing.
    pub(crate) fn new(period_ms: u64) -> Self {
        Self::with_capacity(period_ms, DEFAULT_ORIGIN_CAPACITY)
    }

    /// [`Self::new`] with an explicit cardinality ceiling.
    ///
    /// The ceiling is clamped to 1: a bound of zero would evict the origin the
    /// caller is waiting for, which is "no floor at all" wearing a bound.
    pub(crate) fn with_capacity(period_ms: u64, capacity: usize) -> Self {
        let period = Duration::from_millis(period_ms.max(1));
        // `Quota::with_period` is fallible only for a zero period, which the
        // clamp above makes unreachable; the fallback keeps this constructor
        // total without an `unwrap`/`expect` on a production path.
        let quota = Quota::with_period(period)
            .unwrap_or_else(|| Quota::per_second(NonZeroU32::MIN))
            // Burst 1: the point of a floor is that the SECOND request to an
            // origin waits a full period, unlike the global bucket whose burst
            // is the crawl's concurrency.
            .allow_burst(NonZeroU32::MIN);
        Self {
            shared: Arc::new(Shared {
                quota,
                clock: GovernorClock::default(),
                capacity: capacity.max(1),
                buckets: DashMap::new(),
                ticks: AtomicU64::new(0),
            }),
        }
    }

    /// Origins currently tracked. Never above [`Self::capacity`].
    ///
    /// The production surface does not read this: it exists so the cardinality
    /// bound is pinned by an exact count instead of a promise (S8b), and so a
    /// future diagnostic can report it without re-deriving the map.
    #[cfg(test)]
    pub(crate) fn tracked_origins(&self) -> usize {
        self.shared.buckets.len()
    }

    /// The cardinality ceiling this floor was built with.
    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.shared.capacity
    }

    /// Wait until `origin` may dial again, abandoning the wait if `cancel`
    /// fires first (#3138).
    ///
    /// Returns the measured wait — `Duration::ZERO` when the origin's single
    /// burst permit was available immediately — and emits one structured
    /// `rate limit wait` event with `scope = `[`ORIGIN_FLOOR_SCOPE`].
    ///
    /// A cancelled wait returns [`RateLimitCancelled`] having consumed NO
    /// token: the governor future is dropped before it can grant, so the next
    /// caller of that origin gets the refill this one would have spent.
    pub(crate) async fn until_ready_or_cancel_observed(
        &self,
        origin: &Origin,
        ctx: &PacingContext<'_>,
        cancel: &CancellationToken,
    ) -> Result<Duration, RateLimitCancelled> {
        let started = std::time::Instant::now();
        // Synchronous critical section: the DashMap guard is released HERE, and
        // only the `Arc` handle travels into the await below.
        let bucket = self.shared.bucket_for(origin);
        let result = tokio::select! {
            () = bucket.limiter.until_ready() => Ok(()),
            () = cancel.cancelled() => Err(RateLimitCancelled),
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
        result.map(|()| waited)
    }
}

/// The state every clone of one [`PerOriginFloor`] shares.
struct Shared {
    /// The ONE homogeneous quota every origin's bucket is built from.
    quota: Quota,
    /// Clock of every bucket — the same source the global limiter uses.
    clock: GovernorClock,
    /// Cardinality ceiling; see `PerOriginFloor::tracked_origins`.
    capacity: usize,
    /// Origin → its own bucket.
    buckets: DashMap<Origin, Arc<Bucket>>,
    /// Monotonic access counter feeding [`Bucket::last_used`].
    ticks: AtomicU64,
}

impl Shared {
    /// The bucket for `origin`, creating it — and evicting the coldest origin
    /// when the map is full — on first use.
    fn bucket_for(&self, origin: &Origin) -> Arc<Bucket> {
        let tick = self.ticks.fetch_add(1, Ordering::Relaxed);
        if let Some(existing) = self.buckets.get(origin) {
            existing.value().touch(tick);
            return Arc::clone(existing.value());
        }

        // Not tracked yet. The stamp is taken BEFORE the map is touched so two
        // workers racing for one new origin cannot both claim the oldest slot.
        let fresh = Arc::new(Bucket {
            limiter: GovernorLimiter::direct_with_clock(self.quota, &self.clock),
            last_used: AtomicU64::new(tick),
        });
        let (bucket, inserted) = match self.buckets.entry(origin.clone()) {
            Entry::Occupied(occupied) => {
                occupied.get().touch(tick);
                (Arc::clone(occupied.get()), false)
            },
            Entry::Vacant(vacant) => {
                vacant.insert(Arc::clone(&fresh));
                (fresh, true)
            },
        };
        if inserted {
            self.enforce_capacity();
        }
        bucket
    }

    /// Evict least-recently-used origins until the map is back under the
    /// ceiling.
    ///
    /// Runs AFTER the insert, so every caller that added an origin leaves the
    /// map bounded; the loop terminates because each pass removes one entry and
    /// stops as soon as the map is under the ceiling (or empty).
    fn enforce_capacity(&self) {
        let mut evicted = 0usize;
        while self.buckets.len() > self.capacity {
            if !self.evict_coldest() {
                break;
            }
            evicted += 1;
        }
        // Eviction is a real behaviour — the coldest origins lose their pacing
        // state and may burst again — so it is reported, not silent.
        if evicted > 0 {
            tracing::debug!(
                evicted,
                tracked = self.buckets.len(),
                capacity = self.capacity,
                "per-origin politeness floor reached its cardinality bound"
            );
        }
    }

    /// Remove the single least-recently-used origin. `false` when the map is
    /// empty (nothing to evict).
    fn evict_coldest(&self) -> bool {
        // The victim is resolved BEFORE the removal: holding a read guard while
        // taking the write lock for the same shard can deadlock.
        let victim = self
            .buckets
            .iter()
            .min_by_key(|entry| entry.value().last_used.load(Ordering::Relaxed))
            .map(|entry| entry.key().clone());
        match victim {
            Some(key) => self.buckets.remove(&key).is_some(),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The period the isolation tests use: long enough that "not granted within
    /// a 200ms probe" can only mean "paced", never "slow machine".
    const LONG_PERIOD_MS: u64 = 60_000;

    fn origin_of(url: &str) -> Origin {
        Origin::of(&Url::parse(url).expect("valid test URL")).expect("tuple origin")
    }

    /// #3138 / S8a: quota is per origin. One origin's spend must not pace
    /// another's, and spelling one origin differently must not escape it.
    #[tokio::test]
    async fn issue_3138_two_origins_do_not_share_the_per_origin_quota() {
        let floor = PerOriginFloor::with_capacity(LONG_PERIOD_MS, 8);
        let cancel = CancellationToken::new();
        let ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE);

        // Spend origin A's single burst permit.
        floor
            .until_ready_or_cancel_observed(&origin_of("https://a.example.com/page"), &ctx, &cancel)
            .await
            .expect("the first call on a fresh origin is never paced");

        // A is spent: a second page on the SAME origin cannot be granted inside
        // the period. The other spelling must resolve to the same key.
        let same_origin = tokio::time::timeout(
            Duration::from_millis(200),
            floor.until_ready_or_cancel_observed(
                &origin_of("https://A.EXAMPLE.com:443/other"),
                &ctx,
                &cancel,
            ),
        )
        .await;
        assert!(
            same_origin.is_err(),
            "a spent origin must pace its next request, got {same_origin:?}"
        );

        // B spent nothing: it must NOT inherit A's spend.
        let other_origin = tokio::time::timeout(
            Duration::from_millis(200),
            floor.until_ready_or_cancel_observed(
                &origin_of("https://b.example.com/page"),
                &ctx,
                &cancel,
            ),
        )
        .await;
        assert!(
            matches!(other_origin, Ok(Ok(_))),
            "one origin's spend must not pace another origin, got {other_origin:?}"
        );
        assert_eq!(floor.tracked_origins(), 2, "one bucket per distinct origin");
    }

    /// #3138 / S8b: the keyed map is bounded by its own ceiling, numerically.
    ///
    /// A crawl that discovers a huge number of origins inflates the map, and
    /// residency time alone never shrinks it back (that is what `retain_recent`
    /// bounds). The ceiling is therefore a hard one, asserted here as an exact
    /// count of how many origins stay tracked.
    #[tokio::test]
    async fn issue_3138_the_keyed_map_stays_bounded_under_massive_discovery() {
        const CAPACITY: usize = 64;
        const DISCOVERED: usize = 10_000;

        let floor = PerOriginFloor::with_capacity(1, CAPACITY);
        let cancel = CancellationToken::new();
        let ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE);

        for n in 0..DISCOVERED {
            floor
                .until_ready_or_cancel_observed(
                    &origin_of(&format!("https://host{n}.example.com/page")),
                    &ctx,
                    &cancel,
                )
                .await
                .expect("a fresh origin is never paced");
        }

        assert_eq!(
            floor.tracked_origins(),
            CAPACITY,
            "{DISCOVERED} discovered origins must not keep {DISCOVERED} buckets"
        );
        assert_eq!(
            floor.capacity(),
            CAPACITY,
            "the bound asserted above is the one the floor was built with"
        );
    }

    /// #3138 / S8c: a wait abandoned by shutdown consumes NO token.
    ///
    /// If the cancelled wait had spent the permit it was queued for, the next
    /// caller would pay a SECOND period. That next wait must therefore land on
    /// the first refill (~1 period after the start), not on the one after it.
    #[tokio::test]
    async fn issue_3138_cancelling_the_origin_wait_consumes_no_token() {
        const PERIOD_MS: u64 = 500;

        let floor = PerOriginFloor::with_capacity(PERIOD_MS, 8);
        let origin = origin_of("https://a.example.com/page");
        let ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE);
        let never = CancellationToken::new();

        // Spend the origin's burst permit.
        floor
            .until_ready_or_cancel_observed(&origin, &ctx, &never)
            .await
            .expect("burst permit");

        let start = tokio::time::Instant::now();
        let cancel = CancellationToken::new();
        let waiter = {
            let floor = floor.clone();
            let origin = origin.clone();
            let cancel = cancel.clone();
            tokio::spawn(async move {
                let ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE);
                floor
                    .until_ready_or_cancel_observed(&origin, &ctx, &cancel)
                    .await
            })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        cancel.cancel();
        assert!(
            matches!(
                tokio::time::timeout(Duration::from_secs(1), waiter).await,
                Ok(Ok(Err(RateLimitCancelled)))
            ),
            "a wait cancelled before its permit must report the cancellation"
        );

        // The permit is still there for the first refill (~500ms from start).
        let next = tokio::time::timeout(
            Duration::from_secs(2),
            floor.until_ready_or_cancel_observed(&origin, &ctx, &never),
        )
        .await;
        assert!(
            matches!(next, Ok(Ok(_))),
            "the next caller must be granted, got {next:?}"
        );
        assert!(
            start.elapsed() < Duration::from_millis(900),
            "the cancelled wait leaked a token: the next grant took {:?}",
            start.elapsed()
        );
    }
}
