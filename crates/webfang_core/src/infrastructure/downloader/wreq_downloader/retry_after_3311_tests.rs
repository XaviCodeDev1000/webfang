//! #3311 — the declared outcomes for every `Retry-After` form.
//!
//! Child of `retry_after_tests` (same fixtures, same helpers): split out
//! because the parent file sits at the 500-line ratchet and grows by
//! declaration, never by widening the baseline. Hosts also the #3293 model
//! (`model_honored_ms`) the parent's forms/random tests check against.

use super::super::retry::{RetryAfterCase, RetryAfterReading, RetryLogRecord};
use super::*;

/// HTTP-date far in the future (2042-01-01 is a Wednesday). A constant, not
/// `now + 1h`: the pinned rows must be deterministic whenever the suite runs.
const FUTURE_HTTP_DATE: &str = "Wed, 01 Jan 2042 00:00:00 GMT";

/// The canonical past date: Sunday 1994-11-06 08:49:37 GMT (the fixture the
/// embeddings stack pins its verdicts against).
const PAST_HTTP_DATE: &str = "Sun, 06 Nov 1994 08:49:37 GMT";

/// The jitter shape, restated for the parent's model: the wiremock fixture's
/// (host, path, attempt) hashed exactly as production hashes (host, path,
/// attempt). The VALUE is pinned literally in
/// `explicit_zero_and_past_date_get_floor_plus_jitter` below, so a change to
/// the production inputs fails there even though this restatement tracks it.
pub(super) fn model_jitter_ms(attempt: u32, span_ms: u64) -> u64 {
    if span_ms == 0 {
        return 0;
    }
    // Same explicit FNV-1a layout as production `zero_jitter_ms` (host, 0,
    // path, 0, attempt LE). Restated, not called, so the model stays an
    // independent derivation; the literal pin below catches layout drift.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
    };
    feed(b"127.0.0.1");
    feed(&[0]);
    feed(b"/");
    feed(&[0]);
    feed(&attempt.to_le_bytes());
    hash % span_ms
}

/// The honoured value, derived INDEPENDENTLY of the parser (#3293 review,
/// #3311 outcomes).
///
/// The product is computed in `u128` so the model cannot reuse the
/// `saturating_mul` it is validating — a model that shares the operation
/// under test is a tautology, and this file already had to learn that once
/// with the bound. Numeric forms clamp in `u128`; overflow clamps to the
/// ceiling; `0` and the past-date constant take the floor-plus-jitter shape
/// (step restated here, jitter restated above — its exact value pinned in
/// the zero test below); anything else instructs nothing (`None`).
pub(super) fn model_honored_ms(
    raw: Option<&str>,
    ceiling_ms: u64,
    attempt: u32,
    backoff_base_ms: u64,
    backoff_max_ms: u64,
) -> Option<u64> {
    let step = backoff_base_ms
        .saturating_mul(2u64.pow(attempt))
        .min(backoff_max_ms);
    let zero_floor = || {
        step.saturating_add(model_jitter_ms(attempt, backoff_base_ms))
            .min(step.max(ceiling_ms))
    };
    let value = raw?.trim();
    if value.is_empty() {
        return None;
    }
    match value.parse::<u64>() {
        Ok(0) => Some(zero_floor()),
        Ok(secs) => Some(
            u64::try_from((u128::from(secs) * 1_000).min(u128::from(ceiling_ms)))
                .expect("the clamp is at most ceiling_ms"),
        ),
        Err(err) if *err.kind() == std::num::IntErrorKind::PosOverflow => Some(ceiling_ms),
        Err(_) if value == PAST_HTTP_DATE => Some(zero_floor()),
        Err(_) => None,
    }
}

/// Serve one raw HTTP response head (duplicated headers included, which
/// `ResponseTemplate` cannot express) and return the honoured value.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
async fn parse_for_raw_response(
    downloader: &WreqDownloader,
    head: &str,
    attempt: u32,
) -> Option<u64> {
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

    let url = url::Url::parse(&format!("http://{addr}/")).expect("the fixture url parses");
    let response = wreq::Client::new()
        .get(format!("http://{addr}/"))
        .send()
        .await
        .expect("the fixture answers every request");
    let honored = downloader
        .retry_after_ms(&url, &response, attempt)
        .honored_ms();
    server.await.expect("the fixture task completes");
    honored
}

