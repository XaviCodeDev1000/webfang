//! #3315 — per-hop dial observability, end to end over a redirect chain.
//!
//! Own file beside `wiremock_retry_tests` (the 500-line ratchet): same
//! fixture family, declared beside it in `wreq_downloader.rs`.

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::infrastructure::observability::test_log_capture::LogBuffer;

/// #3315: one page can dial far more often than the ladder's attempt count
/// suggests. A 3-redirect chain ending in `429` + `Retry-After: 0`, fetched
/// with one retry, must dial 8 times — (1 initial + 1 retry) × (1 + 3
/// redirects) — and every redirect hop must be observable as a structured
/// event, so a trace can count the dials one page caused.
///
/// The server-side counts pin the arithmetic (they pass today: the dials
/// happen, nobody can see them); the hop events are the #3315 assertion —
/// zero exist today.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_redirect_chain_ending_in_429_dials_per_attempt_and_reports_each_hop() {
    use crate::domain::ssrf_guard::SsrfGuard as _;

    let server = MockServer::start().await;
    for (from, to) in [("/r0", "/r1"), ("/r1", "/r2"), ("/r2", "/final")] {
        Mock::given(method("GET"))
            .and(path(from))
            .respond_with(ResponseTemplate::new(302).insert_header("location", to))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/final"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0"))
        .mount(&server)
        .await;

    // The production client stops redirects to literal loopback targets
    // synchronously (S9) — correct in a shipped binary, wrong fixture here.
    // The loopback-permitted variant is the seam built for self-hosted
    // endpoints; `from_client` puts it under the ladder with fast knobs.
    let client = crate::domain::ssrf_guard::ssrf_guard()
        .secure_client_with_loopback(
            wreq::Client::builder()
                .emulation(Profile::Chrome145)
                .timeout(std::time::Duration::from_secs(10))
                .connect_timeout(std::time::Duration::from_secs(5)),
            true,
        )
        .build()
        .expect("test client builds");
    let mut downloader = WreqDownloader::from_client(client, 10, 5);
    downloader.max_retries = 1;
    downloader.backoff_base_ms = 1;
    downloader.backoff_max_ms = 10;
    let url: Url = format!("{}/r0", server.uri()).parse().unwrap();

    let (buffer, guard) = LogBuffer::capture();
    let result = downloader.fetch(&url).await;
    drop(guard);

    assert!(result.is_err(), "the 429 exhausts the one-retry ladder");
    let received = server.received_requests().await.expect("received requests");
    assert_eq!(received.len(), 8, "2 attempts x (1 + 3 redirects) dials");
    for expected_path in ["/r0", "/r1", "/r2", "/final"] {
        assert_eq!(
            received
                .iter()
                .filter(|request| request.url.path() == expected_path)
                .count(),
            2,
            "{expected_path} dialled once per attempt"
        );
    }
    let out = buffer.text();
    assert_eq!(
        out.matches("redirect_hop=").count(),
        6,
        "every redirect hop carries a structured field (#3315): {out}"
    );
}
