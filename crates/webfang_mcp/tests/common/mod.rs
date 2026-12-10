// Test policy (#1951): tokio::spawn in tests is deliberate harness
// concurrency — blanket exemption; production keeps per-site supervision.
// This module is included by every MCP integration test binary.
#![cfg_attr(test, allow(clippy::disallowed_methods))]
//! Shared MCP test harness — centralized server bootstrap + JSON-RPC helpers.
//!
//! Each integration test binary is standalone, so every test file that needs a
//! live MCP server previously duplicated ~70 lines of bootstrap (container +
//! state + axum serve + session helpers). This module centralizes that setup.
//!
//! It also owns the arrange helpers that used to be copied per test file
//! (#1757, S2): the relative temp dir (`RelTempDir`), the JSONL export
//! normalizer (`normalized_records`), the recursive file walk (`walk_dir`)
//! and the CLI binary resolver (`webfang_binary`).
//!
//! Include it with `mod common;` (or `mod common; use common::*;`) at the top of
//! a test file, then call `common::start_test_server()` and friends. The helpers
//! are intentionally `pub` but only a subset is used by any given binary, so the
//! module carries `#![allow(dead_code)]`.
//!
//! **Declare it bare — no `#[path]`.** `mod common;` already resolves to this
//! exact file (`tests/common/mod.rs`), so `#[path = "common/mod.rs"]` would be a
//! no-op that restates the compiler's own resolution. This crate settled the
//! bare form deliberately when #1598 migrated the last three stragglers off
//! their local harness copies: all 15 test targets here declare a bare
//! `mod common;`, none spells out `#[path]`, and the three that previously
//! carried one were the minority, not the convention. Note this is the
//! *webfang_mcp* convention — `webfang_core`'s `tests/common/mod.rs` is reached
//! as `common::cli_harness::{...}` (a nested submodule) and 20 of its 24
//! targets do spell out `#[path]`; the two crates' harnesses are not
//! interchangeable, so do not copy one crate's header shape into the other.
//!
//! **Leave the `use common::{...}` line on one line.** `rustfmt.toml` sets
//! `max_width = 100` and no `imports_width`/`imports_layout` override, so
//! rustfmt's `Mixed` layout keeps a nested import list on a single line
//! whenever it fits in `max_width` — and it *rewrites* a hand-wrap back.
//! The longest such line here (`start_test_server_ssrf_enabled` in
//! security_tools_test.rs / obsidian_tools_test.rs) measures 96 chars. Only
//! past 100 does the wrap become mandatory, as in
//! `sitemap_crawl_run_staleness_test.rs`, whose single-line import form
//! would be 152 chars.
//!
//! Page fixtures live here too: [`mount_page_200`] is the ONE canonical way an
//! MCP test mounts an HTML page (#1371) — do not hand-roll a second one.
//!
//! **SSRF Note**: `start_test_server()` and related functions disarm BOTH
//! wiremock-loopback hatches before building the router: the MCP entry
//! pre-check (`WEBFANG_MCP_DISABLE_SSRF=1`) and the literal-IP filter in the
//! asset download chain (`DISABLE_ENTRY_GUARD_ENV=1`, PI-1/SEC F1). See
//! [`arm_wiremock_hatches`].
//! This is required because wiremock uses 127.0.0.1 for its mock HTTP server,
//! which SSRF protection blocks by design. The single exception is
//! `start_test_server_ssrf_enabled()`, which intentionally leaves the guard ON
//! to exercise it against forbidden addresses (issue #703 integration probe).

#![allow(dead_code)]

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

/// Arm BOTH wiremock-loopback hatches, idempotently: the MCP entry pre-check
/// (layer 1, `WEBFANG_MCP_DISABLE_SSRF`) AND the literal-IP filter the asset
/// download chain enforces at `download_asset_urls` (layer 2,
/// `DISABLE_ENTRY_GUARD_ENV`, PI-1/SEC F1). wiremock binds 127.0.0.1 — a
/// forbidden production literal — so asset URLs extracted from mock HTML are
/// now rejected by layer 2 unless it is disarmed too.
///
/// Process-wide, permanent setup (no restore-on-drop): `env_set` acquires
/// ENV_LOCK itself, so the mutation stays serialized under the workspace
/// ENV_LOCK invariant (issue #1126) without a manual `env_lock` binding.
pub fn arm_wiremock_hatches() {
    webfang_test_utils::env_set(
        webfang_core::domain::ssrf_guard::WEBFANG_MCP_DISABLE_SSRF_ENV,
        "1",
    );
    webfang_test_utils::env_set(
        webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
        "1",
    );
}

/// Initialize SSRF disable flags for tests (idempotent).
///
/// Once per process: the hatches are armed PERMANENTLY, so priming them
/// twice would only re-acquire the non-reentrant `ENV_LOCK` — and that
/// deadlocks when the caller already holds an `EnvGuard` (the #1224 nesting
/// invariant). The per-file copies this helper replaces carried the same
/// `Once`, and the priming order ("prime BEFORE taking the guard") is the
/// caller's, unchanged.
pub fn init_ssrf_disabled() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(arm_wiremock_hatches);
}

