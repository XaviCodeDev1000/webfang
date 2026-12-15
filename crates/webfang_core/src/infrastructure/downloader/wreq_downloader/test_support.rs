use super::*;
use wiremock::matchers::{method, path};
use wiremock::Match;
use wiremock::{Mock, MockServer, ResponseTemplate};

impl WreqDownloader {
    /// Create a WreqDownloader from an existing `wreq::Client`.
    ///
    /// Useful when you need custom client configuration beyond the defaults.
    /// Only tests call it (moved here from the grandfathered downloader file —
    /// every caller was a test), so it lives with the other test constructors.
    pub(super) fn from_client(
        client: Client,
        timeout_secs: u64,
        _connect_timeout_secs: u64,
    ) -> Self {
        Self {
            client: Arc::new(client),
            timeout_secs,
            pinned_ua: None,
            max_page_bytes: crate::domain::downloader_factory::DEFAULT_MAX_PAGE_BYTES,
            max_retries: 3,
            backoff_base_ms: 1000,
            backoff_max_ms: 10000,
            ignore_waf: false,
            // #3161: test downloaders keep the historical client-level jar.
            cookie_jar_scope: crate::domain::JarScope::Shared,
            seed_jar: None,
            cancel: None,
            #[cfg(test)]
            observed_waits_ms: std::sync::Mutex::new(Vec::new()),
            #[cfg(test)]
            rotation_pool_override: None,
        }
    }
}

/// Default test downloader: short timeouts, Chrome145 fingerprint, no
/// operator overrides, 3 retries with 1s→10s backoff, default page cap.
/// Covers the majority of wiremock tests; variants below exist only for
/// call sites whose arguments genuinely differ (no silent unification).
pub(super) fn test_downloader() -> WreqDownloader {
    WreqDownloader::new(
        10,
        5,
        Profile::Chrome145,
        None,
        Vec::new(),
        None,
        None,
        3,
        1000,
        10000,
        crate::domain::downloader_factory::DEFAULT_MAX_PAGE_BYTES,
    )
    .expect("test downloader builds")
}

/// Default downloader whose 403-rotation pool is replaced (#3490): the
/// only way to drive single-entry / shuffled pools through the real
/// fetch path, since production always draws from the canonical pool.
pub(super) fn test_downloader_with_rotation_pool(pool: Vec<String>) -> WreqDownloader {
    let mut dl = test_downloader();
    dl.rotation_pool_override = Some(pool);
    dl
}

/// Longer-timeout variant (30s/10s) for tests that never hit the network
/// (construction proofs, SSRF-guard wiring). The profile stays a
/// parameter so the TLS triangulation test keeps passing each catalog
/// profile through the builder instead of a hardcoded default.
pub(super) fn test_downloader_with_profile(profile: Profile) -> WreqDownloader {
    WreqDownloader::new(
        30,
        10,
        profile,
        None,
        Vec::new(),
        None,
        None,
        3,
        1000,
        10000,
        crate::domain::downloader_factory::DEFAULT_MAX_PAGE_BYTES,
    )
    .unwrap_or_else(|e| panic!("client must build for profile {profile:?}: {e}"))
}

/// Pinned-User-Agent variant (#503): every request carries `user_agent`
/// and the 403 pool-rotation retry stays disabled.
pub(super) fn test_downloader_with_user_agent(user_agent: &str) -> WreqDownloader {
    WreqDownloader::new(
        10,
        5,
        Profile::Chrome145,
        Some(user_agent.to_string()),
        Vec::new(),
        None,
        None,
        3,
        1000,
        10000,
        crate::domain::downloader_factory::DEFAULT_MAX_PAGE_BYTES,
    )
    .expect("test downloader builds")
}

/// Fast-backoff variant for retry-exhaustion tests: same timeouts and
/// profile as the default, custom retry budget and backoff bounds so the
/// loop settles in milliseconds instead of seconds.
pub(super) fn test_downloader_with_backoff(
    max_retries: u32,
    backoff_base_ms: u64,
    backoff_max_ms: u64,
) -> WreqDownloader {
    WreqDownloader::new(
        10,
        5,
        Profile::Chrome145,
        None,
        Vec::new(),
        None,
        None,
        max_retries,
        backoff_base_ms,
        backoff_max_ms,
        crate::domain::downloader_factory::DEFAULT_MAX_PAGE_BYTES,
    )
    .expect("test downloader builds")
}

