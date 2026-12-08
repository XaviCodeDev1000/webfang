//! #3293 — the page ladder's worst case, measured instead of asserted.
//!
//! `RetryBudget::ladder_ceiling` is what the crawl engine tolerates without
//! declaring `crawl stalled`; the ladder is what `WreqDownloader::fetch_inner`
//! actually sleeps. These tests drive the SAME functions the fetch path uses —
//! `parse_retry_after_ms` (over a real response), `status_retry_delay_ms` and
//! `RetryBudget` — and compare the sum with the bound.
//!
//! # Why the sleep decisions and not a paused clock
//!
//! `tokio::time::pause` is not available in this crate: the workspace pins
//! `tokio = { features = ["full"] }`, and `test-util` is deliberately NOT part
//! of `full`. Pausing would not help anyway — the sleeps sit inside
//! `WreqDownloader::fetch_inner` around real dials, and a paused clock
//! auto-advances on any park, including while awaiting real I/O, which is
//! exactly what a wiremock response does. So the ladder's delay decision is
//! lifted into `status_retry_delay_ms` (one line of production code, no seam
//! invented) and summed here: what the path WOULD sleep per attempt, at its
//! worst, with zero wall clock spent.

use std::time::Duration;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::test_support::test_downloader_with_backoff;
use super::WreqDownloader;
use crate::domain::site::{RetryBudget, RETRY_AFTER_CEILING_MS};
use crate::infrastructure::observability::test_log_capture::LogBuffer;

/// Mirrors `domain::site`'s rotation term (`pub(crate)`, so this test restates
/// the number the bound charges — as it must, to stay independent of it).
const UA_ROTATION_ATTEMPTS: u32 = 1;

/// Production retry knobs: 3 retries, 1 s doubling capped at 10 s.
const MAX_RETRIES: u32 = 3;
const BACKOFF_BASE_MS: u64 = 1_000;
const BACKOFF_MAX_MS: u64 = 10_000;
/// The same ladder with `--backoff-max-ms` raised ABOVE the scraping ceiling.
/// Used by the clamp tests on purpose: at the production default the operator's
/// cap and the domain ceiling are both 10 s, so a pre-#3293 ladder (which capped
/// the header at `backoff_max_ms` alone) would coincidentally agree and prove
/// nothing. With 60 s here the two policies are distinguishable.
const RAISED_BACKOFF_MAX_MS: u64 = 60_000;
/// The operator's own backoff cap set BELOW this stack's 1 s `Retry-After`
/// default — the only arrangement in which the default itself can be clamped,
/// and therefore the only one where clamping the DEFAULT can be mistaken for
/// clamping a server instruction (#3293).
const SUB_DEFAULT_BACKOFF_MAX_MS: u64 = 500;
/// The client's TOTAL request timeout (`--timeout` default).
const FETCH_CEILING: Duration = Duration::from_secs(30);

/// Serve one response carrying `retry_after` (raw header text, `None` = absent)
/// and return the honoured value the FETCH PATH computes for it.
///
/// This drives `WreqDownloader::retry_after_ms`, the function `fetch_inner`
/// calls, so the clamp's call site is under test and not only the adapter.
async fn parse_for(downloader: &WreqDownloader, retry_after: Option<&str>) -> u64 {
    let server = MockServer::start().await;
    let mut template = ResponseTemplate::new(429);
    if let Some(value) = retry_after {
        template = template.insert_header("retry-after", value);
    }
    Mock::given(method("GET"))
        .respond_with(template)
        .mount(&server)
        .await;

    let response = wreq::Client::new()
        .get(server.uri())
        .send()
        .await
        .expect("the fixture answers every request");
    downloader.retry_after_ms(&response)
}

/// The honoured value, derived INDEPENDENTLY of the parser (#3293 review).
///
/// The product is computed in `u128` so the model cannot reuse the
/// `saturating_mul` it is validating — a model that shares the operation under
/// test is a tautology, and this file already had to learn that once with the
/// bound. A form that is not `u64` seconds takes the declared 1 s default.
fn model_honored_ms(raw: Option<&str>, ceiling_ms: u64) -> u64 {
    match raw.and_then(|value| value.trim().parse::<u64>().ok()) {
        Some(secs) => u64::try_from((u128::from(secs) * 1_000).min(u128::from(ceiling_ms)))
            .expect("the clamp is at most ceiling_ms"),
        None => 1_000,
    }
}

