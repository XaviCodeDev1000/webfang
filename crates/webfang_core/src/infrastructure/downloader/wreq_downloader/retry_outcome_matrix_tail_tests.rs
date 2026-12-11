//! #3313 PR-1a — RED outcome matrix, tail rows (capture harness in
//! `retry_outcome_matrix_tests`). Same invariant as the main matrix: every
//! logical request emits exactly one classified event.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::retry_outcome_matrix_tests::{
    capture_layer, only_outcome, MSG_RETRY_ROTATION, MSG_RETRY_STATUS, MSG_RETRY_TRANSPORT,
};
use super::test_support::{
    test_downloader, test_downloader_with_backoff, test_downloader_with_timeout,
    test_downloader_with_user_agent, until_first_hit,
};
use super::wiremock_fetch_tests::RawHeaderEquals;
use super::*;

/// Row 8: 403, then the rotated dial fails in transport — the rotated
/// request's outcome is `transport_error`, marked `ua_rotated`.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_rotated_transport_failure_emits_transport_error_marked_rotated() {
    let server = MockServer::start().await;
    let pool_agent = UserAgentCache::fallback_agents().swap_remove(1);
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(ResponseTemplate::new(403))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/"))
        .and(RawHeaderEquals {
            name: "user-agent",
            value: pool_agent,
        })
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("late")
                .set_delay(Duration::from_millis(1500)),
        )
        .expect(1)
        .mount(&server)
        .await;
    let dl = test_downloader_with_timeout(3, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    let err = dl
        .fetch(&url)
        .await
        .expect_err("the rotated dial times out");
    assert!(
        matches!(err, DownloadError::Timeout { .. }),
        "expected transport Timeout, got {err:?}"
    );
    let events = log.events();
    assert_eq!(events.len(), 2, "two requests, two events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_ROTATION);
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("transport_error"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, None, "the rotated dial got no response");
    assert_eq!(outcome.ua_rotated, Some(true));
}

/// Row 9a: pinned-UA 403 — one terminal outcome, unmarked.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_pinned_403_emits_one_unmarked_terminal_outcome() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    let dl = test_downloader_with_user_agent("QA-Bot/9.9");
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect_err("pinned 403 is terminal");
    let events = log.events();
    assert_eq!(events.len(), 1, "one request, one event: {events:?}");
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("terminal"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, Some(403));
    assert_eq!(outcome.ua_rotated, None);
}

/// Row 9b: always-403 — rotation WARN, then the rotated request's terminal
/// outcome, marked.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_always_403_marks_the_rotated_terminal_outcome() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    let dl = test_downloader();
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url)
        .await
        .expect_err("always-403 exhausts terminally");
    let events = log.events();
    assert_eq!(events.len(), 2, "two requests, two events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_ROTATION);
    assert_eq!(events[0].ua_rotated, None);
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("terminal"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, Some(403));
    assert_eq!(outcome.ua_rotated, Some(true));
}

/// Row 10: a 404 is one terminal outcome.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_404_emits_one_terminal_outcome() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let dl = test_downloader_with_backoff(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect_err("404 is terminal");
    let events = log.events();
    assert_eq!(events.len(), 1, "one request, one event: {events:?}");
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("terminal"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, Some(404));
}

/// Row 11 + the `clamped` invariant: the retry record carries the ask, the
/// honored wait and the cut — and `clamped` stays exactly
/// `requested_ms > honored_ms`, computed from the captured fields.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_clamped_429_retry_records_ask_honored_and_clamped() {
    let server = MockServer::start().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let scripted = Arc::clone(&hits);
    Mock::given(method("GET"))
        .respond_with(move |_req: &wiremock::Request| {
            if scripted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(429).insert_header("retry-after", "3600")
            } else {
                ResponseTemplate::new(200).set_body_string("<html>recovered</html>")
            }
        })
        .mount(&server)
        .await;
    // Ceiling min(backoff_max=10, 10_000): the hour ask clamps to 10 ms.
    let dl = test_downloader_with_backoff(2, 1, 10);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect("the retry recovers");
    let events = log.events();
    assert_eq!(events.len(), 2, "two requests, two events: {events:?}");
    let retry = &events[0];
    assert_eq!(retry.message, MSG_RETRY_STATUS);
    assert_eq!(retry.attempt, Some(0));
    assert_eq!(retry.status, Some(429));
    assert_eq!(retry.delay_ms, Some(10));
    assert_eq!(retry.retry_after_case.as_deref(), Some("delta_seconds"));
    assert_eq!(retry.requested_ms, Some(3_600_000));
    assert_eq!(retry.honored_ms, Some(10));
    assert_eq!(retry.ua_rotated, None);
    let (Some(requested), Some(honored), Some(clamped)) =
        (retry.requested_ms, retry.honored_ms, retry.clamped)
    else {
        panic!("a clamped retry must carry requested/honored/clamped: {retry:?}");
    };
    assert_eq!(
        clamped,
        requested > honored,
        "clamped stays requested > honored by definition: {retry:?}"
    );
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("success"));
    assert_eq!(outcome.attempt, Some(1));
    assert_eq!(outcome.status, Some(200));
}