/// Parse `retry_after` through the production adapter and return the whole
/// verdict — the case that decided, plus the ask and the honoured wait.
///
/// One fixture for `retry_after_tests` and its declared-outcome child
/// (`retry_after_3311_tests`): the clamp chain is drivable without a socket
/// budget, and neither file has to restate the wiremock arrangement.
pub(super) async fn retry_after_verdict(
    downloader: &WreqDownloader,
    retry_after: Option<&str>,
    attempt: u32,
) -> super::retry::RetryAfterVerdict {
    let mock_server = MockServer::start().await;
    let mut template = ResponseTemplate::new(429);
    if let Some(value) = retry_after {
        template = template.insert_header("retry-after", value);
    }
    Mock::given(method("GET"))
        .respond_with(template)
        .mount(&mock_server)
        .await;

    let uri = mock_server.uri();
    let url: Url = uri.parse().expect("the fixture uri parses");
    let response = wreq::Client::new()
        .get(uri)
        .send()
        .await
        .expect("the fixture answers every request");
    downloader.retry_after_ms(&url, &response, attempt)
}

/// Mount a `GET /` mock returning `body` (200), then fetch it via a fresh
/// `WreqDownloader` and assert the basics (ok, status 200, body matches).
/// Returns the fetched `FetchedPage` so callers can add extra assertions.
#[allow(dead_code)]
pub(super) async fn fetch_mock_get(body: &str) -> FetchedPage {
    let mock_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(ResponseTemplate::new(200).set_body_string(body))
        .mount(&mock_server)
        .await;

    let downloader = test_downloader();
    let url: Url = mock_server.uri().parse().unwrap();

    let result = downloader.fetch(&url).await;
    assert!(result.is_ok());
    let page = result.unwrap();
    assert_eq!(page.status, 200);
    assert_eq!(page.html, body);
    page
}

/// 1 s request timeout so a 1.5 s delayed mock always trips it (the
/// `wiremock_retry_tests` timeout fixture shape), with caller knobs.
pub(super) fn test_downloader_with_timeout(
    max_retries: u32,
    backoff_base_ms: u64,
    backoff_max_ms: u64,
) -> WreqDownloader {
    WreqDownloader::new(
        1,
        1,
        Profile::Chrome145,
        None,
        Vec::new(),
        None,
        None,
        max_retries,
        backoff_base_ms,
        backoff_max_ms,
        crate::domain::downloader_factory::DEFAULT_MAX_PAGE_BYTES,
    )
    .expect("test downloader builds")
}

/// The waits a downloader actually slept, in order (`wait_ms` records into
/// `observed_waits_ms` under `#[cfg(test)]`, before its `select!`).
pub(super) fn observed_waits(downloader: &WreqDownloader) -> Vec<u64> {
    downloader
        .observed_waits_ms
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
}

/// Requests the mock server has received so far.
pub(super) async fn received_count(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .expect("received requests")
        .len()
}

/// Poll until the mock has seen a hit, with a bounded give-up so a broken
/// fetch fails the test instead of hanging it.
pub(super) async fn until_first_hit(server: &MockServer) {
    for _ in 0..500 {
        if received_count(server).await >= 1 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the fetch never dialled the mock");
}

/// Mount a single unconditional `GET` answer.
pub(super) async fn mount_get(server: &MockServer, template: ResponseTemplate) {
    Mock::given(method("GET"))
        .respond_with(template)
        .mount(server)
        .await;
}

/// Mount a two-step script by hit count: the first hit answers with
/// `first()`, every later hit with `rest()`.
pub(super) async fn mount_first_then(
    server: &MockServer,
    first: fn() -> ResponseTemplate,
    rest: fn() -> ResponseTemplate,
) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let hits = Arc::new(AtomicUsize::new(0));
    Mock::given(method("GET"))
        .respond_with(move |_req: &wiremock::Request| {
            if hits.fetch_add(1, Ordering::SeqCst) == 0 {
                first()
            } else {
                rest()
            }
        })
        .mount(server)
        .await;
}

/// A delayed 200 that always trips a 1 s client timeout.
pub(super) fn slow_template() -> ResponseTemplate {
    ResponseTemplate::new(200)
        .set_body_string("late")
        .set_delay(std::time::Duration::from_millis(1500))
}

/// `GET /slow` always delayed: every attempt times out.
pub(super) async fn mount_always_slow(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(slow_template())
        .mount(server)
        .await;
}

