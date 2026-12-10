// Test policy (#1951): tokio::spawn in tests is deliberate harness
// concurrency — blanket exemption; production keeps per-site supervision.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

//! Scraping tools behavioral coverage (issue #450).
//!
//! End-to-end tests for scraping tools not covered by the existing suite:
//! - `scrape_url`: invalid-URL invalid-params (-32602) + HTTP error path
//! - `discover_urls`: real link extraction (internal + external)
//! - `detect_spa`: SPA-marker detection vs. sufficient-content pass vs.
//!   scrape-verdict parity on a JS shell (#760)
//! - `scrape_batch`: partial results when some URLs fail
//! - `crawl_site`: BFS with max_depth=0 (seed only) and max_depth=1 (follows
//!   internal links)
//!
//! All HTTP is wiremock (no real network); all time/randomness is injected.
//!
//! **SSRf Note**: These tests use wiremock on 127.0.0.1 which SSRF blocks.
//! Run with: `WEBFANG_MCP_DISABLE_SSRF=1 cargo nextest run -p webfang_mcp --features mcp --test scraping_coverage_test`

#![cfg(feature = "mcp")]

use serde_json::{json, Value};
use std::net::SocketAddr;
use tokio::net::TcpListener;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use wreq::Client;

use webfang_core::config::Config;
use webfang_core::di::Container;
use webfang_mcp::mcp_server::server::build_mcp_router;
use webfang_mcp::mcp_server::server::ServerOptions;
use webfang_mcp::mcp_server::state::McpState;

// Canonical HTML page fixture, shared with every other MCP test binary
// (#1371). Imported by name, not `use common::*`: this file still owns its
// own server prologue (`start_test_server` declares the system temp dir as
// its export root) plus the crawl-specific helpers below — and a glob would
// collide with those. The JSON-RPC client (`call_tool`,
// `init_session_with_name`, `tool_text`, `is_tool_error`), the SSRF priming
// (`init_ssrf_disabled`) and the relative output dir (`RelTempDir`) are
// shared via `common` (mcp_request/extract_json live there too).
mod common;
#[cfg(feature = "chromium")]
use common::RelTempDir;
use common::{
    call_tool, init_session_with_name, init_ssrf_disabled, is_tool_error, mount_page_200, tool_text,
};

/// Minimal article HTML that Readability extracts deterministically (mirrors
/// mcp_behavioral_test.rs), so scraped pages produce real content.
const ARTICLE_HTML: &str = r#"<!DOCTYPE html>
<html>
<head><title>Test Page</title></head>
<body>
<article>
<h1>Main Heading</h1>
<p>This is the content of the article. It has enough text to be extracted by Readability.</p>
</article>
</body>
</html>"#;

/// A long paragraph whose extracted text exceeds MIN_CONTENT_CHARS (50).
const SUFFICIENT_HTML: &str = r#"<!DOCTYPE html>
<html>
<body>
<p>This is a long paragraph with plenty of substantive content that definitely exceeds the fifty character threshold set by the SPA detector comfortably.</p>
</body>
</html>"#;

/// Lift both SSRF guards for a wiremock-loopback test (MCP entry validator
/// + shared core literal-IP entry guard, F-06 + F-32, #1217).
///
/// **Ordering invariant (fixes the `Tests (all features)` hang, PR #1224):**
/// the process-wide ONCE init in [`init_ssrf_disabled`] mutates the process
/// environment under the workspace ENV_LOCK (`env_set` acquires it itself,
/// #1126), which is NOT reentrant and which the `EnvGuard` returned here
/// holds for the test's whole lifetime. Running that init *after* acquiring
/// the guard (the pre-fix path, via `start_test_server`) therefore
/// self-deadlocked: the ONCE inside the test blocked on a lock this same
/// test was holding. We prime it first, in a blocking thread, while this
/// task holds no lock — under nextest every test is its own process so the
/// ONCE has not fired yet, and under a shared-process `cargo test` run this
/// merely serializes against a sibling's guard instead of deadlocking. The
/// init inside `start_test_server` remains as a no-op belt-and-suspenders
/// for the tests that run without this guard.
async fn ssrf_guards_off() -> webfang_test_utils::EnvGuard {
    // Prime the ONCE outside our own lock scope (see doc comment).
    let _ = tokio::task::spawn_blocking(init_ssrf_disabled).await;
    webfang_test_utils::EnvGuard::with(&[
        (
            webfang_core::domain::ssrf_guard::WEBFANG_MCP_DISABLE_SSRF_ENV,
            "1",
        ),
        (
            webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
            "1",
        ),
    ])
}

/// This suite's request-future timeout, in seconds
/// (`ServerOptions::request_timeout_secs`).
///
/// It is NOT the tool call's budget: #3253 moved that onto each tool
/// (`handlers::tool_budget`), and `crawl_*`/`crawl_with_sitemap` declare none,
/// so these calls are unbounded here regardless of this value. What it still
/// bounds is the router's `TimeoutLayer` — the REQUEST future — and this suite
/// keeps it large because its sitemap fixtures deliberately name unroutable
/// targets (`https://external.example/x`) and a forbidden literal
/// (`http://10.0.0.5/forbidden`) whose connect timeouts the suite then excludes
/// from the RESULT. What this file asserts is that post-hoc filter, never a
/// deadline; #3203's 30 s dispatch deadline used to answer it instead, and that
/// deadline is gone for these tools.
const SUITE_CALL_BUDGET_SECS: u64 = 600;

