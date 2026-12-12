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

use tokio_util::sync::CancellationToken;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::application::crawler::origin_floor::PerOriginFloor;
use crate::application::crawler::ports::{FetchOutcome, PageFetcher, ProductionPageFetcher};
use crate::domain::{CrawlError, CrawlerConfig};
use crate::infrastructure::downloader::wreq_downloader::WreqDownloader;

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

// ── #3467: a cancellation inside the ladder's backoff is not a spend ──
//
// Cancelling while the downloader waits out a 429/transport backoff must
// neither teach the shared floor nor spend a `transient_attempts` count:
// the wait was abandoned by the operator, the server's instruction was
// never waited out, and the attempt never concluded. The teach half is
// observable here (the next worker's dial instant); the spend half keys
// on the returned error being exactly `CrawlError::Cancelled` — the
// variant `Engine::record_completion` excludes — pinned directly in
// `engine::tests_checkpoint_settled::cancelled_completion_does_not_spend_a_transient_attempt`.

/// A real downloader behind the production fetcher adapter: the same
/// shape `build_fetch_router` wires, with the test's cancel token on the
/// ladder.
fn real_fetcher(
    timeout_secs: u64,
    max_retries: u32,
    backoff_base_ms: u64,
    backoff_max_ms: u64,
    cancel: CancellationToken,
) -> Arc<ProductionPageFetcher> {
    let downloader = WreqDownloader::new(
        timeout_secs,
        5,
        wreq_util::Profile::Chrome145,
        None,
        Vec::new(),
        None,
        None,
        max_retries,
        backoff_base_ms,
        backoff_max_ms,
        crate::domain::downloader_factory::DEFAULT_MAX_PAGE_BYTES,
    )
    .expect("the fixture downloader builds")
    .with_cancel_token(cancel);
    Arc::new(ProductionPageFetcher {
        router: Some(Arc::new(downloader)),
        fallback: crate::application::container::build_static_fetcher(),
    })
}

/// Poll until the mock has journalled `n` arrivals, bounded so a fetch
/// that never dials fails instead of hanging the test.
async fn until_arrivals(server: &MockServer, n: usize) {
    for _ in 0..500 {
        let seen = server
            .received_requests()
            .await
            .expect("the fixture journals arrivals")
            .len();
        if seen >= n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the fetch never reached the mock");
}

/// The second-worker half of a #3467 row: a fresh worker on the same
/// origin must dial promptly — under 2 s, far below the 5 s / 2 s waits
/// a taught gate would impose — proving the cancelled wait taught the
/// shared floor nothing.
async fn assert_second_worker_dials_promptly(
    collector_collector: Arc<dyn crate::application::crawler::ports::CrawlResultCollector>,
    floor: PerOriginFloor,
    origin_base: &str,
    returned_at: Instant,
) {
    let dials = Arc::new(Mutex::new(Vec::new()));
    let ctx = TestCtxBuilder::new(collector_collector)
        .fetcher(Arc::new(TeachScriptedFetcher {
            dials: Arc::clone(&dials),
        }))
        .origin_floor(floor)
        .build();
    run_crawl_task(ctx, test_url(&format!("{origin_base}/second"), 0))
        .await
        .expect("the second worker recovers once it dials");
    let dials = dials
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(dials.len(), 1, "one dial from the second worker: {dials:?}");
    assert!(
        dials[0] < returned_at + Duration::from_millis(2_000),
        "the second worker dialled {:?} after the cancelled wait — a taught \
         gate would hold it for the honored wait: cancelling inside backoff \
         must teach the shared floor nothing (#3467)",
        dials[0] - returned_at
    );
}

/// Runs the first worker against `server`, cancels it once the mock has
/// journalled one arrival, and pins the shared #3467 verdict: the task
/// concludes `CrawlError::Cancelled` (the variant that spends and teaches
/// nothing) and no attempt follows the cancelled wait. Returns the
/// instant the cancelled task came back, for the prompt-second-dial half.
async fn run_cancelled_first_worker(
    server: &MockServer,
    ctx: Arc<CrawlTaskCtx>,
    cancel: CancellationToken,
    verdict: &str,
) -> Instant {
    let first_url = format!("{}/first", server.uri());
    let task = tokio::spawn(run_crawl_task(Arc::clone(&ctx), test_url(&first_url, 0)));
    until_arrivals(server, 1).await;
    cancel.cancel();
    let result = task.await.expect("the cancelled worker joins");
    let returned_at = Instant::now();
    assert!(
        matches!(result, Err(CrawlError::Cancelled)),
        "a cancelled {verdict} must conclude Cancelled — got {result:?} (#3467)"
    );
    assert_eq!(
        server
            .received_requests()
            .await
            .expect("the fixture journals arrivals")
            .len(),
        1,
        "no attempt may follow a cancelled wait"
    );
    returned_at
}

/// #3467: cancelling during the 429 backoff concludes as
/// `CrawlError::Cancelled` (never the Http 429 a real expiry returns),
/// dials no second attempt, teaches the floor nothing — and, being the
/// variant the engine excludes, spends no transient attempt.
#[tokio::test]
async fn cancel_during_429_backoff_does_not_teach_or_spend_attempt() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "60"))
        .mount(&server)
        .await;
    let (collector, _sent) = mock_collector();
    let floor = PerOriginFloor::with_capacity(1, 8);
    let cancel = CancellationToken::new();
    // Honored wait after the clamp: min(backoff_max 5000, ceiling 10_000).
    let ctx = TestCtxBuilder::new(Arc::clone(&collector))
        .fetcher(real_fetcher(10, 3, 1000, 5000, cancel.clone()))
        .origin_floor(floor.clone())
        .cancel_token(cancel.clone())
        .build();
    let returned_at = run_cancelled_first_worker(
        &server,
        ctx,
        cancel,
        "429 backoff — the variant that teaches nothing and spends nothing",
    )
    .await;
    assert_second_worker_dials_promptly(collector, floor, &server.uri(), returned_at).await;
}

/// #3467 transport equivalent: cancelling during a transport backoff
/// concludes as `CrawlError::Cancelled` (never the Timeout a real
/// expiry returns), dials no second attempt, and teaches nothing.
#[tokio::test]
async fn cancel_during_transport_backoff_does_not_teach_or_spend_attempt() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("late")
                .set_delay(Duration::from_millis(1500)),
        )
        .mount(&server)
        .await;
    let (collector, _sent) = mock_collector();
    let floor = PerOriginFloor::with_capacity(1, 8);
    let cancel = CancellationToken::new();
    // 1 s request timeout trips on the 1.5 s delay; the 2 s backoff that
    // follows is the wait the cancellation must cut.
    let ctx = TestCtxBuilder::new(Arc::clone(&collector))
        .fetcher(real_fetcher(1, 3, 2000, 2000, cancel.clone()))
        .origin_floor(floor.clone())
        .cancel_token(cancel.clone())
        .build();
    let returned_at = run_cancelled_first_worker(
        &server,
        ctx,
        cancel,
        "transport backoff — not the Timeout a real expiry returns",
    )
    .await;
    // A transport failure carries no honored signal, so nothing may be
    // taught either way; the prompt second dial also proves the 2 s
    // backoff was abandoned, not slept into the floor.
    assert_second_worker_dials_promptly(collector, floor, &server.uri(), returned_at).await;
}