/// Bind `app` to a random 127.0.0.1 port, serve it, and wait until it accepts
/// connections. Returns the base URL and the server handle.
///
/// This is the shared tail of every server starter in this module — do not
/// duplicate the bind/serve/wait sequence.
pub async fn serve_on_random_port(app: axum::Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    // Wait for the server to accept TCP connections instead of a fixed sleep.
    for _ in 0..20 {
        if tokio::net::TcpStream::connect(&addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    (base_url, handle)
}

/// Ephemeral DI container over the default test configuration. NOTE:
/// `Container::new` creates real HTTP clients (wreq) and a real service layer.
/// This is intentional for integration tests — the container is ephemeral and
/// scoped to the test, so real infrastructure gives confidence that the MCP
/// server works end-to-end with the actual application state.
async fn test_container() -> Container {
    let config = Config::default();
    Container::new(config.crawler, config.scraper)
        .await
        .expect("container creation failed")
}

/// The token-less test preset (#1611 G-18): authentication is fail-closed by
/// default, so every harness that drives a token-less router states the
/// opt-in once, here. Production gets the same choice from `--allow-anonymous`.
pub fn anonymous_server_options() -> ServerOptions {
    ServerOptions {
        allow_anonymous: true,
        ..Default::default()
    }
}

/// Start the real MCP router with explicit [`ServerOptions`] on a random
/// loopback port. The general form every starter in this module presets —
/// call it directly when a suite needs a token, a quota, or any other
/// non-default option.
pub async fn start_server_with_options(
    options: ServerOptions,
) -> (String, tokio::task::JoinHandle<()>) {
    let app = build_mcp_router(McpState::new(test_container().await), &options);
    serve_on_random_port(app).await
}

/// Start a test MCP server on a random port and return the base URL.
pub async fn start_test_server() -> (String, tokio::task::JoinHandle<()>) {
    // Disable SSRF protection for tests (uses 127.0.0.1 for wiremock)
    init_ssrf_disabled();

    start_server_with_options(anonymous_server_options()).await
}

/// Start a test server AND complete the MCP handshake, returning
/// `(base_url, client, session_id, server_handle)`.
///
/// The ONE arrange prologue for the suites that drive real JSON-RPC over
/// Streamable HTTP (#1757: helpers that used to be copied per test file). A
/// suite whose calls need a live session arranges with this instead of a local
/// copy. The handle MUST stay bound by the caller: dropping it kills the
/// server.
pub async fn live_session() -> (String, Client, String, tokio::task::JoinHandle<()>) {
    let (base_url, handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;
    (base_url, client, session_id, handle)
}

/// Start a test MCP server on a random port. Pass `Some(downloader)` to inject
/// a shared `AssetDownloaderPort` (the production wiring in `mcp_server.rs`);
/// pass `None` to exercise the per-call fallback downloader built from config.
pub async fn start_server(
    downloader: Option<std::sync::Arc<webfang_core::adapters::downloader::Downloader>>,
) -> (String, tokio::task::JoinHandle<()>) {
    // Disable BOTH SSRF hatches for tests (wiremock binds 127.0.0.1).
    // Permanent set (no restore-on-drop) — see `arm_wiremock_hatches` for the
    // layer-2 rationale and the ENV_LOCK serialization (issue #1126).
    arm_wiremock_hatches();

    let container = test_container().await;
    let state = match downloader {
        Some(d) => McpState::new(container).with_downloader(d),
        None => McpState::new(container),
    };

    let app = build_mcp_router(state, &anonymous_server_options());

    serve_on_random_port(app).await
}

/// Start a test MCP server whose SESSION-owned results buffer is pre-seeded
/// with `n` `ScrapedContent` items.
///
/// Returns `(base_url, server_handle, container_tmp)`. The container temp dir
/// is returned so the caller keeps it alive (the append-only repository log
/// lives inside it) and so tests can locate exports that default to the
/// container's configured `output_dir` (e.g. `process_export_pipeline`).
///
/// The seed goes into the SESSION buffer — the source the export tools read
/// (re-pointed from the legacy repository read in #1290), so a fixture that
/// seeded the repository would hand the exporter an empty session. It is
/// in-memory: no background writer to wait for.
pub async fn start_seeded_server(
    n: usize,
) -> (String, tokio::task::JoinHandle<()>, tempfile::TempDir) {
    use webfang_core::domain::config::ScraperConfig;
    use webfang_core::domain::{CrawlerConfig, ScrapedContent, ValidUrl};

    let container_tmp = tempfile::TempDir::new().expect("create container temp dir");
    let crawler_config =
        CrawlerConfig::new(url::Url::parse("https://seed.example.com").expect("valid seed URL"));
    let scraper_config = ScraperConfig {
        output_dir: container_tmp.path().to_path_buf(),
        ..Default::default()
    };
    let container = Container::new(crawler_config, scraper_config)
        .await
        .expect("container creation failed");

    // The pipeline's write target is the container's configured output_dir;
    // process_export_pipeline enforces the export-root gate at request time
    // (XP-P-08/G-9, issue #1608), so the fixture declares the container temp
    // dir as a root — the shape of a deployment whose --export-roots covers
    // the configured output directory.
    let state =
        McpState::new(container).with_export_roots(vec![container_tmp.path().to_path_buf()]);

    for i in 0..n {
        let url_str = format!("https://seed.example.com/page/{i}");
        let url = url::Url::parse(&url_str).expect("valid seeded URL");
        let content = ScrapedContent {
            title: format!("Seed Title {i}"),
            content: format!("Seed body content number {i} for export testing."),
            url: ValidUrl::try_from_url(url).expect("seeded fixture is a plain https URL"),
            excerpt: None,
            author: None,
            date: None,
            html: None,
            assets: vec![],
            correlation_id: None,
            quality_hint: None,
        };
        state
            .session_results
            .lock()
            .expect("fresh session lock is never poisoned")
            .push(content);
    }

    // Disable BOTH SSRF hatches for tests (uses 127.0.0.1 for wiremock).
    // Permanent set serialized under ENV_LOCK by `env_set` — see
    // `arm_wiremock_hatches` (issue #1126).
    arm_wiremock_hatches();

    let app = build_mcp_router(state, &anonymous_server_options());

    let (base_url, handle) = serve_on_random_port(app).await;

    (base_url, handle, container_tmp)
}

/// Start a test MCP server with SSRF protection ENABLED.
///
/// Every other starter sets `WEBFANG_MCP_DISABLE_SSRF=1` because wiremock binds
/// 127.0.0.1; this one exists precisely to exercise the guard against those
/// forbidden addresses (issue #703 integration probe). Tests using it must
/// target IPs that fail validation BEFORE any fetch, so no mock server is
/// needed. Also actively removes the disable flag in case a shared CI/parent
/// environment exported it.
pub async fn start_test_server_ssrf_enabled() -> (String, tokio::task::JoinHandle<()>) {
    // Actively remove both hatches (serialized under ENV_LOCK by
    // `env_remove` — see `arm_wiremock_hatches`) in case a shared CI/parent
    // environment exported them (issue #1126).
    webfang_test_utils::env_remove(webfang_core::domain::ssrf_guard::WEBFANG_MCP_DISABLE_SSRF_ENV);
    webfang_test_utils::env_remove(webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV);

    start_server_with_options(anonymous_server_options()).await
}

/// JSON-RPC 2.0 standard error code for "Invalid params".
///
/// Shared by the suites that assert on rejection envelopes (`params_rejection`,
/// `mcp_ssrf_error_class`, `mcp_error_channel_mapping`) so the constant has one
/// definition instead of one per file.
pub const JSONRPC_INVALID_PARAMS: i64 = -32602;

/// The JSON-RPC `error.code` of a parsed response, or `None` when the response
/// carries no top-level `error` member (the tool-error channel).
pub fn error_code(resp: &Value) -> Option<i64> {
    resp.get("error")
        .and_then(|e| e.get("code"))
        .and_then(|c| c.as_i64())
}

/// Build a JSON-RPC request body for MCP protocol.
pub fn mcp_request(method: &str, params: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params,
    })
}

/// The `Accept` value a spec-compliant MCP client must send: rmcp answers 406
/// to anything naming neither media type.
pub const MCP_ACCEPT: &str = "application/json, text/event-stream";

/// A well-formed `initialize` body — the request that creates a session.
/// `client_name` only identifies the caller in server logs; pass the suite's
/// name.
pub fn initialize_body(client_name: &str) -> Value {
    mcp_request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": client_name, "version": "1.0.0" }
        }),
    )
}

