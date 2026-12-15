//! #3313 PR-1a — RED outcome matrix, tail rows (capture harness in
//! `retry_outcome_matrix_tests`). Same invariant as the main matrix: every
//! logical request emits exactly one classified event.

use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use wiremock::{MockServer, ResponseTemplate};

use super::retry_outcome_matrix_tests::{
    assert_outcome, assert_transport_retry, capture_layer, only_outcome, MSG_RETRY_ROTATION,
    MSG_RETRY_STATUS,
};
use super::test_support::{
    ensure_waf_inspector, fetch_until_cancelled, fixture_default, fixture_with_timeout,
    mount_always_slow, mount_first_attempt_then_distinct_ua, mount_first_then, mount_get,
    observed_waits, received_count, rotated_second_ua, slow_template, test_downloader_with_backoff,
    test_downloader_with_timeout, test_downloader_with_user_agent,
};
use super::*;

/// Row 8: 403, then the rotated dial fails in transport — the rotated
/// request's outcome is `transport_error`, marked `ua_rotated`.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_rotated_transport_failure_emits_transport_error_marked_rotated() {
    let (server, dl, url) = fixture_with_timeout(3, 10, 50).await;
    mount_first_attempt_then_distinct_ua(&server, 403, slow_template()).await;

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
    assert_outcome(
        only_outcome(&events),
        "transport_error",
        0,
        None,
        Some(true),
    );
    assert_eq!(received_count(&server).await, 2);
    assert!(
        observed_waits(&dl).is_empty(),
        "rotation error returns before any backoff"
    );
}

/// Row 9a: pinned-UA 403 — one terminal outcome, unmarked.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_pinned_403_emits_one_unmarked_terminal_outcome() {
    let server = MockServer::start().await;
    mount_get(&server, ResponseTemplate::new(403)).await;
    let dl = test_downloader_with_user_agent("QA-Bot/9.9");
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect_err("pinned 403 is terminal");
    let events = log.events();
    assert_eq!(events.len(), 1, "one request, one event: {events:?}");
    assert_outcome(only_outcome(&events), "terminal", 0, Some(403), None);
    assert_eq!(received_count(&server).await, 1);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 9b: always-403 — rotation WARN, then the rotated request's terminal
