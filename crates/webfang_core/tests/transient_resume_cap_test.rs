#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! #3314 — a transiently failing page stops being re-driven across resumes.
//!
//! Driven through the REAL binary over a REAL `--state-dir` checkpoint.
//! The seed answers 503 forever (a transient failure the ladder retries),
//! and four consecutive `--resume` runs must stop re-driving it through
//! the engine once the bound is spent. Ground truth is the mock server's
//! request log for the seed path.
//!
//! Shape note, measured: the default CLI shape scrapes the seed once
//! (its own ladder, outside engine-checkpoint governance) and then crawls
//! it through the engine — 8 dials per driving run. The cap is observable
//! as the increment dropping from 8 to 4 on the fourth run: the engine
//! ladder stops, the pre-crawl scrape remains. (The `--use-sitemap` shape
//! never engages the engine checkpoint at HEAD — its session resolves to
//! Resume-only persistence — so it cannot exercise this bound.)
//!
//! Before #3314 every resume re-drove the page through the engine forever
//! (32 dials by the fourth run) and each finish deleted the checkpoint.

#[path = "common/mod.rs"]
mod common;

use common::cli_harness::BehavioralTest;
use tempfile::TempDir;
use wiremock::matchers::{method, path as wm_path};
use wiremock::{Mock, ResponseTemplate};

/// Requests the mock server received for the seed path.
async fn dials(server: &wiremock::MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|request| request.url.path() == "/")
        .count()
}

#[tokio::test]
async fn a_transiently_failing_page_stops_being_redriven_after_the_bound() {
    let t = BehavioralTest::new().await;
    // The seed path alone fails transiently; robots.txt stays unmocked
    // (404 = definitively absent), so the seed fetch is what is measured.
    Mock::given(method("GET"))
        .and(wm_path("/"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&t.server)
        .await;
    let state_dir = TempDir::new().expect("state dir");

    // Per driving run: scrape ladder (4) + engine ladder (4). The bound
    // (#3314) is three engine drives; the fourth resume adds only the
    // scrape ladder's 4.
    let mut expected_total = 0_usize;
    for run in 1..=4_usize {
        let mut cmd = t.state_dir_cmd(state_dir.path());
        cmd.arg("--delay-ms")
            .arg("0")
            .arg("--backoff-base-ms")
            .arg("1")
            .arg("--backoff-max-ms")
            .arg("10")
            .arg("--quiet");
        let _output = cmd.output().expect("spawn the webfang binary");
        expected_total += if run <= 3 { 8 } else { 4 };
        assert_eq!(
            dials(&t.server).await,
            expected_total,
            "after resume run {run}: the seed must have been dialled \
             {expected_total} times in total (8 per driving run; the \
             fourth resume adds only the pre-crawl scrape ladder once \
             the transient bound is spent)"
        );
    }
}
