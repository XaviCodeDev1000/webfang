//! Results Channel — mpsc-based results collector for URLs
//!
//! Replaces `Arc<Mutex<Vec<T>>>` with tokio mpsc channel for lock-free,
//! backpressure-protected URL collection in high-concurrency crawlers.
//!
//! # Architecture
//!
//! ```text
//! Worker Task 1 ──► channel(256) ──┐
//! Worker Task 2 ──►             ├──► Receiver Worker (tokio::spawn)
//! Worker N ──►                  │         │ owns Vec<DiscoveredUrl>
//!                                     │         ▼
//!                                     │    returns Vec on drop(tx)
//!                                     └────────────────────────────
//! ```
//!
//! # Benefits
//!
//! - **Zero Lock Contention**: No Mutex in hot path
//! - **Natural Backpressure**: bounded channel + await on send()
//! - **Deterministic Shutdown**: the channel closes when every tx dies

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::{debug, error, info, Instrument};

use crate::domain::{CrawlError, DiscoveredUrl};

/// Messages for the results channel (discovered URLs)
///
/// We use DiscoveredUrl because that is what the crawler collects.
#[derive(Debug, Clone)]
pub(crate) enum CrawlMessage {
    /// Successfully scraped URL
    Success(DiscoveredUrl),
}

impl CrawlMessage {
    /// Create a success message
    pub fn success(url: DiscoveredUrl) -> Self {
        Self::Success(url)
    }
}

/// Results Collector with an mpsc channel for DiscoveredUrl
///
/// This struct is THIN: it only provides the transmitter and atomic access.
/// The worker (tokio::spawn) is the sole owner of the results Vec.
///
/// # Usage
///
/// ```compile_fail
/// let collector = ResultsCollector::new(512, Some(1000));
///
/// // In each worker:
/// collector.send(CrawlMessage::success(url)).await;
///
/// // At the end:
/// let results = collector.collect().await.expect("collector must drain");
/// ```
pub struct ResultsCollector {
    /// Sender for producing messages (cloned for each worker)
    tx: mpsc::Sender<CrawlMessage>,
    /// Atomic counter to check max_pages without a lock
    counter: Arc<AtomicUsize>,
    /// Pages the worker actually collected. `counter` counts what was handed to
    /// the channel; this one counts what the worker turned into a page, so a
    /// panic reports real loss instead of hand-off (#3163).
    collected: Arc<AtomicUsize>,
    /// Worker handle to await termination
    handle: Option<JoinHandle<Vec<DiscoveredUrl>>>,
}

impl Clone for ResultsCollector {
    fn clone(&self) -> Self {
        Self {
            tx: self.tx.clone(),
            counter: Arc::clone(&self.counter),
            collected: Arc::clone(&self.collected),
            handle: None, // Only the original can collect
        }
    }
}

impl ResultsCollector {
    /// Create a new collector with the specified capacity
    ///
    /// # Arguments
    ///
    /// * `capacity` - Channel buffer size (backpressure).
    /// * `max_capacity` - Pre-allocation for the internal Vec
    pub fn new(capacity: usize, max_capacity: Option<usize>) -> Self {
        // tokio mpsc panics on a zero buffer (#780); the CLI parser rejects
        // --max-pages 0, but programmatic / config-file paths still need a
        // backstop. Clamp to 1: identical semantics for the crawl (backpressure
        // channel of 1 slot, no silent loss).
        let capacity = capacity.max(1);
        let (tx, mut rx) = mpsc::channel(capacity);
        let counter = Arc::new(AtomicUsize::new(0));
        // The worker's own tally: pages it actually collected, which is what a
        // panic destroys. `counter` above is a hand-off tally used by
        // `is_full`, so the two differ whenever the channel holds URLs the
        // worker never turned into a page (#3163).
        let collected = Arc::new(AtomicUsize::new(0));
        let vec_capacity = max_capacity.unwrap_or(capacity);

        // Dedicated worker that owns the receiver and the final Vec
        let collected_in_worker = Arc::clone(&collected);
        // Supervised: the JoinHandle is stored in `ResultsCollector.handle`
        // and joined in `collect()`, which returns the collected results.
        #[allow(clippy::disallowed_methods)]
        let handle = tokio::spawn(
            async move {
                let mut results = Vec::with_capacity(vec_capacity);

                // The loop ends when rx closes (every tx dead)
                while let Some(CrawlMessage::Success(url)) = rx.recv().await {
                    debug!("Collected: {}", url.url);
                    results.push(url);
                    collected_in_worker.fetch_add(1, Ordering::Relaxed);
                }

                info!("Collector finished: {} URLs", results.len());
                results
            }
            .in_current_span(),
        );

        Self {
            tx,
            counter,
            collected,
            handle: Some(handle),
        }
    }

    /// Simple version with default capacity
    pub fn with_capacity(capacity: usize) -> Self {
        Self::new(capacity, None)
    }

    /// Check whether max_pages was reached (lock-free)
    ///
    /// Uses AtomicUsize for an O(1) non-blocking check.
    #[inline]
    pub fn is_full(&self, max_pages: usize) -> bool {
        self.counter.load(Ordering::Relaxed) >= max_pages
    }