/// outcome, marked.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_always_403_marks_the_rotated_terminal_outcome() {
    let (server, dl, url) = fixture_default().await;
    mount_get(&server, ResponseTemplate::new(403)).await;

    let (log, _guard) = capture_layer();
    dl.fetch(&url)
        .await
        .expect_err("always-403 exhausts terminally");
    let events = log.events();
    assert_eq!(events.len(), 2, "two requests, two events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_ROTATION);
    assert_eq!(events[0].ua_rotated, None);
    assert_outcome(only_outcome(&events), "terminal", 0, Some(403), Some(true));
    assert_eq!(received_count(&server).await, 2);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 10: a 404 is one terminal outcome.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_404_emits_one_terminal_outcome() {
    let server = MockServer::start().await;
    mount_get(&server, ResponseTemplate::new(404)).await;
    let dl = test_downloader_with_backoff(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect_err("404 is terminal");
    let events = log.events();
    assert_eq!(events.len(), 1, "one request, one event: {events:?}");
    assert_outcome(only_outcome(&events), "terminal", 0, Some(404), None);
    assert_eq!(received_count(&server).await, 1);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 11 + the `clamped` invariant: the retry record carries the ask, the
/// honored wait and the cut — and `clamped` stays exactly
/// `requested_ms > honored_ms`, computed from the captured fields.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_clamped_429_retry_records_ask_honored_and_clamped() {
    let server = MockServer::start().await;
    mount_first_then(
        &server,
        || ResponseTemplate::new(429).insert_header("retry-after", "3600"),
        || ResponseTemplate::new(200).set_body_string("<html>recovered</html>"),
    )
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
    assert_outcome(only_outcome(&events), "success", 1, Some(200), None);
    assert_eq!(received_count(&server).await, 2);
    assert_eq!(observed_waits(&dl), [10]);
}

/// Row 12: exhausted 429 — retry record, then `retries_exhausted` with the
/// last observed status.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_exhausted_429_emits_retry_then_retries_exhausted() {
    let server = MockServer::start().await;
    mount_get(
        &server,
        ResponseTemplate::new(429).insert_header("retry-after", "1"),
    )
    .await;
    let dl = test_downloader_with_backoff(1, 1, 10);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    let err = dl.fetch(&url).await.expect_err("429 forever exhausts");
    assert!(
        matches!(
            err,
            DownloadError::Http {
                status: 429,
                retry_after_ms: Some(10),
                ..
            }
        ),
        "expected Http 429 with honored 10 ms, got {err:?}"
    );
    let events = log.events();
    assert_eq!(events.len(), 2, "two requests, two events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_STATUS);
    assert_eq!(events[0].attempt, Some(0));
    assert_eq!(events[0].ua_rotated, None);
    assert_outcome(
        only_outcome(&events),
        "retries_exhausted",
        1,
        Some(429),
        None,
    );
    assert_eq!(received_count(&server).await, 2);
    assert_eq!(observed_waits(&dl), [10]);
}

/// Row 13: cancelling inside the 429 backoff — NO retry record for the
/// cancelled attempt (the WARN sits after the sleep), one `cancelled`
/// outcome carrying the last observed status. #3467 flips the return
/// value this row used to pin: the cancelled wait returns
/// `DownloadError::Cancelled`, never the Http 429 a real expiry
/// returns, so it can neither teach the gate nor spend an attempt.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_cancel_in_429_backoff_emits_cancelled_without_a_retry_record() {
    let server = MockServer::start().await;
    mount_get(
        &server,
        ResponseTemplate::new(429).insert_header("retry-after", "60"),
    )
    .await;
    let cancel = CancellationToken::new();
    let dl =
        Arc::new(test_downloader_with_backoff(3, 1000, 5000).with_cancel_token(cancel.clone()));
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    let err = fetch_until_cancelled(dl.clone(), url, &server, cancel)
        .await
        .expect_err("a cancelled backoff surfaces the cancellation");
    assert!(
        matches!(err, DownloadError::Cancelled),
        "expected Cancelled (the wait was abandoned, never waited out), got {err:?} (#3467)"
    );
    assert_eq!(
        received_count(&server).await,
        1,
        "no attempt after the cancelled wait"
    );
    assert_eq!(
        observed_waits(&dl),
        [5000],
        "the interrupted wait was recorded by wait_ms"
    );

    let events = log.events();
    assert_eq!(
        events.len(),
        1,
        "one request, one (outcome) event: {events:?}"
    );
    assert_outcome(only_outcome(&events), "cancelled", 0, Some(429), None);
}

/// Row 14: cancelling inside the transport backoff — no transport WARN
/// (it sits after the sleep), one `cancelled` outcome without status,
/// and #3467's `DownloadError::Cancelled` instead of the Timeout a
/// real transport expiry returns.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_cancel_in_transport_backoff_emits_cancelled_without_status() {
    let server = MockServer::start().await;
    mount_always_slow(&server).await;
    let cancel = CancellationToken::new();
    let dl =
        Arc::new(test_downloader_with_timeout(3, 2000, 2000).with_cancel_token(cancel.clone()));
    let url: Url = format!("{}/slow", server.uri()).parse().unwrap();

    let (log, _guard) = capture_layer();
    let err = fetch_until_cancelled(dl.clone(), url, &server, cancel)
        .await
        .expect_err("a cancelled transport backoff surfaces the cancellation");
    assert!(
        matches!(err, DownloadError::Cancelled),
        "expected Cancelled, got {err:?} (#3467)"
    );
    assert_eq!(
        received_count(&server).await,
        1,
        "no attempt after the cancelled wait"
    );
    assert_eq!(
        observed_waits(&dl),
        [2000],
        "the interrupted backoff was recorded by wait_ms"
    );

    let events = log.events();
    assert_eq!(
        events.len(),
        1,
        "one request, one (outcome) event: {events:?}"
    );
    assert_outcome(only_outcome(&events), "cancelled", 0, None, None);
}

/// Mixed A: 429 at attempt 0, transport until exhaustion ⇒ the final
/// outcome is `transport_error` with NO status — `last_error` was reset by
/// the attempt-0 response, then set by the transport tail.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_429_then_transport_exhaustion_emits_transport_error_without_status() {
    let (server, dl, url) = fixture_with_timeout(2, 10, 50).await;
    mount_first_then(
        &server,
        || ResponseTemplate::new(429).insert_header("retry-after", "1"),
        slow_template,
    )
    .await;

    let (log, _guard) = capture_layer();
    let err = dl.fetch(&url).await.expect_err("transport tail exhausts");
    assert!(
        matches!(err, DownloadError::Timeout { .. }),
        "expected Timeout after the 429 reset last_error, got {err:?}"
    );
    let events = log.events();
    assert_eq!(events.len(), 3, "three requests, three events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_STATUS);
    assert_eq!(events[0].status, Some(429));
    assert_eq!(events[0].requested_ms, Some(1000));
    assert_eq!(events[0].honored_ms, Some(50));
    assert_eq!(events[0].clamped, Some(true));
    assert_transport_retry(&events[1], 1, 20);
    assert_outcome(only_outcome(&events), "transport_error", 2, None, None);
    assert_eq!(received_count(&server).await, 3);
    assert_eq!(
        observed_waits(&dl),
        [50, 20],
        "honored 50, then backoff(1)=20"
    );
}

