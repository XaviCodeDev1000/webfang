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
//! # What the guards buy
//!
//! | Test | Fails when |
//! | :--- | :--- |
//! | `every_registered_tool_declares_a_call_budget` | a tool was added without a row |
//! | `every_declared_budget_names_a_registered_tool` | a row outlived its tool, or a name is a typo |
//! | `every_unbounded_budget_states_why_and_names_an_issue` | an `unbounded` row states no justification, or one that names no issue |
//! | `the_justification_guard_rejects_an_empty_or_issueless_declaration` | the guard itself stopped rejecting the inputs the table must never hold |
//!
//! # Why `unbounded` needs its own guard
//!
//! "No deadline of this tool's own" is a DECLARED exception, not an absence: a
//! row that says nothing reads as "no problem here" when the truth is "the
//! total clock was the wrong instrument, and #3260 replaces it" (#3253).
//! `ToolBudget::unbounded` therefore takes the justification as an argument, and
//! this guard rejects an empty one and one that names no issue — the compiler
//! can see that SOME text was passed, never that it argues anything.
//!
//! Run: `cargo nextest run -p webfang_mcp --test mcp_tool_budget_registry_test`

#![cfg(feature = "mcp")]

use webfang_mcp::mcp_server::handlers::declared_tool_router;
use webfang_mcp::mcp_server::handlers::tool_budget::{declared_budget, ToolBudget, TOOL_BUDGETS};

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

/// A GitHub issue/PR reference: `#` followed by at least one digit.
///
/// Deliberately liberal about what precedes and follows it — the guard's job is
/// to catch a justification that names NO issue, not to police prose style.
fn names_an_issue(text: &str) -> bool {
    text.split('#')
        .skip(1)
        .any(|tail| tail.chars().next().is_some_and(|c| c.is_ascii_digit()))
}

/// Every `unbounded` row whose justification is missing, blank, or names no
/// issue.
///
/// The one function the real table and the synthetic rows below are both fed
/// to, so the green on [`TOOL_BUDGETS`] means the same thing as the red on the
/// synthetic rows.
fn unbounded_rows_without_a_justification(budgets: &[ToolBudget]) -> Vec<&'static str> {
    budgets
        .iter()
        .filter(|budget| budget.deadline().is_none())
        .filter(|budget| {
            !budget
                .justification()
                .is_some_and(|text| !text.trim().is_empty() && names_an_issue(text))
        })
        .map(ToolBudget::tool)
        .collect()
}

/// The justification guard: an `unbounded` row IS an exception, so it states
/// why the total clock is the wrong instrument and names the issue that retires
/// it (#3253).
#[test]
fn every_unbounded_budget_states_why_and_names_an_issue() {
    let unjustified = unbounded_rows_without_a_justification(TOOL_BUDGETS);

    assert!(
        unjustified.is_empty(),
        "these tools declare NO deadline and no usable justification: {unjustified:?}\n\
         `ToolBudget::unbounded` is a declared exception, not a bare `None`: the \
         justification must say why a total wall-clock budget is the wrong instrument and \
         name the issue that replaces it (`#` followed by digits). A row that argues \
         nothing is the silent gap #3253 exists to close.\n\
         Declared tools ({}): {:?}",
        TOOL_BUDGETS.len(),
        TOOL_BUDGETS
            .iter()
            .map(ToolBudget::tool)
            .collect::<Vec<_>>()
    );
}

/// The guard is only worth its green when it is proven to reject the inputs the
/// real table must never hold: the synthetic rows below are the ways a
/// justification fails (empty, whitespace-only, prose that names no issue), fed
/// to the SAME function the real table is checked with.
#[test]
fn the_justification_guard_rejects_an_empty_or_issueless_declaration() {
    let synthetic = [
        ToolBudget::unbounded("empty_justification", ""),
        ToolBudget::unbounded("whitespace_justification", "   \n  "),
        ToolBudget::unbounded("issueless_justification", "no problem exists here"),
        ToolBudget::unbounded("justified", "retired by #3260"),
    ];

    assert_eq!(
        unbounded_rows_without_a_justification(&synthetic),
        vec![
            "empty_justification",
            "whitespace_justification",
            "issueless_justification"
        ],
        "the guard must reject an empty, a whitespace-only, and an issueless \
         justification, and accept the one that names an issue"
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
