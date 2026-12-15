//! Crawl scheduling policy — visited tracking, work queue, and concurrency limits.
//!
//! Extracted from `engine.rs` (strangler fig Corte C, issue #440). Encapsulates
//! the *scheduling decisions* that were previously inlined in `Engine::run()`:
//! which URL to crawl next, deduplication of visited URLs, the pending-work
//! buffer drained from the shared [`UrlQueue`](crate::infrastructure::crawler::UrlQueue), and the autoscale-aware
//! concurrency limit.
//!
//! The `Engine` remains the *orchestration mechanism*: it owns the `JoinSet`,
//! spawns tasks via the `crawl_task` module, coordinates signal-driven shutdown,
//! and persists checkpoints. `CrawlScheduler` carries no task, shutdown, or
//! checkpoint state.
//!
//! # Shared state
//!
//! `visited`, `visited_urls`, and `queue` are `Arc`-shared with the spawned
//! per-page tasks (via `CrawlTaskCtx`): tasks dedup discovered links and push
//! them onto `queue`, while the scheduler drains `queue` into its local
//! `pending` buffer and decides what to crawl next. The scheduler owns the
//! canonical `Arc`s and exposes accessors so the `Engine` clones them into the
//! task context exactly once.
//!
//! # D6 lock-across-await audit (task 2.3, change stabilization-concurrency-budget)
//!
//! Functions rewired by commit 20806c7a (scheduler gating):
//!
//! | Function | `.await` points | Guard discipline | Verdict |
//! |---|---|---|---|
//! | `CrawlScheduler::new` | none (sync fn) | constructs `RwLock`/dedup state by value; no guard held past initialization expressions | PASS |
//! | `CrawlScheduler::effective_concurrency` | none (sync fn) | reads `SharedConcurrencyLevel` atomics only; no lock guard taken | PASS |
//!
//! Async callers (`snapshot_pending`, queue drain) touch the shared [`UrlQueue`](crate::infrastructure::crawler::UrlQueue)
//! whose sole `tokio::sync::Mutex` is confined to documented sync-only sections
//! (`infrastructure/crawler/url_queue.rs`, invariant AL-2).
//!
//! Enforcement: `#![deny(clippy::await_holding_lock)]` below fails the build if
//! a future edit ever holds a `std` lock guard across an `.await` in this module.

#![deny(clippy::await_holding_lock)]

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, RwLock};

use url::Url;

use super::concurrency_level::SharedConcurrencyLevel;
use crate::application::deduplicator::UrlDeduplicator;
use crate::domain::budget::CrawlConcurrency;
use crate::domain::crawler_port::UrlQueuePort;
use crate::domain::crawler_port::UrlSource;
use crate::domain::url_validation::DedupQueryPolicy;
use crate::domain::DiscoveredUrl;

mod survivor_queue;

use survivor_queue::SurvivorTrackingQueue;