/// The budget the downloader was built with, as the domain type the crawl
/// engine bounds it by.
fn production_budget() -> RetryBudget {
    RetryBudget::new(MAX_RETRIES, BACKOFF_BASE_MS, BACKOFF_MAX_MS)
}

/// Condition 1 of the #3293 review: the REAL worst case is compared with the
/// DECLARED bound, per attempt, without spending wall clock.
///
/// A 429-heavy page is the worst a ladder can be: every attempt gets a 429
/// whose `Retry-After` asks for more than the ceiling. The delay the path
/// schedules is `status_retry_delay_ms`'s, the same rule `fetch_inner` calls,
/// and the header went through `parse_retry_after_ms` — this is the real chain,
/// not a restatement of it.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_hostile_retry_after_on_every_retry_spends_exactly_the_declared_bound() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);
    let budget = RetryBudget::new(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);

    // Condition 3 (#3293), mechanically: the operator raised the EXPONENTIAL cap
    // to 60 s, and the honoured header is still cut at the domain ceiling.
    assert_eq!(
        downloader.retry_after_ceiling_ms(),
        RETRY_AFTER_CEILING_MS,
        "a --backoff-max-ms above the ceiling must not widen the honoured Retry-After"
    );

    // One hour on every attempt, parsed by the production adapter.
    let hostile_ms = parse_for(&downloader, Some("3600")).await;
    assert_eq!(
        hostile_ms, RETRY_AFTER_CEILING_MS,
        "the header must reach the ladder already cut at the scraping ceiling"
    );

    let mut scheduled_ms = 0_u64;
    for attempt in 0..MAX_RETRIES {
        let delay_ms = downloader.status_retry_delay_ms(attempt, Some(hostile_ms));
        assert_eq!(
            delay_ms,
            budget.worst_case_wait_ms(attempt),
            "attempt {attempt}: the path schedules {delay_ms} ms, the bound declares \
             {} ms — a bound and a sleep that disagree is the defect, whichever is larger",
            budget.worst_case_wait_ms(attempt)
        );
        scheduled_ms = scheduled_ms.saturating_add(delay_ms);
    }
    assert_eq!(
        scheduled_ms,
        budget.worst_case_wait_sum_ms(),
        "the sum of the scheduled sleeps is the worst case the bound counts"
    );

    // The whole ladder, at its worst: 5 requests (4 attempts + the 403 rotation)
    // x 30 s + 3 x 10 s = 180 s.
    let declared = budget.ladder_ceiling(FETCH_CEILING);
    assert_eq!(
        declared,
        FETCH_CEILING
            .saturating_mul(MAX_RETRIES + 1 + UA_ROTATION_ATTEMPTS)
            .saturating_add(Duration::from_millis(scheduled_ms)),
        "the bound must be every request's ceiling plus every wait, and nothing else"
    );
    assert_eq!(
        declared,
        Duration::from_secs(180),
        "the number the crawl engine tolerates at production defaults"
    );
    assert_eq!(
        declared,
        production_budget().ladder_ceiling(FETCH_CEILING),
        "raising the exponential cap does not move the bound at three retries: the \
         exponential half never reaches 60 s, and the header is cut at 10 s either way"
    );
}

/// The named EXTREME (condition B): a property test may never generate the worst
/// sequence, so the worst sequence gets a test of its own.
///
/// The shape: the first attempt answers `403` with an unpinned UA, so
/// `fetch_inner` spends the rotation request; the rotated answer and all three
/// following attempts answer `429` with a one-hour `Retry-After`. That is
/// **5 requests** and **3 sleeps**, every sleep at the ceiling — the exact
/// arithmetic the bound has to cover, with no wall clock spent: the requests are
/// counted from the control flow and the sleeps from the delay function.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn the_worst_known_sequence_requests_five_and_sleeps_three_ceilings() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);
    let budget = RetryBudget::new(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);

    let hostile_ms = parse_for(&downloader, Some("3600")).await;

    // Request 1: 403. Request 2: the rotation (`attempt == 0`, unpinned UA) —
    // charged from the documented control flow, not from `ladder_ceiling`, or
    // this test would inherit the blind spot it exists to catch.
    let mut requests = 2_u32;
    let mut sleeps_ms = 0_u64;
    for attempt in 0..MAX_RETRIES {
        // Requests 3..5: the three retries the rotated 429 leaves on the ladder.
        requests += 1;
        sleeps_ms =
            sleeps_ms.saturating_add(downloader.status_retry_delay_ms(attempt, Some(hostile_ms)));
    }

    assert_eq!(requests, 5, "4 attempts + 1 rotation request");
    assert_eq!(sleeps_ms, 30_000, "3 sleeps, each at the 10 s ceiling");

    // The protocol's own sum, spelled out: 5 x 30 s + 3 x 10 s = 180 s.
    let protocol_worst = Duration::from_secs(5 * 30 + 3 * 10);
    assert_eq!(
        budget.ladder_ceiling(FETCH_CEILING),
        protocol_worst,
        "the declared bound must be the wall clock this sequence spends"
    );
}

