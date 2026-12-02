// Test policy (#1951): tokio::spawn in tests is deliberate harness
// concurrency — blanket exemption; production keeps per-site supervision.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

//! T15 (#3196): a client cancellation stops the work, cooperatively.
//!
//! S1 — a `notifications/cancelled` for an in-flight `tools/call` must stop the
//! call from STARTING new work: the second page of a two-page crawl is never
//! requested, and the item already in flight finishes draining instead of being
//! aborted (T7A S7: an abort loses that drain).
//!
//! S2 — the cancellation is observable as ONE structured event naming the tool
//! and the cancellation, on the operator's own query surface (the JSONL trace
//! `FileTraceLayer` writes, see `docs/src/debugging.md`) — not a bare `warn!`.
//!
//! The proof is the wiremock request log plus the trace record: the crawl is
//! driven through the REAL router (`start_server_with_options`), so this
//! exercises the rmcp transport, `McpHandler::call_tool`, the crawl session and
//! the guarded fetch path, not a replica of them.
//!
//! SSRF note: wiremock binds 127.0.0.1, so both loopback hatches are armed (the
//! MCP entry pre-check and the core literal-IP entry guard) — the same contract
//! every crawl test in this crate honors.

#![cfg(feature = "mcp")]

#[path = "common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{json, Value};
use tracing_subscriber::layer::SubscriberExt;
use wreq::Client;

use webfang_core::infrastructure::observability::FileTraceLayer;
use webfang_mcp::mcp_server::handlers::build_tool_router;

/// Delay on the FIRST page, so the cancellation lands while it is in flight
/// (the drain the cooperative design preserves).
const PAGE_ONE_DELAY_MS: u64 = 800;

/// How long after the `tools/call` POST the cancellation is sent. Well inside
/// [`PAGE_ONE_DELAY_MS`], so the call has started but not finished.
const CANCEL_AFTER_MS: u64 = 250;

/// Upper bound on the whole call. A cancellation that leaked past the fetch
/// still finishes here; the assertions, not the timeout, are the proof.
const CALL_TIMEOUT_SECS: u64 = 60;

const PAGE_ONE_HTML: &str = r#"<html><body>
<a href="/page-two">Page two</a>
</body></html>"#;

const PAGE_TWO_HTML: &str = r#"<html><body><p>second page</p></body></html>"#;

/// The trace file every assertion reads: this binary installs ONE process-wide
/// subscriber (nextest runs a process per test), so the path is fixed per
/// process and lives in the system temp dir — never in the worktree.
static TRACE_PATH: OnceLock<PathBuf> = OnceLock::new();

