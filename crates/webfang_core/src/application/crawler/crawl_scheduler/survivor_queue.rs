//! First-survivor tracking for the discovery queue (#3336).
//!
//! The frontier already counts rejected query duplicates and logs each
//! collapse (dropped URL, surviving canonical key) at `debug!`. The crawl
//! summary is emitted at `info!` and carried only the count, so an operator
//! reading the summary line could not tell WHICH key a dropped query variant
//! collapsed into. This decorator sits on the [`UrlQueuePort`] the scheduler
//! hands to seed, sitemap and per-page tasks, delegates every operation to
//! the real frontier unchanged, and records the canonical key of the FIRST
//! rejected query duplicate — the same collapse criteria the frontier's own
//! report uses (`Drop` policy, query-bearing URL, canonical form differs).
//! The engine summary reads the cell once at the end of the run.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;

use crate::domain::crawler_port::{UrlQueuePort, UrlSource};
use crate::domain::url_validation::{dedup_key, DedupQueryPolicy};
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
/// `PoisonError::into_inner()` still grants exclusive access.
pub(crate) fn survivor_of(cell: &SharedSurvivor) -> Option<String> {
    cell.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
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

    /// Record `url`'s canonical key as the survivor when `url` is a
    /// query-bearing duplicate the `drop` identity removed the query from —
    /// the frontier report's collapse criteria, reused so the summary and
    /// the debug line can never disagree about what counts as a collapse.
    fn record(&self, url: &DiscoveredUrl) {
        if self.policy != DedupQueryPolicy::Drop || url.url.query().is_none() {
            return;
        }
        let raw = url.url.as_str();
        let canonical = dedup_key(raw, DedupQueryPolicy::Drop);
        if raw == canonical {
            return;
        }
        let mut slot = self
            .survivor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
            let accepted = inner.push_prioritized(url.clone(), source).await;
            if !accepted {
                self.record(&url);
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