/// One POST to `/mcp` with an optional bearer token, returning
/// `(status, retry-after, mcp-session-id)`. A header the response does not
/// carry comes back as `None`, so suites that don't exercise rate limiting
/// or sessions just ignore the slots they don't need.
pub async fn post_mcp(
    client: &Client,
    base_url: &str,
    body: &Value,
    token: Option<&str>,
) -> (u16, Option<String>, Option<String>) {
    let mut request = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", MCP_ACCEPT);
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let resp = request
        .json(body)
        .send()
        .await
        .expect("request should be sent");
    let status = resp.status().as_u16();
    let header = |name: &str| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(String::from)
    };
    (status, header("retry-after"), header("mcp-session-id"))
}

/// Extract the first JSON-RPC object from an SSE (`data: ` prefixed) or direct
/// JSON response body.
pub fn extract_json(body: &str) -> Option<Value> {
    if body.contains("data: ") {
        body.lines()
            .filter(|line| line.starts_with("data: "))
            .filter_map(|line| {
                let json_str = line.strip_prefix("data: ").unwrap_or(line);
                serde_json::from_str::<Value>(json_str).ok()
            })
            .next()
    } else {
        serde_json::from_str::<Value>(body).ok()
    }
}

/// Redact a known output directory path so insta snapshots stay stable
/// run-to-run.
///
/// Snapshots are authored on Linux and store `/` separators, while the host may
/// render the same path with `\`. Payloads that carry the path inside
/// serialized JSON escape each separator as `\\`, so both the raw and the
/// escaped needle are redacted and doubled separators collapse.
///
/// The contract, as three properties:
///
/// 1. **Global prefix substitution.** Every occurrence of the directory — raw
///    and backslash-escaped — is replaced with `[OUT_DIR]` anywhere in the
///    payload: a plain global string replace, not scoped to a recognized path
///    span.
/// 2. **Bounded separator canonicalization.** After each `[OUT_DIR]` marker,
///    only the bounded run that follows it — up to the closing quote of a JSON
///    string or the next whitespace, whichever comes first — has its
///    separators canonicalized to `/`. An unrelated backslash elsewhere in the
///    payload (a regex in a diagnostic, an escaped literal) survives intact.
/// 3. **The bounded run is what keeps multi-segment paths correct.** A
///    `[OUT_DIR]/images\71a5.png` tail canonicalizes to
///    `[OUT_DIR]/images/71a5.png`; a whole-payload normalizer would instead
///    rewrite those unrelated backslashes and corrupt them. Full-payload
///    normalization is deliberately not done — document, do not rewrite
///    (R1-1, review of #2303).
pub fn redact_path(text: &str, dir: &std::path::Path) -> String {
    const MARKER: &str = "[OUT_DIR]";

    fn to_snapshot_separators(s: &str) -> String {
        s.replace("\\\\", "/").replace('\\', "/")
    }

    let raw = dir.to_string_lossy();
    let escaped = raw.replace('\\', "\\\\");
    let redacted = text
        .replace(escaped.as_str(), MARKER)
        .replace(raw.as_ref(), MARKER);

    // Canonicalize the separators of the path that follows each marker, and
    // nothing else: the run ends at the closing quote of a JSON string or at
    // any whitespace, whichever comes first.
    let mut out = String::with_capacity(redacted.len());
    let mut rest = redacted.as_str();
    while let Some(pos) = rest.find(MARKER) {
        let (head, after) = rest.split_at(pos + MARKER.len());
        out.push_str(head);
        let end = after
            .find(|c: char| c == '"' || c.is_whitespace())
            .unwrap_or(after.len());
        let (run, tail) = after.split_at(end);
        out.push_str(&to_snapshot_separators(run));
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// Initialize an MCP session (initialize + notifications/initialized) and
/// return the session ID. The client name only identifies the caller in
/// server logs; suites that want their own name use
/// [`init_session_with_name`].
pub async fn init_session(client: &Client, base_url: &str) -> String {
    init_session_with_name(client, base_url, "export-test").await
}

/// [`init_session`] with an explicit client name, so suites keep the exact
/// `initialize` body they sent before the client moved into `common`
/// (request bytes unchanged — only the log label travels with the suite).
pub async fn init_session_with_name(client: &Client, base_url: &str, client_name: &str) -> String {
    let init_body = initialize_body(client_name);
    let resp = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", MCP_ACCEPT)
        .json(&init_body)
        .send()
        .await
        .expect("initialize should succeed");
    let session_id = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(String::from)
        .expect("initialize must return mcp-session-id");

    let _ = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", MCP_ACCEPT)
        .header("mcp-session-id", &session_id)
        .json(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .send()
        .await;

    session_id
}

/// Call an MCP tool and return the parsed JSON-RPC response object.
pub async fn call_tool(
    client: &Client,
    base_url: &str,
    session_id: &str,
    name: &str,
    args: Value,
) -> Value {
    let body = mcp_request("tools/call", json!({ "name": name, "arguments": args }));
    let resp = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", MCP_ACCEPT)
        .header("mcp-session-id", session_id)
        .json(&body)
        .send()
        .await
        .expect("tools/call should succeed");
    let text = resp.text().await.expect("read response body");
    extract_json(&text).expect("response must parse as JSON-RPC")
}

/// Extract the first content text from a tool result object.
///
/// #1600 provenance-aware: `untrusted_text` responses arrive wrapped in the
/// UNTRUSTED envelope, so the raw tool text is NOT the payload. Strip the
/// envelope when present (errors and `local_text` results are unenveloped)
/// and dedent the one-space indentation `RemoteDerived` bodies carry, so
/// assertions keep comparing against the handler's original payload.
pub fn tool_text(result: &Value) -> String {
    payload_text(
        result
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.first())
            .and_then(|first| first.get("text"))
            .and_then(|t| t.as_str())
            .unwrap_or_default(),
    )
}

/// Provenance-envelope-aware payload extraction: the payload between the
/// BEGIN/END UNTRUSTED markers when the text is enveloped, the text itself
/// otherwise. See [`unwrap_untrusted`] for the strict variant.
pub fn payload_text(raw: &str) -> String {
    match webfang_mcp::mcp_server::provenance::payload_of(raw) {
        // RemoteDerived bodies keep their one-space indentation (part of the
        // defense, see provenance::indent_lines) — tests that compare exact
        // text against such a payload trim it explicitly.
        Some(payload) => payload.to_string(),
        None => raw.to_string(),
    }
}

/// Whether a tool result is flagged as an error (CallToolResult::error).
pub fn is_tool_error(result: &Value) -> bool {
    result
        .get("isError")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

// ========================================================================
// Page fixtures — the ONE canonical HTML page mount (#1371, follows #1354)
// ========================================================================

/// The `200` response behind [`mount_page_200`]: the single place the page
/// MIME is decided, for the rare mount that needs its own wiring (an
/// expectation is covered by [`mount_page_200_expect`]; anything else goes
/// through [`mount_page_200`]).
///
/// `text/html` is load-bearing, not cosmetic: wiremock's `set_body_string`
/// answers `text/plain`, and Chrome renders that as an inert source dump —
/// scripts never execute, so a render or settle test over such a fixture
/// asserts on the delivery, never the render path (#1354). Serving HTML as
/// HTML is what lets every plane below (static extraction *and* chromium)
/// see the same document.
pub fn html_page_response(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body, "text/html")
}

/// Mount a static HTML page at `route`, answered `200` as `text/html` —
/// the canonical page fixture for every MCP test binary (#1371). See
/// [`html_page_response`] for why the MIME is part of the contract.
pub async fn mount_page_200(mock: &MockServer, route: &str, body: &str) {
    Mock::given(method("GET"))
        .and(path(route))
        .respond_with(html_page_response(body))
        .mount(mock)
        .await;
}

/// [`mount_page_200`] plus a wiremock request-count expectation, for tests
/// whose proof IS the number of hits (`expect(1)` on a fetched page,
/// `expect(0)` on one that must never be reached). Keeping the MIME in the
/// shared helper is the point: the count-only variants were exactly where
/// a `text/plain` HTML fixture crept back in (#1354).
///
/// The count is a `u64` because that is what wiremock's `Times` accepts
/// (`From<u64>`); call sites pass plain literals.
pub async fn mount_page_200_expect(
    mock: &MockServer,
    route: &str,
    body: &str,
    expected_requests: u64,
) {
    Mock::given(method("GET"))
        .and(path(route))
        .respond_with(html_page_response(body))
        .expect(expected_requests)
        .mount(mock)
        .await;
}

/// Provenance-envelope inverse for tests (#1600): most provenance-gated tool
/// responses now arrive wrapped in the UNTRUSTED envelope, so a test that
/// asserts on the payload itself extracts the section between the
/// `---- BEGIN UNTRUSTED <nonce> ----` / `---- END UNTRUSTED <nonce> ----`
/// marker lines first. Delegates to the canonical inverse
/// `webfang_mcp::mcp_server::provenance::payload_of`; panics when the text is
/// NOT enveloped (local_text results and errors need no unwrap).
pub fn unwrap_untrusted(text: &str) -> &str {
    webfang_mcp::mcp_server::provenance::payload_of(text)
        .expect("expected a provenance-enveloped (untrusted_text) result; local results and errors carry no envelope")
}

// ========================================================================
// Shared arrange helpers (#1757, S2) — one copy of each
// ========================================================================

/// A relative temporary directory that deletes itself on drop.
///
/// `tempfile::TempDir` always returns an absolute path (it joins with
/// `env::current_dir`), which the MCP `require_safe_path` validator rejects.
/// These tests need a *relative* output dir, so we manage one manually.
pub struct RelTempDir {
    path: std::path::PathBuf,
}

impl RelTempDir {
    /// Create a relative temp dir named after `prefix`, the process id and a
    /// per-process counter (unique per directory, so two suites in the same
    /// process never collide).
    pub fn new(prefix: &str) -> Self {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let name = format!("{prefix}-{}-{}", std::process::id(), n);
        let path = std::path::PathBuf::from(name);
        std::fs::create_dir_all(&path).expect("create relative temp dir");
        RelTempDir { path }
    }

    /// The relative path of this directory.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for RelTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Read a JSONL export into timestamp-redacted records sorted by url.
///
/// `timestamp_utc` is the only per-run field of the shared record shape;
/// everything else (checksum, word count, metadata version, content) must
/// match across surfaces byte-for-byte. The sort key falls back to
/// `failed_url` for the failure records, so a mixed export still has a
/// deterministic order.
pub fn normalized_records(path: &std::path::Path) -> Vec<Value> {
    let text =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let mut records: Vec<Value> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let mut v: Value = serde_json::from_str(l).expect("export line must be JSON");
            if let Some(obj) = v.as_object_mut() {
                if obj.contains_key("timestamp_utc") {
                    obj.insert(
                        "timestamp_utc".to_string(),
                        Value::String("[TIMESTAMP]".to_string()),
                    );
                }
            }
            v
        })
        .collect();
    records.sort_by(|a, b| {
        a.get("url")
            .or_else(|| a.get("failed_url"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .cmp(
                b.get("url")
                    .or_else(|| b.get("failed_url"))
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            )
    });
    records
}

/// Minimal recursive file walk (the workspace ships no `walkdir` dep).
pub fn walk_dir(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files
}

/// Resolve the `webfang` CLI binary.
///
/// Delegates to the canonical harness helper
/// (`webfang_test_utils::webfang_path()`): it resolves `CARGO_TARGET_DIR` /
/// the workspace root and BUILDS the binary on demand. The per-file copies
/// this replaces probed a `target/` cargo never populates in this virtual
/// workspace (the shape of the bug #1366) and panicked instead of building.
/// `webfang_test_utils` is a dev-dependency of this crate, so this adds no
/// dependency.
pub fn webfang_binary() -> std::path::PathBuf {
    webfang_test_utils::webfang_path()
}

// ========================================================================
// Call lifecycle — cancellation (T15 #3196) and deadline (T15b #3203, #3253)
// ========================================================================
//
// Both suites drive the same two-page crawl through the REAL router and read
// the same two surfaces: the wiremock request log (did the run stop starting
// new work?) and the JSONL trace `FileTraceLayer` writes (which authority
// ended the call?). These helpers are that arrange/observe half, stated once.

/// The first page of the one-level crawl both suites drive.
///
/// `/` links to `/page-two`, so "the second page was never requested" is the
/// observable proof that a cancellation or a deadline stopped the run (#3196
/// S1, #3203 S2).
pub const CRAWL_PAGE_ONE_HTML: &str = r#"<html><body>
<a href="/page-two">Page two</a>
</body></html>"#;

/// The page a stopped run must never reach.
pub const CRAWL_PAGE_TWO_HTML: &str = r#"<html><body><p>second page</p></body></html>"#;

/// Route of [`CRAWL_PAGE_ONE_HTML`]; fetched first.
pub const CRAWL_PAGE_ONE_ROUTE: &str = "/";

/// Route of [`CRAWL_PAGE_TWO_HTML`]; the fetch a stopped run must not start.
pub const CRAWL_PAGE_TWO_ROUTE: &str = "/page-two";

/// Tool arguments for that crawl: one level deep, so there IS a second page to
/// not request.
pub fn crawl_site_arguments(seed: &str) -> Value {
    json!({ "url": seed, "max_depth": 1, "max_pages": 3 })
}

/// Serve the two pages of a one-level crawl; `/` answers after `delay`.
///
/// A delayed page cannot go through [`mount_page_200`] — wiremock's delay is a
/// property of the response template — but the MIME decision stays in
/// [`html_page_response`], which is the load-bearing half (#1354, #1371).
pub async fn mount_two_page_site(delay: Option<std::time::Duration>) -> MockServer {
    let mock = MockServer::start().await;
    match delay {
        Some(delay) => {
            Mock::given(method("GET"))
                .and(path(CRAWL_PAGE_ONE_ROUTE))
                .respond_with(html_page_response(CRAWL_PAGE_ONE_HTML).set_delay(delay))
                .mount(&mock)
                .await;
        },
        None => mount_page_200(&mock, CRAWL_PAGE_ONE_ROUTE, CRAWL_PAGE_ONE_HTML).await,
    }
    mount_page_200(&mock, CRAWL_PAGE_TWO_ROUTE, CRAWL_PAGE_TWO_HTML).await;
    mock
}

/// The paths wiremock was asked for, in order.
pub async fn requested_paths(mock: &MockServer) -> Vec<String> {
    mock.received_requests()
        .await
        .expect("wiremock keeps its request log")
        .iter()
        .map(|request| request.url.path().to_string())
        .collect()
}

/// How many times `route` appears in a request log — the count both suites
/// assert on (`>= 1` for the started fetch, `0` for the one never started).
pub fn request_count(paths: &[String], route: &str) -> usize {
    paths.iter().filter(|path| path.as_str() == route).count()
}

/// The trace file the call-lifecycle assertions read.
///
/// One process-wide subscriber per test BINARY (nextest runs a process per
/// test), so the path is resolved once and lives in the system temp dir — never
/// in the worktree.
static TRACE_PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Install the JSONL trace subscriber once per test binary and return its path.
///
/// `FileTraceLayer` is the layer an operator queries (`--trace-file`,
/// `docs/src/debugging.md`), so asserting on its records proves the call-lifecycle
/// events are observable rather than merely printed. `tag` names this binary's
/// file; it is ignored after the first call in the process.
pub fn install_trace_capture(tag: &str) -> std::path::PathBuf {
    use tracing_subscriber::layer::SubscriberExt as _;

    TRACE_PATH
        .get_or_init(|| {
            let path = std::env::temp_dir()
                .join(format!("webfang_mcp_{tag}_{}.jsonl", std::process::id()));
            let layer =
                webfang_core::infrastructure::observability::FileTraceLayer::new(path.clone())
                    .expect("trace layer over a system temp file");
            tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer))
                .expect("this test binary installs exactly one global subscriber");
            path
        })
        .clone()
}

/// Read every JSON record the trace layer wrote so far.
pub fn trace_records(path: &std::path::Path) -> Vec<Value> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect()
}

