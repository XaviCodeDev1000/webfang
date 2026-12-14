#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! #3293 — a hostile `Retry-After` cannot park the scraping stack.
//!
//! The page and asset ladder (`WreqDownloader::fetch_inner`) sleeps
//! `max(Retry-After, exponential backoff)` and the hardened scrape client
//! (`retry_with_backoff`) sleeps the header verbatim. Neither had a ceiling of
//! its own: the ladder's only bound was the operator's `--backoff-max-ms` (an
//! EXPONENTIAL knob, not a Retry-After ceiling) and the hardened client had
//! none at all. An origin answering `Retry-After: 3600` therefore parked a
//! worker for an hour — per retry — while the AI stack had already bounded
//! exactly this header at 30 s (`LLM_RETRY_AFTER_MAX_MS`) and 60 s
//! (`RETRY_AFTER_MAX_MS`).
//!
//! The fixture is the shape the issue names: an always-429 origin that asks for
//! far more than the stack will ever grant, with the operator's exponential cap
//! deliberately ABOVE the scraping ceiling (60 s > 10 s) so the clamp, not the
//! cap, is what shortens the wait. The run must end on its retained budget
//! (`exit 69`, `HttpError::RateLimited`), and the clamp must be *visible*: the
//! retry record names the case, both numbers and the cut itself, because a
//! silent cut is the other half of the defect. The page ladder emits one WARN
//! per retry (#3313), so that record is where the clamp has to appear.

#[path = "common/mod.rs"]
mod common;

use std::time::Duration;

use common::cli_harness::cmd;
use tempfile::TempDir;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// What the hostile origin asks for: one hour, per retry.
const HOSTILE_RETRY_AFTER_SECS: u64 = 3_600;

/// The scraping stack's ceiling, in ms — a LITERAL on purpose (an assertion
/// that read the constant would pass whatever the constant said). 10 s is the
/// page ladder's production cap, so this ceiling moves no existing wait.
const SCRAPING_CEILING_MS: u64 = 10_000;

/// The operator's exponential cap for this run: far ABOVE the ceiling, so a
/// ladder without a Retry-After ceiling sleeps it (60 s on the one retry) while
/// a bounded one sleeps the ceiling. The two must stay distinguishable by more
/// than timer noise, which a 20 s cap against a 10 s ceiling was not.
const BACKOFF_MAX_MS: u64 = 60_000;

/// Wall-clock bound for the whole run: above the bounded wait (the 10 s ceiling
/// plus spawn and one more request) and far below the unbounded one (the
/// operator's cap).
///
/// DERIVED from the ceiling under test, never a hand-pinned number: three of the
/// honoured wait, which is one ceiling slept plus spawn and one more request.
///
/// Measured, so nobody re-tunes this blindly (command + commit are mandatory
/// here): `cargo nextest run --test retry_after_ceiling_test
/// -E 'test(=a_hostile_retry_after_cannot_park_the_scrape)'` — 41 unmutated runs
/// at `44e97ceb`, 0 failures: 10.36-10.40 s steady state (20 runs, ~1.04x the
/// ceiling), 10.41-10.51 s with 8 CPU burners (20 runs), 16.07 s on the first
/// run after a rebuild (1.61x the ceiling). The bound is 3x the ceiling, i.e.
/// 2.89x the steady state and 1.87x the worst observed.
///
/// Failure modes, named so a red run is diagnosable instead of a mystery
/// (#3474 / #3421 — the same test, two different failures):
/// - #3474: a cold target paid the `cargo build` inside this test's timed
///   window (49.77 s measured) — `cmd()` resolves the binary lazily, so
///   resolving it after `started` charged compilation to the scrape. The
///   fix resolves/pre-warms the binary BEFORE the timer; the bound, the
///   lower bound and every other assertion below are unchanged.
/// - #3421: on another attempt a different, still-unidentified assertion
///   failed. This fix does NOT close #3421: it closes only when that
///   failing assertion is identified with evidence (which assert, on
///   which run). Until then a failure here must be captured with the
///   assertion name and the elapsed/stderr it printed — never folded
///   into #3474's cold-build story.
const RUN_BOUND: Duration = Duration::from_millis(SCRAPING_CEILING_MS * 3);

/// Kill guard only — never the discriminator: a pre-fix run sleeps the 60 s cap
/// and lands far below it once the header is cut.
const HANG_GUARD: Duration = Duration::from_secs(120);

