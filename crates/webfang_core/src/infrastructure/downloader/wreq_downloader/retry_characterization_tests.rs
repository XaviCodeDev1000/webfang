//! #3313 PR-1a — behaviour characterization of `WreqDownloader::fetch_inner`.
//!
//! Recorded against the UNMODIFIED ladder (after the T1 test extraction,
//! before any outcome event exists): per matrix row, the hits at the mock,
//! the waits the ladder actually slept (`observed_waits_ms`, recorded inside
//! `wait_ms`), and the returned error variant. These numbers are the
//! "nothing changed" proof for the GREEN commit: the outcome-matrix suite
//! (`retry_outcome_matrix_tests`) asserts the events, this suite asserts
//! that hits/waits/variants stay identical when they land. Tail rows
//! (rotation-error, terminal, cancellation, mixed) live in
//! `retry_characterization_tail_tests`.
//!
//! Row 5b (resolution) is not re-arranged here: its behaviour is already
//! pinned by `ssrf::resolution_pair::a_hung_resolver_spends_its_own_budget_not_the_site_ladder`,
//! and its waits belong to the DNS budget's own `tokio::sleep`, never to
//! `wait_ms` — asserting `observed_waits_ms` there would pin the wrong layer.

use std::time::Duration;

use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::test_support::{
    observed_waits, received_count, test_downloader, test_downloader_with_backoff,
    test_downloader_with_timeout,
};
use super::wiremock_fetch_tests::RawHeaderEquals;
use super::*;

// Install the real WAF inspector on first test access (#996). Idempotent;
// nextest runs each test in its own process, so the binary's startup
// registration does not happen here.
fn ensure_waf_inspector() {
    use crate::domain::waf::set_waf_inspector;
    use crate::infrastructure::http::waf_engine::WafInspector;
    use std::sync::{Arc, OnceLock};
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        set_waf_inspector(Arc::new(WafInspector) as Arc<dyn crate::domain::waf::WafInspectorPort>);
    });
}

/// Row 1: a fetch whose token is already fired dials nothing.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn an_entry_cancelled_fetch_dials_nothing_and_returns_cancelled() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    let cancel = CancellationToken::new();
    cancel.cancel();
    let dl = test_downloader_with_timeout(2, 10, 50).with_cancel_token(cancel);
    let url: Url = server.uri().parse().unwrap();

    let err = dl.fetch(&url).await.expect_err("entry-cancelled fetch");
    assert!(
        matches!(err, DownloadError::Cancelled),
        "expected Cancelled, got {err:?}"
    );
    assert_eq!(
        received_count(&server).await,
        0,
        "no dial may leave the process"
    );
    assert!(observed_waits(&dl).is_empty(), "no wait may be recorded");
}

/// Row 2: a direct 200 is one hit and no wait.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_direct_200_fetches_once_with_no_waits() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>ok</html>"))
        .mount(&server)
        .await;
    let dl = test_downloader_with_backoff(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let page = dl.fetch(&url).await.expect("200 recovers");
    assert_eq!(page.status, 200);
    assert_eq!(received_count(&server).await, 1);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 3: one transport timeout, one backoff wait (10 ms), then recovery.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_transport_failure_retries_once_after_one_backoff_wait() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("late")
                .set_delay(Duration::from_millis(1500)),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(ResponseTemplate::new(200).set_body_string("fast"))
        .mount(&server)
        .await;
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = format!("{}/slow", server.uri()).parse().unwrap();

    let page = dl.fetch(&url).await.expect("the retry recovers");
    assert_eq!(page.html, "fast");
    assert_eq!(received_count(&server).await, 2);
    assert_eq!(
        observed_waits(&dl),
        [10],
        "one recorded backoff of backoff(0)=10 ms"
    );
}

/// Rows 4/15: transport forever — every attempt dials, waits are the
/// exponential steps, and the surfaced error is the last transport error.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn an_exhausted_transport_ladder_dials_every_attempt_and_returns_the_timeout() {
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
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = format!("{}/slow", server.uri()).parse().unwrap();

    let err = dl
        .fetch(&url)
        .await
        .expect_err("transport forever exhausts");
    assert!(
        matches!(err, DownloadError::Timeout { .. }),
        "expected the transport Timeout, got {err:?}"
    );
    assert_eq!(
        received_count(&server).await,
        3,
        "1 + 2 retries hit the mock"
    );
    assert_eq!(
        observed_waits(&dl),
        [10, 20],
        "backoff(0) then backoff(1), none after the last"
    );
}

/// Row 5a: a permanent (builder-class) failure returns at once, no wait.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_permanent_failure_returns_invalid_url_without_waiting() {
    let dl = test_downloader_with_timeout(3, 10, 50);
    let url = Url::parse("ftp://example.com/x").expect("parseable scheme");
    let started = std::time::Instant::now();

    let err = dl.fetch(&url).await.expect_err("ftp must fail");
    assert!(
        matches!(err, DownloadError::InvalidUrl(_)),
        "expected InvalidUrl, got {err:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(2), "must fail fast");
    assert!(observed_waits(&dl).is_empty());
}

/// A challenge answer in the shape real edges use (the gauntlet fixture):
/// control headers plus marker prose — the inspector's phase 2 reads the
/// body, so a header-only mock does not block.
const CHALLENGE_HTML: &str = r#"<html><head><title>Just a moment...</title></head><body><form id="challenge-form">Checking your browser before accessing this site.</form><script src="/cdn-cgi/challenge-platform/h/b/orchestrate/chl_page/v1"></script></body></html>"#;

/// Row 6: a WAF challenge costs one hit and no wait.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_waf_challenge_fails_once_without_a_wait() {
    ensure_waf_inspector();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("cf-mitigated", "challenge")
                .insert_header("server", "cloudflare")
                .insert_header("content-type", "text/html; charset=utf-8")
                .set_body_string(CHALLENGE_HTML),
        )
        .mount(&server)
        .await;
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let err = dl.fetch(&url).await.expect_err("WAF must surface");
    assert!(
        matches!(err, DownloadError::WafChallenge(_)),
        "expected WafChallenge, got {err:?}"
    );
    assert_eq!(received_count(&server).await, 1);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 7: 403 then rotated-UA 200 — two hits, no wait.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_rotated_403_recovery_fetches_twice_without_a_wait() {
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
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>rotated</html>"))
        .expect(1)
        .mount(&server)
        .await;
    let dl = test_downloader();
    let url: Url = server.uri().parse().unwrap();

    let page = dl.fetch(&url).await.expect("the rotation recovers");
    assert_eq!(page.status, 200);
    assert_eq!(received_count(&server).await, 2);
    assert!(observed_waits(&dl).is_empty());
}
