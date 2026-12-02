#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! Issue #3183: the `Content-Type` charset label is decoded the way servers
//! actually write it.
//!
//! Servers write the parameter in every shape — `Charset=Windows-1252` with a
//! capital C, `charset = windows-1252` with spaces around the `=`, quoted or
//! bare. Both bounded readers used to match the literal prefix `charset=`, so
//! every one of those shapes missed and the body silently decoded as UTF-8:
//! mojibake in the export, no diagnostic.
//!
//! This is the acceptance pair from the issue: the SAME windows-1252 page,
//! labelled both ways, must reach the Markdown export carrying its real glyphs.

#[path = "common/cli_harness.rs"]
mod common;

use common::BehavioralTest;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

/// The page as the server sends it: windows-1252, NOT UTF-8.
///
/// `0x93`/`0x94` are the curly quotes and `0x80` the euro sign — bytes UTF-8
/// cannot decode, so a reader that misses the label renders `\u{fffd}` where
/// those glyphs belong.
const PAGE_WINDOWS_1252: &[u8] = b"<html><body><article>\
<h1>Charset \x93probe\x94</h1>\
<p>The \x80 price tag and the caf\xe9 sign-off sit in a paragraph long enough \
to clear the fifty character minimum content guard comfortably.</p>\
</article></body></html>";

/// Mount [`PAGE_WINDOWS_1252`] on a fresh harness server under `content_type`,
/// then run the single-page scrape against it.
async fn scrape_labelled(content_type: &str) -> (BehavioralTest, std::process::Output) {
    let harness = BehavioralTest::new().await;
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(PAGE_WINDOWS_1252.to_vec())
                .insert_header("Content-Type", content_type),
        )
        .expect(1)
        .mount(&harness.server)
        .await;

    let output = harness
        .scraper_cmd()
        .arg("--single-page")
        .arg("--quiet")
        .output()
        .expect("run webfang");
    (harness, output)
}

/// The run must succeed, and the exported Markdown — the observable artifact —
/// must carry the decoded page. Pinned as a snapshot, never as a substring
/// match: the whole rendered document is the evidence.
fn assert_decoded_snapshot(name: &str, harness: &BehavioralTest, output: &std::process::Output) {
    assert_eq!(
        output.status.code(),
        Some(0),
        "a windows-1252 page with a resolvable label must scrape; stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    common::assert_snapshot_redacted(name, harness.out.path(), harness.read_md_content());
}

/// `Charset=Windows-1252` — capitalised parameter name.
#[tokio::test]
async fn upper_case_label_decodes_the_page_end_to_end() {
    let (harness, output) = scrape_labelled("text/html; Charset=Windows-1252").await;
    assert_decoded_snapshot("upper_case_label_md", &harness, &output);
}

/// `charset = windows-1252` — spaces around the `=`.
#[tokio::test]
async fn spaced_label_decodes_the_page_end_to_end() {
    let (harness, output) = scrape_labelled("text/html; charset = windows-1252").await;
    assert_decoded_snapshot("spaced_label_md", &harness, &output);
}