/// Poll the trace until `done` accepts the records, or `bound` expires.
///
/// Sampling the file once is not enough: both events these suites assert on are
/// ASYNCHRONOUS relative to the client. rmcp closes the `tools/call` stream the
/// moment a cancellation is delivered, so the POST returning is not "the call
/// ended", and the event itself is emitted by the dispatch as it returns — a
/// few steps after the run has closed.
pub async fn wait_for_records<F>(
    trace_path: &std::path::Path,
    bound: std::time::Duration,
    done: F,
) -> Vec<Value>
where
    F: Fn(&[Value]) -> bool,
{
    let deadline = std::time::Instant::now() + bound;
    loop {
        let records = trace_records(trace_path);
        if done(&records) || std::time::Instant::now() >= deadline {
            return records;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// The records whose structured `cancellation` field is `slug`, in order.
///
/// The two authorities share that field and differ by value (`client_cancelled`
/// vs `deadline_exceeded`) — the shape #3196 S2 and #3203 S3 require so an
/// operator can tell "the client gave up" from "we ran out of time".
pub fn events_with_slug<'a>(records: &'a [Value], slug: &str) -> Vec<&'a Value> {
    records
        .iter()
        .filter(|record| event_field_str(record, "cancellation") == Some(slug))
        .collect()
}

/// The single record carrying `slug`, asserting there is exactly one.
///
/// "Exactly ONE" is the contract of both events (#3196 S2, #3203 S3): the event
/// is emitted as the dispatch returns, so a second copy would mean one dispatch
/// was ended twice.
pub fn exactly_one_event<'a>(records: &'a [Value], slug: &str) -> &'a Value {
    let events = events_with_slug(records, slug);
    assert_eq!(
        events.len(),
        1,
        "exactly ONE structured `{slug}` event must be logged, got {} — trace: {}",
        events.len(),
        serde_json::to_string_pretty(records).unwrap_or_default()
    );
    events[0]
}

