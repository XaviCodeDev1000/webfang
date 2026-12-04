//! Unit tests for the feature-gate error (#3296, T10 E14).
//!
//! The transport-level half — that this shape reaches the wire and stays
//! distinct from an unknown tool — lives in
//! `tests/mcp_feature_gated_tool_test.rs`. What is asserted HERE is what that
//! suite cannot reach deterministically: the registry rows in every feature
//! combination, and the contrast with the opaque construction the rest of the
//! crate still uses for runtime failures.

use super::*;
use crate::mcp_server::handlers::build_tool_router;
use rmcp::model::CallToolResult;

/// The `structuredContent` of a result, or `None` when it carries none.
fn structured_content(result: &CallToolResult) -> Option<&serde_json::Value> {
    result.structured_content.as_ref()
}

/// Text of the first content block.
fn text_of(result: &CallToolResult) -> String {
    result
        .content
        .first()
        .and_then(|block| block.as_text())
        .map(|text| text.text.clone())
        .unwrap_or_default()
}

/// S2: the code is the machine-readable half, so it is a stable constant and
/// not something derived from a message.
#[test]
fn the_code_is_the_stable_machine_readable_slug() {
    // The core's `DomainError::FeatureGated` is the same condition under the same
    // name, so this string is a contract two crates share: it may not drift.
    assert_eq!(FEATURE_GATED_CODE, "feature_gated");
}

/// S2: the error names the tool and the feature, in both halves.
#[test]
fn error_result_carries_code_tool_and_feature() {
    let gate = FeatureGate::new("some_gated_tool", "some_feature");
    let result = gate.error_result();

    assert_eq!(result.is_error, Some(true), "a gate is a tool error");

    let structured = structured_content(&result).expect("the machine-readable half must exist");
    assert_eq!(structured["code"], FEATURE_GATED_CODE);
    assert_eq!(structured["tool"], "some_gated_tool");
    assert_eq!(structured["feature"], "some_feature");

    let text = text_of(&result);
    for named in ["some_gated_tool", "some_feature"] {
        assert!(
            text.contains(named),
            "the text must name {named:?} too, got: {text}"
        );
    }
}

/// S2: "feature compiled out" must not be confusable with a runtime failure.
///
/// The opaque construction below is the one every ordinary tool failure in this
/// crate uses (`provenance::neutralized_error`): it sets `isError` and nothing
/// machine-readable. The gate result is the same channel with a code attached —
/// the ONLY difference a caller can branch on.
#[test]
fn a_gate_carries_a_code_where_a_runtime_failure_carries_none() {
    let gated = FeatureGate::new("some_gated_tool", "some_feature").error_result();
    let runtime_failure = provenance::neutralized_error("could not fetch the resource: timeout");

    assert_eq!(
        gated.is_error, runtime_failure.is_error,
        "both are tool errors — the channel is deliberately shared"
    );
    assert!(
        structured_content(&gated).is_some(),
        "the gate must carry a machine-readable code"
    );
    assert!(
        structured_content(&runtime_failure).is_none(),
        "an ordinary runtime failure stays prose-only; if this ever changes, the \
         distinction S2 requires is gone"
    );
}

/// The gate is a fact about ONE tool, and it is decided by the registry row:
/// every other registered tool is ungated, and so is a name nobody registered.
#[test]
fn only_the_gated_tool_has_a_gate() {
    let gated: Vec<&str> = GATED_TOOLS.iter().map(|gate| gate.tool).collect();

    for tool in build_tool_router().list_all() {
        let name = tool.name.to_string();
        assert_eq!(
            blocking_gate(&name).is_some(),
            gated.contains(&name.as_str()),
            "`{name}`: gate presence must match the registry row, not the tool's shape"
        );
    }
    assert!(
        blocking_gate("not_a_registered_tool").is_none(),
        "an unknown tool is the router's answer (-32602), never a feature gate"
    );
}

/// No gated row may outlive its tool: a rename that forgets the row would make
/// the dispatch check silently stop firing.
#[test]
fn every_gated_row_names_a_registered_tool() {
    let router = build_tool_router();
    for gate in GATED_TOOLS {
        assert!(
            router.get(gate.tool).is_some(),
            "gate row `{}` names a tool the router does not register",
            gate.tool
        );
    }
}

/// A gated row may only name a feature the crate actually declares — otherwise
/// the "rebuild with --features X" advice is a lie.
#[test]
fn every_gated_row_names_a_feature_the_crate_declares() {
    /// The `[features]` of this crate (`Cargo.toml`), kept beside the rows so a
    /// renamed or removed feature fails here instead of in a user's build log.
    const CRATE_FEATURES: &[&str] = &["mcp", "persistence", "chromium"];

    for gate in GATED_TOOLS {
        assert!(
            CRATE_FEATURES.contains(&gate.feature),
            "gate row `{}` names feature `{}`, which webfang_mcp does not declare",
            gate.tool,
            gate.feature
        );
    }
}

/// The handler's own fallback and the dispatch row are the same gate.
#[cfg(not(feature = "chromium"))]
#[test]
fn axtree_handler_gate_is_the_dispatch_row() {
    let gate = axtree_gate();
    assert_eq!(gate.tool, "get_accessibility_snapshot");
    assert_eq!(gate.feature, "chromium");
    assert_eq!(blocking_gate(gate.tool), Some(gate));
}

/// With the feature compiled in, nothing is gated — a working tool must never
/// be refused by this module.
#[cfg(feature = "chromium")]
#[test]
fn a_chromium_build_gates_nothing() {
    assert!(GATED_TOOLS.is_empty());
    assert!(blocking_gate("get_accessibility_snapshot").is_none());
}
