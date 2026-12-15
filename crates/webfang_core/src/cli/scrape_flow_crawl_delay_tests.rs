//! Per-origin politeness on the scrape path (#3506, epic #3569 Fase 2).
//!
//! The scrape phase paced only with the run's global token bucket, so under
//! the default concurrency a burst of same-origin URLs could fire in one
//! window. These tests pin the two stages discovery already applies — the
//! per-origin floor and the site's declared `Crawl-delay` — on the scrape
//! path, measured through the public `scrape_urls` seam against a wiremock
//! loopback recorder.
//!
//! Determinism contract: gaps are asserted with a 0.75x LOWER bound on real
//! sleeps (a sleep never fires early), never with zero-margin equality —
//! Phase 1's lesson (`a5d360f84`) is that wall-clock equality assertions are
//! environment-dependent.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, Request, Respond, ResponseTemplate};

use super::scrape_urls;
use crate::application::crawl_options::CrawlOptions;

/// Page body rich enough for the extractor to return content, so the
/// assertions measure cadence only (same harness as #P4-4's rate-limit test).
const POLITENESS_PAGE_HTML: &str = "<html><head><title>Politeness probe</title></head>\
    <body><main><article><h1>Politeness probe</h1>\
    <p>Substantive article text, long enough for the content extractor to\
    consider this a real page rather than an empty shell document.</p>\
    <p>A second paragraph of substantive prose keeps the quality score above\
    the extraction floor used by the pipeline.</p>\
    </article></main></body></html>";

/// Server-side arrival recorder for PAGE requests only.
///
/// `wiremock::Request` (0.6.5) carries no timestamp, so `received_requests()`
/// cannot answer "when did this arrive?". `Respond::respond` runs inside the
/// mock server's request handler BEFORE the template's `set_delay` is awaited,
/// so the instant recorded here IS the server-side arrival time the spacing
/// assertion needs. The robots.txt probe is excluded: it is pacing
/// infrastructure, not a paced page.
#[derive(Clone)]
struct PageArrivals {
    template: ResponseTemplate,
    seen: Arc<Mutex<Vec<Instant>>>,
}

impl Respond for PageArrivals {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        if request.url.path() != "/robots.txt" {
            self.seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(Instant::now());
        }
        self.template.clone()
    }
}

/// Mount the page mock (two arrivals expected) and return the recorder.
async fn mount_page_server(
    server: &wiremock::MockServer,
    latency_ms: u64,
) -> Arc<Mutex<Vec<Instant>>> {
    mount_page_server_n(server, latency_ms, 2).await
}

/// [`mount_page_server`] with an explicit expected arrival count.
async fn mount_page_server_n(
    server: &wiremock::MockServer,
    latency_ms: u64,
    expected: u64,
) -> Arc<Mutex<Vec<Instant>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    Mock::given(method("GET"))
        .respond_with(PageArrivals {
            template: ResponseTemplate::new(200)
                .set_body_string(POLITENESS_PAGE_HTML)
                .set_delay(Duration::from_millis(latency_ms)),
            seen: seen.clone(),
        })
        .expect(expected)
        .mount(server)
        .await;
    seen
}