// Server prologue — stays local: unlike `common::start_test_server`, this
// harness declares the SYSTEM temp dir as its export root so absolute
// `checkpoint_dir` (and `TempDir`) paths under it stay reachable now that
// `checkpoint_dir` shares the #696/#1588 root gate. NOT the production
// default — production ships with no export roots (fail-closed) until the
// operator sets `--export-roots`.
async fn start_test_server() -> (String, tokio::task::JoinHandle<()>) {
    // Disable SSRF before building the router
    init_ssrf_disabled();

    let config = Config::default();
    let container = Container::new(config.crawler, config.scraper)
        .await
        .expect("container creation failed");
    let state = McpState::new(container)
        // Test-only policy: declare the SYSTEM temp dir as this harness's
        // export root so absolute `checkpoint_dir` (and `TempDir`) paths
        // under it stay reachable now that `checkpoint_dir` shares the
        // #696/#1588 root gate. NOT the production default — production
        // ships with no export roots (fail-closed) until the operator sets
        // `--export-roots`.
        .with_export_roots(vec![std::env::temp_dir()]);
    let app = build_mcp_router(
        state,
        &ServerOptions {
            // #1611 G-18: anonymous operation is an explicit opt-in now,
            // and this suite is one of the places that makes it.
            allow_anonymous: true,
            // See `SUITE_CALL_BUDGET_SECS`: the unroutable fixtures in this file
            // outlive the 30 s default request-future timeout by design.
            request_timeout_secs: SUITE_CALL_BUDGET_SECS,
            ..Default::default()
        },
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    for _ in 0..20 {
        if tokio::net::TcpStream::connect(&addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    (base_url, handle)
}

/// Call a single-URL tool against `target_uri` and return the extracted
/// `result` object from the JSON-RPC envelope.
async fn call_single_url_tool_result(
    client: &Client,
    base_url: &str,
    session_id: &str,
    tool: &str,
    target_uri: &str,
) -> Value {
    let resp = call_tool(
        client,
        base_url,
        session_id,
        tool,
        json!({ "url": target_uri }),
    )
    .await;
    resp.get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone()
}

/// Run ONE tool call against a fresh MCP server, assert it succeeded, and
/// return the parsed JSON payload of its text result. This file's crawl tests
/// share this prologue as their single canonical copy.
async fn crawl_tool_parsed(tool: &str, params: Value) -> Value {
    let (base_url, _server) = start_test_server().await;
    let client = Client::new();
    let session = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;
    let resp = call_tool(&client, &base_url, &session, tool, params).await;
    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "{tool} should succeed: {}",
        tool_text(&result)
    );
    serde_json::from_str(&tool_text(&result)).expect("tool result must be valid JSON")
}

// ============================================================================
// scrape_url
// ============================================================================

/// A malformed URL is rejected before any fetch with a JSON-RPC
/// invalid-params error (-32602).
#[tokio::test]
async fn test_scrape_url_invalid_url_is_invalid_params() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "scrape_url",
        json!({ "url": "not a valid url" }),
    )
    .await;

    // #1116: the invalid URL is rejected at the `McpUrl` deserialization
    // boundary. rmcp 1.8.0 surfaces argument-deserialization failures as a
    // tool-level error (isError:true); a JSON-RPC -32602 is also accepted.
    // The invariant: the call is rejected and never reaches a fetch.
    let rejected_as_protocol_error = resp
        .get("error")
        .and_then(|e| e.get("code"))
        .and_then(|c| c.as_i64())
        == Some(-32602);
    let rejected_as_tool_error = resp.get("result").map(is_tool_error).unwrap_or(false);
    assert!(
        rejected_as_protocol_error || rejected_as_tool_error,
        "invalid URL must be rejected (protocol -32602 or tool isError), got: {resp}"
    );
}

/// An HTTP 500 from the server surfaces as an honest `CallToolResult::error`
/// (isError:true) — never a fake success.
#[tokio::test]
async fn test_scrape_url_http_error_is_honest_error() {
    let mock = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&mock)
        .await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let result =
        call_single_url_tool_result(&client, &base_url, &session_id, "scrape_url", &mock.uri())
            .await;
    assert!(
        is_tool_error(&result),
        "HTTP 500 must return isError:true, got: {}",
        tool_text(&result)
    );
}

/// A JS-shell page (`<div id="app">` mount point, <50 chars of extractable
/// text, spec MCP-1 scenario) must surface as an honest tool error
/// (isError:true) — never a fake `isError:false` success with near-empty
/// content. The underlying `ScrapeError::ExtractionFailed` flows through the
/// existing Err→`CallToolResult::error` mapping (#694, #706).
#[tokio::test]
async fn test_scrape_url_js_shell_is_error_result() {
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    // Deterministic JS shell: app mount point + Next.js payload, well under
    // the 50-char content threshold once readability/fallback strips markup.
    let html = r#"<!DOCTYPE html>
<html><head><title>App</title>
<script id="__NEXT_DATA__" type="application/json">{"page":"/"}</script>
</head><body><div id="app"></div></body></html>"#;
    mount_page_200(&mock, "/", html).await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let result =
        call_single_url_tool_result(&client, &base_url, &session_id, "scrape_url", &mock.uri())
            .await;
    assert!(
        is_tool_error(&result),
        "a JS-shell scrape must return isError:true, got: {}",
        tool_text(&result)
    );

    // Semantic invariant: the error text names the JS-rendering cause.
    let text = tool_text(&result);
    assert!(
        text.contains("JavaScript rendering"),
        "error text must explain the JS-rendering cause, got: {text}"
    );

    // Redacted snapshot (XC-2): the wiremock port is the only
    // non-deterministic element — collapse it before snapshotting.
    let redacted = text.replace(&mock.uri(), "http://127.0.0.1:<PORT>");
    insta::assert_snapshot!("scrape_url_js_shell_is_error", redacted);
}

// ============================================================================
// discover_urls
// ============================================================================