/// A structured field of one trace record, as text.
pub fn event_field_str<'a>(record: &'a Value, field: &str) -> Option<&'a str> {
    record.get("fields")?.get(field)?.as_str()
}

/// A structured field of one trace record, as an unsigned integer.
pub fn event_field_u64(record: &Value, field: &str) -> Option<u64> {
    record.get("fields")?.get(field)?.as_u64()
}

/// POST one JSON-RPC body inside an initialized session.
///
/// [`post_mcp`] sends no `mcp-session-id`; both an in-flight `tools/call` and a
/// `notifications/cancelled` need that header to reach the session worker that
/// owns the request.
pub async fn post_in_session(
    client: &Client,
    base_url: &str,
    session_id: &str,
    body: &Value,
) -> wreq::Response {
    client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", MCP_ACCEPT)
        .header("mcp-session-id", session_id)
        .json(body)
        .send()
        .await
        .expect("the JSON-RPC body must be sent")
}

/// Cancel the in-flight call [`mcp_request`] built (JSON-RPC id 1).
///
/// The acceptance check lives here rather than in each caller: a rejected
/// notification would let the assertions that follow pass vacuously, with
/// nothing cancelled.
pub async fn cancel_in_flight_request(client: &Client, base_url: &str, session_id: &str) {
    let status = post_in_session(
        client,
        base_url,
        session_id,
        &json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": { "requestId": 1, "reason": "the client gave up" },
        }),
    )
    .await
    .status()
    .as_u16();
    assert!(
        (200..300).contains(&status),
        "the server must accept notifications/cancelled, got HTTP {status}"
    );
}

