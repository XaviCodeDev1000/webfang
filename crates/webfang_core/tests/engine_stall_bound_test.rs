#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! RED for #3260: the engine's no-progress bound is SMALLER than the retry
//! ladder one legitimate page may run, so a page that is slow, retries, and
//! eventually SUCCEEDS makes the whole run fail as `crawl stalled`.
//!
//! The two numbers, at production defaults:
//!
//! - bound: `Engine::worker_wait_bound` = `2 * max(timeout_secs,
//!   delay_ms/1000) + SHUTDOWN_GRACE_SECS` = `2 * 30 + 10` = **70 s**;
//! - ladder: `WreqDownloader::fetch_inner` = 4 attempts, each capped by the
//!   TOTAL request timeout (`--timeout`, 30 s; `.connect_timeout()` is a
//!   sub-limit INSIDE it, so it does not add up) `+ backoff(1 + 2 + 4)`, i.e. a
//!   **127 s** ceiling — and **97 s** actually spent by the page below, which
//!   times out three times and is answered on the fourth and last attempt.
//!
//! 70 < 97 < 127: the page never outlives its own retry budget, yet the bound
//! gives up on it 27 s before the answer. That is the defect — a legitimate
//! slow endpoint reported as a wedge.
//!
//! # Why this runs on the real clock, at 10 s instead of 30 s
//!
//! `tokio::time::pause` is not available here: this crate's test build has no
//! tokio `test-util` feature, so `pause`/`advance`/`Builder::start_paused` are
//! compiled out ("the item is gated behind the `test-util` feature"). And it
//! would not help this scenario anyway — wiremock's `set_delay` runs on the
//! mock server's own thread and runtime, i.e. real time, and a paused clock
//! auto-advances on any park, including while awaiting real I/O.
//!
//! So the same shape is exercised at 1/3 scale: `timeout_secs = 10` gives
//! bound `2 * 10 + 10` = 30 s, and the page spends `3 * 10 + (1 + 2 + 4)` =
//! 37 s before its answer. The inequality scales with the ceiling — the margin
//! is `spend - bound` = `ceilings_spent * T + 7 - (2T + 10)` = `T - 3`, i.e.
//! 27 s at production's T = 30 and 7 s here — so the mechanism, the shape and
//! the sign are production's, and the wall clock stays ~30 s instead of ~97 s.

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::time::timeout;
use url::Url;
use webfang_core::application::{crawl_site_with_options, EngineOptions};
use webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV;
use webfang_core::domain::{CorrelationId, CrawlerConfig, JsStrategy};
use webfang_core::infrastructure::downloader::fetch_router::DefaultDownloaderFactory;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

/// Per-attempt request ceiling (`--timeout`): the engine's bound doubles it.
const REQUEST_TIMEOUT_SECS: u64 = 10;
/// Retries after the first attempt — the production default, kept as-is.
const MAX_RETRIES: u32 = 3;
/// Production backoff defaults: base 1000 ms doubling, capped at 10 000 ms, so
/// the ladder waits 1 + 2 + 4 s between its attempts.
const BACKOFF_BASE_MS: u64 = 1_000;
const BACKOFF_MAX_MS: u64 = 10_000;
/// Backoff total for the three retries of this ladder (`1 + 2 + 4`).
const BACKOFF_TOTAL_SECS: u64 = 7;
/// How long the mock holds the answer that the client must give up on. Only
/// has to outlive the 10 s ceiling; 30 s keeps a 3x margin under load.
const SLOW_RESPONSE: Duration = Duration::from_secs(30);

/// The bound `Engine::worker_wait_bound` derives for this configuration:
/// `2 * max(timeout_secs, delay_ms/1000) + SHUTDOWN_GRACE_SECS` (10 s).
const ENGINE_WAIT_BOUND: Duration = Duration::from_secs(2 * REQUEST_TIMEOUT_SECS + 10);
/// What the page actually spends before its answer: every attempt but the last
/// burns its full ceiling, the last one is answered at once.
const LADDER_SPEND: Duration =
    Duration::from_secs(MAX_RETRIES as u64 * REQUEST_TIMEOUT_SECS + BACKOFF_TOTAL_SECS);

/// Hang guard only — never the discriminator: today's tree fails at the bound
/// (~30 s) and a fixed tree succeeds after `LADDER_SPEND` (~37 s), so the guard
/// sits far above both.
const HANG_GUARD: Duration = Duration::from_secs(120);