/// The same claim as a PROPERTY over random response sequences rather than one
/// fixture: whatever the origin answers, the page never outspends the bound.
///
/// The generator covers the shapes the fetch path distinguishes — answered,
/// `429` with any header form, `5xx`, `403` (which the rotation consumes, at
/// attempt 0 only), a request TIMEOUT and a mid-body RESET (both transient,
/// both consuming an attempt) — so the rotation cannot hide behind a generator
/// that never produces a 403, which is how the bound missed it.
///
/// The expected worst case is derived from the PROTOCOL, not from
/// `ladder_ceiling`: `requests * fetch_ceiling + sleeps * ceiling`, with the
/// request and sleep counts bounded by the documented control flow. A formula
/// change must therefore be able to make this test red — asserting against
/// `ladder_ceiling()` would be a tautology.
///
/// The sequence generator is seeded (deterministic, no flaky draws) and the
/// header forms are the ones a real origin sends, hostile ones included; each is
/// parsed once through the production adapter. The invariant asserted is the one
/// the engine depends on: `spent <= ladder_ceiling(fetch_ceiling)`.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn no_random_response_sequence_outspends_the_declared_bound() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);
    let budget = RetryBudget::new(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);
    let bound = budget.ladder_ceiling(FETCH_CEILING);

    // Everything a `Retry-After` can be, through the production parser: an hour,
    // `u64::MAX` seconds, the `* 1000` overflow boundary, a small legitimate
    // delay, `0`, an HTTP-date, garbage and the absent case (`fetch_inner`
    // parses every 429). Each is checked against [`model_honored_ms`], whose
    // clamp is `u128` arithmetic — not the `saturating_mul` under test.
    let mut honored_ms = Vec::new();
    for raw in [
        Some("3600"),
        Some("18446744073709551"),
        Some("18446744073709552"),
        Some("18446744073709551615"),
        Some("18446744073709551616"),
        Some("8"),
        Some("0"),
        Some("Sun, 06 Nov 1994 08:49:37 GMT"),
        Some("garbage"),
        None,
    ] {
        let honored = parse_for(&downloader, raw).await;
        assert_eq!(
            honored,
            model_honored_ms(raw, RETRY_AFTER_CEILING_MS),
            "no header form may be honoured differently than the u128 model derives: {raw:?}"
        );
        honored_ms.push(honored);
    }

    let mut rng = StdRng::seed_from_u64(0x3293);
    for case in 0..256_u32 {
        // What the page spends, counted the way the protocol allows: every
        // request costs at most one fetch ceiling, every sleep at most one
        // Retry-After ceiling.
        let mut requests = 0_u32;
        let mut sleeps = 0_u32;
        let mut attempt = 0_u32;
        let mut rotated = false;

        loop {
            requests += 1;
            // 0 = answered, 1 = 429 (any header), 2 = 503, 3 = 403 (rotation),
            // 4 = timeout, 5 = mid-body reset. The last two are transport
            // failures: no status, one attempt consumed.
            let response = rng.random_range(0..6_u32);

            if response == 3 && attempt == 0 && !rotated {
                // The rotation spends ONE extra request and consumes the attempt;
                // it can happen once (the `attempt == 0` guard).
                rotated = true;
                requests += 1;
            }
            if response == 0 || attempt >= MAX_RETRIES {
                break;
            }
            let retry_after =
                (response == 1).then(|| honored_ms[rng.random_range(0..honored_ms.len())]);
            let delay_ms = downloader.status_retry_delay_ms(attempt, retry_after);
            assert!(
                delay_ms <= RETRY_AFTER_CEILING_MS.max(BACKOFF_MAX_MS),
                "no scheduled wait may exceed the larger of the two ceilings: {delay_ms} ms"
            );
            // A transport failure sleeps the exponential step; a 429/5xx sleeps
            // `max(header, step)` — both are bounded by the ceiling terms above.
            sleeps += 1;
            attempt += 1;
        }

        // The protocol's own model: 5 requests and 3 sleeps are the maxima the
        // control flow allows on a 3-retry budget.
        assert!(requests <= 5, "sequence {case} issued {requests} requests");
        assert!(sleeps <= 3, "sequence {case} slept {sleeps} times");
        let protocol_worst =
            FETCH_CEILING
                .saturating_mul(requests)
                .saturating_add(Duration::from_millis(
                    u64::from(sleeps) * RETRY_AFTER_CEILING_MS,
                ));

        assert!(
            bound >= protocol_worst,
            "sequence {case}: the protocol allows {protocol_worst:?} \
             ({requests} requests + {sleeps} sleeps), the declared bound is {bound:?}"
        );
    }
}

