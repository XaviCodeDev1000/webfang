//! Unit tests for the per-tool budget table and the single global override
//! (#3253).
//!
//! The registry guard — every REGISTERED tool declares a budget, and every row
//! names a registered tool — lives in
//! `tests/mcp_tool_budget_registry_test.rs`, because it has to iterate the real
//! router. These are the semantics of resolution, which need no router.

use super::*;

/// The shipped default: the table alone decides.
#[test]
fn absent_override_uses_the_declaration() {
    let deadlines = ToolDeadlines::default();

    assert_eq!(
        deadlines.deadline_for("crawl_site"),
        None,
        "crawl_site declares no deadline of its own — declaring one is the \
         regression #3253 fixes"
    );
    assert_eq!(
        deadlines.deadline_for("crawl_with_sitemap"),
        None,
        "crawl_with_sitemap shares the crawl budget"
    );
    assert_eq!(
        deadlines.deadline_for("validate_url"),
        Some(Duration::from_secs(LOCAL_BUDGET_SECS)),
        "a purely local tool keeps its declared budget"
    );
    assert_eq!(
        deadlines.deadline_for("scrape_url"),
        Some(Duration::from_secs(ONE_FETCH_BUDGET_SECS)),
        "a single-fetch tool keeps its declared budget"
    );
}

/// An undeclared tool has no budget to report, and must not be confused with a
/// tool that declared "unbounded".
#[test]
fn an_undeclared_tool_is_not_an_unbounded_declaration() {
    let deadlines = ToolDeadlines::default();

    assert_eq!(declared_budget("no_such_tool"), None);
    assert_eq!(deadlines.deadline_for("no_such_tool"), None);

    let declared = declared_budget("crawl_site").expect("crawl_site is declared");
    assert_eq!(
        declared.deadline(),
        None,
        "the crawl rows are declared AND unbounded — the pair `declared_budget(..).is_some()` \
         + `deadline().is_none()` is what the registry guard reads"
    );
}

/// A cap can only ever shorten a declared budget, and it is the only deadline an
/// unbounded tool can have.
#[test]
fn a_cap_shortens_declared_budgets_and_caps_the_unbounded_ones() {
    let capped = ToolDeadlines::with_override(DeadlineOverride::Cap(Duration::from_secs(5)));

    assert_eq!(
        capped.deadline_for("validate_url"),
        Some(Duration::from_secs(5)),
        "a cap below the declaration wins"
    );
    assert_eq!(
        capped.deadline_for("crawl_site"),
        Some(Duration::from_secs(5)),
        "a cap applies to a tool whose own declaration is unbounded"
    );

    let generous = ToolDeadlines::with_override(DeadlineOverride::Cap(Duration::from_secs(3_600)));
    assert_eq!(
        generous.deadline_for("validate_url"),
        Some(Duration::from_secs(LOCAL_BUDGET_SECS)),
        "a cap above the declaration must not RAISE it — the cap is a ceiling, \
         not a second default"
    );
}

/// `0` is the kill switch: no tool has a deadline, declared or not.
#[test]
fn a_zero_override_disables_every_deadline() {
    let disabled = ToolDeadlines::with_override(DeadlineOverride::Disabled);

    for tool in [
        "validate_url",
        "scrape_url",
        "crawl_site",
        "test_panic_probe",
    ] {
        assert_eq!(
            disabled.deadline_for(tool),
            None,
            "{tool} must have no deadline once the operator disables them"
        );
    }
}

/// The env value is total: only a plain integer changes anything, and an
/// unparseable value keeps the table instead of failing the server.
#[test]
fn the_override_value_is_parsed_totally() {
    assert_eq!(DeadlineOverride::parse(None), DeadlineOverride::Absent);
    assert_eq!(DeadlineOverride::parse(Some("")), DeadlineOverride::Absent);
    assert_eq!(
        DeadlineOverride::parse(Some("   ")),
        DeadlineOverride::Absent
    );
    assert_eq!(
        DeadlineOverride::parse(Some("0")),
        DeadlineOverride::Disabled
    );
    assert_eq!(
        DeadlineOverride::parse(Some("90")),
        DeadlineOverride::Cap(Duration::from_secs(90))
    );
    assert_eq!(
        DeadlineOverride::parse(Some(" 90 ")),
        DeadlineOverride::Cap(Duration::from_secs(90)),
        "surrounding whitespace is not a configuration error"
    );
    assert_eq!(
        DeadlineOverride::parse(Some("2 minutes")),
        DeadlineOverride::Absent,
        "an unparseable value falls back to the declared budgets, never to a panic \
         and never to a wrong deadline"
    );
}