/// The endpoint from the issue: slow — it holds the answer past the attempt
/// ceiling — on every attempt but the ladder's last, which it answers at once.
/// Nothing exotic: an endpoint that fails and then answers, well inside the
/// 4-attempt / 127 s budget it is allowed to use.
struct SlowThenAnswers {
    attempts: Arc<AtomicUsize>,
}

impl Respond for SlowThenAnswers {
    fn respond(&self, _request: &Request) -> ResponseTemplate {
        let attempt = self.attempts.fetch_add(1, Ordering::SeqCst);
        if attempt < MAX_RETRIES as usize {
            // Slower than the per-attempt ceiling: the client gives up at 10 s,
            // exactly as it would against a hanging endpoint in production.
            return ResponseTemplate::new(200)
                .set_body_string("<html><body><h1>too slow</h1></body></html>")
                .set_delay(SLOW_RESPONSE);
        }
        ResponseTemplate::new(200).set_body_string("<html><body><h1>finally</h1></body></html>")
    }
}

/// #3260: one crawl over one page that times out on every attempt but the
/// ladder's last, which answers — the run must be COLLECTED (`Ok`,
/// `total_pages == 1`), never failed as a stall.
///
/// Today the engine's wait bound (30 s here, 70 s at production defaults) is
/// shorter than the 37 s of ladder the page legitimately spends, so the run
/// fails with `crawl stalled: a worker exceeded the 30s wait bound` while the
/// single in-flight worker is still inside its own retry budget.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via DefaultDownloaderFactory) not supported by Miri: TLS_method"
)]
async fn page_that_times_out_past_the_wait_bound_then_answers_is_not_a_stall() {
    // Entry-guard allowance (F-06 + F-32, #1217): the engine fetches a
    // wiremock loopback literal through the production router.
    let _entry_guard = webfang_test_utils::EnvGuard::with(&[(DISABLE_ENTRY_GUARD_ENV, "1")]);
    let server = MockServer::start().await;
    let attempts = Arc::new(AtomicUsize::new(0));
    Mock::given(method("GET"))
        .respond_with(SlowThenAnswers {
            attempts: Arc::clone(&attempts),
        })
        .mount(&server)
        .await;

    // Fixture invariant: the ladder this page runs must outlive the bound the
    // engine measures it with, or the test proves nothing.
    assert!(
        LADDER_SPEND > ENGINE_WAIT_BOUND,
        "fixture invariant: the page spends {LADDER_SPEND:?}, which must outlive the \
         engine's {ENGINE_WAIT_BOUND:?} wait bound"
    );

    let seed: Url = format!("{}/slow-but-alive", server.uri())
        .parse()
        .expect("valid seed URL");
    let config = CrawlerConfig::builder(seed)
        .max_depth(0)
        .max_pages(1)
        // Exactly ONE worker in flight for the whole run: the one page whose
        // wait the engine times — never "one of them".
        .concurrency(NonZeroUsize::new(1).expect("1 is non-zero"))
        .timeout_secs(REQUEST_TIMEOUT_SECS)
        .delay_ms(0)
        .ignore_robots(true)
        .build();
    let options = EngineOptions {
        js_strategy: JsStrategy::Static,
        ignore_robots: true,
        // Without the factory the engine builds no router and falls back to the
        // static `fetch_url` path, whose retry ladder is a different one.
        downloader_factory: Some(Arc::new(DefaultDownloaderFactory)),
        max_retries: MAX_RETRIES,
        backoff_base_ms: BACKOFF_BASE_MS,
        backoff_max_ms: BACKOFF_MAX_MS,
        ..Default::default()
    };

    let started = std::time::Instant::now();
    let outcome = timeout(
        HANG_GUARD,
        crawl_site_with_options(config, options, &CorrelationId::new()),
    )
    .await
    .expect("the run must end inside the retry ladder, not hang");
    let elapsed = started.elapsed();

    let result = match outcome {
        Ok(result) => result,
        Err(err) => panic!(
            "a page that times out {} times over {LADDER_SPEND:?} and then answers must be \
             collected, not failed as a stall ({elapsed:?} into the run, {} requests dispatched); \
             got: {err}",
            MAX_RETRIES,
            attempts.load(Ordering::SeqCst)
        ),
    };

    assert_eq!(
        result.total_pages, 1,
        "the page that timed out and then answered must be collected, got {}",
        result.total_pages
    );
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        MAX_RETRIES as usize + 1,
        "the page must have used its whole ladder of {} attempts before answering",
        MAX_RETRIES + 1
    );
}