/// 5 bis of the #3293 review: what each `Retry-After` form does TODAY, measured
/// instead of assumed, so the silent cases are declared.
///
/// | form | honoured as | why |
/// |---|---|---|
/// | `"8"` / `"120"` | the value, or the ceiling | numeric, clamped by this slice |
/// | `"18446744073709551"` | the ceiling | numeric, the largest `* 1000` that does NOT overflow `u64` |
/// | `"18446744073709552"` | the ceiling | numeric, the SMALLEST that does (wrap = 384 ms) |
/// | `"18446744073709551615"` (`u64::MAX`) | the ceiling | numeric, saturates instead of overflowing |
/// | `"0"` | `0` | numeric zero: the ladder then sleeps `max(0, backoff)` |
/// | `"18446744073709551616"` (`u64::MAX + 1`) | `1_000` | NOT a `u64`: the historical default (#3311) |
/// | HTTP-date, `"-5"`, `"garbage"`, `""` | `1_000` | not a `u64`: the same default |
/// | absent | `1_000` | same default; `fetch_inner` only parses on a 429 |
///
/// Every expectation comes from [`model_honored_ms`], which computes the clamp
/// in `u128` — never with the implementation's `saturating_mul`.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn the_retry_after_forms_this_stack_honours_and_ignores() {
    let downloader =
        test_downloader_with_backoff(MAX_RETRIES, BACKOFF_BASE_MS, RAISED_BACKOFF_MAX_MS);
    let ceiling = RETRY_AFTER_CEILING_MS;

    // The two values that bracket the `* 1000` overflow. `u64::MAX` alone is NOT
    // a discriminator: its wrap lands at 18446744073709550616, which the ceiling
    // clamps to 10 000 — identical to correct. Only the first value whose product
    // wraps BELOW the ceiling tells a saturating parser from a wrapping one.
    assert_eq!(
        (18_446_744_073_709_552_u128 * 1_000) % (1_u128 << 64),
        384,
        "the wrapping product a `* 1000` parser would honour for 18446744073709552"
    );

    for raw in [
        // NOTE: `model_honored_ms` derives the absent/unparsable default as a
        // flat 1 000 and does NOT cut it at `ceiling_ms`, so this model is only
        // valid while the ceiling is at or above 1 000 — which every case in
        // this loop is. The sub-default ceiling is covered by
        // `only_a_retry_after_the_server_sent_is_reported_as_clamped`, which
        // asserts the concrete honoured value instead of the model.
        //
        // Numeric, honoured and clamped.
        Some("8"),
        Some("120"),
        Some("3600"),
        // The overflow boundary, both sides.
        Some("18446744073709551"),
        Some("18446744073709552"),
        Some("18446744073709551615"),
        // Numeric zero: honoured as zero, not as the 1 s default.
        Some("0"),
        // Too many digits for a u64 — INCLUDING the single most hostile header a
        // server can send, `u64::MAX + 1` seconds, which gets the 1 s default and
        // never meets the ceiling. Declared here; fixed by #3311, not this slice.
        Some("18446744073709551616"),
        // Not integer seconds at all: RFC 9110 allows an HTTP-date, this ladder
        // does not parse one, and every unparsable form shares the 1 s default.
        Some("Sun, 06 Nov 1994 08:49:37 GMT"),
        Some("-5"),
        Some("garbage"),
        Some(""),
        // Absent: `fetch_inner` only parses on a 429, and this is where it lands.
        None,
    ] {
        assert_eq!(
            parse_for(&downloader, raw).await,
            model_honored_ms(raw, ceiling),
            "Retry-After {raw:?} must be honoured as the model derives it"
        );
    }
}

