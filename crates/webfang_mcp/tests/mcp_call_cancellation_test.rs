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
//! driven through the REAL router, so this exercises the rmcp transport,
//! `McpHandler::call_tool`, the crawl session and the guarded fetch path, not a
//! replica of them. That run — and the shared harness under `tests/common` —
//! is the same one the deadline suite (#3203) reads, so the two suites cannot
//! disagree about what a stopped crawl is.

#![cfg(feature = "mcp")]

mod common;

use serde_json::Value;

use webfang_mcp::mcp_server::handlers::build_tool_router;

/// Delay on the FIRST page, so the cancellation lands while it is in flight
/// (the drain the cooperative design preserves).
const PAGE_ONE_DELAY_MS: u64 = 800;

/// S1 + S2: the cancelled call stops before the next fetch and logs one
/// structured cancellation event.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn client_cancelled_tool_call_stops_before_the_next_fetch() {
    let run = common::drive_cancelled_two_page_crawl(
        "call_cancel",
        "t15-call-cancellation",
        None,
        common::anonymous_server_options(),
        Some(std::time::Duration::from_millis(PAGE_ONE_DELAY_MS)),
    )
    .await;
    let paths = &run.request_paths;

    let page_one_hits = common::request_count(paths, common::CRAWL_PAGE_ONE_ROUTE);
    let page_two_hits = common::request_count(paths, common::CRAWL_PAGE_TWO_ROUTE);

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

    let cancellation = common::exactly_one_event(&run.records, common::CLIENT_CANCELLED);
    assert_eq!(
        common::event_field_str(cancellation, "tool"),
        Some("crawl_site"),
        "the cancellation event must name the tool: {cancellation}"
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
