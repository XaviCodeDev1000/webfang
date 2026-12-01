//! Concurrent URL queue for crawling
//!
//! Thread-safe URL queue with deduplication and priority scheduling.
//!
//! # Rules Applied
//!
//! - **async-no-lock-across-await**: The pending-URL `BinaryHeap` is guarded by a
//!   `tokio::sync::Mutex` acquired via `.lock().await` (never
//!   `blocking_lock()`). Each guard is held for nanoseconds across no `.await`
//!   point. The dedup `seen` set is a lock-free `DashSet`.
//! - **mem-with-capacity**: Pre-allocates internal structures.
//! - **mem-u64-dedup**: `seen` stores `u64` hashes (8 B) instead of `String`s
//!   (~150 B), keyed by the fixed deterministic `ahash::RandomState` seed
//!   (F-13 crawl order, #1237).
//! - **coll-binaryheap**: Uses `BinaryHeap` for priority queue semantics.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use dashmap::DashSet;
use tokio::sync::Mutex;
use tracing::{debug, info};

use crate::domain::crawler_port::{UrlQueuePort, UrlSource};
use crate::domain::url_validation::{dedup_key, DedupQueryPolicy};
use crate::domain::DiscoveredUrl;

/// Fixed `ahash` seeds pinning the frontier hash to one deterministic stream
/// (F-13 deterministic crawl order, #1237).
///
/// Nothing-up-my-sleeve numbers: the first 256 bits of the fractional part of
/// π in hexadecimal
/// (3.243F_6A88_85A3_08D3_1319_8A2E_0370_7344_A409_3822_299F_31D0_082E_FA98_EC4E_6C89…),
/// split into four `u64` lanes for [`ahash::RandomState::with_seeds`].
///
/// HashDoS tradeoff: a fixed seed forgoes per-process randomization, so a
/// hostile page could in principle feed colliding URLs at the dedup set. The
/// risk is accepted because this queue is CLI-local (the operator chooses the
/// seeds they crawl; worst case is local slowdown, bounded by `max_pages`),
/// and the fixed seed is the deterministic base the #1222 checkpoint needs:
/// same seed/config/input HTML ⇒ same push set ⇒ same pop sequence.
const FIXED_SEED_K0: u64 = 0x243F_6A88_85A3_08D3;
const FIXED_SEED_K1: u64 = 0x1319_8A2E_0370_7344;
const FIXED_SEED_K2: u64 = 0xA409_3822_299F_31D0;
const FIXED_SEED_K3: u64 = 0x082E_FA98_EC4E_6C89;

// UrlSource moved to domain::crawler_port (sub-slice 3.A). Infra re-exports
// it for backwards compatibility.

/// A URL with priority for the priority queue.
///
/// Implements `Ord` so that `BinaryHeap` yields highest-priority URLs first;
/// equal priorities yield the lexicographically smallest URL first (F-13).
#[derive(Debug, Clone)]
pub struct PrioritizedUrl {
    /// The discovered URL
    pub url: DiscoveredUrl,
    /// Priority score (higher = more important)
    pub priority: u32,
}

impl PrioritizedUrl {
    /// Create a new prioritized URL with explicit priority
    #[must_use]
    pub fn new(url: DiscoveredUrl, priority: u32) -> Self {
        Self { url, priority }
    }

    /// Create a prioritized URL from a source type and depth.
    ///
    /// Priority scoring rules:
    /// - Seed URL: 1000
    /// - Sitemap URL: 500
    /// - Link URL: 200
    /// - Depth penalty: priority -= depth * 10
    /// - Minimum priority: 1
    #[must_use]
    pub fn from_source(url: DiscoveredUrl, source: UrlSource) -> Self {
        let base_priority: u32 = match source {
            UrlSource::Seed => 1000,
            UrlSource::Sitemap => 500,
            UrlSource::Link => 200,
        };
        let depth_penalty = (url.depth as u32) * 10;
        let priority = base_priority.saturating_sub(depth_penalty).max(1);
        Self { url, priority }
    }
}