/// #3313 phase 1: the verdict table — the case that decided, what each
/// `Retry-After` form ASKS (`requested_ms`, before any ladder policy) and what
/// this ladder HONOURS (`honored_ms`).
///
/// A `None` reading means no instruction was read, so nothing is reported and
/// the exponential step alone decides — but the case still names *why* (absent,
/// empty, unparsable), which is what keeps the one WARN honest. The honoured
/// side comes from the #3293 model, which derives it independently of the
/// parser.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn the_verdict_table_states_what_each_header_asks_and_honours() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);
    let ceiling = RETRY_AFTER_CEILING_MS;
    let zero_floor = model_honored_ms(
        Some("0"),
        ceiling,
        0,
        BACKOFF_BASE_MS,
        RAISED_BACKOFF_MAX_MS,
    )
    .expect("an explicit zero is a reading, never an absence");
    let reading = |requested_ms, honored_ms| {
        Some(RetryAfterReading {
            requested_ms,
            honored_ms,
        })
    };

    let rows: &[(Option<&str>, RetryAfterCase, Option<RetryAfterReading>)] = &[
        // No instruction: no reading, and the case says which kind of silence.
        (None, RetryAfterCase::Absent, None),
        (Some(""), RetryAfterCase::Empty, None),
        (Some("   "), RetryAfterCase::Empty, None),
        (Some("garbage"), RetryAfterCase::Unparsable, None),
        (Some("-5"), RetryAfterCase::Unparsable, None),
        // Delta-seconds: the ask survives the cut, the honoured side is cut.
        (
            Some("5"),
            RetryAfterCase::DeltaSeconds,
            reading(Some(5_000), 5_000),
        ),
        (
            Some("120"),
            RetryAfterCase::DeltaSeconds,
            reading(Some(120_000), ceiling),
        ),
        // "Retry now" in both wire forms: an ask of zero, a floored wait.
        (
            Some("0"),
            RetryAfterCase::Zero,
            reading(Some(0), zero_floor),
        ),
        (
            Some(PAST_HTTP_DATE),
            RetryAfterCase::PastDate,
            reading(Some(0), zero_floor),
        ),
        // The most hostile magnitudes a server can send are asks, not gaps.
        (
            Some("18446744073709551615"),
            RetryAfterCase::DeltaSeconds,
            reading(Some(u64::MAX), ceiling),
        ),
        (
            Some("18446744073709551616"),
            RetryAfterCase::Overflow,
            reading(Some(u64::MAX), ceiling),
        ),
    ];

    for (raw, case, want) in rows {
        let verdict = retry_after_verdict(&downloader, *raw, 0).await;
        assert_eq!(verdict.case, *case, "Retry-After {raw:?} case");
        assert_eq!(verdict.reading, *want, "Retry-After {raw:?} reading");
    }
}

/// #3311 (S2): a future HTTP-date is a long wait, not the 1 s default. The
/// server asks until 2042 and must be cut at the scraping ceiling — at least
/// what delta-seconds of the same instant would honour.
///
/// #3313 phase 1 adds the reading's other side: the ask is the whole distance
/// to that date, reported before the ceiling cut.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_future_http_date_is_cut_at_the_ceiling_not_read_as_one_second() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);

    assert_eq!(
        parse_for(&downloader, Some(FUTURE_HTTP_DATE), 0).await,
        Some(RETRY_AFTER_CEILING_MS),
        "a future HTTP-date must be honoured like delta-seconds and cut at the \
         ceiling (#3311), never collapsed to the 1 s default"
    );

    let verdict = retry_after_verdict(&downloader, Some(FUTURE_HTTP_DATE), 0).await;
    assert_eq!(verdict.case, RetryAfterCase::HttpDate);
    let reading = verdict
        .reading
        .expect("a future date is an instruction, so it carries a reading");
    assert_eq!(reading.honored_ms, RETRY_AFTER_CEILING_MS);
    assert!(
        reading
            .requested_ms
            .is_some_and(|asked| asked > RETRY_AFTER_CEILING_MS),
        "the ask is the distance to that date, not the honoured ceiling: {reading:?}"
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
            parse_for(&downloader, Some(raw), 0).await,
            Some(RETRY_AFTER_CEILING_MS),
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
        let honored = parse_for(&downloader, Some(raw), 0).await;
        assert_eq!(
            downloader.status_retry_delay_ms(0, honored),
            100,
            "Retry-After {raw:?} must fall back to the exponential step alone (#3311)"
        );
    }
}