/// Scheduling policy for a crawl: visited dedup, pending-work buffer, and
/// concurrency limits.
///
/// Owns the canonical `Arc`s for the visited set ([`UrlDeduplicator`]), the
/// checkpoint string mirror (`visited_urls`), and the shared discovery queue
/// ([`UrlQueue`](crate::infrastructure::crawler::UrlQueue)). These are `Arc`-shared with the per-page tasks, which push
/// discovered links onto `queue`; the scheduler drains that queue into a local
/// `pending` buffer and hands out the next URL to crawl.
pub(crate) struct CrawlScheduler {
    /// Lock-free dedup of visited URLs (hash set).
    visited: Arc<UrlDeduplicator>,
    /// String mirror of visited URLs for checkpoint persistence.
    visited_urls: Arc<RwLock<Vec<String>>>,
    /// URLs whose failure was permanent, so a resume must not retry them.
    /// Owned by the engine's completion path (one writer, the loop thread), so
    /// a plain set is enough — no `Arc`, because no task mutates it.
    settled: HashSet<String>,
    /// Transient-failure count per URL (#3314), owned by the same loop
    /// thread: how many already-concluded runs failed this URL transiently.
    /// Persisted in the checkpoint; at the bound the restore treats the URL
    /// as settled.
    transient_attempts: HashMap<String, u32>,
    /// Shared discovery queue — tasks push discovered links here. Erased
    /// behind the domain [`UrlQueuePort`]; `Arc`-shared with the
    /// per-page tasks so enqueue-time dedup stays global.
    queue: Arc<dyn UrlQueuePort>,
    /// First canonical key a rejected query duplicate collapsed into
    /// (#3336), shared with the [`SurvivorTrackingQueue`] decorator wrapping
    /// `queue`; read once by the crawl summary at info level.
    query_collapse_survivor: survivor_queue::SharedSurvivor,
    /// Local work buffer drained from `queue`; the scheduler pops from here.
    pending: VecDeque<DiscoveredUrl>,
    /// URL handed to each in-flight worker, keyed by tokio task id (#3163).
    ///
    /// A panicking worker takes its outcome — and with it the URL — down with
    /// it, so a join error carries no page identity. `next_url` is what hands a
    /// URL to a task, so the ledger that closes that loop lives here too.
    /// Entries are removed when the worker joins, on BOTH arms.
    dispatched: HashMap<tokio::task::Id, String>,
    /// Base concurrency — the budget model's `Operation.crawl` tier.
    /// A plain `usize` would let zero or unclamped values in; the tier
    /// newtype makes an invalid bound unrepresentable (design D4).
    base_concurrency: CrawlConcurrency,
    /// Optional autoscale level for RAM-aware concurrency adjustment.
    autoscale_level: Option<Arc<SharedConcurrencyLevel>>,
}

impl CrawlScheduler {
    /// Create a scheduler with fresh scheduling state, gated by the budget
    /// model's crawl tier.
    ///
    /// Builds the visited set, its checkpoint string mirror, and the shared
    /// discovery queue internally; these are `Arc`-shared with the per-page
    /// tasks via the accessors below.
    ///
    /// Test-only convenience for the default dedup identity: every production
    /// construction goes through [`Self::with_dedup_query_policy`] and passes
    /// the run's ONE policy value (#3185/S2).
    #[cfg(test)]
    pub(crate) fn new(base_concurrency: CrawlConcurrency) -> Self {
        Self::with_dedup_query_policy(base_concurrency, DedupQueryPolicy::default())
    }

    /// Create a scheduler whose visited set AND discovery queue are built for
    /// the run's ONE dedup identity value (#3185, S2).
    ///
    /// Both members receive the same [`DedupQueryPolicy`] here, from the same
    /// argument: the scheduler is not a place where the identity is decided,
    /// only a place where it travels.
    pub(crate) fn with_dedup_query_policy(
        base_concurrency: CrawlConcurrency,
        dedup_query_policy: DedupQueryPolicy,
    ) -> Self {
        // The frontier sits behind the survivor-tracking decorator (#3336):
        // every push path (seed, sitemap, per-page tasks) shares this one
        // object, so the first query collapse is recorded exactly where the
        // frontier rejects it, with delegation otherwise unchanged.
        let survivor = survivor_queue::new_shared_survivor();
        let queue: Arc<dyn UrlQueuePort> = Arc::new(SurvivorTrackingQueue::new(
            crate::application::container::build_url_queue(dedup_query_policy),
            dedup_query_policy,
            Arc::clone(&survivor),
        ));
        Self {
            visited: Arc::new(UrlDeduplicator::with_dedup_query_policy(dedup_query_policy)),
            visited_urls: Arc::new(RwLock::new(Vec::new())),
            settled: HashSet::new(),
            transient_attempts: HashMap::new(),
            queue,
            query_collapse_survivor: survivor,
            pending: VecDeque::new(),
            dispatched: HashMap::new(),
            base_concurrency,
            autoscale_level: None,
        }
    }