/// Link extraction resolves relative links against the page URL; the
/// discover_urls response keeps only seed-host-internal links (PI-13, the
/// same filter_ssrf_safe gate crawl_site applies) — the external link is
/// dropped from the response, the internal ones stay absolute and in
/// document order.
#[tokio::test]
async fn test_discover_urls_extracts_internal_and_external_links() {
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    let html = r#"<html><body>
<a href="/page1">Page 1</a>
<a href="/page2">Page 2</a>
<a href="https://other.example.com/foo">External</a>
</body></html>"#;
    mount_page_200(&mock, "/", html).await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "discover_urls",
        json!({ "url": mock.uri() }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "discover_urls should succeed: {}",
        tool_text(&result)
    );

    let links: Vec<String> =
        serde_json::from_str(&tool_text(&result)).expect("discovered links must be a JSON array");
    assert_eq!(
        links,
        vec![
            format!("{}/page1", mock.uri()),
            format!("{}/page2", mock.uri()),
        ],
        "links must be absolute, deduped, in document order, and seed-host-internal only (PI-13)"
    );
    assert!(
        !links.iter().any(|l| l.contains("other.example.com")),
        "external-domain links must not reach the MCP response (PI-13): {links:?}"
    );
}

// ============================================================================
// detect_spa
// ============================================================================

/// A short body with a `<div id="root">` mount point is flagged as an SPA with
/// `has_spa_markers: true`.
#[tokio::test]
async fn test_detect_spa_short_content_with_root_marker() {
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    let html = r#"<html><body><div id="root"></div></body></html>"#;
    mount_page_200(&mock, "/", html).await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "detect_spa",
        json!({ "url": mock.uri() }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "detect_spa should succeed: {}",
        tool_text(&result)
    );

    let parsed: Value =
        serde_json::from_str(&tool_text(&result)).expect("SPA result must be valid JSON");
    let reported_url = parsed.get("url").and_then(|v| v.as_str());
    assert!(
        reported_url.is_some(),
        "SPA result must report a URL, got: {parsed}"
    );
    let mock_uri = mock.uri();
    let url_str = reported_url.unwrap();
    // Mock URI normalization: wiremock URI may have trailing slash or not
    assert!(
        url_str == mock_uri.as_str() || url_str.trim_end_matches('/') == mock_uri.as_str(),
        "SPA result must report the analyzed URL, expected: {mock_uri}, got: {url_str}"
    );
    assert_eq!(
        parsed.get("has_spa_markers").and_then(|v| v.as_bool()),
        Some(true),
        "root mount point must set the SPA marker"
    );
    let char_count = parsed
        .get("char_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(u64::MAX);
    assert!(
        char_count < 50,
        "extracted content must be below MIN_CONTENT_CHARS, got: {parsed}"
    );
}

/// A body with substantial text (> MIN_CONTENT_CHARS) is NOT an SPA.
#[tokio::test]
async fn test_detect_spa_sufficient_content_not_spa() {
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    mount_page_200(&mock, "/", SUFFICIENT_HTML).await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "detect_spa",
        json!({ "url": mock.uri() }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "detect_spa should succeed: {}",
        tool_text(&result)
    );
    assert_eq!(tool_text(&result), "not an SPA - sufficient content found");
}

/// #760 parity: one JS-shell fixture (app mount point + a long `<noscript>`
/// block that defeated the pre-fix detector — raw htmd counted the noscript
/// text, clean-based extraction does not) must produce IDENTICAL verdicts on
/// both surfaces: `detect_spa` reports an SPA (JSON, markers true) and
/// `scrape_url` fails honestly with the JavaScript-rendering error. The tool
/// signal now PREDICTS the scrape's behavior instead of contradicting it.
#[tokio::test]
async fn test_detect_spa_predicts_scrape_verdict_on_js_shell() {
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    // Shell whose only text lives inside <noscript>: enough (200+ chars) to
    // clear MIN_CONTENT_CHARS on the old raw-htmd detector, near-zero once the
    // real pipeline's cleaning runs.
    let html = format!(
        "<!DOCTYPE html><html><head><title>JS App</title></head><body>\
         <div id=\"app\"></div>\
         <noscript>{}</noscript>\
         </body></html>",
        "JavaScript must be enabled to view this quoting application. ".repeat(4)
    );
    mount_page_200(&mock, "/", &html).await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    // 1. detect_spa must predict the SPA verdict (JSON with markers), not the
    //    pre-fix "not an SPA - sufficient content found" literal.
    let result =
        call_single_url_tool_result(&client, &base_url, &session_id, "detect_spa", &mock.uri())
            .await;
    assert!(
        !is_tool_error(&result),
        "detect_spa should succeed: {}",
        tool_text(&result)
    );
    let text = tool_text(&result);
    assert_ne!(
        text, "not an SPA - sufficient content found",
        "the tool must no longer contradict the scrape on a JS shell"
    );
    let parsed: Value = serde_json::from_str(&text).expect("SPA result must be valid JSON");
    assert_eq!(
        parsed.get("has_spa_markers").and_then(|v| v.as_bool()),
        Some(true),
        "the app mount point must be reported: {parsed}"
    );
    let char_count = parsed
        .get("char_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(u64::MAX);
    assert!(
        char_count < 50,
        "extracted content after cleaning must be below the threshold: {parsed}"
    );

    // 2. scrape_url on the SAME fixture must fail with the JS-rendering
    //    verdict the tool just predicted.
    let scrape_result =
        call_single_url_tool_result(&client, &base_url, &session_id, "scrape_url", &mock.uri())
            .await;
    assert!(
        is_tool_error(&scrape_result),
        "the scrape must fail the minimum-content guard the tool predicted: {}",
        tool_text(&scrape_result)
    );
    assert!(
        tool_text(&scrape_result).contains("JavaScript rendering"),
        "the scrape error must name the JS cause: {}",
        tool_text(&scrape_result)
    );

    // Snapshot (XC-2): redact the wiremock port for determinism.
    let redacted = text.replace(&mock.uri(), "http://127.0.0.1:<PORT>");
    insta::assert_snapshot!("detect_spa_js_shell_predicts_scrape", redacted);
}

// ============================================================================
// scrape_batch
// ============================================================================

/// Parse a scrape_batch JSONL response into (success records, failure
/// records). Every line must be a JSON object; success records are those
/// without a `failed_url` key.
fn parse_batch_records(text: &str) -> (Vec<Value>, Vec<Value>) {
    let mut successes = Vec::new();
    let mut failures = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let record: Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("every record must be a JSON object: {e} — got: {text}"));
        if record.get("failed_url").is_some() {
            failures.push(record);
        } else {
            successes.push(record);
        }
    }
    (successes, failures)
}

