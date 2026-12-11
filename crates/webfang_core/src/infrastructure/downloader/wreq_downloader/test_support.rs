use super::*;
use wiremock::matchers::{method, path};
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