/// Install the JSONL trace subscriber once per process and return its path.
///
/// `FileTraceLayer` is the layer the operator queries (`--trace-file`,
/// `docs/src/debugging.md`), so asserting on its records proves the event is
/// queryable rather than merely printed.
fn install_trace_capture() -> &'static Path {
    TRACE_PATH
        .get_or_init(|| {
            let path = std::env::temp_dir().join(format!(
                "webfang_mcp_call_cancel_{}.jsonl",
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
/// Sampling the file once is not enough: both facts this test asserts on are
/// ASYNCHRONOUS relative to the client. The `tools/call` HTTP stream is closed
/// by rmcp the moment the cancellation is delivered, so the POST returning is
/// not "the call finished"; and the cancellation event is emitted by the
/// dispatch as it returns, i.e. AFTER the run itself has closed.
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

/// The records that carry the structured cancellation event (S2).
fn cancellation_events(records: &[Value]) -> Vec<&Value> {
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

/// Has the crawl run closed? (The engine's own close event.)
fn crawl_closed(records: &[Value]) -> bool {
    records
        .iter()
        .any(|r| r.get("message").and_then(Value::as_str) == Some("crawl session closed"))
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

/// What one cancelled two-page crawl left behind on the server side.
struct CancelledRun {
    /// Path of the JSONL trace the server wrote.
    trace_path: PathBuf,
    /// Every path wiremock was asked for, in order.
    request_paths: Vec<String>,
}

/// Drive a two-page crawl through the REAL router and cancel it while the
/// first page is still in flight.
///
/// Returns once the run has closed — a snapshot taken mid-flight would make the
/// "page two was never requested" assertion pass vacuously.
async fn drive_cancelled_two_page_crawl() -> CancelledRun {
    let trace_path = install_trace_capture().to_path_buf();
    // Prime the SSRF-hatch `Once` BEFORE taking the env lock (the #1224 nesting
    // invariant), then hold both hatches for this test's duration.
    let _ = tokio::task::spawn_blocking(common::init_ssrf_disabled).await;
    let _env = webfang_test_utils::EnvGuard::with(&[
        (
            webfang_core::domain::ssrf_guard::WEBFANG_MCP_DISABLE_SSRF_ENV,
            "1",
        ),
        (
            webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
            "1",
        ),
    ]);

    let mock = wiremock::MockServer::start().await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/"))
        .respond_with(
            common::html_page_response(PAGE_ONE_HTML)
                .set_delay(Duration::from_millis(PAGE_ONE_DELAY_MS)),
        )
        .mount(&mock)
        .await;
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/page-two"))
        .respond_with(common::html_page_response(PAGE_TWO_HTML))
        .mount(&mock)
        .await;

    let (base_url, _server) =
        common::start_server_with_options(common::anonymous_server_options()).await;
    let client = Client::new();
    let session_id =
        common::init_session_with_name(&client, &base_url, "t15-call-cancellation").await;

    // The crawl runs in its own task: rmcp ends the request stream when the
    // cancellation is delivered, so the POST returning is not "the call ended".
    let call_body = common::mcp_request(
        "tools/call",
        json!({
            "name": "crawl_site",
            "arguments": { "url": mock.uri(), "max_depth": 1, "max_pages": 3 },
        }),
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
                .expect("tools/call body must be readable")
        }
    });

    tokio::time::sleep(Duration::from_millis(CANCEL_AFTER_MS)).await;

    // JSON-RPC id 1 is `common::mcp_request`'s id and therefore the request id
    // the cancellation targets.
    let status = post_in_session(
        &client,
        &base_url,
        &session_id,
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
        .expect("the calling task must not panic");

    // Wait for the run's real end: the engine's own close event is the only
    // signal both a cancelled and an uncancelled run produce.
    let _closed = wait_for_records(
        &trace_path,
        Duration::from_secs(CALL_TIMEOUT_SECS),
        crawl_closed,
    )
    .await;

    let requests = mock
        .received_requests()
        .await
        .expect("wiremock keeps its request log");
    CancelledRun {
        trace_path,
        request_paths: requests.iter().map(|r| r.url.path().to_string()).collect(),
    }
}

/// S1 + S2: the cancelled call stops before the next fetch and logs one
/// structured cancellation event.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn client_cancelled_tool_call_stops_before_the_next_fetch() {
    let run = drive_cancelled_two_page_crawl().await;
    let paths = &run.request_paths;

    let page_one_hits = paths.iter().filter(|p| p.as_str() == "/").count();
    let page_two_hits = paths.iter().filter(|p| p.as_str() == "/page-two").count();

    assert!(
        page_one_hits >= 1,
        "the crawl must have started (the first page was fetched) before the \
         cancellation: requests={paths:?}"
    );
    assert_eq!(
        page_two_hits, 0,
        "the server requested page two AFTER the client cancelled: {paths:?} — a \
         cancelled call must stop starting new work before the next fetch"
    );

    // The event lands as the dispatch returns, a few steps after the close, so
    // it is waited for instead of sampled at one instant.
    let records = wait_for_records(&run.trace_path, Duration::from_secs(10), |records| {
        !cancellation_events(records).is_empty()
    })
    .await;
    let cancellations = cancellation_events(&records);
    assert_eq!(
        cancellations.len(),
        1,
        "exactly ONE structured cancellation event must be logged, got {} — trace: {}",
        cancellations.len(),
        serde_json::to_string_pretty(&records).unwrap_or_default()
    );
    assert_eq!(
        cancellations[0]
            .get("fields")
            .and_then(|f| f.get("tool"))
            .and_then(Value::as_str),
        Some("crawl_site"),
        "the cancellation event must name the tool: {}",
        cancellations[0]
    );
}

/// S4 / D5 guard (owner decision, 2026-11-30): NO tool input schema may gain a
/// `resume` knob, and `crawl_site`'s documented `checkpoint_dir` stays exactly
/// where it is.
///
/// This is the schema half of the tool-surface pin (`mcp_tool_contract_test.rs`
/// owns the names and the count); it exists so a "just add a resume flag"
/// change fails here instead of shipping a consumed-contract break.
#[test]
fn no_tool_input_schema_gains_a_resume_knob() {
    let router = build_tool_router();
    let mut violations: Vec<String> = Vec::new();

    for (name, route) in &router.map {
        // The env-gated panic probe is not a product surface (#1626 PC-3).
        if name.as_ref() == "test_panic_probe" {
            continue;
        }
        let schema = Value::Object(route.attr.input_schema.as_ref().clone());
        collect_resume_paths(&schema, "", name.as_ref(), &mut violations);
    }

    assert!(
        violations.is_empty(),
        "D5 forbids a `resume` field on any tool input schema \
         (CrawlSiteParams::checkpoint_dir is the ONLY resume surface):\n{}",
        violations.join("\n")
    );

    let crawl_site = router
        .map
        .get("crawl_site")
        .expect("crawl_site must stay registered");
    let properties = crawl_site
        .attr
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("crawl_site advertises a properties object");
    assert!(
        properties.contains_key("checkpoint_dir"),
        "S4: CrawlSiteParams::checkpoint_dir must keep its documented schema \
         presence; advertised properties: {:?}",
        properties.keys().collect::<Vec<_>>()
    );
}

/// The tool count does not move off 36 (S4 / D5): the pin is the issue's own
/// number, and the env-gated development probe is excluded from it.
#[test]
fn tool_count_stays_pinned_at_36() {
    let listed = build_tool_router().list_all().len();
    let derived = webfang_mcp::mcp_server::mcp_tool_count();
    assert_eq!(
        listed, derived,
        "the advertised list and `mcp_tool_count()` must agree"
    );
    assert_eq!(
        derived, 36,
        "the MCP tool count moved off the pinned 36 — D5 forbids growing the \
         tool surface with a resume knob (derived: {derived})"
    );
}

/// Walk every property name (and `required` entry) of a JSON schema, recording
/// any `resume` key with the path that carries it.
fn collect_resume_paths(value: &Value, pointer: &str, tool: &str, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let child_pointer = format!("{pointer}/{key}");
                if pointer.ends_with("/properties") && key == "resume" {
                    out.push(format!(
                        "{tool}: input schema advertises a `resume` property at {child_pointer}"
                    ));
                }
                if key == "required" {
                    let requires_resume = child.as_array().is_some_and(|items| {
                        items.iter().any(|item| item.as_str() == Some("resume"))
                    });
                    if requires_resume {
                        out.push(format!(
                            "{tool}: input schema requires a `resume` argument at {child_pointer}"
                        ));
                    }
                }
                collect_resume_paths(child, &child_pointer, tool, out);
            }
        },
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                collect_resume_paths(child, &format!("{pointer}/{index}"), tool, out);
            }
        },
        _ => {},
    }
}
