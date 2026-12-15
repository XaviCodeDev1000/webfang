//! First-survivor tracking for the discovery queue (#3336).
//!
//! The frontier already counts rejected query duplicates and logs each
//! collapse (dropped URL, surviving canonical key) at `debug!`. The crawl
//! summary is emitted at `info!` and carried only the count, so an operator
//! reading the summary line could not tell WHICH key a dropped query variant
//! collapsed into. This decorator sits on the [`UrlQueuePort`] the scheduler
//! hands to seed, sitemap and per-page tasks, delegates every operation to
//! the real frontier unchanged, and records the canonical key of the FIRST
//! rejected query duplicate.
//!
//! THE collapse criterion is
//! [`query_collapse_key`](crate::domain::url_validation::query_collapse_key):
//! the frontier's own duplicate report reads that same ONE function, so the
//! summary and the debug line cannot disagree about what counts as a collapse
//! (epic #3570, S1).
//!
//! First-survivor semantics (epic #3570, S4 — a recorded decision, not an
//! accident): the winner is the first query-collapse REJECTION to reach the
//! cell with an empty slot, i.e. rejection-completion order across
//! concurrent tasks. Nothing ranks the racing keys, so between two
//! simultaneous collapses of DIFFERENT families the recorded key is
//! NON-DETERMINISTIC by design; within one family every variant collapses
//! to the same canonical key, so the value is stable there. The pin in
//! `tests_survivor.rs` orders the arrivals deterministically and asserts the
//! mechanism — first arrival wins — never a winner picked by timing.
//!
//! The engine summary reads the cell once at the end of the run.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use tracing::warn;

use crate::domain::crawler_port::{UrlQueuePort, UrlSource};
use crate::domain::url_validation::{query_collapse_key, DedupQueryPolicy};
use crate::domain::DiscoveredUrl;

/// The shared first-survivor cell: written by the decorator on the first
/// query collapse, read once by the crawl summary.
pub(crate) type SharedSurvivor = Arc<Mutex<Option<String>>>;

/// A fresh, empty survivor cell.
pub(crate) fn new_shared_survivor() -> SharedSurvivor {
    Arc::new(Mutex::new(None))
}

/// Read the recorded survivor.
///
/// A poisoned lock is RECOVERED, never fatal and never silent (AGENTS.md):
/// `PoisonError::into_inner()` still grants exclusive access, and the
/// recovery emits a structured event naming the lock and the operation, so a
/// poisoned cell is observable in the trace instead of silently changing
/// hands (#3570, S3).
pub(crate) fn survivor_of(cell: &SharedSurvivor) -> Option<String> {
    let guard = match cell.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            warn!(
                lock = "query_collapse_survivor",
                operation = "read",
                "survivor cell lock poisoned; recovered with PoisonError::into_inner (never fatal, never silent)"
            );
            poisoned.into_inner()
        },
    };
    guard.clone()
}

/// [`UrlQueuePort`] decorator over the real frontier that additionally
/// records the first query-collapse survivor canonical key (#3336).
///
/// Delegation is exact: accept/reject decisions, ordering and the rejected
/// counter all come from the inner queue untouched; the only new state is
/// the survivor cell, written at most once per run.
pub(crate) struct SurvivorTrackingQueue {
    inner: Arc<dyn UrlQueuePort>,
    policy: DedupQueryPolicy,
    survivor: SharedSurvivor,
}

impl SurvivorTrackingQueue {
    pub(crate) fn new(
        inner: Arc<dyn UrlQueuePort>,
        policy: DedupQueryPolicy,
        survivor: SharedSurvivor,
    ) -> Self {
        Self {
            inner,
            policy,
            survivor,
        }
    }

    /// Record the survivor carried by `collapse`, the ONE shared
    /// query-collapse criterion
    /// ([`query_collapse_key`](crate::domain::url_validation::query_collapse_key))
    /// evaluated once per push: the frontier and this decorator read the same
    /// function, so the summary and the debug line cannot disagree about what
    /// counts as a collapse.
    ///
    /// First-arrival semantics (see the module docs): the key is kept only
    /// while the slot is empty, so the winner is the first rejection to arrive
    /// — never a ranking of the racing keys.
    fn record(&self, collapse: Option<String>) {
        let Some(canonical) = collapse else {
            return;
        };
        let mut slot = match self.survivor.lock() {
            Ok(slot) => slot,
            Err(poisoned) => {
                warn!(
                    lock = "query_collapse_survivor",
                    operation = "write",
                    "survivor cell lock poisoned; recovered with PoisonError::into_inner (never fatal, never silent)"
                );
                poisoned.into_inner()
            },
        };
        if slot.is_none() {
            *slot = Some(canonical);
        }
    }
}

impl UrlQueuePort for SurvivorTrackingQueue {
    fn push_prioritized<'a>(
        &'a self,
        url: DiscoveredUrl,
        source: UrlSource,
    ) -> BoxFuture<'a, bool> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            // The ONE criterion, evaluated once per push: `None` for every
            // URL that cannot collapse (any policy but `drop`, or no query),
            // so the canonicalization is paid only by query-bearing URLs
            // under `drop` — and paid once, not again per rejection. The URL
            // moves into the inner queue with no per-push clone (S5); the
            // trade-off is one canonicalization for a query-bearing URL that
            // IS accepted (the first variant of its family), which the old
            // shape skipped while cloning every single push.
            let collapse = query_collapse_key(&url.url, self.policy);
            let accepted = inner.push_prioritized(url, source).await;
            if !accepted {
                self.record(collapse);
            }
            accepted
        })
    }

    fn snapshot_urls<'a>(&'a self) -> BoxFuture<'a, Vec<String>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move { inner.snapshot_urls().await })
    }

    fn snapshot_urls_bounded<'a>(&'a self, n: usize) -> BoxFuture<'a, Vec<String>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move { inner.snapshot_urls_bounded(n).await })
    }

    fn drain_all<'a>(&'a self) -> BoxFuture<'a, VecDeque<DiscoveredUrl>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move { inner.drain_all().await })
    }

    fn len<'a>(&'a self) -> BoxFuture<'a, usize> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move { inner.len().await })
    }

    fn is_empty<'a>(&'a self) -> BoxFuture<'a, bool> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move { inner.is_empty().await })
    }

    fn query_duplicates_rejected(&self) -> usize {
        self.inner.query_duplicates_rejected()
    }
}