/// #3293 — the clamp WARN names a header the server ACTUALLY sent, or nothing.
///
/// The clamp is a report, not a delay: `parse_retry_after_ms` returns
/// `min(requested, ceiling)` whether or not the WARN fires, so the log line is
/// the ONLY observable the guard can change. Below this stack's own 1 s default
/// the naive guard `honored_ms < requested_ms` is true for an ABSENT header —
/// `requested_ms` is the stack's 1 000 default, `honored_ms` is the operator's
/// 500 — so every bare `429` printed `Retry-After clamped to the scraping
/// ceiling requested_ms=1000 honored_ms=500`, naming a server instruction that
/// was never sent.
///
/// Both directions are pinned in one test because the negative half is only
/// evidence when the positive half proves this harness SEES the event: same
/// downloader, same ceiling, same capture.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn only_a_retry_after_the_server_sent_is_reported_as_clamped() {
    /// The event's message text, verbatim from `parse_retry_after_ms`.
    const CLAMP_WARN: &str = "Retry-After clamped to the scraping ceiling";

    let downloader = test_downloader_with_backoff(
        MAX_RETRIES,
        SUB_DEFAULT_BACKOFF_MAX_MS,
        SUB_DEFAULT_BACKOFF_MAX_MS,
    );
    assert_eq!(
        downloader.retry_after_ceiling_ms(),
        SUB_DEFAULT_BACKOFF_MAX_MS,
        "the operator's cap must be the ceiling, or the default is never clamped"
    );

    // ── Half 1: no server instruction, so there is nothing to cut. The capture
    // is a THREAD-LOCAL subscriber (`LogBuffer::capture` installs it with
    // `set_default`, never `set_global_default`) and `#[tokio::test]` is a
    // current_thread runtime, so the event is emitted on this thread.
    for raw in [None, Some("garbage")] {
        let (buffer, guard) = LogBuffer::capture();
        let honored_ms = parse_for(&downloader, raw).await;
        drop(guard);

        assert_eq!(
            honored_ms, SUB_DEFAULT_BACKOFF_MAX_MS,
            "the delay is unchanged by this slice: the 1 s default cut at the operator's cap"
        );
        let out = buffer.text();
        assert!(
            !out.contains(CLAMP_WARN),
            "Retry-After {raw:?} carries no server instruction — cutting the stack's own \
             default is not a cut, and reporting one sends an operator hunting a header \
             that was never sent. Captured: {out}"
        );
    }

    // ── Half 2, the positive control: an instruction ABOVE the ceiling IS cut,
    // and the cut is reported with the three numbers that were compared.
    let (buffer, guard) = LogBuffer::capture();
    let honored_ms = parse_for(&downloader, Some("3600")).await;
    drop(guard);

    assert_eq!(
        honored_ms, SUB_DEFAULT_BACKOFF_MAX_MS,
        "an hour asked for, the operator's cap granted"
    );
    let out = buffer.text();
    assert!(out.contains(CLAMP_WARN), "the cut must be reported: {out}");
    assert!(
        out.contains("requested_ms=3600000"),
        "the report must name what the server asked for: {out}"
    );
    assert!(
        out.contains(&format!("honored_ms={SUB_DEFAULT_BACKOFF_MAX_MS}")),
        "the report must name what was honoured: {out}"
    );
    assert!(
        out.contains(&format!("ceiling_ms={SUB_DEFAULT_BACKOFF_MAX_MS}")),
        "the report must name the ceiling that cut it: {out}"
    );
}

/// #3311 declared-outcome rows. Child module so this file stays under the
/// 500-line ratchet; same fixtures and helpers via `super::*`.
#[path = "retry_after_3311_tests.rs"]
mod declared_outcomes_3311;
