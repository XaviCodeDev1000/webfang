//! #3313 PR-1a — characterization (tail rows) of `WreqDownloader::fetch_inner`.
//!
//! Companion to `retry_characterization_tests`: rotation-error, terminal,
//! retry-success, cancellation and mixed-tail rows of the same matrix.
//! Hits / `observed_waits_ms` / returned variant only — events are asserted
//! in `retry_outcome_matrix_tests`. Recorded against the unmodified ladder;
//! these numbers must stay identical when the outcome events land.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::test_support::{
    observed_waits, received_count, test_downloader, test_downloader_with_backoff,
    test_downloader_with_timeout, test_downloader_with_user_agent, until_first_hit,
};
use super::wiremock_fetch_tests::RawHeaderEquals;
use super::*;

/// Row 8: the rotated dial itself fails in transport — that error surfaces
/// at once (no ladder), after exactly two hits and no wait.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_rotated_dial_transport_failure_returns_the_transport_error_without_a_wait() {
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

    let err = dl
        .fetch(&url)
        .await
        .expect_err("the rotated dial times out");
    assert!(
        matches!(err, DownloadError::Timeout { .. }),
        "expected the rotated dial's transport Timeout, got {err:?}"
    );
    assert_eq!(received_count(&server).await, 2);
    assert!(
        observed_waits(&dl).is_empty(),
        "rotation error returns before any backoff"
    );
}

/// Row 9a: a pinned-UA 403 is terminal after one hit.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_pinned_403_is_terminal_after_one_request_without_a_wait() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    let dl = test_downloader_with_user_agent("QA-Bot/9.9");
    let url: Url = server.uri().parse().unwrap();

    let err = dl.fetch(&url).await.expect_err("pinned 403 is terminal");
    assert!(
        matches!(err, DownloadError::Http { status: 403, .. }),
        "expected Http 403, got {err:?}"
    );
    assert_eq!(received_count(&server).await, 1);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 9b: an always-403 origin costs default + rotated, then terminal.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn an_always_403_origin_costs_two_requests_and_returns_http_403() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;
    let dl = test_downloader();
    let url: Url = server.uri().parse().unwrap();

    let err = dl
        .fetch(&url)
        .await
        .expect_err("always-403 exhausts terminally");
    assert!(
        matches!(err, DownloadError::Http { status: 403, .. }),
        "expected Http 403, got {err:?}"
    );
    assert_eq!(received_count(&server).await, 2);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 10: a 404 is terminal after one hit.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_404_is_terminal_after_one_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let dl = test_downloader_with_backoff(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let err = dl.fetch(&url).await.expect_err("404 is terminal");
    assert!(
        matches!(err, DownloadError::Http { status: 404, .. }),
        "expected Http 404, got {err:?}"
    );
    assert_eq!(received_count(&server).await, 1);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 11: the honored wait is slept (clamped to the 10 ms ceiling here),
/// then the recovery answers.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_429_retry_waits_the_honored_delay_then_recovers() {
    let server = MockServer::start().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let scripted = Arc::clone(&hits);
    Mock::given(method("GET"))
        .respond_with(move |_req: &wiremock::Request| {
            if scripted.fetch_add(1, Ordering::SeqCst) == 0 {
                ResponseTemplate::new(429).insert_header("retry-after", "1")
            } else {
                ResponseTemplate::new(200).set_body_string("<html>recovered</html>")
            }
        })
        .mount(&server)
        .await;
    let dl = test_downloader_with_backoff(2, 1, 10);
    let url: Url = server.uri().parse().unwrap();

    let page = dl.fetch(&url).await.expect("the retry recovers");
    assert_eq!(page.status, 200);
    assert_eq!(received_count(&server).await, 2);
    assert_eq!(observed_waits(&dl), [10], "max(honored=10, backoff(0)=1)");
}

/// Row 12: an exhausted 429 ladder surfaces Http 429 carrying the honored
/// signal of the last response.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn an_exhausted_429_ladder_returns_http_429_with_the_honored_signal() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "1"))
        .mount(&server)
        .await;
    let dl = test_downloader_with_backoff(1, 1, 10);
    let url: Url = server.uri().parse().unwrap();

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
    assert_eq!(received_count(&server).await, 2);
    assert_eq!(observed_waits(&dl), [10]);
}

/// Row 13: cancelling inside the 429 backoff starts no new attempt and —
/// the characterization baseline — surfaces the last HTTP error via
/// `exhausted_error`, NOT `Cancelled`. (The event label changes in PR-1a;
/// this return value must not.)
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn cancelling_during_a_429_backoff_returns_the_http_error_and_starts_no_new_attempt() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "60"))
        .mount(&server)
        .await;
    let cancel = CancellationToken::new();
    // Ceiling min(5000, 10_000): the 60 s ask is honored as a 5 s wait —
    // long enough to cancel inside it, short enough to bound the test.
    let dl =
        Arc::new(test_downloader_with_backoff(3, 1000, 5000).with_cancel_token(cancel.clone()));
    let url: Url = server.uri().parse().unwrap();
    let task = tokio::spawn({
        let dl = Arc::clone(&dl);
        async move { dl.fetch(&url).await }
    });
    until_first_hit(&server).await;
    cancel.cancel();

    let err = task
        .await
        .expect("fetch task joins")
        .expect_err("a cancelled backoff still surfaces the HTTP error");
    assert!(
        matches!(
            err,
            DownloadError::Http {
                status: 429,
                retry_after_ms: Some(5000),
                ..
            }
        ),
        "expected Http 429 honored 5000 (NOT Cancelled), got {err:?}"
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
}

/// Row 14: cancelling inside the transport backoff likewise surfaces the
/// transport error, with the interrupted wait recorded by `wait_ms`.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn cancelling_during_a_transport_backoff_returns_the_timeout_and_starts_no_new_attempt() {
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
    let task = tokio::spawn({
        let dl = Arc::clone(&dl);
        async move { dl.fetch(&url).await }
    });
    until_first_hit(&server).await;
    cancel.cancel();

    let err = task
        .await
        .expect("fetch task joins")
        .expect_err("a cancelled transport backoff surfaces the timeout");
    assert!(
        matches!(err, DownloadError::Timeout { .. }),
        "expected Timeout (NOT Cancelled), got {err:?}"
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
}

/// Mixed A: 429 first, then transport until exhaustion. The response at
/// attempt 0 resets `last_error`, so the surfaced error is the transport one.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_429_then_transport_exhaustion_returns_the_transport_error() {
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

    let err = dl.fetch(&url).await.expect_err("transport tail exhausts");
    assert!(
        matches!(err, DownloadError::Timeout { .. }),
        "expected Timeout after the 429 reset last_error, got {err:?}"
    );
    assert_eq!(received_count(&server).await, 3);
    assert_eq!(
        observed_waits(&dl),
        [50, 20],
        "honored 50, then backoff(1)=20"
    );
}

/// Mixed B: transport first, then 429 until exhaustion. The surfaced error
/// is the final Http 429 with its honored signal.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_transport_then_429_exhaustion_returns_http_429_with_signal() {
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
    assert_eq!(received_count(&server).await, 3);
    assert_eq!(
        observed_waits(&dl),
        [10, 50],
        "backoff(0)=10, then honored 50"
    );
}
