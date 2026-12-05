#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! RED for #3260: the engine's no-progress bound must never be smaller than the
//! retry ladder one legitimate page may run, or a page that is slow, retries,
//! and eventually SUCCEEDS fails the whole run as `crawl stalled`.
//!
//! # The numbers, as they stand after #3293
//!
//! - bound: `Engine::worker_wait_bound` = `ladder_ceiling + delay + margin`,
//!   with `ladder_ceiling` = `(1 + max_retries + UA_ROTATION_ATTEMPTS) *
//!   timeout_secs + worst_case_wait_sum`: `5 * 30 s + 3 * 10 s + 1 s` =
//!   **181 s** at production defaults — FIVE request ceilings (four attempts
//!   plus the 403 UA rotation) plus three waits. The `delay` term is
//!   `delay_ms / 1000`, zero both at the 500 ms default and in this fixture,
//!   which sets `delay_ms(0)`;
//! - ladder: `WreqDownloader::fetch_inner` = `1 + max_retries` = 4 attempts, plus
//!   the one 403 UA-rotation request the bound charges, each capped by the
//!   TOTAL request timeout (`--timeout`, 30 s; `.connect_timeout()` is a
//!   sub-limit INSIDE it, so it does not add up) plus the waits between them.
//!   Each wait is now `max(step, Retry-After ceiling)` (#3293), not the
//!   exponential step alone.
//!
//! # What #3260 measured, and why the fixture still uses this shape
//!
//! At the time, the bound was `2 * max(timeout_secs, delay_ms/1000) + 10` =
//! **70 s** against a **127 s** ladder, so a page that timed out three times and
//! was answered on the fourth (97 s of legitimate spending) was declared a wedge
//! 27 s before its answer. Both numbers have moved since (#3266 gave the bound
//! the ladder's own arithmetic, #3293 added the header's allowance), and the
//! property this file exists for is unchanged and asserted below: the bound is
//! STRICTLY GREATER than the ladder the fixture declares.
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
//! So the same shape is exercised with `timeout_secs` at a third of production:
//! `timeout_secs = 10` gives `5 * 10 + 3 * 10 + 1` = 81 s of bound, and the page
//! spends `3 * 10 + (1 + 2 + 4)` = 37 s before its answer (it is answered with a
//! slow 200, never a 429, so it sleeps the exponential steps). The mechanism, the
//! shape and the sign are production's, and the wall clock stays ~37 s instead
//! of ~97 s.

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
/// the ladder's exponential waits are 1 + 2 + 4 s between its attempts.
const BACKOFF_BASE_MS: u64 = 1_000;
const BACKOFF_MAX_MS: u64 = 10_000;
/// Backoff total for the three retries of this fixture (`1 + 2 + 4`): the page
/// below is answered with a SLOW 200, never a 429, so it sleeps the exponential
/// steps and not the header's ceiling.
const BACKOFF_TOTAL_SECS: u64 = 7;
/// The scraping stack's ceiling for a server-requested `Retry-After` (#3293),
/// duplicated on purpose: `RetryBudget::retry_after_ceiling_ms` is `pub(crate)`
/// and this integration test compiles as its own crate. The value is pinned by
/// `domain::site`'s own unit test; here it only feeds the bound arithmetic.
const SCRAPING_CEILING_MS: u64 = 10_000;
/// `LADDER_BOUNDARY_MARGIN` in `engine.rs`: the slack between a deadline firing
/// and the worker observing it, added by `Engine::worker_wait_bound`.
const ENGINE_WAIT_MARGIN_SECS: u64 = 1;
/// The 403 UA-rotation request `WreqDownloader::fetch_inner` sends at
/// `attempt == 0` when the UA is not pinned. It consumes the attempt instead of
/// `continue`-ing the loop, so a page issues `1 + max_retries + 1` requests and
/// the bound must charge all of them (#3293 review finding).
const UA_ROTATION_ATTEMPTS: u32 = 1;
/// How long the mock holds the answer that the client must give up on. Only
/// has to outlive the 10 s ceiling; 30 s keeps a 3x margin under load.
const SLOW_RESPONSE: Duration = Duration::from_secs(30);

/// The longest ONE retry may sleep, at `attempt` (0-based): the exponential step
/// or a server-dictated delay cut at [`SCRAPING_CEILING_MS`], whichever is
/// longer — `RetryBudget::worst_case_wait_ms`'s rule, restated here because that
/// type is `pub(crate)`.
const fn worst_case_wait_ms(attempt: u32) -> u64 {
    let exponential = BACKOFF_BASE_MS.saturating_mul(1_u64 << attempt);
    let capped = if exponential < BACKOFF_MAX_MS {
        exponential
    } else {
        BACKOFF_MAX_MS
    };
    if capped < SCRAPING_CEILING_MS {
        SCRAPING_CEILING_MS
    } else {
        capped
    }
}

/// Every wait the ladder may sleep, each at its worst.
const fn worst_case_wait_sum_ms() -> u64 {
    let mut attempt = 0_u32;
    let mut sum = 0_u64;
    while attempt < MAX_RETRIES {
        sum += worst_case_wait_ms(attempt);
        attempt += 1;
    }
    sum
}

/// The bound `Engine::worker_wait_bound` derives for this configuration:
/// `ladder_ceiling + delay + margin`, with `ladder_ceiling` =
/// `(1 + max_retries + UA_ROTATION_ATTEMPTS) * fetch_ceiling +
/// worst_case_wait_sum` and `delay` = `delay_ms / 1000`, i.e. 0 both at the
/// production default and in this fixture (which sets `delay_ms(0)`) — DERIVED
/// here from the same knobs the engine is given, not remembered.
const ENGINE_WAIT_BOUND: Duration = Duration::from_secs(
    (MAX_RETRIES as u64 + 1 + UA_ROTATION_ATTEMPTS as u64) * REQUEST_TIMEOUT_SECS
        + worst_case_wait_sum_ms() / 1_000
        + ENGINE_WAIT_MARGIN_SECS,
);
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
/// The defect #3260 fixed was the opposite sign: the engine's wait bound (70 s
/// at production defaults) was SHORTER than the 97 s of ladder a page could
/// legitimately spend, so a slow-but-alive endpoint was reported as a wedge.
/// The invariant that fix established — bound strictly greater than the ladder
/// it declares — is the one asserted below; #3293 changed the ladder's number
/// (waits are now `max(step, Retry-After ceiling)`), not the direction.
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

    // Fixture invariant, and the point of #3266 kept intact: the bound must be
    // STRICTLY GREATER than the ladder this fixture declares, or the page below
    // would be measured by a bound it cannot fit inside.
    assert!(
        ENGINE_WAIT_BOUND > LADDER_SPEND,
        "fixture invariant: the page spends {LADDER_SPEND:?}, which the engine's \
         {ENGINE_WAIT_BOUND:?} wait bound must strictly exceed"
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
