//! #3313 PR-1b — permanent characterization of a 503 ladder, per Retry-After
//! header form, against UNMODIFIED production behaviour.
//!
//! One parametrized loop over the six header forms. Every form must show
//! the same hits and the same exponential waits: on 503 the ladder reads
//! the header only for the gate signal, never for the delay. The signal is
//! the one thing that differs per form, and it is invisible in the log —
//! it rides the final error (`Http.retry_after_ms`) to the gate.
//!
//! These asserts pin BEHAVIOUR only (hits, waits, error variant, signal).
//! The event-field asserts live in their own commit and must not merge
//! into this file.

use wiremock::{MockServer, ResponseTemplate};

use super::test_support::{
    mount_get, observed_waits, received_count, test_downloader_with_backoff,
};
use super::*;

/// Backoff knobs for every row: ceiling `min(500, 10_000) = 500`, so the
/// exponential steps are exactly 100 ms then 200 ms and any honoured
/// header value is visible against them.
const MAX_RETRIES: u32 = 2;
const BACKOFF_BASE_MS: u64 = 100;
const BACKOFF_MAX_MS: u64 = 500;
/// The exponential waits a 503 ladder must sleep, whatever the header says.
const EXPECTED_WAITS: [u64; 2] = [100, 200];
/// Far-future HTTP-date fixture (2042-01-01), pinned like the #3311 rows.
const FUTURE_HTTP_DATE: &str = "Wed, 01 Jan 2042 00:00:00 GMT";

/// One 503 flavour: its label, the raw header (`None` = absent) and the
/// gate signal the exhausted ladder must carry out.
struct Row {
    label: &'static str,
    header: Option<&'static str>,
    signal: Option<u64>,
}

/// Run one always-503 fetch and return (hits, waits, final error).
async fn run_503(header: Option<&str>) -> (usize, Vec<u64>, DownloadError) {
    let server = MockServer::start().await;
    let mut template = ResponseTemplate::new(503);
    if let Some(header) = header {
        template = template.insert_header("retry-after", header);
    }
    mount_get(&server, template).await;

    let downloader = test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, BACKOFF_MAX_MS);
    let url: Url = server.uri().parse().expect("the fixture uri parses");
    let err = downloader
        .fetch(&url)
        .await
        .expect_err("an always-503 ladder exhausts");
    (
        received_count(&server).await,
        observed_waits(&downloader),
        err,
    )
}

/// Assert the exhausted error is the Http 503 carrying `signal`.
fn assert_exhausted_503(err: &DownloadError, signal: Option<u64>, label: &str) {
    match err {
        DownloadError::Http {
            status,
            message,
            retry_after_ms,
        } => {
            assert_eq!(*status, 503, "{label}: final status");
            assert_eq!(
                message, "retries exhausted at status 503",
                "{label}: final message"
            );
            assert_eq!(
                *retry_after_ms, signal,
                "{label}: final error variant and gate signal"
            );
        },
        other => panic!("{label}: expected Http 503, got {other:?}"),
    }
}

/// The six header forms: hits, waits and the final error are identical
/// across rows; only the gate signal differs. For `0` the signal is the
/// zero floor at the final attempt (400 ms step + jitter < 100 ms, capped
/// at the 500 ms ceiling), so it is asserted as the range the floor can
/// produce, never as one jitter value.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_503_ladder_characterizes_every_retry_after_form() {
    let rows = [
        Row {
            label: "absent",
            header: None,
            signal: None,
        },
        Row {
            label: "five",
            header: Some("5"),
            signal: Some(BACKOFF_MAX_MS),
        },
        Row {
            label: "3600",
            header: Some("3600"),
            signal: Some(BACKOFF_MAX_MS),
        },
        Row {
            label: "future-date",
            header: Some(FUTURE_HTTP_DATE),
            signal: Some(BACKOFF_MAX_MS),
        },
        Row {
            label: "zero",
            header: Some("0"),
            signal: None,
        },
        Row {
            label: "garbage",
            header: Some("garbage"),
            signal: None,
        },
    ];
    for row in rows {
        let (hits, waits, err) = run_503(row.header).await;
        assert_eq!(hits, 3, "{}: 1 + max_retries requests", row.label);
        assert_eq!(
            waits, EXPECTED_WAITS,
            "{}: exponential waits only",
            row.label
        );
        if row.label == "zero" {
            match &err {
                DownloadError::Http {
                    status: 503,
                    retry_after_ms: Some(signal),
                    ..
                } => {
                    assert!(
                        (400..=BACKOFF_MAX_MS).contains(signal),
                        "zero: signal {signal} must be the zero floor in 400..=500"
                    );
                },
                other => panic!("zero: expected Http 503 with a floored signal, got {other:?}"),
            }
        } else {
            assert_exhausted_503(&err, row.signal, row.label);
        }
    }
}

/// The mandatory row, named on its own so a regression cannot hide inside
/// the table: a 503 asking for one hour still sleeps the exponential.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_503_with_retry_after_3600_still_sleeps_the_exponential() {
    let (hits, waits, err) = run_503(Some("3600")).await;
    assert_eq!(hits, 3);
    assert_eq!(
        waits, EXPECTED_WAITS,
        "the hour ask must not be slept on 503"
    );
    assert_exhausted_503(&err, Some(BACKOFF_MAX_MS), "3600");
}

/// #3422 — the 503 sibling of the 429 clamp pin
/// (`tests/retry_after_ceiling_test.rs` pins the 429 `honored_ms` at the
/// literal 10_000 ceiling): a 503 asking for an hour carries the CLAMPED
/// honored wait out on its final error as the gate signal, while the
/// ladder itself still sleeps only its exponential step. The literal is
/// the contract — reading the ceiling constant would assert
/// `min(x, C) == C`.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_503_retry_after_signal_is_clamped_to_the_scraping_ceiling() {
    let server = MockServer::start().await;
    mount_get(
        &server,
        ResponseTemplate::new(503).insert_header("retry-after", "3600"),
    )
    .await;
    // Operator cap far above the ceiling, as in the 429 E2E, so the
    // clamp — not the cap — decides the signal.
    let downloader = test_downloader_with_backoff(1, 10, 60_000);
    let url: Url = server.uri().parse().expect("the fixture uri parses");
    let err = downloader
        .fetch(&url)
        .await
        .expect_err("an always-503 ladder exhausts");
    assert_eq!(
        received_count(&server).await,
        2,
        "one attempt plus its retry"
    );
    assert_eq!(
        observed_waits(&downloader),
        [10],
        "the ladder sleeps the exponential step, never the honored header"
    );
    assert_exhausted_503(&err, Some(10_000), "3600-clamped");
}