impl PartialEq for PrioritizedUrl {
    fn eq(&self, other: &Self) -> bool {
        // Kept consistent with `Ord` (F-13): equality is the full
        // (priority, URL) identity, so `==` and `cmp` never disagree.
        self.priority == other.priority && self.url.url.as_str() == other.url.url.as_str()
    }
}

impl Eq for PrioritizedUrl {}

impl Ord for PrioritizedUrl {
    fn cmp(&self, other: &Self) -> Ordering {
        // BinaryHeap is a max-heap: higher priority pops first. The URL
        // tie-break is REVERSED so the lexicographically smallest URL
        // compares greatest and pops first (F-13 total order, #1237).
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.url.url.as_str().cmp(self.url.url.as_str()))
    }
}

impl PartialOrd for PrioritizedUrl {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The collapses the report retains in memory. The COUNT is always exact
/// (one `usize`); the retained window is bounded so a 10 M-page paginated
/// crawl cannot grow the accounting without limit (FR-2: ~8 B per URL is the
/// dedup budget, and the report must not compete with it).
const MAX_RETAINED_COLLAPSES: usize = 64;

/// One query variant the frontier collapsed into a key it already held (S1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryCollapse {
    /// The URL that was NOT enqueued: a query variant of a document already
    /// in the frontier.
    pub dropped: String,
    /// The dedup key the variant collapsed into — the surviving document's
    /// identity in the frontier.
    pub survivor: String,
}

/// What the frontier collapsed because of the query policy (S1, #3185).
///
/// The report exists so an operator can tell "one page fetched" from "one page
/// fetched and one dropped": the count, and which URL was dropped into which
/// surviving key. The fetched set itself is unchanged — the loser is rejected
/// exactly as before, it just stops being invisible.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryCollapseReport {
    collapsed: usize,
    retained: Vec<QueryCollapse>,
}

impl QueryCollapseReport {
    /// Number of query variants the frontier collapsed into an existing key.
    #[must_use]
    pub fn collapsed(&self) -> usize {
        self.collapsed
    }

    /// The retained collapses, in arrival order (the first
    /// `MAX_RETAINED_COLLAPSES` of them; the count above is always exact).
    #[must_use]
    pub fn collapses(&self) -> &[QueryCollapse] {
        &self.retained
    }

    /// Record one collapse and return the new exact total.
    fn record(&mut self, collapse: QueryCollapse) -> usize {
        self.collapsed += 1;
        if self.retained.len() < MAX_RETAINED_COLLAPSES {
            self.retained.push(collapse);
        }
        self.collapsed
    }
}

/// Thread-safe URL queue with deduplication and priority scheduling
///
/// Following **async-no-lock-across-await**: uses `tokio::sync::Mutex` with
/// `.lock().await` for the pending-URL buffer (held across no `.await`), and a
/// lock-free `DashSet<u64, ahash::RandomState>` for the seen set.
/// Following **mem-with-capacity**: pre-allocates internal storage.
/// Following **coll-binaryheap**: uses `BinaryHeap` for priority queue semantics.
pub struct UrlQueue {
    /// Pending URLs to crawl — the only `tokio::sync::Mutex`, held briefly.
    queue: Mutex<BinaryHeap<PrioritizedUrl>>,
    /// Set of URL hashes already enqueued or visited (for deduplication).
    /// `u64` keys (8 B) instead of `String` (~150 B).
    seen: DashSet<u64, ahash::RandomState>,
    /// Fixed deterministic hash seed (F-13, #1237). Cloned into `seen` at
    /// construction so both use identical keys.
    rs: ahash::RandomState,
    /// The ONE dedup identity this frontier was built for (issue #3185, S2).
    /// The same value the visited set and the resume gate read.
    dedup_query_policy: DedupQueryPolicy,
    /// Query variants this frontier collapsed into keys it already held (S1).
    /// `std::sync::Mutex`, never held across `.await`; a poisoned lock is
    /// recovered, never fatal.
    query_collapses: std::sync::Mutex<QueryCollapseReport>,
}