    /// Get the current number of results
    #[inline]
    pub fn len(&self) -> usize {
        self.counter.load(Ordering::Relaxed)
    }

    /// Check whether the collector is empty
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Send a result (with implicit backpressure)
    ///
    /// If the channel is full, this call will await.
    pub(crate) async fn send(
        &self,
        msg: CrawlMessage,
    ) -> Result<(), Box<mpsc::error::SendError<CrawlMessage>>> {
        self.tx.send(msg).await.map_err(Box::new)?;
        // Counted only once the channel ACCEPTED the message, so `len`/`is_full`
        // track what the worker was actually handed. Counting the attempt first
        // inflated `handed` by every send a closed channel refused, and that
        // inflated `never_collected` by URLs the worker was never given
        // (#3163).
        self.counter.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Test-only seam: a collector whose worker panics (#3163).
    ///
    /// No crawl input can make the real worker panic, which is why the loss
    /// path stayed unreachable AND silent: such a panic takes every
    /// already-collected page down with the worker. This seam makes that state
    /// reachable from a test instead: `after_pages` messages are collected,
    /// then the worker panics while still holding them.
    #[cfg(test)]
    pub(crate) fn with_panicking_worker(capacity: usize, after_pages: usize) -> Self {
        let (tx, mut rx) = mpsc::channel(capacity.max(1));
        let counter = Arc::new(AtomicUsize::new(0));
        let collected = Arc::new(AtomicUsize::new(0));
        let collected_in_worker = Arc::clone(&collected);
        // Supervised by the collector itself: `collect()` awaits this handle.
        #[allow(clippy::disallowed_methods)]
        let handle = tokio::spawn(async move {
            let mut results = Vec::new();
            while results.len() < after_pages {
                match rx.recv().await {
                    Some(CrawlMessage::Success(url)) => {
                        results.push(url);
                        collected_in_worker.fetch_add(1, Ordering::Relaxed);
                    },
                    None => break,
                }
            }
            panic!("injected collector worker panic (#3163)");
        });
        Self {
            tx,
            counter,
            collected,
            handle: Some(handle),
        }
    }

    /// Drain the collector and return every page it collected.
    ///
    /// IMPORTANT: Must be called ONLY ONCE when the crawl finishes.
    ///
    /// # Errors
    ///
    /// Returns [`CrawlError::Internal`] when the worker task panicked. The
    /// worker is the sole owner of the collected pages, so its panic destroys
    /// them: answering `Vec::new()` here reported a clean crawl that collected
    /// nothing while `error_count` stayed at zero — the pages were lost, not
    /// absent (#3163). The count of URLs handed to the collector travels with
    /// the error so the loss is quantified instead of merely admitted.
    pub async fn collect(mut self) -> Result<Vec<DiscoveredUrl>, CrawlError> {
        // Close the channel — the worker will receive None and terminate
        drop(self.tx);

        // A clone carries no handle: nothing was ever collected through it.
        let Some(handle) = self.handle.take() else {
            return Ok(Vec::new());
        };
        match handle.await {
            Ok(results) => Ok(results),
            Err(e) => {
                // Two different numbers, deliberately not merged: pages the
                // worker had already collected — the real losses — and URLs it
                // was handed but never turned into a page. Reporting the
                // hand-off count as lost pages was the defect (#3163).
                let collected = self.collected.load(Ordering::Relaxed);
                let handed = self.counter.load(Ordering::Relaxed);
                let never_collected = handed.saturating_sub(collected);
                error!(
                    error = %e,
                    collected,
                    never_collected,
                    "results collector worker panicked"
                );
                Err(CrawlError::Internal(format!(
                    "results collector worker panicked: {e} — the worker had collected {collected} page(s) and they were lost with it; {never_collected} more URL(s) were accepted but never collected"
                )))
            },
        }
    }
}

impl Default for ResultsCollector {
    fn default() -> Self {
        Self::new(256, None)
    }
}

/// Adapter for compatibility with existing code
///
/// Simpler wrapper if you only need to send URLs.
pub struct ResultsAdapter {
    collector: ResultsCollector,
}

impl ResultsAdapter {
    /// Check the limit
    pub fn is_full(&self, max_pages: usize) -> bool {
        self.collector.is_full(max_pages)
    }

    /// Obtener count
    pub fn len(&self) -> usize {
        self.collector.len()
    }

    /// Check whether it is empty
    pub fn is_empty(&self) -> bool {
        self.collector.len() == 0
    }
}

#[cfg(test)]
mod tests {
    // Test-only module: the `.unwrap()`/`.expect()` calls below operate on test fixtures.
    use super::*;
    use url::Url;

    fn make_url(url: &str) -> DiscoveredUrl {
        let u = Url::parse(url).unwrap();
        let parent = Url::parse("https://example.com/").unwrap();
        DiscoveredUrl::html(u, 0, parent)
    }

    // =========================================================================
    // Basic functionality
    // =========================================================================

    #[tokio::test]
    async fn test_collector_basic() {
        let collector = ResultsCollector::new(100, Some(200));

        collector
            .send(CrawlMessage::success(make_url("https://a.com")))
            .await
            .unwrap();
        collector
            .send(CrawlMessage::success(make_url("https://b.com")))
            .await
            .unwrap();

        assert_eq!(collector.len(), 2);

        let results = collector.collect().await.expect("collector must drain");
        assert_eq!(results.len(), 2);
    }

    #[tokio::test]
    async fn test_collector_is_full() {
        let collector = ResultsCollector::new(100, None);

        for i in 0..5 {
            collector
                .send(CrawlMessage::success(make_url(&format!("https://{i}.com"))))
                .await
                .unwrap();
        }

        assert!(collector.is_full(3));
        assert!(!collector.is_full(10));
    }

    #[tokio::test]
    async fn test_collector_concurrent() {
        use tokio::task::JoinSet;

        let collector = ResultsCollector::new(100, None);
        let mut set = JoinSet::new();

        for i in 0..10 {
            let collector = collector.clone();
            set.spawn(async move {
                for j in 0..5 {
                    let url = make_url(&format!("https://worker{i}-{j}.com"));
                    collector.send(CrawlMessage::success(url)).await.ok();
                }
            });
        }

        while set.join_next().await.is_some() {}

        assert_eq!(collector.len(), 50);

        let results = collector.collect().await.expect("collector must drain");
        assert_eq!(results.len(), 50);
    }

    // =========================================================================
    // Delivery and lifecycle tests
    // =========================================================================

    #[tokio::test]
    async fn test_send_before_collect_delivers_message() {
        // Create collector, send a message, then collect (which drops tx).
        // After collect, the internal worker finishes. We verify the worker
        // received the message by checking the collected results.
        let collector = ResultsCollector::new(100, None);

        collector
            .send(CrawlMessage::success(make_url(
                "https://before-collect.com",
            )))
            .await
            .unwrap();

        let results = collector.collect().await.expect("collector must drain");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].url.as_str(), "https://before-collect.com/");
    }

