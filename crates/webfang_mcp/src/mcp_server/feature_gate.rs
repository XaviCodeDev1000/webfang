//! Feature-gated tools — answer a structured error that names the TOOL and the
//! FEATURE this build lacks (#3296, T10 E14).
//!
//! A tool can be registered in every build while the work its body performs
//! needs a cargo feature a particular build left out (`get_accessibility_snapshot`
//! needs `chromium`). Until this module existed, the answer was prose thrown
//! from inside the handler — `isError: true` plus a sentence. That is exactly
//! the shape a *runtime* failure takes, so a caller could not distinguish three
//! different situations:
//!
//! | situation | wire shape |
//! |---|---|
//! | the tool does not exist | JSON-RPC `error`, `-32602`, no `result` at all |
//! | the tool ran and failed | `result.isError == true`, free text, no code |
//! | the tool needs a feature this build lacks | **`result.isError == true` + `result.structuredContent.code == "feature_gated"`** |
//!
//! The third row is this module. The code, not the prose, is what a caller
//! branches on; `tool` and `feature` travel beside it and the prose repeats
//! them, so a client that only renders text still knows which tool it called
//! and which feature to build with.
//!
//! # One vocabulary, borrowed from the core
//!
//! The condition is the one the core's live `FeatureGated` variants already
//! carry (`domain/downloader_port.rs` raises it, and the infrastructure and
//! `ScraperError` layers map it). The `InfraError` and `DownloadError`
//! variants display it as `feature unavailable: {detail}` and
//! `feature not available: {detail}` respectively;
//! `ScraperError` maps it to the English `functionality unavailable: {detail}`.
//! This module does not invent a second
//! name for it: the machine code is that variant's name in lower snake case
//! ([`FEATURE_GATED_CODE`](crate::mcp_server::feature_gate::FEATURE_GATED_CODE)),
//! and the payload is the two facts the core variant keeps flattened into one
//! string. Only the human sentence is English, because
//! every new repository-facing artifact is (`AGENTS.md`), and the
//! infra/downloader Display text and the funnel's are already English.
//!
//! # Where the gate is consulted
//!
//! [`blocking_gate`](crate::mcp_server::feature_gate::blocking_gate) is asked
//! ONCE, at the dispatch choke point (`McpHandler::call_tool`), before the tool
//! body is entered — so a call that cannot possibly succeed never spends a
//! rate-limit token, an SSRF check or a network round trip. The handler's own
//! feature-off arm uses the same
//! [`FeatureGate::error_result`](crate::mcp_server::feature_gate::FeatureGate::error_result),
//! so a direct invocation that bypasses dispatch cannot produce a different
//! shape.

use rmcp::model::CallToolResult;

use crate::mcp_server::provenance;

/// Stable machine-readable code of "this build was compiled without the feature
/// the tool needs".
///
/// Same condition as the core's live `FeatureGated` variants, and the only
/// code that distinguishes this answer from an ordinary tool failure (`isError:
/// true` with no `structuredContent`) or from an unknown tool (JSON-RPC
/// `-32602`, no `result`).
pub const FEATURE_GATED_CODE: &str = "feature_gated";

/// A registered tool, and the cargo feature its body needs but this build
/// does not have.
///
/// Built only by this module: the rows in `GATED_TOOLS` are the single source
/// of truth for "which tool needs which feature", so the dispatch check and the
/// handler's own fallback cannot disagree about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureGate {
    /// Registered tool name, exactly as it appears in `tools/list`.
    pub tool: &'static str,
    /// Cargo feature the tool's body is compiled under.
    pub feature: &'static str,
}

impl FeatureGate {
    /// Build a gate row.
    #[must_use]
    pub const fn new(tool: &'static str, feature: &'static str) -> Self {
        Self { tool, feature }
    }

    /// The English sentence carried as the result's text.
    ///
    /// Names both facts and the fix, so a client that surfaces only the text is
    /// not left guessing which tool it called or what to build with.
    #[must_use]
    pub fn message(&self) -> String {
        format!(
            "tool `{tool}` is not available in this build: it requires the `{feature}` cargo \
             feature (rebuild with `--features {feature}`)",
            tool = self.tool,
            feature = self.feature,
        )
    }

    /// The tool result for this gate: `isError: true`, neutralized text, and a
    /// `structuredContent` object carrying [`FEATURE_GATED_CODE`], `tool` and
    /// `feature`.
    ///
    /// The error travels the same path as every other tool result: the text is
    /// built by the sanctioned constructor in [`crate::mcp_server::provenance`]
    /// (`neutralized_error`) and the structured half is an additive field on
    /// that result, exactly as the export tools attach `skipped_non_utf8` to a
    /// success. `structuredContent` on an error result is supported by the
    /// pinned `rmcp 3.9.0` (`CallToolResult::structured_error` sets
    /// `is_error: Some(true)` **and** `structured_content: Some(_)` together).
    #[must_use]
    pub fn error_result(&self) -> CallToolResult {
        // Observability: the refusal is a fact about the BINARY, so it is worth
        // a structured event an operator can query on the JSONL trace — the
        // per-result `tracing::debug!` inside provenance is not that signal.
        tracing::warn!(
            tool = self.tool,
            feature = self.feature,
            code = FEATURE_GATED_CODE,
            "MCP tool call refused: this build was compiled without the cargo feature the tool \
             needs"
        );
        let mut result = provenance::neutralized_error(&self.message());
        result.structured_content = Some(serde_json::json!({
            "code": FEATURE_GATED_CODE,
            "tool": self.tool,
            "feature": self.feature,
        }));
        result
    }
}

/// The AXTree snapshot tool, and the feature it needs.
///
/// Only compiled in when the feature is ABSENT: a row that keeps existing in a
/// build that has the feature would let the dispatch check refuse a tool that
/// works.
#[cfg(not(feature = "chromium"))]
const AXTREE_GATE: FeatureGate = FeatureGate::new("get_accessibility_snapshot", "chromium");

/// Every tool this build advertises whose body needs a feature it does not have.
///
/// EMPTY when every feature is compiled in — that emptiness is what keeps the
/// dispatch check from having to know anything about features. A new gated tool
/// adds one `#[cfg]`-gated row here and no branch anywhere in the dispatch path.
#[cfg(not(feature = "chromium"))]
const GATED_TOOLS: &[FeatureGate] = &[AXTREE_GATE];

/// Every tool this build advertises whose body needs a feature it does not have.
#[cfg(feature = "chromium")]
const GATED_TOOLS: &[FeatureGate] = &[];

/// The gate blocking `tool_name` in THIS build, or `None` when the tool is not
/// gated (unregistered names answer `None` too — "does not exist" is the
/// router's answer, never this module's).
#[must_use]
pub fn blocking_gate(tool_name: &str) -> Option<FeatureGate> {
    GATED_TOOLS
        .iter()
        .copied()
        .find(|gate| gate.tool == tool_name)
}

/// The AXTree handler's own gate, for the path that bypasses dispatch.
///
/// Same row as [`GATED_TOOLS`], so the two entry points cannot drift.
#[cfg(not(feature = "chromium"))]
#[must_use]
pub(crate) const fn axtree_gate() -> FeatureGate {
    AXTREE_GATE
}

#[cfg(test)]
#[path = "feature_gate_tests.rs"]
mod tests;