/// Await a spawned `tools/call`, bounding the wait so a call the suite expected
/// to answer fails the test instead of hanging it.
pub async fn await_bounded_call(
    call: tokio::task::JoinHandle<String>,
    bound: std::time::Duration,
) -> String {
    tokio::time::timeout(bound, call)
        .await
        .expect("the call must answer inside the client's bound, never hang")
        .expect("the calling task must not panic")
}

/// Spawn `tools/call` for `name`/`arguments` in its own task and return the
/// answer text.
///
/// The call-lifecycle suites cancel or deadline the request while it is in
/// flight, and rmcp ends the request stream the moment a cancellation is
/// delivered: the POST returning is not "the call ended", so the client must
/// not block on it. Reading the answer is asserted here — an unreadable body
/// would leave the trace assertions prove nothing.
pub fn spawn_call(
    client: &Client,
    base_url: &str,
    session_id: &str,
    name: &str,
    arguments: Value,
) -> tokio::task::JoinHandle<String> {
    let body = mcp_request(
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    );
    let client = client.clone();
    let base_url = base_url.to_string();
    let session_id = session_id.to_string();
    tokio::spawn(async move {
        post_in_session(&client, &base_url, &session_id, &body)
            .await
            .text()
            .await
            .expect("tools/call body must be readable")
    })
}

