//! MCP Handler modules — tool implementations organized by category
//!
//! Each module provides a `#[tool_router]` impl block with tools and a
//! `build_router()` function that returns a partial `ToolRouter<McpHandler>`.
//! All routers are combined with the `+` operator in `build_tool_router()`.

pub use super::McpHandler;

use rmcp::handler::server::tool::ToolRouter;

use crate::mcp_server::test_probe;

pub mod ai;
pub mod assets;
pub mod axtree;
/// Per-call cancellation for the tool dispatch (T15, #3196): the ambient
/// `RequestContext.ct` plus the ONE structured event a cancellation emits.
pub mod call_cancel;
pub mod content;
pub mod export;
pub mod obsidian;
pub mod scraping;
pub mod security;
/// Per-tool call budgets (#3203, T15b; #3253): the declaration every registered
/// tool must carry, plus the one global override (`WEBFANG_MCP_TOOL_DEADLINE_SECS`).
pub mod tool_budget;
pub mod url_utils;

pub use tool_budget::{
    DeadlineOverride, ToolBudget, ToolDeadlines, TOOL_BUDGETS, TOOL_DEADLINE_ENV,
};

/// Test-only fixtures shared by the per-handler unit-test modules. Compiled
/// only under `cfg(test)`; never part of the release surface.
#[cfg(test)]
pub(crate) mod test_support;

/// Build the combined ToolRouter from all 9 category modules.
///
/// After combining the category routers, the schema bridge overrides the
/// advertised input schemas of tools whose parameters overlap an
/// OptionsSpec entry (ADR-002 slice 4, #940).
///
/// # Test-only surface shipped in release builds — read before changing this
///
/// When `WEBFANG_MCP_TEST_PANIC_TOOL` is set in the process environment of a
/// DEVELOPMENT build, this registry ALSO advertises `test_panic_probe`, a tool
/// whose body panics on purpose. That is deliberate (#1626, PC-3, #S14), and
/// the tradeoff is:
///
/// - **Development builds only.** `cfg(test)` would make it invisible to the
///   one thing it exists for: an integration test that spawns the real
///   `webfang-mcp-stdio` binary and drives JSON-RPC over stdio, where the
///   in-crate `#[cfg(test)]` seam cannot be seen. A release build ignores the
///   variable entirely, so a shipped server can never advertise it.
/// - **It is contained, not a foot-gun.** The panic is caught by the existing
///   `catch_unwind` in `McpHandler::call_tool`: the session survives, the
///   caller gets the normal `isError: true` result, and the process keeps
///   serving. It cannot crash the server, and it grants no access to anything
///   the real tools do not already expose.
/// - **It exists only when an operator sets the variable.** Unset or empty, or
///   in a release build, the advertised surface is byte-for-byte what it was
///   before this was added, which the `tools.len() == 36` stdio assertion pins.
/// - **What it costs:** a deployment that sets the variable in production gets
///   one extra advertised tool that always fails. That is a configuration
///   mistake with a visible symptom, not a latent vulnerability — and the
///   trade is worth it, because the alternative is an untested panic path on
///   the transport that matters most.
///
/// Do not "harden" this by adding a second containment layer, by moving the
/// registration behind a feature flag, or by removing the env gate.
pub fn build_tool_router() -> ToolRouter<McpHandler> {
    declared_tool_router(test_probe::panic_probe_enabled())
}

/// The same registry, with the env gate for the panic probe lifted.
///
/// `build_tool_router` is this function with [`test_probe::panic_probe_enabled`]
/// as the argument, so there is exactly ONE composition of the nine category
/// routers and a caller cannot accidentally describe a different tool set.
///
/// `include_probe = true` is what the budget guard
/// (`tests/mcp_tool_budget_registry_test.rs`) passes: a tool that only appears
/// under an operator's env var is still a tool that must carry a declared
/// budget, and iterating the gated registry in a test process would let that one
/// row escape the guard.
///
/// The production entry point is [`build_tool_router`]; nothing in the server
/// calls this with `true`. Read the doc on `build_tool_router` before changing
/// what may be added to the registry this builds.
pub fn declared_tool_router(include_probe: bool) -> ToolRouter<McpHandler> {
    let mut router = scraping::build_router()
        + content::build_router()
        + export::build_router()
        + url_utils::build_router()
        + security::build_router()
        + obsidian::build_router()
        + assets::build_router()
        + ai::build_router()
        + axtree::build_router();
    crate::mcp_server::schema_bridge::apply_overrides(&mut router);
    // #1626 PC-3: the env-gated probe is added AFTER the schema bridge on
    // purpose — the bridge is the OptionsSpec SSOT for the real tools, and a
    // zero-argument test probe has no spec to derive a schema from.
    if include_probe {
        router += test_probe::build_router();
    }
    router
}