    /// Enable RAM-aware autoscaling of the concurrency limit.
    pub(crate) fn set_autoscale(&mut self, level: Arc<SharedConcurrencyLevel>) {
        self.autoscale_level = Some(level);
    }

    /// Borrow the autoscale level handle (if any) — used by engine integration
    /// tests to assert the background poller has moved the level.
    #[cfg(test)]
    pub(crate) fn autoscale_level(&self) -> Option<&Arc<SharedConcurrencyLevel>> {
        self.autoscale_level.as_ref()
    }

    /// Clone the discovery queue for the shared task context.
    pub(crate) fn queue(&self) -> Arc<dyn UrlQueuePort> {
        Arc::clone(&self.queue)
    }

    /// Query-bearing duplicates the frontier rejected under `drop` (#3185, S1).
    /// Read once by the crawl summary.
    pub(crate) fn query_duplicates_rejected(&self) -> usize {
        self.queue.query_duplicates_rejected()
    }

    /// The first canonical key a query-bearing duplicate collapsed into
    /// under `drop` (#3336), or `None` when the run recorded no query
    /// collapse. Read once by the crawl summary.
    ///
    /// "First" is first ARRIVAL, not a ranking: the key of the earliest
    /// query-collapse rejection to reach the cell (epic #3570, S4). Between
    /// simultaneous collapses of DIFFERENT families that order is
    /// non-deterministic by design — no key beats another — while every
    /// variant of one family collapses to the same key, so the value is
    /// stable there.
    pub(crate) fn query_collapse_survivor(&self) -> Option<String> {
        survivor_queue::survivor_of(&self.query_collapse_survivor)
    }

    /// Record which URL the task with `id` was dispatched for (#3163).
    pub(crate) fn register_dispatch(&mut self, id: tokio::task::Id, url: String) {
        self.dispatched.insert(id, url);
    }

    /// Take the URL the task with `id` was dispatched for.
    ///
    /// Removing it keeps the ledger bounded by the work actually in flight
    /// (#3163). `None` means this scheduler never dispatched that task.
    pub(crate) fn take_dispatched_url(&mut self, id: tokio::task::Id) -> Option<String> {
        self.dispatched.remove(&id)
    }

    /// Record a URL as visited (hash dedup + string mirror).
    ///
    /// Returns `true` if newly inserted, `false` if already visited.
    pub(crate) fn record_visit(&self, url: &str) -> bool {
        if self.visited.try_insert(url) {
            // Recovers a poisoned lock instead of dropping the write (#3163):
            // `PoisonError::into_inner()` still grants exclusive access, so the
            // mirror keeps one entry per visited URL even after an unrelated
            // panic poisoned this lock (AGENTS.md).
            self.visited_urls
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(url.to_string());
            true
        } else {
            false
        }
    }

    /// Restore visited URLs from a checkpoint (idempotent via dedup).
    pub(crate) fn restore_visited(&self, urls: &HashSet<String>) {
        for url in urls {
            self.record_visit(url);
        }
    }

    /// Mark a URL as permanently settled: its failure cannot be fixed by
    /// retrying it, so no resume may re-drive it. Settling also spends
    /// the transient count: a settled URL's attempts no longer owe a
    /// resume anything, and keeping them would pin
    /// [`Self::has_transient_attempts`] true forever (#3314 review).
    pub(crate) fn record_settled(&mut self, url: &str) {
        self.settled.insert(url.to_string());
        self.transient_attempts.remove(url);
    }

    /// Clear a URL's transient-failure count (#3314): called when the URL
    /// later succeeds or settles at the cap on restore, so a completed
    /// crawl is still recognised as fully completed.
    pub(crate) fn clear_transient_attempt(&mut self, url: &str) {
        self.transient_attempts.remove(url);
    }

    /// Snapshot the settled set for checkpoint persistence.
    pub(crate) fn snapshot_settled(&self) -> HashSet<String> {
        self.settled.clone()
    }

