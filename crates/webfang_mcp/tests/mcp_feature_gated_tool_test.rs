#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! #3296 (T10 E14, S2/S3): a tool whose cargo feature is compiled OUT answers a
//! STRUCTURED error that names the tool and the feature — not prose.
//!
//! Before this suite there were two failure shapes and one of them was
//! unreadable:
//!
//! * a tool that does not exist → a JSON-RPC `error` member (`-32602`,
//!   `"tool not found"`), and **no** `result` at all;
//! * a tool that ran and failed → `result.isError == true` with free text, and
//!   no machine-readable code. A *feature-gated* tool answered in exactly this
//!   second shape ("funcionalidad no disponible: …"), so an agent could not
//!   tell "this binary was built without the feature" from "the fetch failed",
//!   and the sentence did not even name the tool it had called.
//!
//! This file pins the third shape, asserted on the WIRE (a real MCP server over
//! Streamable HTTP, real `tools/call` JSON-RPC): `result.isError == true` plus
//! `result.structuredContent.code == "feature_gated"` (with `tool` and
//! `feature` beside it). The two rmcp facts this relies on, verified against the
//! pinned `rmcp 3.9.0` (see `Cargo.lock`) and its upstream documentation:
//!
//! * `Err(ErrorData)` becomes the JSON-RPC `error` member; `Ok(CallToolResult)`
//!   becomes the `result` member — the two never share a channel
//!   (<https://docs.rs/rmcp/3.9.0/rmcp/model/struct.CallToolResult.html>,
//!   `rmcp-3.9.0/src/model/mrtr.rs` `From<CallToolResult> for CallToolResponse`).
//! * an error result may carry `structuredContent`: `CallToolResult::structured_error`
//!   sets `is_error: Some(true)` **and** `structured_content: Some(_)` together
//!   (`rmcp-3.9.0/src/model.rs`, pinned by that crate's own
//!   `tests/test_structured_output.rs::test_structured_error_in_call_result`).
//!
//! No network is touched: the gate answers before the handler body runs, so the
//! URL in the arguments is never fetched (and the SSRF guard is never reached).

#![cfg(all(feature = "mcp", not(feature = "chromium")))]

use serde_json::{json, Value};

mod common;
use common::{call_tool, is_tool_error, live_session, tool_text};

/// The only tool this crate registers whose body needs a cargo feature.
const GATED_TOOL: &str = "get_accessibility_snapshot";
/// The feature it needs, and this build does not have.
const GATED_FEATURE: &str = "chromium";
/// A name no `#[tool]` registers — the "does not exist" half of the contrast.
const UNKNOWN_TOOL: &str = "definitely_not_a_registered_tool";

/// The JSON-RPC `result` member of a tool-call response.
fn result_of(response: &Value) -> &Value {
    response
        .get("result")
        .unwrap_or_else(|| panic!("expected a tool result, got: {response}"))
}

/// The `structuredContent` object of a tool result.
fn structured_content(response: &Value) -> &Value {
    result_of(response)
        .get("structuredContent")
        .unwrap_or_else(|| panic!("expected `result.structuredContent`, got: {response}"))
}

/// S2/S3: the gated tool answers `isError: true` **and** a machine-readable
/// code naming the tool and the feature.
///
/// Every assertion here is on the wire shape, which is what an agent branches
/// on: the code (`feature_gated`), the two facts beside it (`tool`, `feature`),
/// and the prose — which must name the same two facts, so a client that only
/// renders text is not left guessing which tool it called.
#[tokio::test]
async fn feature_gated_tool_answers_a_structured_error_naming_both() {
    let (base_url, client, session_id, _handle) = live_session().await;

    let response = call_tool(
        &client,
        &base_url,
        &session_id,
        GATED_TOOL,
        json!({ "url": "https://example.com/page" }),
    )
    .await;

    assert!(
        is_tool_error(result_of(&response)),
        "a compiled-out feature must be a tool error (`isError: true`), got: {response}"
    );

    let structured = structured_content(&response);
    assert_eq!(
        structured.get("code").and_then(Value::as_str),
        Some("feature_gated"),
        "the machine-readable code must be `feature_gated`, got: {response}"
    );
    assert_eq!(
        structured.get("tool").and_then(Value::as_str),
        Some(GATED_TOOL),
        "the error must name the TOOL it refused, got: {response}"
    );
    assert_eq!(
        structured.get("feature").and_then(Value::as_str),
        Some(GATED_FEATURE),
        "the error must name the FEATURE the build lacks, got: {response}"
    );

    let text = tool_text(result_of(&response));
    for named in [GATED_TOOL, GATED_FEATURE] {
        assert!(
            text.contains(named),
            "the human-readable half must name {named:?} too, got: {text}"
        );
    }
}

/// S2: "does not exist" and "exists but its feature is compiled out" are
/// different answers on different channels, so a caller can tell them apart.
///
/// `rmcp 3.9.0`'s `ToolRouter::call` answers an unregistered name with
/// `ErrorData::invalid_params("tool not found", None)` — a JSON-RPC `-32602`
/// `error` member and no `result` (`rmcp-3.9.0/src/handler/server/router/tool.rs`;
/// `ErrorCode::INVALID_PARAMS = -32602` in `rmcp-3.9.0/src/model.rs`). The gate
/// answer asserted above is the opposite shape: a `result`, no `error` member.
#[tokio::test]
async fn unknown_tool_is_a_protocol_error_not_a_feature_gate() {
    let (base_url, client, session_id, _handle) = live_session().await;

    let response = call_tool(&client, &base_url, &session_id, UNKNOWN_TOOL, json!({})).await;

    assert!(
        response.get("result").is_none(),
        "an unknown tool must not produce a tool result, got: {response}"
    );
    let error = response
        .get("error")
        .unwrap_or_else(|| panic!("an unknown tool must be a JSON-RPC error, got: {response}"));
    assert_eq!(
        error.get("code").and_then(Value::as_i64),
        Some(-32602),
        "`tool not found` is `invalid_params`, got: {response}"
    );
    assert!(
        response.to_string().find("feature_gated").is_none(),
        "an unknown tool must not be reported as feature-gated, got: {response}"
    );
}