impl UrlQueue {
    /// Create a new URL queue
    ///
    /// Following **mem-with-capacity**: pre-allocates internal structures.
    /// The hash seed is FIXED (`FIXED_SEED_K0..K3`, F-13) so every queue
    /// built from the same input drains in the same order in every process;
    /// see the `FIXED_SEED_*` docs for the accepted HashDoS tradeoff.
    #[must_use]
    pub fn new() -> Self {
        Self::with_dedup_query_policy(DedupQueryPolicy::default())
    }

    /// Create a URL queue for an explicit dedup identity.
    ///
    /// The composition root passes the run's single [`DedupQueryPolicy`] value
    /// here; the frontier never decides the identity on its own (S2).
    #[must_use]
    pub fn with_dedup_query_policy(dedup_query_policy: DedupQueryPolicy) -> Self {
        let rs = ahash::RandomState::with_seeds(
            FIXED_SEED_K0,
            FIXED_SEED_K1,
            FIXED_SEED_K2,
            FIXED_SEED_K3,
        );
        Self {
            queue: Mutex::new(BinaryHeap::with_capacity(100)),
            seen: DashSet::with_capacity_and_hasher(100, rs.clone()),
            rs,
            dedup_query_policy,
            query_collapses: std::sync::Mutex::new(QueryCollapseReport::default()),
        }
    }

    /// The dedup identity this frontier was built for.
    #[must_use]
    pub fn dedup_query_policy(&self) -> DedupQueryPolicy {
        self.dedup_query_policy
    }

