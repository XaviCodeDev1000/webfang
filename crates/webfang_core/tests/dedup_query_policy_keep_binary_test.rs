#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! Binary-level proof for `--dedup-query-policy keep`: query variants are
//! distinct pages across a resumed run, measured from server request logs.

#[path = "common/mod.rs"]
mod common;

use std::path::Path;

use common::cli_harness::{mock_sitemap, BehavioralTest};
use tempfile::TempDir;
use webfang_core::domain::url_validation::DedupQueryPolicy;
use wiremock::matchers::{method, path as wm_path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn page_body(label: &str) -> String {
    format!(
        "<html><body><article><h1>{label}</h1><p>The body of {label} carries enough \
         substantive text to pass the minimum-content guard comfortably.</p></article></body></html>"
    )
}

async fn mount_sitemap(server: &MockServer, name: &str, locs: &[&str]) -> String {
    let sitemap_url = format!("{}/{name}.xml", server.uri());
    let entries: String = locs
        .iter()
        .map(|loc| format!("    <url><loc>{loc}</loc></url>"))
        .collect();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
{entries}
</urlset>"#
    );
    mock_sitemap(server, &sitemap_url, &xml).await;
    sitemap_url
}

async fn query_hits(server: &MockServer, variant: &str) -> usize {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|request| {
            request.url.path() == "/list"
                && request
                    .url
                    .query_pairs()
                    .any(|(key, value)| key == "page" && value == variant)
        })
        .count()
}

fn keep_query_variants_cmd(
    t: &BehavioralTest,
    state_dir: &Path,
    sitemap: &str,
) -> assert_cmd::Command {
    let mut cmd = t.state_dir_cmd(state_dir);
    cmd.arg("--use-sitemap")
        .arg("--sitemap-url")
        .arg(sitemap)
        .arg("--no-checkpoint")
        .arg("--delay-ms")
        .arg("0")
        .arg("--quiet")
        .arg("--dedup-query-policy")
        .arg(DedupQueryPolicy::Keep.as_str());
    cmd
}

fn run(mut cmd: assert_cmd::Command, what: &str) {
    let output = cmd.output().expect("spawn the webfang binary");
    assert!(
        output.status.success(),
        "{what} must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test]
async fn keep_distinguishes_query_variants_across_resume_from_request_logs() {
    let t = BehavioralTest::new().await;
    let list = format!("{}/list", t.server.uri());
    let page1 = format!("{list}?page=1");
    let page2 = format!("{list}?page=2");

    Mock::given(method("GET"))
        .and(wm_path("/list"))
        .respond_with(ResponseTemplate::new(200).set_body_string(page_body("List")))
        .mount(&t.server)
        .await;

    let first_sitemap = mount_sitemap(&t.server, "first", &[page1.as_str()]).await;
    let expanded_sitemap =
        mount_sitemap(&t.server, "expanded", &[page1.as_str(), page2.as_str()]).await;
    let state_dir = TempDir::new().expect("state dir");

    run(
        keep_query_variants_cmd(&t, state_dir.path(), &first_sitemap),
        "the first keep run",
    );

    assert_eq!(
        query_hits(&t.server, "1").await,
        1,
        "query page=1 must be fetched exactly once under keep"
    );
    assert_eq!(
        query_hits(&t.server, "2").await,
        0,
        "query page=2 has not been discovered yet"
    );
    let page1_after_first = query_hits(&t.server, "1").await;
    let page2_after_first = query_hits(&t.server, "2").await;

    run(
        keep_query_variants_cmd(&t, state_dir.path(), &expanded_sitemap),
        "the resumed keep run",
    );

    assert_eq!(
        query_hits(&t.server, "1").await,
        page1_after_first,
        "page=1 must not be re-driven once its query identity is committed"
    );
    assert_eq!(
        query_hits(&t.server, "2").await,
        page2_after_first + 1,
        "page=2 must be fetched as a DISTINCT query variant on resume"
    );
    assert_eq!(
        query_hits(&t.server, "1").await + query_hits(&t.server, "2").await,
        2,
        "both query variants were driven exactly once across two runs"
    );
}