/// How long after the `tools/call` POST the cancellation is sent: well inside
/// every page delay the suites arm, so the CLIENT is the first authority to fire.
pub const CANCEL_AFTER_MS: u64 = 250;

/// Upper bound on one tool call these suites drive. A cancellation or a deadline
/// that leaked past the fetch still answers here; the assertions, not the bound,
/// are the proof.
pub const CALL_BOUND_SECS: u64 = 60;

/// The `cancellation` slug a CLIENT cancellation emits (T15 #3196, S2).
pub const CLIENT_CANCELLED: &str = "client_cancelled";

/// What a cancelled two-page crawl left behind, on the server's own surfaces.
pub struct CancelledCrawl {
    /// Path of the JSONL trace the server wrote.
    pub trace_path: std::path::PathBuf,
    /// Every path wiremock was asked for, in order.
    pub request_paths: Vec<String>,
    /// Trace records captured while waiting for the cancellation to land.
    pub records: Vec<Value>,
    /// Both loopback hatches (plus the budget override, if armed), held for the
    /// caller's duration: dropping it restores the environment.
    pub environment: webfang_test_utils::EnvGuard,
}

/// Drive a two-page crawl through the REAL router and cancel it while the first
/// page is still in flight, returning once the run has CLOSED.
///
/// Both call-lifecycle suites prove the same two facts from this run — the second
/// page was never requested, and ONE `client_cancelled` event was recorded — and
/// differ only in what they assert about the OTHER authority (#3203 S3: a
/// deadline must not be reported as a cancellation, and vice versa). Waiting for
/// the run's close is what keeps "page two was never requested" from passing
/// vacuously on a mid-flight snapshot.
///
/// The client cancellation is this call's own invariant, so its acceptance is
/// checked here ([`cancel_in_flight_request`]); every assertion about what the
/// run then did stays with the caller.
pub async fn drive_cancelled_two_page_crawl(
    tag: &str,
    client_name: &str,
    tool_deadline: Option<&str>,
    server_options: ServerOptions,
    page_one_delay: Option<std::time::Duration>,
) -> CancelledCrawl {
    let trace_path = install_trace_capture(tag);
    // Prime the SSRF-hatch `Once` BEFORE taking the env lock (the #1224 nesting
    // invariant), then hold both hatches for the run's duration.
    let _ = tokio::task::spawn_blocking(init_ssrf_disabled).await;
    let environment = call_lifecycle_environment(tool_deadline);

    let mock = mount_two_page_site(page_one_delay).await;
    let (base_url, _server) = start_server_with_options(server_options).await;
    let client = Client::new();
    let session_id = init_session_with_name(&client, &base_url, client_name).await;

    let call = spawn_call(
        &client,
        &base_url,
        &session_id,
        "crawl_site",
        crawl_site_arguments(&mock.uri()),
    );

    tokio::time::sleep(std::time::Duration::from_millis(CANCEL_AFTER_MS)).await;
    cancel_in_flight_request(&client, &base_url, &session_id).await;
    let _answer = await_bounded_call(call, std::time::Duration::from_secs(CALL_BOUND_SECS)).await;

    // Wait for the run's real end: the engine's own close event is the only
    // signal both a cancelled and an uncancelled run produce. rmcp ends the
    // request stream when the cancellation is delivered, so the POST returning is
    // not "the call ended".
    let _closed = wait_for_records(
        &trace_path,
        std::time::Duration::from_secs(CALL_BOUND_SECS),
        |records| {
            records
                .iter()
                .any(|r| r.get("message").and_then(Value::as_str) == Some("crawl session closed"))
        },
    )
    .await;
    // The event lands as the dispatch returns, a few steps after the close.
    let records = wait_for_records(&trace_path, std::time::Duration::from_secs(10), |records| {
        !events_with_slug(records, CLIENT_CANCELLED).is_empty()
    })
    .await;

    CancelledCrawl {
        trace_path,
        request_paths: requested_paths(&mock).await,
        records,
        environment,
    }
}

/// Arm both wiremock-loopback SSRF hatches for a call-lifecycle suite, plus the
/// call-budget override when the suite arms one, and hold them for the test's
/// duration.
///
/// One guard for the whole environment is deliberate: `EnvGuard::with` holds the
/// workspace `ENV_LOCK` until it drops (#1126), so these tests are serialized
/// and a budget one test armed can never be read by its neighbour.
///
/// `tool_deadline: None` leaves `WEBFANG_MCP_TOOL_DEADLINE_SECS` unset, which is
/// the shipped default: every tool keeps its own declared budget, and `crawl_*`
/// declares none (#3253).
pub fn call_lifecycle_environment(tool_deadline: Option<&str>) -> webfang_test_utils::EnvGuard {
    let mut vars = vec![
        (
            webfang_core::domain::ssrf_guard::WEBFANG_MCP_DISABLE_SSRF_ENV,
            "1",
        ),
        (
            webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
            "1",
        ),
    ];
    if let Some(value) = tool_deadline {
        vars.push((webfang_mcp::mcp_server::handlers::TOOL_DEADLINE_ENV, value));
    }
    webfang_test_utils::EnvGuard::with(&vars)
}