    /// What this frontier has collapsed because of the query policy (S1).
    ///
    /// Reads a `std::sync::Mutex` guarded by a `usize` and a bounded window;
    /// the guard is never held across an `.await`.
    #[must_use]
    pub fn query_collapse_report(&self) -> QueryCollapseReport {
        match self.query_collapses.lock() {
            Ok(report) => report.clone(),
            // A poisoned accounting lock still grants exclusive access; the
            // count is bookkeeping and must never fail the push path.
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Record one query collapse and return the new exact total.
    fn record_collapse(&self, collapse: QueryCollapse) -> usize {
        let mut report = match self.query_collapses.lock() {
            Ok(report) => report,
            Err(poisoned) => poisoned.into_inner(),
        };
        report.record(collapse)
    }

    /// Push a URL to the queue with a specific source type.
    ///
    /// The source determines the base priority:
    /// - `UrlSource::Seed`: priority 1000
    /// - `UrlSource::Sitemap`: priority 500
    /// - `UrlSource::Link`: priority 200
    ///
    /// Depth penalty is applied automatically from `url.depth`.
    ///
    /// Returns `false` if the URL was already seen (duplicate).
    ///
    /// # Arguments
    ///
    /// * `url` - URL to add
    /// * `source` - Source type for priority scoring
    ///
    /// # Returns
    ///
    /// `true` if added, `false` if duplicate
    pub async fn push_prioritized(&self, url: DiscoveredUrl, source: UrlSource) -> bool {
        // Lock-free, atomic check-and-insert via DashSet::insert (no Mutex, no
        // .await). Prevents the race where two tasks both pass contains() and
        // both insert. The hash uses the fixed deterministic seed (F-13, #1237).
        //
        // The URL is normalized to its canonical form BEFORE hashing (#517):
        // the seed enters the queue raw while links arrive already normalized,
        // so a raw/equivalently-spelled duplicate must still be rejected here.
        //
        // The identity comes from the ONE policy value the queue was built for
        // (#3185/S2): a caller that normalizes for itself can disagree with the
        // visited set and the resume gate about what "the same page" is.
        let raw = url.url.as_str();
        let canonical = dedup_key(raw, self.dedup_query_policy);
        let hash = self.rs.hash_one(&canonical);
        if !self.seen.insert(hash) {
            self.report_duplicate(raw, &canonical, &url);
            return false;
        }

        let prioritized = PrioritizedUrl::from_source(url, source);

        // Pending-URL BinaryHeap is the only tokio::sync::Mutex; the guard is held
        // across no .await (AL-2) — acquired, pushed, dropped.
        let mut queue = self.queue.lock().await;
        queue.push(prioritized);

        true
    }

    /// Report a rejected duplicate, distinguishing a QUERY COLLAPSE from a
    /// plain repeat.
    ///
    /// A collapse is a duplicate whose only difference is the query string the
    /// `drop` policy removed: two URLs an operator thinks of as two pages that
    /// the identity says are one. Plain repeats keep the historical `debug!`
    /// line; a collapse is `info!` with structured fields, so it reaches the
    /// operator-visible log instead of a debug stream.
    fn report_duplicate(&self, raw: &str, canonical: &str, url: &DiscoveredUrl) {
        let is_query_collapse = matches!(self.dedup_query_policy, DedupQueryPolicy::Drop)
            && url.url.query().is_some()
            && raw != canonical;
        if !is_query_collapse {
            debug!("Duplicate URL in queue: {}", url.url);
            return;
        }
        let collapsed = self.record_collapse(QueryCollapse {
            dropped: raw.to_string(),
            survivor: canonical.to_string(),
        });
        info!(
            dropped = %raw,
            survivor = %canonical,
            collapsed,
            dedup_query_policy = self.dedup_query_policy.as_str(),
            "dedup query collapse: a query variant was dropped into a key the frontier already holds"
        );
    }

    /// Push a URL to the queue (defaults to Link source, priority 200)
    ///
    /// Returns `false` if the URL was already seen (duplicate).
    ///
    /// # Arguments
    ///
    /// * `url` - URL to add
    ///
    /// # Returns
    ///
    /// `true` if added, `false` if duplicate
    pub async fn push(&self, url: DiscoveredUrl) -> bool {
        self.push_prioritized(url, UrlSource::Link).await
    }

    /// Pop the highest-priority URL from the queue
    ///
    /// # Returns
    ///
    /// `Some(DiscoveredUrl)` if queue has URLs, `None` if empty
    pub async fn pop(&self) -> Option<DiscoveredUrl> {
        let mut queue = self.queue.lock().await;
        queue.pop().map(|p| p.url)
    }

    /// Drain all pending URLs from the internal queue into a VecDeque.
    ///
    /// Used to transfer discovered links from the deduplicated `UrlQueue` to
    /// the main crawl loop's `VecDeque` work queue.
    ///
    /// URLs are drained in priority order (highest first) from the BinaryHeap.
    ///
    /// # Returns
    ///
    /// VecDeque of all pending URLs (queue is emptied)
    pub async fn drain_all(&self) -> std::collections::VecDeque<DiscoveredUrl> {
        let mut queue = self.queue.lock().await;
        let mut heap = std::mem::take(&mut *queue);
        let mut result = std::collections::VecDeque::with_capacity(heap.len());
        while let Some(prioritized) = heap.pop() {
            result.push_back(prioritized.url);
        }
        result
    }

    /// Snapshot pending URLs as strings WITHOUT consuming them.
    ///
    /// Used by checkpoint persistence (#517): the queue must be serializable at
    /// any point so a resume can re-enqueue what was pending when the crawl
    /// stopped. The `seen` set is untouched, so re-pushing these URLs later
    /// would be rejected as duplicates — callers restoring a checkpoint must
    /// bypass the dedup set for exactly the restored URLs.
    ///
    /// # Returns
    ///
    /// All URLs currently in the queue (heap order, not priority order).
    #[must_use]
    pub async fn snapshot_urls(&self) -> Vec<String> {
        let queue = self.queue.lock().await;
        queue.iter().map(|p| p.url.url.to_string()).collect()
    }

    /// The `n` highest-priority URLs currently queued, in the order the crawler
    /// would actually take them.
    ///
    /// `BinaryHeap::iter()` yields in internal array order, NOT priority order,
    /// so truncating a plain snapshot would discard an arbitrary subset of the
    /// frontier. This pops up to `n` items and pushes them back while holding
    /// the lock (no `.await` inside — AL-2): the queue is not consumed and
    /// nothing proportional to the whole frontier is cloned — O(n log n) time,
    /// O(n) transient space. `PrioritizedUrl`'s `Ord` is a total order over
    /// (priority, reversed URL) and the `seen` set guarantees distinct URLs,
    /// so the popped sequence is exactly the priority order the crawl itself
    /// follows regardless of heap layout, and re-pushing the popped items
    /// restores the identical multiset. Used by the bounded checkpoint
    /// frontier (#1234 / F-39).
    pub async fn snapshot_urls_bounded(&self, n: usize) -> Vec<String> {
        let mut queue = self.queue.lock().await;
        let mut heap = std::mem::take(&mut *queue);
        let capacity = n.min(heap.len());
        let mut popped = Vec::with_capacity(capacity);
        let mut urls = Vec::with_capacity(capacity);
        while urls.len() < n {
            match heap.pop() {
                Some(prioritized) => {
                    urls.push(prioritized.url.url.to_string());
                    popped.push(prioritized);
                },
                None => break,
            }
        }
        for prioritized in popped {
            heap.push(prioritized);
        }
        *queue = heap;
        urls
    }

    /// Get the current queue length
    ///
    /// # Returns
    ///
    /// Number of URLs in the queue
    pub async fn len(&self) -> usize {
        self.queue.lock().await.len()
    }

    /// Peek at the highest-priority URL without removing it
    ///
    /// # Returns
    ///
    /// `Some(&DiscoveredUrl)` if queue has URLs, `None` if empty
    pub async fn peek(&self) -> Option<DiscoveredUrl> {
        self.queue.lock().await.peek().map(|p| p.url.clone())
    }

    /// Check if the queue is empty
    ///
    /// # Returns
    ///
    /// `true` if queue is empty
    #[must_use]
    pub async fn is_empty(&self) -> bool {
        self.queue.lock().await.is_empty()
    }

    /// Get the number of seen URLs
    ///
    /// Reads the lock-free `DashSet` directly — no mutex acquisition, so this
    /// stays synchronous (AL-3 applies only to methods that acquire the lock).
    ///
    /// # Returns
    ///
    /// Number of URLs that have been seen (added or visited)
    #[must_use]
    pub fn seen_count(&self) -> usize {
        self.seen.len()
    }

    /// Clear the queue (but not the seen set)
    pub async fn clear(&self) {
        self.queue.lock().await.clear();
    }

    /// Get all URLs from the queue (for debugging)
    ///
    /// # Returns
    ///
    /// Vec of all URLs currently in the queue (order may not match priority)
    #[cfg(test)]
    pub async fn get_all(&self) -> Vec<DiscoveredUrl> {
        self.queue
            .lock()
            .await
            .iter()
            .map(|p| p.url.clone())
            .collect()
    }
}

impl Default for UrlQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// Port-slice adapter (ADR-0012-B unit 8): the concrete's scheduling surface
/// exposed as the domain [`UrlQueuePort`]. Dedup state, priority ordering,
/// and the `DashSet`/heap machinery stay here; the composition root erases
/// the concrete so scheduler and per-page tasks share the port object.
impl UrlQueuePort for UrlQueue {
    fn push_prioritized<'a>(
        &'a self,
        url: DiscoveredUrl,
        source: UrlSource,
    ) -> futures::future::BoxFuture<'a, bool> {
        Box::pin(UrlQueue::push_prioritized(self, url, source))
    }

    fn snapshot_urls<'a>(&'a self) -> futures::future::BoxFuture<'a, Vec<String>> {
        Box::pin(UrlQueue::snapshot_urls(self))
    }

    fn snapshot_urls_bounded<'a>(
        &'a self,
        n: usize,
    ) -> futures::future::BoxFuture<'a, Vec<String>> {
        Box::pin(UrlQueue::snapshot_urls_bounded(self, n))
    }

    fn drain_all<'a>(
        &'a self,
    ) -> futures::future::BoxFuture<'a, std::collections::VecDeque<DiscoveredUrl>> {
        Box::pin(UrlQueue::drain_all(self))
    }

    fn len<'a>(&'a self) -> futures::future::BoxFuture<'a, usize> {
        Box::pin(UrlQueue::len(self))
    }

    fn is_empty<'a>(&'a self) -> futures::future::BoxFuture<'a, bool> {
        Box::pin(UrlQueue::is_empty(self))
    }
}

#[cfg(test)]
mod tests;
