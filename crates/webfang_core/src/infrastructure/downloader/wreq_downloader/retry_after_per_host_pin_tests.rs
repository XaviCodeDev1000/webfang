//! Pin for epic #3576 Fase 2 / #3510 (rama rechazo; decision (b) registrada en
//! #3576 comment 7728109968): the `Retry-After` signal is PER-REQUEST. A 429's
//! honored delay belongs to that request's own retry ladder only — the next
//! request to the SAME host is dispatched immediately; no per-host pause
//! exists in the fetch path (p4-run1 observed zero Retry-After headers, so the
//! fourth policy was rejected, not adopted).

use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::test_support::{
    ensure_waf_inspector, observed_waits, received_count, test_downloader_with_backoff,
};
use super::*;

/// `/limited` always answers 429 with a huge `Retry-After` (clamped to the
/// 50 ms backoff ceiling here); `/ok` answers 200. After `/limited` exhausts
/// its ladder (2 requests, one honored wait), `/ok` on the same server is
/// served immediately: the wait count does not grow, so no per-host pause
/// leaked from the 429.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn retry_after_is_per_request_not_per_host() {
    ensure_waf_inspector();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/limited"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "3600"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/ok"))
        .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
        .mount(&server)
        .await;

    let dl = test_downloader_with_backoff(1, 10, 50);
    let base: Url = server.uri().parse().unwrap();

    let err = dl
        .fetch(&base.join("/limited").unwrap())
        .await
        .expect_err("the always-429 path exhausts its ladder");
    assert!(
        matches!(err, DownloadError::Http { status: 429, .. }),
        "exhaustion reports the last observed status 429, got {err:?}"
    );
    assert_eq!(
        observed_waits(&dl),
        [50],
        "the 429's Retry-After is honored (clamped to the 50 ms ceiling) for THIS request only"
    );

    dl.fetch(&base.join("/ok").unwrap())
        .await
        .expect("the next request to the same host is dispatched immediately");
    assert_eq!(
        observed_waits(&dl),
        [50],
        "no additional wait after the 429: no per-host pause in the fetch path"
    );
    assert_eq!(
        received_count(&server).await,
        3,
        "2 x /limited (attempt + retry) + 1 x /ok"
    );
}