/// Success records share the exact CLI field set (slice-1 binding): the
/// record-identifying + integrity fields must be present with the pinned
/// schema version.
fn assert_success_record_shape(record: &Value, context: &str) {
    assert_eq!(
        record.get("metadata_version").and_then(Value::as_str),
        Some("2.1.0"),
        "success records carry the shared CLI shape: {context}"
    );
    for field in ["checksum_sha256", "timestamp_utc", "content_length"] {
        assert!(
            record.get(field).is_some(),
            "success record must carry {field}: {context}"
        );
    }
}

/// The failure record is its own shape (#591): failed_url + error text +
/// operational category — never a success field smuggled in.
fn assert_failure_record_shape(
    failed: &Value,
    expected_url: &str,
    error_hint: &str,
    context: &str,
) {
    assert_eq!(
        failed["failed_url"],
        json!(expected_url),
        "failed URL mismatch, got: {context}"
    );
    assert!(
        failed["error"].as_str().unwrap_or("").contains(error_hint),
        "error message should mention {error_hint}, got: {context}"
    );
    assert!(
        failed["category"].is_string(),
        "failure record must carry the operational category, got: {context}"
    );
    assert!(
        failed.get("checksum_sha256").is_none(),
        "failure records must NOT carry success-record fields: {context}"
    );
}

/// RC-1 slice 2: failed URLs are logged but do not stop the batch, and the
/// response is the shared JSONL record shape: ONE line per input URL —
/// successes as CLI `WebfangMetadata` records (slice-1 pipeline), the failed
/// URL as its own `{failed_url, error, category}` record (#591, spec.md
/// slice-2 amendment — NOT a degraded `WebfangMetadata`).
#[tokio::test]
async fn test_scrape_batch_partial_results_on_failure() {
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    mount_page_200(&mock, "/a", ARTICLE_HTML).await;
    mount_page_200(&mock, "/b", ARTICLE_HTML).await;
    Mock::given(method("GET"))
        .and(path("/c"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&mock)
        .await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "scrape_batch",
        json!({
            "urls": [format!("{}/a", mock.uri()), format!("{}/b", mock.uri()), format!("{}/c", mock.uri())]
        }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "batch with partial failures must still succeed, got: {}",
        tool_text(&result)
    );

    let text = tool_text(&result);
    // Record cardinality = input URLs (spec.md slice-2 amendment): 3 in → 3
    // JSONL lines.
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 3, "one record per input URL, got: {text}");

    // Successes first, failures last — but results arrive in completion
    // order (`buffer_unordered`), so success URLs are compared as a set.
    let (success_records, failure_records) = parse_batch_records(&text);
    let success_urls: Vec<String> = success_records
        .iter()
        .map(|r| {
            r["url"]
                .as_str()
                .expect("success record must carry url")
                .to_string()
        })
        .collect();
    for record in &success_records {
        assert_success_record_shape(record, &text);
    }
    assert_eq!(
        success_urls.len(),
        2,
        "only the 2 successful pages become success records, got: {text}"
    );
    assert!(
        success_urls.contains(&format!("{}/a", mock.uri()))
            && success_urls.contains(&format!("{}/b", mock.uri())),
        "success URLs must be /a and /b, got: {success_urls:?}"
    );

    // The failure record is its own shape (#591): failed_url + error text
    // + operational category — see `assert_failure_record_shape`.
    assert_eq!(
        failure_records.len(),
        1,
        "one URL should produce a failure record, got: {text}"
    );
    assert_failure_record_shape(
        &failure_records[0],
        &format!("{}/c", mock.uri()),
        "500",
        &text,
    );

    // Shape pin (XC-2, slice-2 contract): canonicalized success record —
    // timestamp, content, checksum and the wiremock port are the only
    // non-deterministic parts; the FIELD SET is the contract.
    // Results arrive in completion order, so pin the /a record explicitly:
    // taking [0] made the snapshot flaky whenever /b finished first.
    let mut canonical: Value = success_records
        .iter()
        .find(|record| {
            record["url"]
                .as_str()
                .is_some_and(|url| url.ends_with("/a"))
        })
        .expect("the /a success record must be present")
        .clone();
    if let Some(obj) = canonical.as_object_mut() {
        for key in ["timestamp_utc", "content", "checksum_sha256"] {
            obj.insert(key.to_string(), json!("[REDACTED]"));
        }
        if let Some(url) = obj.get("url").and_then(Value::as_str) {
            let redacted = url.replace(&mock.uri(), "http://127.0.0.1:[PORT]");
            obj.insert("url".to_string(), json!(redacted));
        }
    }
    insta::assert_snapshot!(
        "scrape_batch_shared_record_shape",
        serde_json::to_string_pretty(&canonical)
            .unwrap_or_else(|e| panic!("canonical JSON must serialize: {e}"))
    );
}