/// Mixed B: transport at attempt 0, 429 until exhaustion ⇒
/// `retries_exhausted` with `status=429` (the final dial DID respond).
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_transport_then_429_exhaustion_emits_retries_exhausted_with_status() {
    let (server, dl, url) = fixture_with_timeout(2, 10, 50).await;
    mount_first_then(&server, slow_template, || {
        ResponseTemplate::new(429).insert_header("retry-after", "1")
    })
    .await;

    let (log, _guard) = capture_layer();
    let err = dl.fetch(&url).await.expect_err("429 tail exhausts");
    assert!(
        matches!(
            err,
            DownloadError::Http {
                status: 429,
                retry_after_ms: Some(50),
                ..
            }
        ),
        "expected Http 429 honored 50, got {err:?}"
    );
    let events = log.events();
    assert_eq!(events.len(), 3, "three requests, three events: {events:?}");
    assert_transport_retry(&events[0], 0, 10);
    assert_eq!(events[1].message, MSG_RETRY_STATUS);
    assert_eq!(events[1].attempt, Some(1));
    assert_eq!(events[1].status, Some(429));
    assert_outcome(
        only_outcome(&events),
        "retries_exhausted",
        2,
        Some(429),
        None,
    );
    assert_eq!(received_count(&server).await, 3);
    assert_eq!(
        observed_waits(&dl),
        [10, 50],
        "backoff(0)=10, then honored 50"
    );
}

/// #3469: a WAF phase-2 snippet read that fails mid-body exits
/// `fetch_inner` with exactly ONE representation — the existing
/// `transport_error` attempt outcome carrying the response status, and
/// the read error returned unchanged. No second outcome, no WAF
/// verdict: the single classified event is the whole story.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_waf_snippet_read_failure_emits_one_transport_error_outcome() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    ensure_waf_inspector();
    // Raw origin: a 403 (a T2 status, so phase 2 reads the body) whose
    // Content-Length promises 100 bytes but whose socket closes after
    // 3 — the bounded snippet stream errors instead of completing.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the fixture binds");
    let addr = listener.local_addr().expect("the fixture has an address");
    let origin = tokio::spawn(async move {
        let (mut socket, _) = listener
            .accept()
            .await
            .expect("the fixture accepts the fetch");
        let mut buf = [0_u8; 1024];
        let _ = socket.read(&mut buf).await;
        socket
            .write_all(
                b"HTTP/1.1 403 Forbidden\r\nContent-Type: text/html\r\nContent-Length: 100\r\nConnection: close\r\n\r\nabc",
            )
            .await
            .expect("the fixture answers");
        socket.shutdown().await.expect("the fixture closes");
    });

    let dl = test_downloader_with_backoff(3, 10, 50);
    let url: Url = format!("http://{addr}/").parse().unwrap();
    let (log, _guard) = capture_layer();
    let err = dl
        .fetch(&url)
        .await
        .expect_err("the truncated snippet read fails the fetch");
    origin.await.expect("the fixture task completes");
    assert!(
        !matches!(err, DownloadError::WafChallenge(_)),
        "a snippet read failure is not a WAF verdict, got {err:?} (#3469)"
    );
    let events = log.events();
    assert_eq!(
        events.len(),
        1,
        "one request, one classified event — a single representation: {events:?}"
    );
    assert_outcome(only_outcome(&events), "transport_error", 0, Some(403), None);
}

/// S7 (#3490): the rotation WARN must agree with the UA actually sent —
/// its `ua` field is the rotated request's UA, fired only when that
/// retry is really dispatched (exactly 2 requests here).
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn rotation_warn_agrees_with_the_ua_actually_sent() {
    let (server, dl, url) = fixture_default().await;
    let first_ua = mount_first_attempt_then_distinct_ua(
        &server,
        403,
        ResponseTemplate::new(200).set_body_string("<html>rotated</html>"),
    )
    .await;
    let (log, _guard) = capture_layer();
    dl.fetch(&url)
        .await
        .expect("the distinct-UA retry recovers");
    let events = log.events();
    let warns: Vec<_> = events
        .iter()
        .filter(|e| e.message == MSG_RETRY_ROTATION)
        .collect();
    assert_eq!(warns.len(), 1, "one rotation WARN: {events:?}");
    let announced = warns[0]
        .ua
        .as_deref()
        .expect("the WARN carries its ua field");
    let sent = rotated_second_ua(&server, &first_ua).await;
    assert_eq!(announced, sent, "the WARN's ua must equal the UA sent");
}