/// #3311 (S5): an explicit `0` — and a past HTTP-date, which asks for the same
/// instant — must not mean "retry now": the wait is the exponential floor
/// PLUS jitter, strictly above the plain exponential step garbage falls back
/// to, and never above one base span over it.
///
/// The jitter is pinned EXACTLY: 901 ms for (host `127.0.0.1`, path `/`,
/// attempt 0, span 1 000 ms) — the hash inputs production feeds. Changing
/// what feeds the jitter argues here, in the open.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn explicit_zero_and_past_date_get_floor_plus_jitter() {
    const PINNED_JITTER_MS: u64 = 901;

    let downloader = test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, BACKOFF_MAX_MS);
    let budget = RetryBudget::new(MAX_RETRIES, BACKOFF_BASE_MS, BACKOFF_MAX_MS);

    let delay = |honored: Option<u64>| downloader.status_retry_delay_ms(0, honored);
    let garbage_delay = delay(parse_for(&downloader, Some("garbage"), 0).await);
    for (raw, zero_family) in [("0", "delta zero"), (PAST_HTTP_DATE, "past date")] {
        let zero_delay = delay(parse_for(&downloader, Some(raw), 0).await);
        assert_eq!(
            zero_delay,
            garbage_delay + PINNED_JITTER_MS,
            "a {zero_family} takes the exponential floor plus the pinned jitter (#3311 S5)"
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

/// #3311 (S5, endianness row): the attempt above is pinned at attempt 0,
/// where little- and big-endian encodings coincide — so it cannot catch a
/// `to_be_bytes` regression in the FNV layout production feeds. This row
/// pins the same layout at attempt 1, whose encodings already differ
/// (836-ms family at attempt `0x0102` saturates the backoff cap, so the pin
/// sits where the step is still below the cap and the jitter is visible):
/// little-endian is the declared layout, big-endian is the mutation.
/// Changing the attempt encoding argues here, in the open.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn explicit_zero_jitter_pin_distinguishes_attempt_endianness() {
    const ATTEMPT: u32 = 1;
    let downloader = test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, BACKOFF_MAX_MS);
    let budget = RetryBudget::new(MAX_RETRIES, BACKOFF_BASE_MS, BACKOFF_MAX_MS);

    // Ground truth, derived from the declared layout (host, 0, path, 0,
    // attempt LE) over the wiremock fixture — NOT from production code, so
    // a mutation in production cannot move both sides at once.
    let expected_jitter_ms = {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut feed = |bytes: &[u8]| {
            for &byte in bytes {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x100_0000_01b3);
            }
        };
        feed(b"127.0.0.1");
        feed(&[0]);
        feed(b"/");
        feed(&[0]);
        feed(&ATTEMPT.to_le_bytes());
        hash % BACKOFF_BASE_MS
    };
    // The row only discriminates if the two encodings actually differ at
    // this attempt; pin that precondition so a future span change cannot
    // silently re-blind it (the way attempt 0 was blind).
    let big_endian_jitter_ms = {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mut feed = |bytes: &[u8]| {
            for &byte in bytes {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x100_0000_01b3);
            }
        };
        feed(b"127.0.0.1");
        feed(&[0]);
        feed(b"/");
        feed(&[0]);
        feed(&ATTEMPT.to_be_bytes());
        hash % BACKOFF_BASE_MS
    };
    assert_ne!(
        expected_jitter_ms, big_endian_jitter_ms,
        "attempt {ATTEMPT} must distinguish LE from BE or this row pins nothing"
    );

    let delay = |honored: Option<u64>| downloader.status_retry_delay_ms(ATTEMPT, honored);
    let garbage_delay = delay(parse_for(&downloader, Some("garbage"), ATTEMPT).await);
    let zero_delay = delay(parse_for(&downloader, Some("0"), ATTEMPT).await);
    assert_eq!(
        zero_delay,
        garbage_delay + expected_jitter_ms,
        "attempt {ATTEMPT} takes the exponential floor plus the declared-layout jitter (#3311 S5)"
    );
    assert!(
        zero_delay < garbage_delay + BACKOFF_BASE_MS,
        "the jitter is bounded by one base span: {zero_delay} ms"
    );
    assert!(
        zero_delay <= budget.worst_case_wait_ms(ATTEMPT),
        "the floored wait must stay inside the declared bound: {zero_delay} ms"
    );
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
        parse_for_raw_response(&downloader, &head("5", "3600"), 0).await,
        Some(5_000),
        "the first duplicated value (5 s) is the instruction"
    );
    assert_eq!(
        parse_for_raw_response(&downloader, &head("3600", "5"), 0).await,
        Some(RETRY_AFTER_CEILING_MS),
        "swapping the order swaps the outcome: first value wins, cut at the ceiling"
    );
}