    /// Restore the settled set from a checkpoint, so later saves of the same
    /// run never lose an earlier verdict.
    pub(crate) fn restore_settled(&mut self, settled: HashSet<String>) {
        self.settled.extend(settled);
    }

    /// Record one more transient failure for `url` (#3314): the count a
    /// later resume reads to decide whether re-driving is still owed.
    pub(crate) fn record_transient_attempt(&mut self, url: &str) {
        *self.transient_attempts.entry(url.to_string()).or_insert(0) += 1;
    }

    /// Snapshot the transient-attempt counts for checkpoint persistence.
    pub(crate) fn snapshot_transient_attempts(&self) -> HashMap<String, u32> {
        self.transient_attempts.clone()
    }

    /// Restore transient-attempt counts from a checkpoint, so later saves
    /// of the same lineage never lose an earlier count.
    pub(crate) fn restore_transient_attempts(&mut self, attempts: HashMap<String, u32>) {
        self.transient_attempts.extend(attempts);
    }

    /// Whether any transient count survives in this scheduler (#3314):
    /// while one does, the run is not fully completed — its checkpoint must
    /// be kept, because deleting it would silently reset the counts
    /// `--resume` is sworn to carry across the boundary.
    pub(crate) fn has_transient_attempts(&self) -> bool {
        !self.transient_attempts.is_empty()
    }

    /// Snapshot the visited-URL string mirror for checkpoint persistence.
    ///
    /// A poisoned lock is RECOVERED, never fatal and never silent (#3163): the
    /// guard still grants exclusive access, so the snapshot is taken instead of
    /// turning one unrelated panic into a process-wide outage on the next
    /// checkpoint save (AGENTS.md).
    pub(crate) fn snapshot_visited(&self) -> HashSet<String> {
        let urls = self
            .visited_urls
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        urls.iter().cloned().collect()
    }

    /// The pending frontier truncated to the run's own page budget (#1234).
    ///
    /// Already-dequeued `pending` items come first — they are next in line — and
    /// the queue contributes only what fits, in true priority order. A crawl can
    /// never visit more than `max_pages`, so anything beyond that is dead weight
    /// by definition; F-39 measured 4955 queued URLs against 49 visited.
    pub(crate) async fn snapshot_pending_bounded(&self, budget: usize) -> Vec<String> {
        let mut urls: Vec<String> = self.pending.iter().map(|d| d.url.to_string()).collect();
        let remaining = budget.saturating_sub(urls.len());
        urls.extend(self.queue.snapshot_urls_bounded(remaining).await);
        urls.truncate(budget);
        urls
    }

    /// Restore pending (queued-but-unvisited) URLs from a checkpoint.
    ///
    /// Re-enqueues them into the local pending buffer as depth-0 HTML links.
    /// The visited set is restored separately and takes precedence: `next_url`
    /// skips any restored URL that was actually already visited, so a queued
    /// entry that raced into `visited` never gets re-crawled (#517).
    pub(crate) fn restore_pending(&mut self, urls: &[String]) {
        for raw in urls {
            if let Ok(url) = Url::parse(raw) {
                let discovered = DiscoveredUrl::html(url.clone(), 0, url);
                self.pending.push_back(discovered);
            }
        }
    }

    /// Seed the crawl: push the seed onto the discovery queue (highest priority)
    /// and onto the local pending buffer.
    pub(crate) async fn seed(&mut self, seed_url: &Url) {
        let discovered = DiscoveredUrl::html(seed_url.clone(), 0, seed_url.clone());
        self.queue
            .push_prioritized(discovered.clone(), UrlSource::Seed)
            .await;
        self.pending.push_back(discovered);
    }

    /// Drain discovered links from the shared queue into the pending buffer.
    pub(crate) async fn drain_discovered(&mut self) {
        self.pending.append(&mut self.queue.drain_all().await);
    }