/// Mount a robots.txt that ALLOWS everything and declares a `Crawl-delay`.
async fn mount_robots_with_delay(server: &wiremock::MockServer, delay_secs: &str) {
    let body = format!("User-agent: *\nAllow: /\nCrawl-delay: {delay_secs}\n");
    Mock::given(method("GET"))
        .and(path("/robots.txt"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(server)
        .await;
}

fn same_origin_seeds(server: &wiremock::MockServer, count: usize) -> Vec<Url> {
    (0..count)
        .map(|i| Url::parse(&format!("{}/page/{i}", server.uri())).expect("valid URL"))
        .collect()
}

async fn run_scrape(urls: &[Url], opts: &CrawlOptions) -> (usize, usize, usize) {
    run_scrape_with_cancel(urls, opts, &CancellationToken::new()).await
}

async fn run_scrape_with_cancel(
    urls: &[Url],
    opts: &CrawlOptions,
    cancel: &CancellationToken,
) -> (usize, usize, usize) {
    let (results, failures, blocked) = scrape_urls(
        urls,
        &crate::domain::config::ScraperConfig::default(),
        opts,
        &crate::application::progress_observer::NoopObserver,
        None,
        None,
        &crate::domain::CorrelationId::new(),
        cancel,
        &[],
    )
    .await
    .expect("setup must succeed");
    (results.len(), failures.len(), blocked)
}

/// #3506/S1: a run whose shutdown token is already cancelled produces
/// NO blocks and NO failures — every URL is a skip. The in-wait cancellation
/// itself (the wait abandoned while parked on a declared 5 s directive) is
/// pinned deterministically in `scrape_politeness`'s own tests, where the
/// policy and the clock are injected: through the real HTTP stack the shared
/// client token aborts the robots probe too, which measures that race instead
/// of the skip semantics.
///
/// RED without the skip semantics: a cancelled run would surface as
/// `blocked` (robots-shaped) or as `failures`.
#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn scrape_phase_cancelled_run_counts_as_skip_not_block_or_failure() {
    let _guard = webfang_test_utils::EnvGuard::with(&[(
        crate::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
        "1",
    )]);

    let server = wiremock::MockServer::start().await;
    // No page mock: a cancelled run must dial NOTHING, so any expected
    // arrival would be the regression this pin rejects.
    mount_robots_with_delay(&server, "5").await;

    let urls: Vec<Url> = (0..2)
        .map(|i| Url::parse(&format!("{}/page/{i}", server.uri())).expect("valid URL"))
        .collect();

    let mut opts = CrawlOptions::default();
    opts.network.delay_ms = 0;
    opts.network.jitter_ms = 0;
    opts.crawl.honor_crawl_delay = true;
    opts.crawl.ignore_robots = false;

    // Already cancelled before the run starts: nothing may be dialed, and
    // nothing may be counted as a block or a failure.
    let cancel = CancellationToken::new();
    cancel.cancel();

    let (scraped, failures, blocked) = run_scrape_with_cancel(&urls, &opts, &cancel).await;

    assert_eq!(
        scraped, 0,
        "a cancelled run fetches nothing, got {scraped} results"
    );
    assert_eq!(
        failures, 0,
        "a cancelled wait is not a failure, got {failures} failures"
    );
    assert_eq!(
        blocked, 0,
        "a cancelled pacing wait must not count as a robots block"
    );
}

/// #3506/S1: the per-origin state is keyed PER ORIGIN — one origin's floor
/// never parks another origin's request.
#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn scrape_phase_floor_does_not_couple_distinct_origins() {
    let _guard = webfang_test_utils::EnvGuard::with(&[(
        crate::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
        "1",
    )]);

    const FLOOR_MS: u64 = 400;

    let server_a = wiremock::MockServer::start().await;
    let server_b = wiremock::MockServer::start().await;
    let seen_a = mount_page_server_n(&server_a, 0, 1).await;
    let seen_b = mount_page_server_n(&server_b, 0, 1).await;
    let urls = vec![
        Url::parse(&format!("{}/page", server_a.uri())).expect("valid URL"),
        Url::parse(&format!("{}/page", server_b.uri())).expect("valid URL"),
    ];

    let mut opts = CrawlOptions::default();
    opts.network.delay_ms = FLOOR_MS;
    opts.network.jitter_ms = 0;
    opts.crawl.honor_crawl_delay = false;
    opts.crawl.ignore_robots = true;

    let (results, failures, blocked) = run_scrape(&urls, &opts).await;
    assert_eq!(results, 2, "both origins must be scraped");
    assert_eq!(failures, 0, "no seed may fail, got {failures} failures");
    assert_eq!(blocked, 0, "robots ignored here");

    let a = seen_a
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let b = seen_b
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(a.len(), 1, "exactly one arrival on origin A");
    assert_eq!(b.len(), 1, "exactly one arrival on origin B");
    let across = if a[0] <= b[0] {
        b[0] - a[0]
    } else {
        a[0] - b[0]
    };
    assert!(
        across < Duration::from_millis(FLOOR_MS * 3 / 4),
        "distinct origins must not wait on each other's floor, got {across:?}"
    );
}

/// #3506/S1: with the opt-in ON and the site declaring a `Crawl-delay`,
/// the scrape phase must pace same-origin URLs by the declared value —
/// under the DEFAULT concurrency, with no global-bucket burst left to
/// explain the spacing.
///
/// RED without the wiring: both URLs are fetched back-to-back (the gap is
/// the mock's own 50 ms latency, far below the declared 0.4 s). GREEN with
/// it: the declared directive spaces the second arrival.
#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn scrape_phase_honors_declared_crawl_delay_per_origin() {
    // Loopback literals are rejected by the SSRF entry guard in production;
    // the same allowance the robots-blocked and rate-limit tests use.
    let _guard = webfang_test_utils::EnvGuard::with(&[(
        crate::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
        "1",
    )]);

    const DECLARED_MS: u64 = 400;
    const MOCK_LATENCY_MS: u64 = 50;

    // No global bucket and no floor period to hide behind: the ONLY thing
    // that can space these two URLs is the declared Crawl-delay.
    let (_server, seen, urls, opts) = paced_pair("0.4", MOCK_LATENCY_MS, true).await;

    assert_pair_outcome(run_scrape(&urls, &opts).await, "declared pacing");

    let (_arrivals, spacing) = two_arrivals(&seen);
    assert!(
        spacing >= Duration::from_millis(DECLARED_MS * 3 / 4),
        "same-origin arrivals must sit at least 0.75x the declared {DECLARED_MS}ms \
         Crawl-delay apart, got {spacing:?} — the scrape path ignored the directive"
    );
}

