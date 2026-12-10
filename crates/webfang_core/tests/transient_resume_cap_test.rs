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
//! it through the engine. The cap is therefore observable RELATIVELY,
//! never as an exact dial total: each bound-spending run dials the seed at
//! least once, and the run after the bound is spent dials strictly fewer
//! times than ANY bound-spending run (the engine ladder stops; the
//! pre-crawl scrape remains). Asserting totals — absolute, or equal
//! between runs — would couple this test to the retry-ladder arithmetic
//! instead of to the cap behaviour (#3314 review, R3-001). (The
//! `--use-sitemap` shape never engages the engine checkpoint at HEAD —
//! its session resolves to Resume-only persistence — so it cannot
//! exercise this bound.)
//!
//! Before #3314 every resume re-drove the page through the engine forever
//! and each finish deleted the checkpoint.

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

    // Relative shape (#3314 review R3-001): each bound-spending run dials
    // the seed; once the bound (three engine drives) is spent, the next
    // resume dials strictly fewer than any of them — the engine ladder
    // stops while the pre-crawl scrape (outside checkpoint governance)
    // remains. No exact totals, no equality between runs: ladder
    // arithmetic is not this test's contract — per-run dial consistency
    // is pinned where the ladder lives
    // (`wreq_downloader/wiremock_retry_tests.rs`), and re-pinning it here
    // would couple the cap behaviour to retry arithmetic again (the
    // R3-001 WARNING trade, accepted deliberately).
    let mut increments: Vec<usize> = Vec::new();
    let mut previous_total = 0_usize;
    let mut notice_at_bound = String::new();
    for run in 1..=4_usize {
        let mut cmd = t.state_dir_cmd(state_dir.path());
        cmd.arg("--delay-ms")
            .arg("0")
            .arg("--backoff-base-ms")
            .arg("1")
            .arg("--backoff-max-ms")
            .arg("10");
        // The fourth run is the first past the bound: it still reads the
        // checkpoint that carries the spent count (its clean close then
        // deletes it, S4), so it is the one run whose notice can name the
        // cap. It alone runs unquiet so the line is observable (R3-003).
        if run < 4 {
            cmd.arg("--quiet");
        }
        // Exit status is not the contract here: a seed that answers 503
        // forever makes every run a (partial) failure crawl. The dial
        // increments below are the observable behaviour under test.
        let output = cmd.output().expect("spawn the webfang binary");
        if run == 4 {
            notice_at_bound = String::from_utf8_lossy(&output.stderr).into_owned();
        }
        let total = dials(&t.server).await;
        increments.push(total - previous_total);
        previous_total = total;
    }
    assert!(
        increments[0] > 0 && increments[1] > 0 && increments[2] > 0,
        "the three bound-spending runs must each drive the seed: {increments:?}"
    );
    assert!(
        increments[3] < increments[0]
            && increments[3] < increments[1]
            && increments[3] < increments[2],
        "after the bound is spent the engine must stop re-driving the seed \
         (increment drops below every bound-spending run): {increments:?}"
    );

    // R3-003: the same lineage, read through the operator surface. The
    // first post-bound resume must NAME the capped URL in its checkpoint
    // line — the dial count above proves the engine stopped; this proves
    // the notice says why.
    let line = notice_at_bound
        .lines()
        .find(|line| line.contains("webfang: checkpoint:"))
        .unwrap_or_else(|| {
            panic!(
                "the post-bound resume notice must carry a checkpoint line; stderr:\n{notice_at_bound}"
            )
        });
    assert!(
        line.contains("1 capped"),
        "the spent bound must be named in the checkpoint line: {line:?}"
    );
}
