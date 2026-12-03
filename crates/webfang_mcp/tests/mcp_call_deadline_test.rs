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
//! The wiremock crawl, the loopback-hatch environment and the trace readers are
//! the shared `tests/common` helpers the cancellation suite (#3196) uses too —
//! see `common/mod.rs`.

#![cfg(feature = "mcp")]

mod common;

use std::time::Duration;

use serde_json::Value;
use wreq::Client;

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

/// The `data.reason` slug an exceeded deadline carries (S3), and the value of
/// the structured trace event the same authority emits.
const DEADLINE_EXCEEDED: &str = "deadline_exceeded";

/// The router options every test here boots: the deadline test bounds the call
/// itself, so the transport's own request timeout stays far out of the way.
fn deadline_server_options() -> ServerOptions {
    ServerOptions {
        request_timeout_secs: SERVER_REQUEST_TIMEOUT_SECS,
        ..common::anonymous_server_options()
    }
}

/// The arrange the `call_crawl_site` tests share: the trace capture, the
/// wiremock-loopback hatches primed BEFORE the env lock (the #1224 nesting
/// invariant) and held for the test's duration, the armed budget, and the site
/// the call crawls.
///
/// Returned as a tuple rather than a struct because the middle element is an
/// `EnvGuard` that exists only for its `Drop`; keeping it bound until the end of
/// the test is the whole point.
async fn arrange_deadline_call(
    tool_deadline: &str,
    page_one_delay: Option<Duration>,
) -> (
    std::path::PathBuf,
    webfang_test_utils::EnvGuard,
    wiremock::MockServer,
) {
    let trace_path = common::install_trace_capture("call_deadline");
    let _ = tokio::task::spawn_blocking(common::init_ssrf_disabled).await;
    let environment = common::call_lifecycle_environment(Some(tool_deadline));
    let mock = common::mount_two_page_site(page_one_delay).await;
    (trace_path, environment, mock)
}

/// Boot the real router and call `crawl_site` once against `mock`, bounded by
/// [`common::CALL_BOUND_SECS`].
///
/// The call's budget is the environment's (`arrange_deadline_call`), not this
/// function's: the router is built exactly as production builds it.
async fn call_crawl_site(mock: &wiremock::MockServer) -> Value {
    let (base_url, _server) = common::start_server_with_options(deadline_server_options()).await;
    let client = Client::new();
    let session_id = common::init_session_with_name(&client, &base_url, "t15b-call-deadline").await;
    let seed = mock.uri();

    tokio::time::timeout(
        Duration::from_secs(common::CALL_BOUND_SECS),
        common::call_tool(
            &client,
            &base_url,
            &session_id,
            "crawl_site",
            common::crawl_site_arguments(&seed),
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
    let (trace_path, _env, mock) =
        arrange_deadline_call("1", Some(Duration::from_millis(PAGE_ONE_DELAY_MS))).await;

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
    let paths = common::requested_paths(&mock).await;
    let page_one_hits = common::request_count(&paths, common::CRAWL_PAGE_ONE_ROUTE);
    let page_two_hits = common::request_count(&paths, common::CRAWL_PAGE_TWO_ROUTE);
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
    let records = common::wait_for_records(&trace_path, Duration::from_secs(10), |records| {
        !common::events_with_slug(records, DEADLINE_EXCEEDED).is_empty()
    })
    .await;
    let event = common::exactly_one_event(&records, DEADLINE_EXCEEDED);
    assert_eq!(
        common::event_field_str(event, "tool"),
        Some("crawl_site"),
        "the deadline event must name the tool: {event}"
    );
    assert_eq!(
        common::event_field_u64(event, "deadline_ms"),
        Some(DEADLINE_SECS * 1000),
        "the deadline event must name the deadline that was exceeded: {event}"
    );
}

/// S3, other half: an armed deadline that does NOT fire leaves the call
/// untouched — a success stays a success, with no protocol error and no deadline
/// event.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_deadline_that_does_not_fire_leaves_the_call_untouched() {
    // A cap far above what the mock needs: the deadline is armed (it is the only
    // budget `crawl_site` can have, #3253) and must never be reached.
    let generous_cap = GENEROUS_DEADLINE_SECS.to_string();
    let (trace_path, _env, mock) = arrange_deadline_call(&generous_cap, None).await;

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

    let paths = common::requested_paths(&mock).await;
    assert!(
        common::request_count(&paths, common::CRAWL_PAGE_TWO_ROUTE) >= 1,
        "the un-deadlined crawl must still follow the link to page two: {paths:?}"
    );

    let records = common::trace_records(&trace_path);
    assert!(
        common::events_with_slug(&records, DEADLINE_EXCEEDED).is_empty(),
        "no deadline event may be logged for a call that finished in time, got: {}",
        serde_json::to_string_pretty(&records).unwrap_or_default()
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
    let run = common::drive_cancelled_two_page_crawl(
        "call_deadline",
        "t15b-cancel-not-deadline",
        Some("1"),
        deadline_server_options(),
        Some(Duration::from_millis(PAGE_ONE_DELAY_MS)),
    )
    .await;

    let _cancellation = common::exactly_one_event(&run.records, common::CLIENT_CANCELLED);
    assert!(
        common::events_with_slug(&run.records, DEADLINE_EXCEEDED).is_empty(),
        "a client cancellation must never be reported as a deadline (S3: the two are \
         distinguishable) — trace: {}",
        serde_json::to_string_pretty(&run.records).unwrap_or_default()
    );
}