/// Shared arrange for the two same-origin pacing pins: one server, robots
/// with `delay_decimals` declared, two same-origin seeds, global pacing off.
async fn paced_pair(
    delay_decimals: &str,
    latency_ms: u64,
    honor: bool,
) -> (
    wiremock::MockServer,
    Arc<Mutex<Vec<std::time::Instant>>>,
    Vec<Url>,
    CrawlOptions,
) {
    let server = wiremock::MockServer::start().await;
    mount_robots_with_delay(&server, delay_decimals).await;
    let seen = mount_page_server(&server, latency_ms).await;
    let urls = same_origin_seeds(&server, 2);
    let mut opts = CrawlOptions::default();
    opts.network.delay_ms = 0;
    opts.network.jitter_ms = 0;
    opts.crawl.honor_crawl_delay = honor;
    opts.crawl.ignore_robots = false;
    (server, seen, urls, opts)
}

/// Shared measurement: the two page arrivals and their spacing.
fn two_arrivals(seen: &Arc<Mutex<Vec<std::time::Instant>>>) -> (Vec<std::time::Instant>, Duration) {
    let arrivals = seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert_eq!(arrivals.len(), 2, "one page arrival per seed");
    (arrivals.clone(), arrivals[1] - arrivals[0])
}

/// Shared assert: two arrivals, none failed, none blocked.
fn assert_pair_outcome((scraped, failed, blocked): (usize, usize, usize), label: &str) {
    assert_eq!(scraped, 2, "{label}: both seeds must be scraped");
    assert_eq!(
        failed, 0,
        "{label}: no seed may fail, got {failed} failures"
    );
    assert_eq!(blocked, 0, "{label}: robots.txt allows everything here");
}

/// #3506/S1: the OFF state is structural — without the opt-in the declared
/// directive is never honored, so a default scrape is NOT silently paced by
/// whatever a site declares. The huge declared value makes a silent default
/// loud: honoring it would park the second seed for seconds.
#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn scrape_phase_does_not_honor_crawl_delay_without_opt_in() {
    let _guard = webfang_test_utils::EnvGuard::with(&[(
        crate::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
        "1",
    )]);

    const MOCK_LATENCY_MS: u64 = 50;

    // A directive large enough that honoring it would blow any test budget.
    let (_server, seen, urls, opts) = paced_pair("30", MOCK_LATENCY_MS, false).await;

    assert_pair_outcome(run_scrape(&urls, &opts).await, "opt-out");

    let (_arrivals, spacing) = two_arrivals(&seen);
    assert!(
        spacing < Duration::from_secs(1),
        "an unopted run must not be paced by the declared Crawl-delay, got {spacing:?}"
    );
}

/// #3506/S1: the per-origin floor paces same-origin requests even when the
/// GLOBAL bucket's burst would grant them together — the exact burst shape
/// of #3506 (default concurrency, burst tier far above one origin's need).
///
/// RED without the wiring: a generous global burst grants both seeds at once
/// and the arrivals sit within the mock's own latency. GREEN with it: the
/// origin's own burst-1 permit forces one `--delay-ms` period between them.
#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn scrape_per_origin_floor_spaces_same_origin_requests() {
    let _guard = webfang_test_utils::EnvGuard::with(&[(
        crate::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
        "1",
    )]);

    const FLOOR_MS: u64 = 400;
    const MOCK_LATENCY_MS: u64 = 50;

    let server = wiremock::MockServer::start().await;
    let seen = mount_page_server(&server, MOCK_LATENCY_MS).await;
    let urls = same_origin_seeds(&server, 2);

    let mut opts = CrawlOptions::default();
    opts.network.delay_ms = FLOOR_MS;
    opts.network.jitter_ms = 0;
    // A burst the bucket alone would never feel: only the per-origin floor
    // can separate these two arrivals.
    opts.budget_overrides.rate_burst =
        Some(crate::domain::budget::BurstPermits::new(8).expect("burst 8 is valid"));
    opts.crawl.honor_crawl_delay = false;
    // robots.txt would add a request per domain; ignoring it keeps the mock
    // at exactly two page arrivals so the measurement is page-fetch only.
    opts.crawl.ignore_robots = true;

    let (scraped, failed, blocked) = run_scrape(&urls, &opts).await;
    assert_eq!(scraped, 2, "both seeds must be scraped");
    assert_eq!(failed, 0, "no seed may fail, got {failed} failures");
    assert_eq!(blocked, 0, "robots ignored here");

    let (_arrivals, spacing) = two_arrivals(&seen);
    assert!(
        spacing >= Duration::from_millis(FLOOR_MS * 3 / 4),
        "same-origin arrivals must sit at least 0.75x the {FLOOR_MS}ms per-origin \
         floor apart, got {spacing:?} — only the global bucket gated the scrape path"
    );
}