/// G2 (RC-1 slice 4): `delay_ms` paces request starts through the shared
/// token bucket (engine cadence, no second limiter) and the record shape is
/// unchanged. 16 URLs with a 60 ms refill: the burst tier is capped at 8
/// (auto table + budget clamp), so at least 7 full refill gaps are guaranteed
/// on ANY hardware — a plain burst would finish near zero wall time.
#[tokio::test]
async fn test_scrape_batch_delay_ms_spaces_fetches() {
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    for i in 0..16 {
        mount_page_200(&mock, &format!("/{i}"), ARTICLE_HTML).await;
    }
    Mock::given(method("GET"))
        .and(path("/robots.txt"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&mock)
        .await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let start = std::time::Instant::now();
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "scrape_batch",
        json!({
            "urls": (0..16)
                .map(|i| format!("{}/{}", mock.uri(), i))
                .collect::<Vec<_>>(),
            "concurrency": 16,
            "delay_ms": 60
        }),
    )
    .await;
    let elapsed = start.elapsed();

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "paced batch must succeed: {}",
        tool_text(&result)
    );

    let text = tool_text(&result);
    let (successes, failures) = parse_batch_records(&text);
    assert_eq!(successes.len(), 16, "all 16 URLs scraped: {text}");
    assert!(failures.is_empty(), "no URL may fail: {text}");

    // The handler derives the burst from the SAME budget model — mirror it
    // for the exact lower bound: the last request can start no earlier than
    // (N - 1 - burst) refill periods.
    let burst = webfang_core::domain::budget::BudgetModel::build(
        webfang_core::domain::budget::BudgetOverrides::default(),
        &webfang_core::domain::budget::detector::SystemDetector,
    )
    .burst()
    .get() as u64;
    let floor_ms = (16_u64.saturating_sub(1 + burst.min(16))) * 60;
    assert!(
        elapsed >= std::time::Duration::from_millis(floor_ms),
        "paced batch must spend at least (N-1-burst)*delay waiting (burst={burst}), took {elapsed:?}"
    );
}

// ============================================================================
// crawl_site
// ============================================================================

/// max_depth=0 crawls only the seed page: no link following, so the result
/// contains exactly one URL and zero errors.
#[tokio::test]
async fn test_crawl_site_max_depth_zero_single_page() {
    // #1355: static crawls now run through the guarded FetchRouter (the MCP
    // handler injects the factory for every strategy), so the wiremock
    // loopback literal is rejected at the SSRF entry guard unless the
    // hatch is on — same contract the Full-arm tests already honor.
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    let html = r#"<html><body>
<a href="/page_a">A</a>
<a href="/page_b">B</a>
</body></html>"#;
    mount_page_200(&mock, "/", html).await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "crawl_site",
        json!({ "url": mock.uri(), "max_depth": 0 }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "crawl_site should succeed: {}",
        tool_text(&result)
    );

    let parsed: Value =
        serde_json::from_str(&tool_text(&result)).expect("crawl result must be valid JSON");
    assert_eq!(
        parsed.get("total_pages").and_then(|v| v.as_u64()),
        Some(1),
        "max_depth=0 must crawl only the seed, got: {parsed}"
    );
    let urls = parsed
        .get("urls")
        .and_then(|v| v.as_array())
        .expect("urls array present");
    assert_eq!(urls.len(), 1, "exactly one URL expected, got: {parsed}");
    assert_eq!(
        urls[0].as_str(),
        Some(format!("{}/", mock.uri()).as_str()),
        "the single URL must be the seed (root serialized with trailing slash), got: {parsed}"
    );
    assert_eq!(
        parsed.get("errors").and_then(|v| v.as_u64()),
        Some(0),
        "no crawl errors expected, got: {parsed}"
    );
}

/// #1355 coverage pin: with the MCP boundary validator off (the process-wide
/// `WEBFANG_MCP_DISABLE_SSRF` test default), a STATIC crawl of a forbidden
/// literal IP must still be rejected by the core SSRF entry guard — zero
/// pages, one network error, and the wiremock server records ZERO requests,
/// proving the rejection happened before any socket was opened. Pre-#1355
/// the static path degraded to the unguarded `fetch_url()` fallback and this
/// crawl fetched the page: this test is the RED pin against that hole
/// re-opening (it fails on the old `Static => None` factory wiring).
#[tokio::test]
async fn mcp_crawl_static_literal_ip_rejected_by_entry_guard() {
    // Prime the boundary-off init BEFORE taking the env lock (same ordering
    // invariant as `ssrf_guards_off` — the ONCE inside would self-deadlock
    // on the lock this guard holds, PR #1224).
    let _ = tokio::task::spawn_blocking(init_ssrf_disabled).await;
    // The entry guard is explicitly ON for the whole test: any ambient
    // `WEBFANG_DISABLE_SSRF_ENTRY_GUARD` is cleaned while the guard lives
    // (workspace ENV_LOCK invariant, #1126/#1308).
    let _guard = webfang_test_utils::EnvGuard::clean(&[
        webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
    ]);
    let mock = MockServer::start().await;
    mount_page_200(
        &mock,
        "/",
        "<html><body><article><h1>Metadata</h1><p>Enough ordinary sentences \
         for the readability pipeline to accept this document without tripping \
         any minimum content guard at all.</p></article></body></html>",
    )
    .await;

    let parsed =
        crawl_tool_parsed("crawl_site", json!({ "url": mock.uri(), "max_depth": 0 })).await;
    assert_eq!(
        parsed.get("total_pages").and_then(|v| v.as_u64()),
        Some(0),
        "literal-IP static crawl must fetch nothing, got: {parsed}"
    );
    assert_eq!(
        parsed.get("errors").and_then(|v| v.as_u64()),
        Some(1),
        "the rejection must surface as exactly one crawl error, got: {parsed}"
    );
    assert_eq!(
        mock.received_requests().await.unwrap().len(),
        0,
        "the entry guard must reject before any socket is opened"
    );
}

