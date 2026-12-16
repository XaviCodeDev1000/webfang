#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::unwrap_in_result, clippy::expect_used)
)]

//! #3488: `--batch` traverses the REAL fetch ladder — retries 429/503, records.
//!
//! Contract: the production batch wiring used to leave
//! `BatchProcessor::downloader_factory` unset, so every batch URL fetched
//! through the static `fetch_url()` path: one attempt per URL, no 429/503
//! retry classification (guard-chain stage 4), and the body read uncapped
//! (stage 5). With `Container::downloader_factory()` injected, the URLs
//! travel `fetch_inner` and every documented ladder behavior becomes
//! observable at the server:
//!
//! - a URL that answers 429 (then 200) produces MULTIPLE requests for that
//!   path, with the retried attempt served after the `Retry-After` window;
//! - a URL that answers 503 twice (then 200) does the same on the
//!   exponential leg;
//! - the run's summary reports the URL as fetched (ladder success), not as
//!   a permanent failure;
//! - the trace carries the classified ladder records
//!   (`retrying after HTTP status` / `attempt outcome`), which is what the
//!   corpus analyzer needs — pre-fix it exits 2 with
//!   `no classified ladder records in input`.
//!
//! Design mirrors `batch_delay_pacing.rs`: the shared #1433 fixture serves
//! the stateful routes (`/limited` = 429→200 with `Retry-After: 0`,
//! `/flaky` = 500×2→200), the spawned binary arms ONLY the documented
//! test-only SSRF hatches, and every assertion reads either the
//! server-side [`RequestLog`] or the trace file the run itself wrote —
//! no sleeps, no global state.

#[path = "common/mod.rs"]
mod common;

use common::cli_harness::{spawn_budgeted, std_cmd};
use common::fixture_server::{start_fixture, RequestLog};
use webfang_core::domain::ssrf_guard::DISABLE_VALIDATING_RESOLVER_ENV;

/// Run `--batch` with `urls` on stdin, writing the run trace to `trace`.
///
/// The run MUST succeed: both ladder URLs end fetched (the 429/503s are
/// retried away), so a failing child is a regression, not a tolerated shape.
async fn run_batch_ladder(trace: &std::path::Path, urls: &[String], out: &tempfile::TempDir) {
    let mut batch_cmd = std_cmd();
    batch_cmd
        .env(DISABLE_VALIDATING_RESOLVER_ENV, "1")
        .arg("--batch")
        .arg("--ignore-robots")
        .arg("--delay-ms")
        .arg("0")
        .arg("--max-retries")
        .arg("3")
        .arg("--trace-file")
        .arg(trace)
        .arg("--output")
        .arg(out.path());
    let stdin_urls = urls.join("\n");
    let output = spawn_budgeted("run_batch_ladder", batch_cmd, Some(stdin_urls.as_bytes())).await;
    assert!(
        output.status.success(),
        "the ladder must recover both URLs; stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Request count per exact path from the server's log.
fn hits(log: &RequestLog, path: &str) -> usize {
    log.requests().iter().filter(|r| r.path == path).count()
}

/// The classified ladder records a `fetch_inner` run leaves in its trace:
/// `status_retry` rows (`retrying after HTTP status`) and `attempt outcome`
/// rows — the corpus the retry analyzer classifies. Extracted from the
/// trace JSONL exactly as `scripts/analyze_retry_corpus.py` reads it.
fn ladder_records(trace: &std::path::Path) -> (usize, usize) {
    let content = std::fs::read_to_string(trace).expect("the run must write its trace file");
    let mut status_retries = 0usize;
    let mut outcomes = 0usize;
    for line in content.lines() {
        let Ok(rec) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        match rec.get("message").and_then(|m| m.as_str()) {
            Some("retrying after HTTP status") => status_retries += 1,
            Some("attempt outcome") => outcomes += 1,
            _ => {},
        }
    }
    (status_retries, outcomes)
}

/// Shared arrange for the ladder pins: the fixture, one trace path and
/// two seed URLs (the ladder route + one healthy page).
async fn ladder_run(ladder_route: &str) -> (RequestLog, std::path::PathBuf, tempfile::TempDir) {
    let (base, log) = start_fixture().await;
    let urls = vec![format!("{base}/{ladder_route}"), format!("{base}/p0")];
    let out = tempfile::TempDir::new().expect("temp output dir");
    let trace = out.path().join("trace.jsonl");
    run_batch_ladder(&trace, &urls, &out).await;
    (log, trace, out)
}

/// A 429'd URL is retried through the real ladder: the fixture answers
/// `/limited` with 429 once (`Retry-After: 0`) and 200 after — the batch
/// run must produce TWO requests for that path and finish fetched, and the
/// trace must carry the classified retry records the corpus analyzer reads
/// (pre-fix the static path produced neither: one attempt, no records).
#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn batch_traverses_the_ladder_on_429_and_leaves_ladder_records() {
    let (log, trace, _out) = ladder_run("limited").await;

    assert!(
        hits(&log, "/limited") >= 2,
        "the 429'd URL must be retried through the real ladder; server saw {} request(s)",
        hits(&log, "/limited")
    );
    assert_eq!(
        hits(&log, "/p0"),
        1,
        "the healthy URL is fetched exactly once — no spurious retries"
    );
    let (status_retries, outcomes) = ladder_records(&trace);
    assert!(
        status_retries >= 1,
        "the trace must carry classified HTTP-status retry records"
    );
    assert!(
        outcomes >= 2,
        "the trace must carry per-attempt outcome records; got {outcomes}"
    );
}

/// A 503'd URL rides the exponential leg: `/flaky` answers 500 twice then
/// 200 (the fixture's stateful route); with the real ladder the run
/// recovers it in one batch pass with multiple server hits — the static
/// path pre-fix stopped at the first failure and marked the URL failed.
#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn batch_traverses_the_ladder_on_5xx_and_recovers_the_url() {
    let (log, trace, _out) = ladder_run("flaky").await;

    assert!(
        hits(&log, "/flaky") >= 3,
        "the 5xx URL must ride the exponential ladder to its 200; server saw {} request(s)",
        hits(&log, "/flaky")
    );
    let (status_retries, _) = ladder_records(&trace);
    assert!(
        status_retries >= 2,
        "two failed attempts must leave two classified retry records; got {status_retries}"
    );
}