/// First `/slow` hit delayed past the timeout, later hits instant 200.
pub(super) async fn mount_slow_then_fast(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(slow_template())
        .up_to_n_times(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(ResponseTemplate::new(200).set_body_string("fast"))
        .mount(server)
        .await;
}

/// The 403-rotation fixture shared by the rotation suites (#3490, the jscpd
/// lesson from PR #3468 L11).
///
/// `first_ua_receiver` captures the FIRST attempt's effective UA (the
/// emulation-profile default for an unpinned downloader) — every rotation
/// assertion needs it, and capturing it at the wire keeps the fixtures
/// order-independent (no `swap_remove(1)` index pins, #3490).
///
/// Arrangement: the first attempt (whatever UA it carries) answers `status`;
/// any LATER arrival with a UA different from the first one is the rotation
/// retry and answers `rotated`.
pub(super) async fn mount_first_attempt_then_distinct_ua(
    server: &MockServer,
    status: u16,
    rotated: ResponseTemplate,
) -> std::sync::Arc<std::sync::Mutex<Option<String>>> {
    let first_ua: std::sync::Arc<std::sync::Mutex<Option<String>>> = std::sync::Arc::default();
    let first_ua_for_matcher = std::sync::Arc::clone(&first_ua);

    struct DistinctFromFirst(std::sync::Arc<std::sync::Mutex<Option<String>>>);
    impl Match for DistinctFromFirst {
        fn matches(&self, request: &wiremock::Request) -> bool {
            let first = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
            let Some(first) = first.as_deref() else {
                return false;
            };
            request
                .headers
                .get("user-agent")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|ua| ua != first)
        }
    }

    Mock::given(method("GET"))
        .respond_with(move |req: &wiremock::Request| {
            let ua = req
                .headers
                .get("user-agent")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("<missing>")
                .to_string();
            *first_ua_for_matcher
                .lock()
                .unwrap_or_else(|poison| poison.into_inner()) = Some(ua);
            ResponseTemplate::new(status)
        })
        .up_to_n_times(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(DistinctFromFirst(std::sync::Arc::clone(&first_ua)))
        .respond_with(rotated)
        .mount(server)
        .await;
    first_ua
}

/// The rotation retry's wire UA, asserting the fixture shape (exactly
/// two requests) and distinctness from the first attempt's captured UA.
/// Shared by every rotation assertion so no suite restates the capture
/// plumbing (#3490, jscpd lesson).
pub(super) async fn rotated_second_ua(
    server: &MockServer,
    first_ua: &std::sync::Arc<std::sync::Mutex<Option<String>>>,
) -> String {
    let first = first_ua
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
        .expect("the first attempt recorded its UA");
    let requests = server.received_requests().await.expect("received requests");
    assert_eq!(requests.len(), 2, "403 + exactly one rotation retry");
    let second = requests[1]
        .headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .expect("the retry carries a User-Agent")
        .to_string();
    assert_ne!(second, first, "the rotated UA must differ from the first");
    second
}

/// Spawn a fetch, wait until its first dial lands on the mock, then cancel
/// the run token and join it. The caller asserts on the returned result,
/// the recorded waits and the captured events.
pub(super) async fn fetch_until_cancelled(
    dl: std::sync::Arc<WreqDownloader>,
    url: Url,
    server: &MockServer,
    cancel: tokio_util::sync::CancellationToken,
) -> Result<FetchedPage, DownloadError> {
    let task = tokio::spawn({
        let dl = std::sync::Arc::clone(&dl);
        async move { dl.fetch(&url).await }
    });
    until_first_hit(server).await;
    cancel.cancel();
    task.await.expect("fetch task joins")
}

/// A challenge answer in the shape real edges use (the gauntlet fixture):
/// control headers plus marker prose — the inspector's phase 2 reads the
/// body, so a header-only mock does not block.
pub(super) const CHALLENGE_HTML: &str = r#"<html><head><title>Just a moment...</title></head><body><form id="challenge-form">Checking your browser before accessing this site.</form><script src="/cdn-cgi/challenge-platform/h/b/orchestrate/chl_page/v1"></script></body></html>"#;

/// Mount one WAF-challenge answer (403 + control headers + marker prose).
pub(super) async fn mount_waf_challenge(server: &MockServer) {
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("cf-mitigated", "challenge")
                .insert_header("server", "cloudflare")
                .insert_header("content-type", "text/html; charset=utf-8")
                .set_body_string(CHALLENGE_HTML),
        )
        .mount(server)
        .await;
}

// Install the real WAF inspector on first test access (#996). Idempotent;
// nextest runs each test in its own process, so the binary's startup
// registration does not happen here.
pub(super) fn ensure_waf_inspector() {
    use crate::domain::waf::set_waf_inspector;
    use crate::infrastructure::http::waf_engine::WafInspector;
    use std::sync::OnceLock;
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        set_waf_inspector(
            std::sync::Arc::new(WafInspector) as Arc<dyn crate::domain::waf::WafInspectorPort>
        );
    });
}

/// A fresh mock server, a timeout-knobbed downloader and its URL in one
/// arrange line (the matrix rows' shared prologue).
pub(super) async fn fixture_with_timeout(
    max_retries: u32,
    backoff_base_ms: u64,
    backoff_max_ms: u64,
) -> (MockServer, WreqDownloader, Url) {
    let server = MockServer::start().await;
    let dl = test_downloader_with_timeout(max_retries, backoff_base_ms, backoff_max_ms);
    let url: Url = server.uri().parse().unwrap();
    (server, dl, url)
}

/// Same prologue with the default test downloader.
pub(super) async fn fixture_default() -> (MockServer, WreqDownloader, Url) {
    let server = MockServer::start().await;
    let dl = test_downloader();
    let url: Url = server.uri().parse().unwrap();
    (server, dl, url)
}