/// max_depth=1 follows internal links one level: seed + page_a + page_b, with
/// zero errors. The `urls` array is order-independent (JoinSet concurrency).
#[tokio::test]
async fn test_crawl_site_max_depth_one_follows_internal_links() {
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    let index_html = r#"<html><body>
<a href="/page_a">A</a>
<a href="/page_b">B</a>
</body></html>"#;
    mount_page_200(&mock, "/", index_html).await;
    mount_page_200(&mock, "/page_a", "<html><body>Page A</body></html>").await;
    mount_page_200(&mock, "/page_b", "<html><body>Page B</body></html>").await;

    let parsed =
        crawl_tool_parsed("crawl_site", json!({ "url": mock.uri(), "max_depth": 1 })).await;
    assert_eq!(
        parsed.get("total_pages").and_then(|v| v.as_u64()),
        Some(3),
        "max_depth=1 must crawl seed + 2 linked pages, got: {parsed}"
    );
    let urls: Vec<String> = parsed
        .get("urls")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|u| u.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    let mut expected = vec![
        format!("{}/", mock.uri()),
        format!("{}/page_a", mock.uri()),
        format!("{}/page_b", mock.uri()),
    ];
    expected.sort();
    let mut got = urls.clone();
    got.sort();
    assert_eq!(got, expected, "crawled URL set mismatch, got: {urls:?}");
    assert_eq!(
        parsed.get("errors").and_then(|v| v.as_u64()),
        Some(0),
        "no crawl errors expected, got: {parsed}"
    );
}

/// REQ-01 (SSRF defense-in-depth): `crawl_site` output contains only
/// seed-host URLs — an external-domain link in the seed page never reaches
/// the response `urls` array. Note: the crawl engine ALSO gates internal
/// links (the external URL is neither crawled nor surfaced there); this test
/// documents both layers at once, and the MCP post-hoc filter is the
/// authoritative gate for non-crawl discovery paths (sitemap, see below).
#[tokio::test]
async fn test_crawl_site_output_excludes_external_links() {
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    let index_html = r#"<html><body>
<a href="/page_a">A</a>
<a href="https://external.example/x">External</a>
</body></html>"#;
    mount_page_200(&mock, "/", index_html).await;
    mount_page_200(&mock, "/page_a", "<html><body>Page A</body></html>").await;

    let parsed =
        crawl_tool_parsed("crawl_site", json!({ "url": mock.uri(), "max_depth": 1 })).await;
    let urls = parsed
        .get("urls")
        .and_then(|v| v.as_array())
        .expect("urls array present");
    assert!(
        !urls.is_empty(),
        "crawl must discover at least the seed, got: {parsed}"
    );

    // The engine internally gates non-internal links too (defense-in-depth),
    // so this assert is the union of both layers: ONLY seed-host URLs surface.
    let seed_host = url::Url::parse(&mock.uri())
        .expect("mock URI parses")
        .host_str()
        .expect("mock URI has host")
        .to_string();
    let mut got: Vec<String> = urls
        .iter()
        .filter_map(|u| u.as_str().map(String::from))
        .collect();
    got.sort();
    let mut expected = vec![format!("{}/", mock.uri()), format!("{}/page_a", mock.uri())];
    expected.sort();
    assert_eq!(
        got, expected,
        "urls array must contain only seed-host ({seed_host}) URLs, got: {got:?}"
    );
    let has_external = urls
        .iter()
        .filter_map(|u| u.as_str())
        .any(|u| u.contains("external.example"));
    assert!(
        !has_external,
        "external-domain URL must never reach the response, got: {parsed}"
    );
}

/// REQ-01 (SSRF defense-in-depth): `crawl_with_sitemap` output contains only
/// seed-host URLs. Sitemap discovery returns every `<loc>` host-agnostic (the
/// engine does NOT apply internal-link gating there), so this test exercises
/// the MCP post-hoc filter as the authoritative gate: an external-domain URL
/// and a forbidden-literal-IP URL from the sitemap must both be excluded.
/// Fully offline: only the sitemap XML is fetched (wiremock on the seed
/// host); the listed pages are never fetched (discovery-only crawl).
#[tokio::test]
async fn test_crawl_with_sitemap_response_excludes_external_and_forbidden_urls() {
    // #1382: the sitemap path now pays the core entry guard, and the seed is
    // a loopback wiremock literal. This test pins the MCP post-hoc output
    // filter (external + forbidden-literal exclusion), not the entry layer —
    // disarm it for the fetches via the canonical helper (it primes the
    // process-wide ONCE init BEFORE taking the env lock, avoiding the
    // reentrancy deadlock documented on `ssrf_guards_off`).
    let _guards_off = ssrf_guards_off().await;
    let mock = MockServer::start().await;

    let sitemap = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url><loc>{base}/internal</loc></url>
  <url><loc>https://external.example/x</loc></url>
  <url><loc>http://10.0.0.5/forbidden</loc></url>
</urlset>"#,
        base = mock.uri(),
    );
    Mock::given(method("GET"))
        .and(path("/sitemap.xml"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/xml")
                .set_body_string(sitemap),
        )
        .mount(&mock)
        .await;

    let parsed = crawl_tool_parsed(
        "crawl_with_sitemap",
        json!({
            "url": mock.uri(),
            "sitemap_url": format!("{}/sitemap.xml", mock.uri()),
        }),
    )
    .await;

    let urls: Vec<String> =
        serde_json::from_value(parsed).expect("sitemap result must be a JSON array");

    let seed_host = url::Url::parse(&mock.uri())
        .expect("mock URI parses")
        .host_str()
        .expect("mock URI has host")
        .to_string();

    assert!(
        !urls.is_empty(),
        "the internal seed-host URL must survive the filter, got: {urls:?}"
    );
    let mut got = urls.clone();
    got.sort();
    assert_eq!(
        got,
        vec![format!("{}/internal", mock.uri())],
        "only the seed-host ({seed_host}) URL may surface, got: {got:?}"
    );
    assert!(
        !urls.iter().any(|u| u.contains("external.example")),
        "external-domain sitemap URLs must be excluded, got: {urls:?}"
    );
    assert!(
        !urls.iter().any(|u| u.contains("10.0.0.5")),
        "forbidden-literal-IP sitemap URLs must be excluded, got: {urls:?}"
    );
}

