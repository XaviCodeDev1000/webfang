// Test policy (#1951): tokio::spawn in tests is deliberate harness
// concurrency — blanket exemption; production keeps per-site supervision.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

//! T15b (#3203): a tool call gets a deadline it can actually honour.
//!
//! S1 — the deadline is enforced where the call RUNS (`McpHandler::call_tool`),
//! not in the router. `server.rs` mounts `request_timeout_secs` as a
//! `tower_http::TimeoutLayer` and its own comment records the limit: that layer
//! bounds the REQUEST future, and once rmcp has answered with an SSE stream the
//! body keeps flowing past the deadline. The proof drives the REAL router
//! against a mock that takes three seconds to answer.
//!
//! #3253 moved the NUMBER: a `crawl_*` call declares no deadline of its own (it
//! legitimately runs for minutes), so these tests arm one through the documented
//! single override, `WEBFANG_MCP_TOOL_DEADLINE_SECS` — the same knob an operator
//! has, exercised through the real composition root rather than a test-only
//! builder.
//!
//! S2 — the deadline cancels COOPERATIVELY through the call's own token, the
//! same one `notifications/cancelled` fires: the fetch already in flight drains
//! and the crawl starts nothing after it (T7A S7 records that wrapping the tool
//! future in `tokio::time::timeout` loses that drain).
//!
//! S3 — the caller learns what happened. An exceeded deadline answers a
//! `-32603` protocol error carrying `data.reason = "deadline_exceeded"` plus the
//! tool name and the deadline, which is distinguishable from a tool failure
//! (Channel B: `isError`, no `error` member) and from a client cancellation (the
//! tool's own answer).
//!
//! SSRF note: wiremock binds 127.0.0.1, so both loopback hatches are armed (the
//! MCP entry pre-check and the core literal-IP entry guard) — the same contract
//! every crawl test in this crate honors.

#![cfg(feature = "mcp")]

mod common;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{json, Value};
use tracing_subscriber::layer::SubscriberExt;
use wreq::Client;

use webfang_core::infrastructure::observability::FileTraceLayer;
use webfang_mcp::mcp_server::handlers::TOOL_DEADLINE_ENV;
use webfang_mcp::mcp_server::server::ServerOptions;

/// The deadline the call is given, in seconds
/// (`WEBFANG_MCP_TOOL_DEADLINE_SECS`, #3253).
const DEADLINE_SECS: u64 = 1;

/// The cap the "armed but never reached" test arms, in seconds.
const GENEROUS_DEADLINE_SECS: u64 = 60;

/// The router's OWN request-future timeout, in seconds
/// (`ServerOptions::request_timeout_secs`).
///
/// Deliberately far above every budget here: since #3253 that field no longer
/// arms the tool call, and leaving it at its 30 s default would let the
/// `TimeoutLayer` answer `408` in a test that is about the DISPATCH deadline.
const SERVER_REQUEST_TIMEOUT_SECS: u64 = 600;

/// How long the FIRST page takes to answer: three times the deadline, so the
/// call is still fetching when the deadline expires.
const PAGE_ONE_DELAY_MS: u64 = 3_000;

/// Upper bound on the whole call. A call the deadline honours answers well
/// inside it; the assertions, not the timeout, are the proof.
const CALL_TIMEOUT_SECS: u64 = 60;

/// How long after the `tools/call` POST a client cancellation is sent. Well
/// inside [`DEADLINE_SECS`], so the CLIENT is the first authority to fire.
const CANCEL_AFTER_MS: u64 = 250;

/// The `data.reason` slug an exceeded deadline carries (S3).
const DEADLINE_EXCEEDED: &str = "deadline_exceeded";

const PAGE_ONE_HTML: &str = r#"<html><body>
<a href="/page-two">Page two</a>
</body></html>"#;

const PAGE_TWO_HTML: &str = r#"<html><body><p>second page</p></body></html>"#;

/// The trace file the observability assertion reads: this binary installs ONE
/// process-wide subscriber, so the path is fixed per process and lives in the
/// system temp dir — never in the worktree.
static TRACE_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Install the JSONL trace subscriber once per process and return its path.
///
/// `FileTraceLayer` is the layer an operator queries (`--trace-file`,
/// `docs/src/debugging.md`), so asserting on its records proves the deadline is
/// observable rather than merely printed.
fn install_trace_capture() -> &'static Path {
    TRACE_PATH
        .get_or_init(|| {
            let path = std::env::temp_dir().join(format!(
                "webfang_mcp_call_deadline_{}.jsonl",
                std::process::id()
            ));
            let layer =
                FileTraceLayer::new(path.clone()).expect("trace layer over a system temp file");
            tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer))
                .expect("this test binary installs exactly one global subscriber");
            path
        })
        .as_path()
}