    #[tokio::test]
    async fn test_collector_empty_by_default() {
        let collector = ResultsCollector::new(100, None);
        assert!(collector.is_empty());
        assert_eq!(collector.len(), 0);
        assert!(!collector.is_full(1));
    }

    #[tokio::test]
    async fn test_collector_clone_does_not_share_handle() {
        let collector = ResultsCollector::new(100, None);
        let clone = collector.clone();

        // Both can send
        clone
            .send(CrawlMessage::success(make_url("https://clone.com")))
            .await
            .unwrap();
        drop(clone); // Drop clone's tx so channel can close

        // Original can collect
        let results = collector.collect().await.expect("collector must drain");
        assert_eq!(results.len(), 1);
    }

    // =========================================================================
    // Loss quantification (#3163)
    // =========================================================================

    /// The failure must say HOW MUCH the worker actually lost.
    ///
    /// An error that only admitted "the worker panicked" left the operator
    /// unable to tell an empty crawl from one that lost everything it had
    /// collected (#3163). The number that matters is the worker's own tally of
    /// pages, not the count of URLs handed to the channel.
    #[tokio::test]
    async fn issue_3163_panicking_collector_quantifies_the_urls_it_lost() {
        let collector = ResultsCollector::with_panicking_worker(8, 2);
        let first = make_url("https://lost-a.com");
        let second = make_url("https://lost-b.com");
        collector.send(CrawlMessage::success(first)).await.unwrap();
        collector.send(CrawlMessage::success(second)).await.unwrap();

        let error = collector
            .collect()
            .await
            .expect_err("a panicked worker must not report an empty success");
        let msg = error.to_string();
        assert!(
            msg.contains("collected 2 page(s)"),
            "the failure must quantify what the worker lost, got: {msg}"
        );
        assert!(
            msg.contains("0 more URL(s) were accepted but never collected"),
            "every handed URL was also collected here, so nothing is pending, got: {msg}"
        );
    }

    /// The reported loss is the WORKER's tally, not the hand-off count.
    ///
    /// Five URLs are handed over, the worker turns two of them into pages and
    /// then dies: two pages are lost and three URLs were never collected.
    /// Reporting the hand-off count (five) as lost pages overstates the real
    /// loss — that conflation is what made the number misleading (#3163).
    #[tokio::test]
    async fn issue_3163_collector_reports_worker_losses_not_hand_off() {
        let collector = ResultsCollector::with_panicking_worker(8, 2);
        for i in 0..5 {
            collector
                .send(CrawlMessage::success(make_url(&format!(
                    "https://lost-{i}.com"
                ))))
                .await
                .unwrap();
        }

        let error = collector
            .collect()
            .await
            .expect_err("a panicked worker must not report an empty success");
        let msg = error.to_string();
        assert!(
            msg.contains("collected 2 page(s)"),
            "the loss must be the worker's two pages, not the five handed over, got: {msg}"
        );
        assert!(
            msg.contains("3 more URL(s) were accepted but never collected"),
            "the three uncollected URLs must be reported apart from the loss, got: {msg}"
        );
    }
}