// ============================================================================
// P6-2 run parity (#1343): run knobs requested over MCP reach the engine
// ============================================================================

/// Best-effort Chrome probe so the render E2E skips (rather than fails) where
/// no browser exists. Mirrors the downloader-layer probe; the production gate
/// owns real resolution (preflight + #1278).
#[cfg(feature = "chromium")]
fn chrome_present_for_e2e() -> bool {
    [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
    ]
    .iter()
    .any(|binary| {
        std::process::Command::new(binary)
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

/// Crawl one page through the tool, then export the session buffer, returning
/// the concatenated exported text. Fresh server per call so captures never
/// leak across runs.
#[cfg(feature = "chromium")]
async fn crawl_then_export_text(tool_args: Value, out_name: &str) -> String {
    // Surface engine error logs (fetch failures, guard rejections) in the
    // captured test output; the harness otherwise drops tracing events.
    let _ = tracing_subscriber::fmt()
        .with_env_filter("webfang_core=debug,webfang_mcp=debug")
        .with_test_writer()
        .try_init();
    let (base_url, _server) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, "scraping-coverage-test").await;

    let crawl = call_tool(&client, &base_url, &session_id, "crawl_site", tool_args).await;
    let crawl_result = crawl
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {crawl}"))
        .clone();
    assert!(
        !is_tool_error(&crawl_result),
        "crawl_site must succeed: {}",
        tool_text(&crawl_result)
    );

    let out = RelTempDir::new("mcp-render-export");
    let export = call_tool(
        &client,
        &base_url,
        &session_id,
        "export_jsonl",
        json!({
            "output_dir": out.path().to_string_lossy(),
            "filename": out_name,
        }),
    )
    .await;
    let export_result = export
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {export}"))
        .clone();
    assert!(
        !is_tool_error(&export_result),
        "export_jsonl must succeed: {}",
        tool_text(&export_result)
    );
    let path = out.path().join(format!("{out_name}.jsonl"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// #1343: a JS strategy requested over MCP must reach the render path (the
/// F-52-a class, on the MCP plane). The inline page injects
/// `SYNC RENDERED MARKER` via a synchronous parse-time script: a `full` crawl must export it, while the default
/// static crawl must not (readability strips the `<script>` source, so the
/// marker can only come from the rendered DOM).
#[tokio::test]
#[cfg(feature = "chromium")]
async fn mcp_crawl_js_strategy_reaches_render() {
    if !chrome_present_for_e2e() {
        eprintln!("skipping MCP render E2E: no Chrome binary on PATH");
        return;
    }
    // The Full arm renders through the guarded FetchRouter (unlike the static
    // fallback), so the core entry guard must be disarmed for loopback
    // wiremock — held for the whole test via EnvGuard (#1126/#1334).
    let _env = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    // Inline page (not the f52 fixture): the marker is injected by a
    // SYNCHRONOUS parse-time script, so no post-load settlement timing is
    // involved — the test proves the render path is REACHED (the F-52-a
    // class), not that idle-settlement works (already covered by the
    // downloader settle E2E). The marker body is long so readability
    // cannot prune it as a lone short <p>.
    const MARKER_PARA: &str = "SYNC RENDERED MARKER content injected by synchronous JavaScript during \
        parse, repeated with enough ordinary prose that the readability extractor keeps this node as \
        primary content under every downloader layer and never discards it as boilerplate noise.";
    let marker_body = format!("<p>{MARKER_PARA}</p><p>{MARKER_PARA}</p>");
    let page = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Hydration</title></head>\
        <body><main><article><h1>Hydration</h1>\
        <p>This paragraph is present in the raw HTML response and carries prose signal \
        for the readability extractor to select this article as primary content.</p>\
        <p>A second static paragraph reinforces the extraction signal further so the \
        article node remains unambiguous for every downloader layer under test.</p>\
        <div id=\"slot\"><p>PLACEHOLDER_INNER_HTML_STATIC_TEXT</p></div>\
        <script>document.getElementById('slot').innerHTML = '{marker_body}';</script>\
        </article></main></body></html>"
    );
    // text/html is load-bearing (#1354): the old `set_body_string` mount
    // served this page as text/plain, Chrome dumped it inert, and the
    // marker assertion below passed off the script SOURCE text — never
    // proving the render path. mount_page_200 carries the honest MIME.
    mount_page_200(&mock, "/js", &page).await;
    // The API round-trip responds after a server-side delay, keeping the
    // request in flight long past any CDP round-trip latency (mirrors the
    // downloader settle E2E).
    // (no /api/data mount: the sync script needs no network round-trip).
    let full = crawl_then_export_text(
        json!({ "url": format!("{}/js", mock.uri()), "max_depth": 0, "js_strategy": "full" }),
        "render-full",
    )
    .await;
    assert!(
        full.contains("SYNC RENDERED MARKER"),
        "js_strategy=full over MCP must render the sync marker into the export"
    );
    // Honesty rule imported from the downloader settle E2E (#1354): the
    // marker string also lives inside the page's own <script>, so an
    // export served inert (e.g. as text/plain, whose Chrome dump keeps
    // the script text) would satisfy contains(marker) without ANY JS
    // execution. Only the placeholder's absence proves the script ran.
    assert!(
        !full.contains("PLACEHOLDER_INNER_HTML_STATIC_TEXT"),
        "the rendered DOM must show the slot replaced: marker present with \
         placeholder intact means JS never ran and the export is an inert \
         source dump, not a render (#1354)"
    );

    let static_text = crawl_then_export_text(
        json!({ "url": format!("{}/js", mock.uri()), "max_depth": 0 }),
        "render-static",
    )
    .await;
    assert!(
        !static_text.contains("SYNC RENDERED MARKER"),
        "default (static) crawl must not contain the rendered marker"
    );
}

/// #1354: an MCP `js_strategy=full` crawl over the network-driven hydration
/// fixture (`evidence/mode-d/fixtures/f52/dnet.html`, `/api/data` delayed
/// 800ms server-side) must export the HYDRATED document — the `DNETM`
/// marker present and the static `PLACEHOLDER_INNER_HTML_STATIC_TEXT` gone.
/// The same fixture + delay passes at the downloader plane
/// (`settle_modes_capture_delayed_mutation`); the defect this test pins is
/// engine-plane only: the idle drain declared quiet (`idle_reached=true` at
/// ~505ms) while the hydration round-trip was still in flight, so the
/// capture predated the fetch's response.
#[tokio::test]
#[cfg(feature = "chromium")]
async fn mcp_crawl_full_network_hydration_settles_before_capture() {
    if !chrome_present_for_e2e() {
        eprintln!("skipping MCP network-hydration E2E: no Chrome binary on PATH");
        return;
    }
    // Full renders through the guarded FetchRouter: loopback wiremock needs
    // the entry-guard hatch (same contract as the sync-marker render E2E).
    let _env = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    mount_page_200(
        &mock,
        "/js",
        include_str!("../../../evidence/mode-d/fixtures/f52/dnet.html"),
    )
    .await;
    // The API round-trip responds after a server-side delay, keeping the
    // request in flight long past any CDP round-trip latency (mirrors the
    // downloader settle E2E verbatim).
    Mock::given(method("GET"))
        .and(path("/api/data"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(
                    "DNETM RENDERED MARKER content fetched over the network after load.",
                    "text/plain",
                )
                .set_delay(std::time::Duration::from_millis(800)),
        )
        .mount(&mock)
        .await;

    let full = crawl_then_export_text(
        json!({ "url": format!("{}/js", mock.uri()), "max_depth": 0, "js_strategy": "full" }),
        "dnet-full",
    )
    .await;
    // Mutation signal (same honesty rule as the downloader E2E): the
    // placeholder is gone from the live DOM only once hydration replaced
    // the slot — the marker string also lives inside the fixture's own
    // <script>, so asserting on its absence would be vacuous.
    assert!(
        full.contains("DNETM"),
        "idle settle must capture the network-driven hydration, got export:\n{full}"
    );
    assert!(
        !full.contains("PLACEHOLDER_INNER_HTML_STATIC_TEXT"),
        "the export must not carry the pre-hydration placeholder, got:\n{full}"
    );
}

/// #1343: an MCP crawl writes a checkpoint that a subsequent run resumes.
/// Run 1 is truncated by `max_pages` (Write branch — the file must exist);
/// run 2 with the same directory resumes and a fully-completed run deletes
/// the file.
///
/// #3079: the resumed run RE-DRIVES the seed instead of skipping it. An MCP
/// crawl hands its pages back in the tool response and commits no record, so
/// nothing about them is durable: a checkpoint marks a URL at DISPATCH, and
/// treating that as "processed" was E13 — the run silently lost every page
/// still in memory when it died. The accepted cost of the fix is that a
/// resume may re-fetch a page it already returned; it never drops one.
#[tokio::test]
async fn mcp_crawl_checkpoint_resume_roundtrip() {
    // #1355: static crawls now run through the guarded FetchRouter, so the
    // wiremock loopback seed needs the entry-guard hatch like every other
    // crawl test in this binary.
    let _guard = ssrf_guards_off().await;
    let mock = MockServer::start().await;
    let leaf = |title: &str| {
        format!(
            "<html><head><title>{title}</title></head><body><article><h1>{title}</h1>\
             <p>Leaf {title}: the quick brown fox jumps over the lazy dog while the \
             checkpoint fixture holds its ground with enough ordinary sentences for \
             the readability pipeline to accept this document without tripping \
             any minimum content guard at all.</p></article></body></html>"
        )
    };
    mount_page_200(
        &mock,
        "/",
        "<html><body><a href=\"/a\">A</a><a href=\"/b\">B</a></body></html>",
    )
    .await;
    for route in ["/a", "/b"] {
        mount_page_200(&mock, route, &leaf(route)).await;
    }
    let dir = tempfile::TempDir::new().expect("checkpoint temp dir");
    let dir_str = dir.path().to_string_lossy().to_string();
    let count_files = || {
        std::fs::read_dir(dir.path())
            .expect("list checkpoint dir")
            .count()
    };

    // Run 1: truncated → checkpoint kept.
    let first = crawl_tool_parsed(
        "crawl_site",
        json!({ "url": mock.uri(), "max_depth": 1, "max_pages": 1, "checkpoint_dir": dir_str }),
    )
    .await;
    assert_eq!(
        count_files(),
        1,
        "truncated MCP crawl must write exactly one checkpoint file"
    );

    // Run 2: same directory → resumes, and because the seed was never durably
    // settled it is dispatched again (#3079), then the run completes
    // (Delete branch — the directory is empty again).
    let second = crawl_tool_parsed(
        "crawl_site",
        json!({ "url": mock.uri(), "max_depth": 1, "max_pages": 10, "checkpoint_dir": dir_str }),
    )
    .await;
    let total = second
        .get("total_pages")
        .and_then(Value::as_u64)
        .expect("total_pages present");
    assert_eq!(
        total, 3,
        "a visited-but-unsettled page must be re-driven on resume (#3079): the \
         MCP crawl commits no record, so nothing it returned is durable; got: {second}"
    );
    assert_eq!(
        count_files(),
        0,
        "fully-completed resumed crawl must delete its checkpoint, got: {second}"
    );
    let _ = first;
}