    /// Whether the LOCAL buffer still holds URLs to schedule.
    ///
    /// This is not the whole frontier: links a worker pushed onto the shared
    /// queue stay invisible here until [`Self::drain_discovered`] moves them
    /// into `pending`. Every caller that decides the run has nothing left must
    /// therefore drain FIRST — `crawl_loop` does, and the idle arm of
    /// `wait_or_stop` asserts the order, because a decision taken before the
    /// drain drops the last page's links silently (#2313, #3163).
    #[must_use]
    pub(crate) fn has_pending_work(&self) -> bool {
        !self.pending.is_empty()
    }

    /// URLs buffered for dispatch — diagnostic payload for a stalled run
    /// (#2313). A stall report without the frontier size cannot tell "nothing
    /// to do" from "plenty to do and no slot to do it in".
    #[must_use]
    pub(crate) fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Effective concurrency limit (autoscale-aware).
    ///
    /// Autoscale levels stay WITHIN the model's `Operation.crawl` ceiling:
    /// Normal → full tier value, Reduced → half, Critical → 0 (pause). No
    /// re-clamp needed — the tier is already ≤ the global ceiling and every
    /// scaled-down result is bounded by it.
    #[must_use]
    pub(crate) fn effective_concurrency(&self) -> usize {
        match self.autoscale_level.as_ref() {
            Some(level) => level.effective_concurrency(self.base_concurrency.get()),
            None => self.base_concurrency.get(),
        }
    }

    /// Whether another task may be spawned given `in_flight` running tasks.
    #[must_use]
    pub(crate) fn can_spawn(&self, in_flight: usize) -> bool {
        in_flight < self.effective_concurrency()
    }

    /// Next URL to crawl, or `None` if at the concurrency limit or out of work.
    ///
    /// Checks the concurrency limit *before* popping (so the pending buffer is
    /// left untouched when no task may spawn), then skips already-visited URLs,
    /// marking the returned URL as visited.
    pub(crate) fn next_url(&mut self, in_flight: usize) -> Option<DiscoveredUrl> {
        if !self.can_spawn(in_flight) {
            return None;
        }
        while let Some(discovered) = self.pending.pop_front() {
            if self.record_visit(discovered.url.as_str()) {
                return Some(discovered);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_survivor;

// ============================================================================
// Task 5.1 memory probe — visited_urls string mirror growth (BEFORE numbers).
// Writes one line to WEBFANG_MEMORY_REPORT_PATH; no byte assertions by design
// (Q3 MEASURE FIRST — data decides, not preferences).
// ============================================================================
#[cfg(test)]
mod memory_probe_tests {
    use super::*;
    use crate::infrastructure::observability::memory_probe;

    #[cfg_attr(
        miri,
        ignore = "200k-iteration measurement probe hangs Miri past the lane cap (run 35876002219); no assertions, report-file side effect"
    )]
    #[test]
    fn probe_visited_mirror_growth_200k_urls() {
        const N: usize = 200_000;
        let scheduler =
            CrawlScheduler::new(crate::domain::budget::CrawlConcurrency::new(8).expect("8 > 0"));
        let before = memory_probe::rss_bytes();

        for i in 0..N {
            let url = format!("https://probe.example.com/section-{}/page/{i}", i % 64);
            assert!(scheduler.record_visit(&url), "probe URL must be new");
        }

        let after = memory_probe::rss_bytes();
        let mirror_len = scheduler
            .visited_urls
            .read()
            .map(|urls| urls.len())
            .unwrap_or(usize::MAX);
        assert_eq!(mirror_len, N, "mirror holds exactly one entry per URL");

        memory_probe::append_report(
            "BEFORE — visited_urls mirror",
            &format!(
                "entries={mirror_len} rss_before={} rss_after={} delta={}",
                memory_probe::fmt_rss(before),
                memory_probe::fmt_rss(after),
                memory_probe::fmt_rss(after.and_then(|a| before.map(|b| a.saturating_sub(b)))),
            ),
        );
    }
}
