//! #3312 — a 429 teaches the shared per-origin floor; the next worker waits.
//!
//! Own file beside `crawl_task_fetch_tests` (the 500-line ratchet): same
//! harness, same floor, the concurrency-shaped acceptance test.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::tests_support::*;
use super::*;

use crate::application::crawler::origin_floor::PerOriginFloor;
use crate::application::crawler::ports::{FetchOutcome, PageFetcher};
use crate::domain::{CrawlError, CrawlerConfig};

/// Scripts by path: `/first` answers 429 with `Retry-After: 40` (ms via the
/// honored field the error carries), everything else succeeds. Records the
/// instant of every dial so the test can order them.
struct TeachScriptedFetcher {
    dials: Arc<Mutex<Vec<Instant>>>,
}

impl PageFetcher for TeachScriptedFetcher {
    fn fetch_page<'a>(
        &'a self,
        url: &'a Url,
        _config: &'a CrawlerConfig,
    ) -> Pin<Box<dyn Future<Output = Result<FetchOutcome, CrawlError>> + Send + 'a>> {
        self.dials
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Instant::now());
        let is_first = url.path().ends_with("/first");
        let final_url = url.clone();
        Box::pin(async move {
            if is_first {
                // The production shape: `ProductionPageFetcher` maps the
                // downloader's error through `From<DownloadError>`, which
                // wraps it as `CrawlError::Download` — never a bare `Http`.
                Err(CrawlError::Download(Box::new(
                    crate::domain::downloader_port::DownloadError::Http {
                        status: 429,
                        message: "HTTP 429".to_string(),
                        retry_after_ms: Some(40),
                    },
                )))
            } else {
                Ok(FetchOutcome {
                    body: "<html></html>".to_string(),
                    final_url,
                    cookies: Vec::new(),
                    status: 200,
                })
            }
        })
    }
}

/// #3312 S2: two workers, one host, one 429 — the second worker waits out
/// the taught `not_before` instead of firing alongside the first.
#[tokio::test]
async fn a_429_teaches_the_shared_floor_so_the_second_worker_waits() {
    let (collector, _sent) = mock_collector();
    let dials = Arc::new(Mutex::new(Vec::new()));
    // 1 ms period: the governor quota must never be the reason the second
    // worker waits — only the taught gate may pace it.
    let floor = PerOriginFloor::with_capacity(1, 8);
    let ctx = TestCtxBuilder::new(collector)
        .fetcher(Arc::new(TeachScriptedFetcher {
            dials: Arc::clone(&dials),
        }))
        .origin_floor(floor)
        .build();

    let first = run_crawl_task(Arc::clone(&ctx), test_url("https://example.com/first", 0)).await;
    assert!(first.is_err(), "the 429 page fails: {first:?}");
    // Upper bound on the teach instant: teaching happens inside the first
    // task, before it returns.
    let taught_at = Instant::now();

    run_crawl_task(ctx, test_url("https://example.com/second", 0))
        .await
        .expect("the second worker recovers once the gate opens");

    let dials = dials
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(dials.len(), 2, "one dial per worker: {dials:?}");
    let second_dial = dials[1];
    assert!(
        second_dial >= taught_at + Duration::from_millis(40) - Duration::from_millis(5),
        "the second worker dialled {:?} after the 429 — before the taught \
         not-before (40 ms honored ask): the 429 taught the shared floor \
         nothing (#3312)",
        second_dial - taught_at
    );
    // Upper bound (R3-001): the gate imposes approximately the taught
    // wait — 40 ms honored + <1000 ms jitter, plus scheduling slack —
    // never the 10 s cap a broken gate would wait out.
    assert!(
        second_dial < taught_at + Duration::from_millis(40 + 999 + 500),
        "the second worker dialled {:?} after the 429 — past the taught wait \
         plus maximum jitter and slack: the gate must impose approximately \
         the taught wait, not the cap (#3312)",
        second_dial - taught_at
    );
}
