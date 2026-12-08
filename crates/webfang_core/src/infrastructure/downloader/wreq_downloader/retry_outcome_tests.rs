//! #3313 phase 1 — per-retry instrumentation presence on the page path.
//!
//! Own file beside `dial_count_tests` (the 500-line ratchet): the claim
//! under test is that a trace can reconstruct, per retry, what the server
//! asked (`requested_ms`), what the ladder honored (`honored_ms`), whether
//! the ceiling cut it (`clamped`), on which `attempt`/`host` — and how each
//! attempt concluded. Presence only: no wait asserted here may differ from
//! the decision suites'.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::infrastructure::observability::test_log_capture::LogBuffer;

/// One server, a hit counter deciding the script: hit 1 answers `429` with
/// `retry_after`, every later hit answers 200. Returns (server, hits).
async fn mount_429_then_ok(retry_after: &str) -> (MockServer, Arc<AtomicUsize>) {
    let server = MockServer::start().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let scripted = Arc::clone(&hits);
    let header = retry_after.to_string();
    Mock::given(method("GET"))
        .respond_with(move |_request: &wiremock::Request| {
            if scripted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(429).insert_header("retry-after", header.clone())
            } else {
                ResponseTemplate::new(200).set_body_string("<html>recovered</html>")
            }
        })
        .mount(&server)
        .await;
    (server, hits)
}

/// #3313 S1: a clamped retry carries the ask, the honored wait, the cut,
/// the attempt and the host — and the successful attempt that follows
/// carries its outcome.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_clamped_retry_records_requested_honored_clamped_attempt_host_and_outcome() {
    let (server, hits) = mount_429_then_ok("3600").await;
    // Fast knobs: ceiling is min(backoff_max=10, 10_000) = 10 ms, so the
    // one-hour ask is clamped to 10 ms and the retry is near-instant.
    let downloader = super::test_support::test_downloader_with_backoff(3, 1, 10);
    let url: Url = server.uri().parse().unwrap();

    let (buffer, guard) = LogBuffer::capture();
    let page = downloader.fetch(&url).await;
    drop(guard);

    let page = page.expect("the retry recovers");
    assert_eq!(page.html, "<html>recovered</html>");
    assert_eq!(hits.load(Ordering::SeqCst), 2, "one 429, one recovery");
    let out = buffer.text();
    for expected in [
        "requested_ms",
        "3600000",
        "honored_ms",
        "clamped=true",
        "attempt=0",
        "host=\"127.0.0.1\"",
        "outcome=\"success\"",
    ] {
        assert!(out.contains(expected), "missing {expected:?} in: {out}");
    }
}

/// #3313 S1: an unparsable header instructs nothing — `requested_ms` carries
/// no server ask, `clamped` is false, and the exhausted ladder records its
/// outcome instead of succeeding silently into the void.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_garbage_retry_after_records_no_ask_and_the_exhausted_outcome() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "garbage"))
        .mount(&server)
        .await;
    let downloader = super::test_support::test_downloader_with_backoff(1, 1, 10);
    let url: Url = server.uri().parse().unwrap();

    let (buffer, guard) = LogBuffer::capture();
    let result = downloader.fetch(&url).await;
    drop(guard);

    assert!(result.is_err(), "429 forever exhausts the one-retry ladder");
    let out = buffer.text();
    for expected in ["clamped=false", "host=\"127.0.0.1\"", "retries_exhausted"] {
        assert!(out.contains(expected), "missing {expected:?} in: {out}");
    }
    assert!(
        !out.contains("3600000"),
        "no server ask was ever read, so none may be reported: {out}"
    );
    assert!(
        !out.contains("requested_ms="),
        "the field itself is omitted — presence counts presences: {out}"
    );
}
