//! #3311 — the declared outcomes for every `Retry-After` form.
//!
//! Child of `retry_after_tests` (same fixtures, same helpers): split out
//! because the parent file sits at the 500-line ratchet and grows by
//! declaration, never by widening the baseline.

use super::*;

/// HTTP-date far in the future (2042-01-01 is a Wednesday). A constant, not
/// `now + 1h`: the row must be deterministic whenever the suite runs.
const FUTURE_HTTP_DATE: &str = "Wed, 01 Jan 2042 00:00:00 GMT";

/// The canonical past date: Sunday 1994-11-06 08:49:37 GMT (the fixture the
/// embeddings stack pins its verdicts against).
const PAST_HTTP_DATE: &str = "Sun, 06 Nov 1994 08:49:37 GMT";

/// Serve one raw HTTP response head (duplicated headers included, which
/// `ResponseTemplate` cannot express) and return the honoured value.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
async fn parse_for_raw_response(downloader: &WreqDownloader, head: &str) -> u64 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the fixture binds");
    let addr = listener.local_addr().expect("the fixture has an address");
    let head = head.to_string();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("the fixture accepts");
        let mut buf = [0_u8; 1024];
        let _ = socket.read(&mut buf).await;
        socket
            .write_all(head.as_bytes())
            .await
            .expect("the fixture answers");
    });

    let response = wreq::Client::new()
        .get(format!("http://{addr}/"))
        .send()
        .await
        .expect("the fixture answers every request");
    let honored = downloader.retry_after_ms(&response);
    server.await.expect("the fixture task completes");
    honored
}

/// #3311 (S2): a future HTTP-date is a long wait, not the 1 s default. The
/// server asks until 2042 and must be cut at the scraping ceiling — at least
/// what delta-seconds of the same instant would honour.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_future_http_date_is_cut_at_the_ceiling_not_read_as_one_second() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);

    assert_eq!(
        parse_for(&downloader, Some(FUTURE_HTTP_DATE)).await,
        RETRY_AFTER_CEILING_MS,
        "a future HTTP-date must be honoured like delta-seconds and cut at the \
         ceiling (#3311), never collapsed to the 1 s default"
    );
}

/// #3311 (S6): delta-seconds that overflow `u64` are the most hostile value a
/// server can send, and today they get the SHORTEST wait the ladder can
/// produce. Declared policy: clamp to the ceiling.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_u64_overflowing_delta_is_clamped_to_the_ceiling() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);

    for raw in ["18446744073709551616", "99999999999999999999999"] {
        assert_eq!(
            parse_for(&downloader, Some(raw)).await,
            RETRY_AFTER_CEILING_MS,
            "Retry-After {raw:?} overflows u64 and must clamp to the ceiling (#3311)"
        );
    }
}

/// #3311 (S3): garbage, empty and negative values are not server instructions —
/// the ladder falls back to its exponential step alone. The small knobs make
/// the step (100 ms) distinguishable from the historical 1 s default cut at
/// the 500 ms ceiling, which is what the current code honours instead.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn garbage_empty_and_negative_fall_back_to_the_exponential_step() {
    let downloader = test_downloader_with_backoff(MAX_RETRIES, 100, 500);

    for raw in ["garbage", "", "-5"] {
        let honored = parse_for(&downloader, Some(raw)).await;
        assert_eq!(
            downloader.status_retry_delay_ms(0, Some(honored)),
            100,
            "Retry-After {raw:?} must fall back to the exponential step alone (#3311)"
        );
    }
}

/// #3311 (S5): an explicit `0` — and a past HTTP-date, which asks for the same
/// instant — must not mean "retry now": the wait is the exponential floor
/// PLUS jitter, strictly above the plain exponential step garbage falls back
/// to, and never above one base span over it.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn explicit_zero_and_past_date_get_floor_plus_jitter() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, BACKOFF_MAX_MS);
    let budget = RetryBudget::new(MAX_RETRIES, BACKOFF_BASE_MS, BACKOFF_MAX_MS);

    let delay = |honored: u64| downloader.status_retry_delay_ms(0, Some(honored));
    let garbage_delay = delay(parse_for(&downloader, Some("garbage")).await);
    for (raw, zero_family) in [("0", "delta zero"), (PAST_HTTP_DATE, "past date")] {
        let zero_delay = delay(parse_for(&downloader, Some(raw)).await);
        assert!(
            zero_delay > garbage_delay,
            "a {zero_family} must wait strictly longer than the plain exponential \
             step (floor + jitter, #3311): {zero_delay} ms vs {garbage_delay} ms"
        );
        assert!(
            zero_delay < garbage_delay + BACKOFF_BASE_MS,
            "the jitter is bounded by one base span: {zero_delay} ms"
        );
        assert!(
            zero_delay <= budget.worst_case_wait_ms(0),
            "the floored wait must stay inside the declared bound: {zero_delay} ms"
        );
    }
}

/// #3311 (S1, duplicated header row): when a response carries `Retry-After`
/// twice, the FIRST value is the instruction — `HeaderMap::get` semantics,
/// declared here so a future header-map change has to argue with a test. Both
/// orders are pinned: first-wins is only distinguishable from last-wins (and
/// from combine) when swapping the values swaps the outcome.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_duplicated_retry_after_reads_the_first_value() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);
    let head = |first: &str, second: &str| {
        format!(
            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: {first}\r\nRetry-After: {second}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    };

    assert_eq!(
        parse_for_raw_response(&downloader, &head("5", "3600")).await,
        5_000,
        "the first duplicated value (5 s) is the instruction"
    );
    assert_eq!(
        parse_for_raw_response(&downloader, &head("3600", "5")).await,
        RETRY_AFTER_CEILING_MS,
        "swapping the order swaps the outcome: first value wins, cut at the ceiling"
    );
}