/// The console subscriber renders a field as `name: value` (pretty format) and
/// the JSONL trace as `"name":value` — the same event, two separators, so a
/// call site that moves between them must not turn this assertion into a lie.
fn names_field(stderr: &str, field: &str, value: &str) -> bool {
    stderr.contains(&format!("{field}: {value}")) || stderr.contains(&format!("{field}={value}"))
}

#[tokio::test]
async fn a_hostile_retry_after_cannot_park_the_scrape() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/paced"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", HOSTILE_RETRY_AFTER_SECS.to_string()),
        )
        .mount(&server)
        .await;
    let out = TempDir::new().expect("temp output dir");

    // #3474: resolve (and on a cold target, BUILD) the binary before the
    // timer starts. `webfang_path()` shells out to `cargo build` on first
    // use in this process — paid inside the timed window below, a cold
    // build alone measured 49.77 s against this test's own 30 s bound.
    // The timer must measure the scrape, never the compiler.
    let _binary = common::cli_harness::webfang_path();

    let started = std::time::Instant::now();
    let output = cmd()
        .arg("--url")
        .arg(format!("{}/paced", server.uri()))
        .arg("--single-page")
        .arg("--output")
        .arg(out.path())
        .arg("--ignore-robots")
        .arg("--max-retries")
        .arg("1")
        .arg("--backoff-base-ms")
        .arg("10")
        .arg("--backoff-max-ms")
        .arg(BACKOFF_MAX_MS.to_string())
        .timeout(HANG_GUARD)
        .output()
        .expect("run webfang binary");
    let elapsed = started.elapsed();
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert_eq!(
        output.status.code(),
        Some(69),
        "an exhausted rate-limit budget is EXIT_UNAVAILABLE (69); elapsed {elapsed:?}\n\
         stderr: {stderr}"
    );

    // T5 (#3293): the clamp is never silent. Since #3313 the page ladder reports
    // it on the one retry WARN — the per-case clamp events are `debug!` — so the
    // record itself must carry the cut, its case and both numbers.
    assert!(
        stderr.contains("retrying after HTTP status") && names_field(&stderr, "clamped", "true"),
        "the clamp must ride the retry record, marked as clamped\nstderr: {stderr}"
    );
    assert!(
        names_field(&stderr, "retry_after_case", "\"delta_seconds\""),
        "the retry record must name which form decided the wait\nstderr: {stderr}"
    );
    assert!(
        names_field(
            &stderr,
            "requested_ms",
            &(HOSTILE_RETRY_AFTER_SECS * 1_000).to_string()
        ),
        "the clamp must name the requested delay\nstderr: {stderr}"
    );
    assert!(
        names_field(&stderr, "honored_ms", &SCRAPING_CEILING_MS.to_string()),
        "the clamp must name the honored delay\nstderr: {stderr}"
    );

    // Amendment 3 (#3293): the retry WARN fires only on an attempt that really
    // retries. `--max-retries 1` runs two attempts and retries once, so the
    // announcement appears exactly once — pre-fix it appeared twice, the second
    // time on the final attempt, where `sleep_before_retry` skips the wait
    // (AGENTS.md: "WARN only when a retry actually happened").
    assert_eq!(
        stderr.matches("retrying after HTTP status").count(),
        1,
        "one retry happened, so exactly one retry WARN\nstderr: {stderr}"
    );

    // The honoured header must be SLEPT, not merely reported. Without this floor a
    // run that skips the wait entirely passes every other assertion in this test:
    // M10 (`sleep_before_retry`'s early return inverted) finished in 0.32 s with
    // the clamp event present, one retry WARN and two arrivals — and was green.
    assert!(
        elapsed >= Duration::from_millis(SCRAPING_CEILING_MS),
        "the honoured Retry-After must be slept: the run finished in {elapsed:?}, below the \
         {SCRAPING_CEILING_MS} ms the origin asked for and this stack granted"
    );

    assert!(
        elapsed < RUN_BOUND,
        "a hostile Retry-After must not park the scrape: the run took {elapsed:?}, above the \
         {RUN_BOUND:?} a {SCRAPING_CEILING_MS} ms ceiling allows (the operator's \
         {BACKOFF_MAX_MS} ms cap is what an unbounded ladder sleeps)"
    );

    // One 429 and its one retry: the header shapes the wait, never the ladder.
    let arrivals = server
        .received_requests()
        .await
        .expect("the fixture journals every arrival");
    assert_eq!(
        arrivals.iter().filter(|r| r.url.path() == "/paced").count(),
        2,
        "one exhausted attempt plus its retry; the run made {} arrivals in total",
        arrivals.len()
    );
}