/// Read every JSON record the trace layer wrote so far.
fn trace_records(path: &Path) -> Vec<Value> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect()
}

/// Poll the trace until `done` accepts the records, or `bound` expires.
///
/// The deadline event is emitted as the dispatch returns, i.e. a few steps after
/// the client's response, so sampling the file once is not enough.
async fn wait_for_records<F>(trace_path: &Path, bound: Duration, done: F) -> Vec<Value>
where
    F: Fn(&[Value]) -> bool,
{
    let deadline = std::time::Instant::now() + bound;
    loop {
        let records = trace_records(trace_path);
        if done(&records) || std::time::Instant::now() >= deadline {
            return records;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// The records carrying the structured CLIENT-cancellation event, in order.
fn client_cancellation_events(records: &[Value]) -> Vec<&Value> {
    records
        .iter()
        .filter(|record| {
            record
                .get("fields")
                .and_then(|f| f.get("cancellation"))
                .and_then(Value::as_str)
                == Some("client_cancelled")
        })
        .collect()
}

/// The records carrying the structured deadline event, in order.
fn deadline_events(records: &[Value]) -> Vec<&Value> {
    records
        .iter()
        .filter(|record| {
            record
                .get("fields")
                .and_then(|f| f.get("cancellation"))
                .and_then(Value::as_str)
                == Some(DEADLINE_EXCEEDED)
        })
        .collect()
}

/// The tool-call arguments both tests drive: one level deep, so the crawl has a
/// second page to NOT request once the deadline has cancelled the call.
fn crawl_site_arguments(seed: &str) -> Value {
    json!({ "url": seed, "max_depth": 1, "max_pages": 3 })
}

/// Arm both SSRF hatches for the local mock server, exactly as every other crawl
/// test in this crate does, and hold them — plus the call-budget override when a
/// test arms one — for the test's duration.
///
/// One guard for the whole environment is deliberate: `EnvGuard::with` holds the
/// workspace `ENV_LOCK` until it drops (#1126), so these tests are serialized and
/// a budget one test armed can never be read by its neighbour.
///
/// `tool_deadline: None` leaves `WEBFANG_MCP_TOOL_DEADLINE_SECS` unset, which is
/// the shipped default: every tool keeps its own declared budget, and `crawl_*`
/// declares none.
fn test_environment(tool_deadline: Option<&str>) -> webfang_test_utils::EnvGuard {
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
        vars.push((TOOL_DEADLINE_ENV, value));
    }
    webfang_test_utils::EnvGuard::with(&vars)
}

/// Serve the two pages of a one-level crawl; `/` answers after `delay`.
async fn mount_two_page_site(delay: Option<Duration>) -> wiremock::MockServer {
    let mock = wiremock::MockServer::start().await;
    let mut page_one = common::html_page_response(PAGE_ONE_HTML);
    if let Some(delay) = delay {
        page_one = page_one.set_delay(delay);
    }
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/"))
        .respond_with(page_one)
        .mount(&mock)
        .await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/page-two"))
        .respond_with(common::html_page_response(PAGE_TWO_HTML))
        .mount(&mock)
        .await;
    mock
}

/// POST one JSON-RPC body inside an initialized session.
///
/// `common::post_mcp` sends no `mcp-session-id`, which both the in-flight
/// `tools/call` and the cancellation notification need to reach the session
/// worker that owns the request.
async fn post_in_session(
    client: &Client,
    base_url: &str,
    session_id: &str,
    body: &Value,
) -> wreq::Response {
    client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", common::MCP_ACCEPT)
        .header("mcp-session-id", session_id)
        .json(body)
        .send()
        .await
        .expect("the JSON-RPC body must be sent")
}

/// The paths wiremock was asked for, in order.
async fn requested_paths(mock: &wiremock::MockServer) -> Vec<String> {
    mock.received_requests()
        .await
        .expect("wiremock keeps its request log")
        .iter()
        .map(|r| r.url.path().to_string())
        .collect()
}

/// Boot the real router and call `crawl_site` once against `mock`, bounded by
/// [`CALL_TIMEOUT_SECS`].
///
/// The call's budget is the environment's (`test_environment`), not this
/// function's: the router is built exactly as production builds it.
async fn call_crawl_site(mock: &wiremock::MockServer) -> Value {
    let (base_url, _server) = common::start_server_with_options(ServerOptions {
        request_timeout_secs: SERVER_REQUEST_TIMEOUT_SECS,
        ..common::anonymous_server_options()
    })
    .await;
    let client = Client::new();
    let session_id = common::init_session_with_name(&client, &base_url, "t15b-call-deadline").await;
    let seed = mock.uri();

    tokio::time::timeout(
        Duration::from_secs(CALL_TIMEOUT_SECS),
        common::call_tool(
            &client,
            &base_url,
            &session_id,
            "crawl_site",
            crawl_site_arguments(&seed),
        ),
    )
    .await
    .expect("a call with a deadline must answer inside the client's bound, never hang")
}

/// S1 + S2 + S3: an exceeded deadline answers a structured error instead of
/// letting the call run past its budget, and it stops the crawl before the next
/// fetch.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tool_call_deadline_answers_a_structured_error_instead_of_hanging() {
    let trace_path = install_trace_capture().to_path_buf();
    // Prime the SSRF-hatch `Once` BEFORE taking the env lock (the #1224 nesting
    // invariant), then hold both hatches for this test's duration.
    let _ = tokio::task::spawn_blocking(common::init_ssrf_disabled).await;
    let _env = test_environment(Some("1"));

    let mock = mount_two_page_site(Some(Duration::from_millis(PAGE_ONE_DELAY_MS))).await;

    let response = call_crawl_site(&mock).await;

    // S3: Channel A, and only Channel A, carries a machine-readable code.
    assert_eq!(
        common::error_code(&response),
        Some(-32603),
        "an exceeded deadline must answer the JSON-RPC protocol-error channel \
         (-32603) so it is distinguishable from a tool failure; got: {response}"
    );
    let error = response
        .get("error")
        .expect("a deadline answer must carry an `error` member");
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .expect("the error must carry a message");
    assert!(
        message.contains("crawl_site"),
        "the deadline error must name the tool that ran out of time: {message}"
    );
    assert!(
        message.contains(&format!("{DEADLINE_SECS} s"))
            || message.contains(&(DEADLINE_SECS * 1000).to_string()),
        "the deadline error must name the deadline it exceeded: {message}"
    );

    let data = error
        .get("data")
        .expect("the deadline error must carry structured data, not prose alone");
    assert_eq!(
        data.get("reason").and_then(Value::as_str),
        Some(DEADLINE_EXCEEDED),
        "the deadline answer must carry its own reason slug: {data}"
    );
    assert_eq!(
        data.get("tool").and_then(Value::as_str),
        Some("crawl_site"),
        "the deadline answer must name the tool: {data}"
    );
    assert_eq!(
        data.get("deadline_ms").and_then(Value::as_u64),
        Some(DEADLINE_SECS * 1000),
        "the deadline answer must name the deadline that was exceeded: {data}"
    );

    // S2: the fetch already in flight drained (page one WAS requested), and the
    // crawl started nothing after it — a cancelled call, not an abandoned one.
    let paths = requested_paths(&mock).await;
    let page_one_hits = paths.iter().filter(|p| p.as_str() == "/").count();
    let page_two_hits = paths.iter().filter(|p| p.as_str() == "/page-two").count();
    assert!(
        page_one_hits >= 1,
        "the crawl must have started before the deadline expired: requests={paths:?}"
    );
    assert_eq!(
        page_two_hits, 0,
        "the server requested page two AFTER the deadline expired: {paths:?} — the \
         deadline must cancel the work cooperatively, not let it keep spending"
    );

    // Observability: ONE structured event, on the operator's own query surface.
    let records = wait_for_records(&trace_path, Duration::from_secs(10), |records| {
        !deadline_events(records).is_empty()
    })
    .await;
    let events = deadline_events(&records);
    assert_eq!(
        events.len(),
        1,
        "exactly ONE structured deadline event must be logged, got {} — trace: {}",
        events.len(),
        serde_json::to_string_pretty(&records).unwrap_or_default()
    );
    assert_eq!(
        events[0]
            .get("fields")
            .and_then(|f| f.get("tool"))
            .and_then(Value::as_str),
        Some("crawl_site"),
        "the deadline event must name the tool: {}",
        events[0]
    );
    assert_eq!(
        events[0]
            .get("fields")
            .and_then(|f| f.get("deadline_ms"))
            .and_then(Value::as_u64),
        Some(DEADLINE_SECS * 1000),
        "the deadline event must name the deadline that was exceeded: {}",
        events[0]
    );
}

/// S3, other half: an armed deadline that does NOT fire leaves the call
/// untouched — a success stays a success, with no protocol error and no deadline
/// event.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_deadline_that_does_not_fire_leaves_the_call_untouched() {
    let trace_path = install_trace_capture().to_path_buf();
    let _ = tokio::task::spawn_blocking(common::init_ssrf_disabled).await;
    // A cap far above what the mock needs: the deadline is armed (it is the only
    // budget `crawl_site` can have, #3253) and must never be reached.
    let generous_cap = GENEROUS_DEADLINE_SECS.to_string();
    let _env = test_environment(Some(&generous_cap));

    let mock = mount_two_page_site(None).await;

    let response = call_crawl_site(&mock).await;

    assert!(
        response.get("error").is_none(),
        "a call that finishes inside its budget must not answer a protocol error: {response}"
    );
    let is_error = response
        .get("result")
        .and_then(|r| r.get("isError"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    assert!(
        !is_error,
        "a call that finishes inside its budget must not answer a tool error: {response}"
    );
    let text = common::tool_text(response.get("result").unwrap_or(&response));
    assert!(
        text.contains("/page-two") || text.contains("second page"),
        "the crawl must have run to completion and reported its second page: {text}"
    );

    let paths = requested_paths(&mock).await;
    assert!(
        paths.iter().any(|p| p.as_str() == "/page-two"),
        "the un-deadlined crawl must still follow the link to page two: {paths:?}"
    );

    let records = trace_records(&trace_path);
    let events = deadline_events(&records);
    assert!(
        events.is_empty(),
        "no deadline event may be logged for a call that finished in time, got: {}",
        serde_json::to_string_pretty(&events).unwrap_or_default()
    );
}

/// S3, the other discriminator: a client cancellation keeps its own authority.
///
/// The deadline fires the SAME token a `notifications/cancelled` fires, so an
/// operator can only tell the two apart by what the server records — and the
/// call in this test is still draining when the deadline would have expired
/// (`PAGE_ONE_DELAY_MS` is three times `DEADLINE_SECS`), which is exactly the
/// window a naive implementation reports as "we ran out of time".
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_client_cancellation_is_not_reported_as_a_deadline() {
    let trace_path = install_trace_capture().to_path_buf();
    // Prime the SSRF-hatch `Once` BEFORE taking the env lock (the #1224 nesting
    // invariant), then hold both hatches for this test's duration.
    let _ = tokio::task::spawn_blocking(common::init_ssrf_disabled).await;
    let _env = test_environment(Some("1"));

    let mock = mount_two_page_site(Some(Duration::from_millis(PAGE_ONE_DELAY_MS))).await;
    let (base_url, _server) = common::start_server_with_options(ServerOptions {
        request_timeout_secs: SERVER_REQUEST_TIMEOUT_SECS,
        ..common::anonymous_server_options()
    })
    .await;
    let client = Client::new();
    let session_id =
        common::init_session_with_name(&client, &base_url, "t15b-cancel-not-deadline").await;

    // rmcp ends the request stream when the cancellation is delivered, so the
    // POST returning is not "the call ended" — the trace is what this test reads.
    let call_body = common::mcp_request(
        "tools/call",
        json!({ "name": "crawl_site", "arguments": crawl_site_arguments(&mock.uri()) }),
    );
    let call = tokio::spawn({
        let client = client.clone();
        let base_url = base_url.clone();
        let session_id = session_id.clone();
        async move {
            post_in_session(&client, &base_url, &session_id, &call_body)
                .await
                .text()
                .await
                .unwrap_or_default()
        }
    });

    tokio::time::sleep(Duration::from_millis(CANCEL_AFTER_MS)).await;
    let status = post_in_session(
        &client,
        &base_url,
        &session_id,
        // JSON-RPC id 1 is `common::mcp_request`'s id.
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

    tokio::time::timeout(Duration::from_secs(CALL_TIMEOUT_SECS), call)
        .await
        .expect("the cancelled call must not hang the client")
        .expect("the reading task must not panic");

    let records = wait_for_records(&trace_path, Duration::from_secs(20), |records| {
        !client_cancellation_events(records).is_empty()
    })
    .await;
    assert_eq!(
        client_cancellation_events(&records).len(),
        1,
        "a client cancellation must still log exactly ONE client_cancelled event — trace: {}",
        serde_json::to_string_pretty(&records).unwrap_or_default()
    );
    assert!(
        deadline_events(&records).is_empty(),
        "a client cancellation must never be reported as a deadline (S3: the two are \
         distinguishable) — trace: {}",
        serde_json::to_string_pretty(&records).unwrap_or_default()
    );
}
