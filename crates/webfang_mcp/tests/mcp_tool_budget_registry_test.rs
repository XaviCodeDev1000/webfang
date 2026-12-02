// Test policy (#1951): no tokio::spawn here — these are pure registry assertions.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

//! Every registered MCP tool declares its own call budget (#3253).
//!
//! # Why this is a test and not a convention
//!
//! A tool that ships without a budget is not a compile error — the router does
//! not know the concept — so the only thing standing between a new tool and a
//! call that can never be bounded is this guard. It is deliberately
//! REGISTRY-DRIVEN: it iterates the real router the server dispatches from
//! (`handlers::declared_tool_router`), so it cannot drift from the tool set the
//! way a hand-written list would. Adding a tool makes the first test red until
//! its row exists.
//!
//! # Why the probe is forced on
//!
//! `declared_tool_router(true)` builds the same registry with the env-gated
//! `test_panic_probe` (#1626, PC-3) included. That tool IS a registered tool
//! whenever an operator sets the variable, so it must carry a budget too — and a
//! test process that happened to leave the variable unset must not be the reason
//! the row is missing.
//!
//! # What the two directions buy
//!
//! | Test | Fails when |
//! | :--- | :--- |
//! | `every_registered_tool_declares_a_call_budget` | a tool was added without a row |
//! | `every_declared_budget_names_a_registered_tool` | a row outlived its tool, or a name is a typo |
//!
//! Run: `cargo nextest run -p webfang_mcp --test mcp_tool_budget_registry_test`

#![cfg(feature = "mcp")]

use webfang_mcp::mcp_server::handlers::declared_tool_router;
use webfang_mcp::mcp_server::handlers::tool_budget::{declared_budget, TOOL_BUDGETS};

/// The advertised names, sorted, of the FULL registry (probe included).
fn registered_tool_names() -> Vec<String> {
    let mut names: Vec<String> = declared_tool_router(true)
        .list_all()
        .iter()
        .map(|tool| tool.name.to_string())
        .collect();
    names.sort();
    names
}

/// The missing-budget guard: a registered tool with no declared row is a red
/// test, never a client call that cannot be bounded.
#[test]
fn every_registered_tool_declares_a_call_budget() {
    let registered = registered_tool_names();
    assert!(
        !registered.is_empty(),
        "the registry reported no tools at all — an empty registry would make this \
         guard pass vacuously"
    );

    let missing: Vec<&str> = registered
        .iter()
        .map(String::as_str)
        .filter(|name| declared_budget(name).is_none())
        .collect();

    assert!(
        missing.is_empty(),
        "these registered MCP tools declare no call budget: {missing:?}\n\
         Every tool needs a row in `mcp_server::handlers::tool_budget::TOOL_BUDGETS` \
         (a number, or an explicit `unbounded` with the arithmetic that justifies \
         it). A tool with neither inherits whatever a transport happens to arm, \
         which is the #3203 regression #3253 removes.\n\
         Registered tools ({}): {registered:?}",
        registered.len()
    );
}

/// The other direction: a row for a tool that no longer exists is dead weight
/// that hides the real budget of whatever replaced it.
#[test]
fn every_declared_budget_names_a_registered_tool() {
    let registered = registered_tool_names();

    let orphaned: Vec<&str> = TOOL_BUDGETS
        .iter()
        .map(|budget| budget.tool())
        .filter(|name| !registered.iter().any(|tool| tool == name))
        .collect();

    assert!(
        orphaned.is_empty(),
        "these budget rows name no registered MCP tool: {orphaned:?}\n\
         Either the tool was renamed/removed (drop or move the row) or the row is a \
         typo, in which case the real tool silently has no budget and the other \
         direction of this guard passes because of the typo.\n\
         Registered tools ({}): {registered:?}",
        registered.len()
    );
}

/// The shipped default is the table, and the shipped table does NOT end a crawl
/// (#3253): the regression this slice fixes, pinned where it is cheapest to
/// read.
#[test]
fn the_shipped_default_does_not_deadline_a_crawl() {
    // `default()` is the table with no override, which is exactly what an
    // unset `WEBFANG_MCP_TOOL_DEADLINE_SECS` resolves to — stated this way so the
    // assertion cannot inherit an operator's environment.
    let deadlines = webfang_mcp::mcp_server::handlers::ToolDeadlines::default();

    for crawl in ["crawl_site", "crawl_with_sitemap"] {
        assert_eq!(
            deadlines.deadline_for(crawl),
            None,
            "{crawl} must not carry a default deadline: it walks up to \
             CRAWL_SITE_DEFAULT_MAX_PAGES pages at the crawler's own pacing, and a \
             number small enough to be useful cuts a legitimate run (#3253)"
        );
    }
}
