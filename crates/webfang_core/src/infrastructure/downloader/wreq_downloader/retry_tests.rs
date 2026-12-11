//! Wait-policy unit tests for the retry ladder, extracted from `retry.rs`
//! (#3313 PR-1a): a pure move so `retry.rs` stays under the 500-line ratchet
//! once the outcome helpers land there. No assertion changed; the moved
//! tests keep the exact visibility they had inside `retry.rs` (`pub(super)`
//! items of the `retry` module are visible here because this module is
//! also a child of `wreq_downloader`).

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::retry::BackoffWait;
use super::*;

/// A downloader whose token never fires waits the full delay: the
/// historical behaviour, byte for byte.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn uncancelled_wait_elapses() {
    let dl = WreqDownloader::from_client(new_test_client(), 5, 5);
    let started = std::time::Instant::now();
    assert_eq!(
        dl.sleep_before_retry(0, 40).await,
        BackoffWait::Elapsed,
        "no token: the wait must elapse"
    );
    assert!(started.elapsed() >= Duration::from_millis(40));
}

/// A fired token cuts the wait immediately instead of letting the ladder
/// keep its budget after the operator asked to stop.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn fired_token_cuts_the_wait() {
    let dl = WreqDownloader::from_client(new_test_client(), 5, 5);
    let cancel = CancellationToken::new();
    let dl = dl.with_cancel_token(cancel.clone());
    cancel.cancel();
    let started = std::time::Instant::now();
    assert_eq!(
        dl.sleep_before_retry(0, 40_000).await,
        BackoffWait::Cancelled,
        "a fired token must cut the backoff instead of sleeping 40 s"
    );
    assert!(started.elapsed() < Duration::from_millis(5_000));
}

/// The final attempt never waits: the loop is about to exit and the delay
/// would only add dead latency.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn final_attempt_skips_the_wait() {
    let dl = WreqDownloader::from_client(new_test_client(), 5, 5);
    let cancel = CancellationToken::new();
    let dl = dl.with_cancel_token(cancel.clone());
    assert_eq!(
        dl.sleep_before_retry(3, 40).await,
        BackoffWait::Elapsed,
        "attempt == max_retries must skip the wait even with a live token"
    );
    cancel.cancel();
}

/// Minimal client for the wait-policy unit tests: the client is never
/// dialled here, only held.
fn new_test_client() -> wreq::Client {
    wreq::Client::builder().build().expect("test client")
}