/// Row 12: exhausted 429 — retry record, then `retries_exhausted` with the
/// last observed status.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_exhausted_429_emits_retry_then_retries_exhausted() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "1"))
        .mount(&server)
        .await;
    let dl = test_downloader_with_backoff(1, 1, 10);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect_err("429 forever exhausts");
    let events = log.events();
    assert_eq!(events.len(), 2, "two requests, two events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_STATUS);
    assert_eq!(events[0].attempt, Some(0));
    assert_eq!(events[0].ua_rotated, None);
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("retries_exhausted"));
    assert_eq!(outcome.attempt, Some(1));
    assert_eq!(outcome.status, Some(429));
}

/// Row 13: cancelling inside the 429 backoff — NO retry record for the
/// cancelled attempt (the WARN sits after the sleep), one `cancelled`
/// outcome carrying the last observed status. The return value is pinned
/// by the characterization suite and must not change.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_cancel_in_429_backoff_emits_cancelled_without_a_retry_record() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "60"))
        .mount(&server)
        .await;
    let cancel = CancellationToken::new();
    let dl =
        Arc::new(test_downloader_with_backoff(3, 1000, 5000).with_cancel_token(cancel.clone()));
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    let task = tokio::spawn({
        let dl = Arc::clone(&dl);
        async move { dl.fetch(&url).await }
    });
    until_first_hit(&server).await;
    cancel.cancel();
    task.await
        .expect("fetch task joins")
        .expect_err("a cancelled backoff still surfaces the HTTP error");

    let events = log.events();
    assert_eq!(
        events.len(),
        1,
        "one request, one (outcome) event: {events:?}"
    );
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("cancelled"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, Some(429));
    assert_eq!(outcome.ua_rotated, None);
}

/// Row 14: cancelling inside the transport backoff — no transport WARN
/// (it sits after the sleep), one `cancelled` outcome without status.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_cancel_in_transport_backoff_emits_cancelled_without_status() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("late")
                .set_delay(Duration::from_millis(1500)),
        )
        .mount(&server)
        .await;
    let cancel = CancellationToken::new();
    let dl =
        Arc::new(test_downloader_with_timeout(3, 2000, 2000).with_cancel_token(cancel.clone()));
    let url: Url = format!("{}/slow", server.uri()).parse().unwrap();

    let (log, _guard) = capture_layer();
    let task = tokio::spawn({
        let dl = Arc::clone(&dl);
        async move { dl.fetch(&url).await }
    });
    until_first_hit(&server).await;
    cancel.cancel();
    task.await
        .expect("fetch task joins")
        .expect_err("a cancelled transport backoff surfaces the timeout");

    let events = log.events();
    assert_eq!(
        events.len(),
        1,
        "one request, one (outcome) event: {events:?}"
    );
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("cancelled"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, None, "the cancelled dial got no response");
}

/// Mixed A: 429 at attempt 0, transport until exhaustion ⇒ the final
/// outcome is `transport_error` with NO status — `last_error` was reset by
/// the attempt-0 response, then set by the transport tail.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_429_then_transport_exhaustion_emits_transport_error_without_status() {
    let server = MockServer::start().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let scripted = Arc::clone(&hits);
    Mock::given(method("GET"))
        .respond_with(move |_req: &wiremock::Request| {
            if scripted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(429).insert_header("retry-after", "1")
            } else {
                ResponseTemplate::new(200)
                    .set_body_string("late")
                    .set_delay(Duration::from_millis(1500))
            }
        })
        .mount(&server)
        .await;
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect_err("transport tail exhausts");
    let events = log.events();
    assert_eq!(events.len(), 3, "three requests, three events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_STATUS);
    assert_eq!(events[0].status, Some(429));
    assert_eq!(events[0].requested_ms, Some(1000));
    assert_eq!(events[0].honored_ms, Some(50));
    assert_eq!(events[0].clamped, Some(true));
    assert_eq!(events[1].message, MSG_RETRY_TRANSPORT);
    assert_eq!(events[1].attempt, Some(1));
    assert_eq!(events[1].delay_ms, Some(20));
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("transport_error"));
    assert_eq!(outcome.attempt, Some(2));
    assert_eq!(
        outcome.status, None,
        "the final dial is transport: no status, not the stale 429"
    );
}

/// Mixed B: transport at attempt 0, 429 until exhaustion ⇒
/// `retries_exhausted` with `status=429` (the final dial DID respond).
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_transport_then_429_exhaustion_emits_retries_exhausted_with_status() {
    let server = MockServer::start().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let scripted = Arc::clone(&hits);
    Mock::given(method("GET"))
        .respond_with(move |_req: &wiremock::Request| {
            if scripted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(200)
                    .set_body_string("late")
                    .set_delay(Duration::from_millis(1500))
            } else {
                ResponseTemplate::new(429).insert_header("retry-after", "1")
            }
        })
        .mount(&server)
        .await;
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect_err("429 tail exhausts");
    let events = log.events();
    assert_eq!(events.len(), 3, "three requests, three events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_TRANSPORT);
    assert_eq!(events[0].attempt, Some(0));
    assert_eq!(events[0].delay_ms, Some(10));
    assert_eq!(events[1].message, MSG_RETRY_STATUS);
    assert_eq!(events[1].attempt, Some(1));
    assert_eq!(events[1].status, Some(429));
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("retries_exhausted"));
    assert_eq!(outcome.attempt, Some(2));
    assert_eq!(outcome.status, Some(429));
    assert_eq!(outcome.ua_rotated, None);
}
