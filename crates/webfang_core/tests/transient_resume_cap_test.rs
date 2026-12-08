#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! #3314 — a transiently failing page stops being re-driven across resumes.
//!
//! Driven through the REAL binary over a REAL `--state-dir` checkpoint, in
//! the sitemap shape the resume suite already proves end to end: the
//! sitemap lists one page, the page answers 503 forever (a transient
//! failure the ladder retries), and four consecutive `--resume` runs must
//! stop dialling it once the bound is spent. Ground truth is the mock
//! server's request log for the page path — internal state could claim a
//! skip the wire never saw.
//!
//! The bound this pins: one ladder per driving run (initial + 3 retries =
//! 4 dials) for three runs, then no further dials. Before #3314 every
//! resume re-drove the page forever (16 dials by the fourth run), and each
//! run's clean finish deleted the checkpoint that could have remembered.

#[path = "common/mod.rs"]
mod common;

use common::cli_harness::{mock_sitemap, BehavioralTest};
use tempfile::TempDir;
use wiremock::matchers::{method, path as wm_path};
use wiremock::{Mock, ResponseTemplate};

/// Requests the mock server received for the failing page.
async fn dials(server: &wiremock::MockServer) -> usize {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|request| request.url.path() == "/page")
        .count()
}

#[tokio::test]
async fn a_transiently_failing_page_stops_being_redriven_after_the_bound() {
    let t = BehavioralTest::new().await;
    // The seed page alone fails transiently; robots.txt stays unmocked
    // (404 = definitively absent), so the page fetch is what is measured.
    Mock::given(method("GET"))
        .and(wm_path("/page"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&t.server)
        .await;
    let page_url = format!("{}/page", t.server.uri());
    let sitemap_url = format!("{}/sm.xml", t.server.uri());
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
    <url><loc>{page_url}</loc></url>
</urlset>"#
    );
    mock_sitemap(&t.server, &sitemap_url, &xml).await;
    let state_dir = TempDir::new().expect("state dir");

    // Ladder arithmetic per driving run: initial + 3 retries. The bound
    // (#3314) is three driving runs; the fourth resume must not dial.
    let mut expected_total = 0_usize;
    for run in 1..=4_usize {
        let mut cmd = t.state_dir_cmd(state_dir.path());
        cmd.arg("--use-sitemap")
            .arg("--sitemap-url")
            .arg(&sitemap_url)
            .arg("--delay-ms")
            .arg("0")
            .arg("--backoff-base-ms")
            .arg("1")
            .arg("--backoff-max-ms")
            .arg("10")
            .arg("--quiet");
        let _output = cmd.output().expect("spawn the webfang binary");
        if run <= 3 {
            expected_total += 4;
        }
        assert_eq!(
            dials(&t.server).await,
            expected_total,
            "after resume run {run}: the page must have been dialled \
             {expected_total} times in total (4 per driving run, none \
             once the transient bound is spent)"
        );
    }
}