/// The crawl rows are the DECLARED exception of #3253: no deadline of their
/// own, plus the argument naming the issue that replaces it (#3260).
#[test]
fn the_crawl_rows_justify_the_exception_they_declare() {
    for crawl in ["crawl_site", "crawl_with_sitemap"] {
        let budget = declared_budget(crawl).expect("the crawl rows are declared");

        assert_eq!(
            budget.deadline(),
            None,
            "{crawl} declares no deadline of its own — arming one is the #3203 \
             regression #3253 removes"
        );
        let justification = budget
            .justification()
            .expect("an unbounded row always holds its justification");
        assert!(
            !justification.trim().is_empty(),
            "{crawl} must state WHY its total clock is unbounded, never a bare `None`"
        );
        assert!(
            justification.contains("#3260"),
            "{crawl} must name the issue that replaces the total-clock instrument: {justification}"
        );
    }
}

/// A row that declares a deadline has no justification to offer — the two
/// shapes are exclusive, and only one of them can be read.
#[test]
fn a_bounded_row_carries_no_justification() {
    for tool in ["validate_url", "scrape_url"] {
        let budget = declared_budget(tool).expect("row");

        assert!(budget.deadline().is_some(), "{tool} declares a deadline");
        assert_eq!(
            budget.justification(),
            None,
            "{tool} is bounded, so an exception argument would be dead text"
        );
    }
}

/// #3309: the one-fetch deadline must sit strictly behind the worst case the
/// hardened client can legitimately spend, or it fires as the fetch concludes
/// and reports a completed fetch as timed out.
///
/// Both sides read the one named formula (`domain::site`): the budget is
/// derived from it at the production defaults, and this test recomputes the
/// worst case from `HttpClientConfig::default()` through the same formula —
/// so raising a default, the clamp, or the budget alone fails here.
#[test]
fn one_fetch_budget_exceeds_the_hardened_client_worst_case() {
    use webfang_core::domain::http_config::HttpClientConfig;
    use webfang_core::domain::site::{single_fetch_worst_case_secs, RETRY_AFTER_CEILING_MS};

    let defaults = HttpClientConfig::default();
    let worst_at_defaults = single_fetch_worst_case_secs(
        defaults.max_retries,
        defaults.timeout_secs,
        defaults.backoff_max_ms,
    );
    assert!(
        ONE_FETCH_BUDGET_SECS > worst_at_defaults,
        "the one-fetch budget ({ONE_FETCH_BUDGET_SECS} s) must exceed the \
         hardened ladder's worst case at production defaults ({worst_at_defaults} s): \
         a fetch that behaves legitimately must not be reported as timed out \
         as it concludes"
    );
    assert_eq!(
        ONE_FETCH_BUDGET_SECS,
        worst_at_defaults + ONE_FETCH_MARGIN_SECS,
        "the budget's literals must track the production defaults plus \
         exactly the named margin — a stale literal on either side is the \
         drift #3309 exists to remove"
    );

    // At the clamp value: the exponential cap sits exactly on the Retry-After
    // ceiling, so every retry sleep may spend the full clamped delay.
    let worst_at_clamp = single_fetch_worst_case_secs(
        defaults.max_retries,
        defaults.timeout_secs,
        RETRY_AFTER_CEILING_MS,
    );
    assert!(
        ONE_FETCH_BUDGET_SECS > worst_at_clamp,
        "the one-fetch budget ({ONE_FETCH_BUDGET_SECS} s) must exceed the \
         worst case at the clamp value ({worst_at_clamp} s)"
    );
}

/// Two rows for one tool would let a stale number hide behind the first match,
/// and the registry guard cannot see it (both rows pass the "registered tool"
/// direction).
#[test]
fn no_tool_is_declared_twice() {
    let mut seen: Vec<&str> = TOOL_BUDGETS.iter().map(ToolBudget::tool).collect();
    seen.sort_unstable();
    let total = seen.len();
    seen.dedup();
    assert_eq!(
        seen.len(),
        total,
        "TOOL_BUDGETS declares a tool more than once: only the first row would \
         ever be read"
    );
}