/// #3311 (S3/S6) + #3313 phase 1: every anomaly names its case in the ONE
/// retry record, so the forms the old parser merged into one silent 1 s —
/// future date, garbage, overflow — stay distinguishable in production, and
/// `clamped` is true only when a real ask was cut.
///
/// The record is driven directly (`log_retry`) instead of through a DEBUG
/// capture: `tracing`'s callsite interest cache is global, so a `debug!`
/// callsite first reached under an `INFO` subscriber can stay disabled for a
/// later `DEBUG` one — a test that depends on it is order-dependent. The WARN
/// is always enabled, and it is the record production reads.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn each_anomaly_names_its_case_in_the_retry_record() {
    const CASES: [&str; 5] = [
        "overflow",
        "unparsable",
        "empty",
        "http_date",
        "delta_seconds",
    ];

    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);
    let url: url::Url = "http://127.0.0.1/".parse().expect("the fixture url parses");

    for (raw, case, expected, clamped) in [
        (
            "18446744073709551616",
            "overflow",
            Some(RETRY_AFTER_CEILING_MS),
            true,
        ),
        ("garbage", "unparsable", None, false),
        ("", "empty", None, false),
        (
            FUTURE_HTTP_DATE,
            "http_date",
            Some(RETRY_AFTER_CEILING_MS),
            true,
        ),
        ("3600", "delta_seconds", Some(RETRY_AFTER_CEILING_MS), true),
    ] {
        let verdict = retry_after_verdict(&downloader, Some(raw), 0).await;
        assert_eq!(
            verdict.honored_ms(),
            expected,
            "Retry-After {raw:?} honoured outcome"
        );

        let (buffer, guard) = LogBuffer::capture();
        downloader.log_retry(
            &url,
            0,
            &RetryLogRecord {
                status: 429,
                delay_ms: expected.unwrap_or(0),
                verdict_delay: Some(&verdict),
                verdict_logging: Some(&verdict),
                ua_rotated: false,
            },
        );
        drop(guard);
        let out = buffer.text();

        assert!(
            out.contains(&format!("retry_after_case=\"{case}\"")),
            "the retry record for {raw:?} must name its case ({case}): {out}"
        );
        for other in CASES {
            if other != case {
                assert!(
                    !out.contains(&format!("retry_after_case=\"{other}\"")),
                    "the record for {raw:?} must not wear another case's name ({other}): {out}"
                );
            }
        }
        assert_eq!(
            out.contains("clamped=true"),
            clamped,
            "the record's clamped flag for {raw:?}: {out}"
        );
    }
}
