//! Per-tool call budgets (#3203, T15b; #3253): every registered tool declares
//! its own deadline, in the same module that registers it.
//!
//! # Why the budget is declared per tool
//!
//! One server-wide number cannot describe this tool surface. `crawl_site` walks
//! up to `CRAWL_SITE_DEFAULT_MAX_PAGES` pages at the crawler's own pacing;
//! `validate_url` is a pure URL parse. #3203 armed ONE deadline —
//! `ServerOptions::request_timeout_secs`, default 30 s — for every tool, so a
//! crawl that used to run to completion started answering a deadline error at
//! 30 seconds. #3253 fixes that by moving the number onto the tool that has it.
//!
//! # One declaration, and the guard that keeps it honest
//!
//! [`TOOL_BUDGETS`] is the declaration. It is deliberately NOT a second
//! registry: the guard iterates the REAL router
//! ([`crate::mcp_server::handlers::declared_tool_router`]) and fails when a
//! registered tool has no row, so a tool added without a budget is a red test
//! instead of a review catch (`tests/mcp_tool_budget_registry_test.rs`). The
//! same guard rejects an `unbounded` row whose justification is empty or names
//! no issue: "no deadline of ours" is a DECLARED exception that has to argue for
//! itself, never a bare `None`.
//!
//! # The one global override
//!
//! [`TOOL_DEADLINE_ENV`] is the only server-wide input, and it can only cap or
//! disable the table — never replace a per-tool number with a smaller default:
//!
//! | Value | Effect |
//! | :--- | :--- |
//! | unset / empty | [`TOOL_BUDGETS`] decides — the default |
//! | `N` > 0 | caps every tool at `N` s; a tool declared unbounded is capped too |
//! | `0` | disables the deadline for every tool |
//! | anything else | ignored, with one `tracing::warn!` naming the variable |
//!
//! # Where it is enforced (unchanged here)
//!
//! [`McpHandler::call_tool`](crate::mcp_server::McpHandler) resolves the budget
//! for the tool it is about to dispatch and hands it to
//! `call_cancel::scope_dispatch`: the timer fires the
//! call's OWN cancellation token, the dispatch is awaited to completion, and the
//! earlier authority (a client `notifications/cancelled`) still wins. This
//! module only says *how long*; it changes nothing about *how*.

use std::time::Duration;

use webfang_core::domain::site::single_fetch_worst_case_secs;

/// The one server-wide knob: an optional cap on every tool's declared budget.
///
/// See the module table for the accepted values. Read once per handler
/// (`McpHandler::new`), so a value set before a session starts applies to that
/// session and nothing else.
pub const TOOL_DEADLINE_ENV: &str = "WEBFANG_MCP_TOOL_DEADLINE_SECS";

/// Budget of a tool that performs no network I/O.
///
/// A parse, a transform over a caller-supplied body (itself capped at
/// `max_page_bytes`), a disk write, an in-memory scan. 30 s is the whole call,
/// not a per-item step: nothing in this tier has a legitimate minute in it.
const LOCAL_BUDGET_SECS: u64 = 30;

/// Budget of a tool that performs exactly ONE network fetch.
///
/// Derived, not asserted (#3309): the hardened client's retry ladder may
/// legitimately spend [`single_fetch_worst_case_secs`] — `(1 + max_retries)`
/// sends bounded by `timeout_secs` plus `max_retries` sleeps bounded by the
/// larger of the exponential cap and the Retry-After clamp. At production
/// defaults (`HttpClientConfig::default()`: 3 retries, 30 s timeout, 10 s
/// caps) that worst case is `(1 + 3) * 30 + 3 * 10 = 150` s. The budget adds
/// [`ONE_FETCH_MARGIN_SECS`] — one more fetch ceiling — so the deadline stays
/// behind the fetch's own typed error for every call that can still succeed,
/// instead of firing as the fetch concludes. The literals are the production
/// defaults pinned by test against `HttpClientConfig::default()`: raising a
/// default on either side alone fails loudly.
const ONE_FETCH_MARGIN_SECS: u64 = 30;
const ONE_FETCH_BUDGET_SECS: u64 =
    single_fetch_worst_case_secs(3, 30, 10_000) + ONE_FETCH_MARGIN_SECS;

/// Why `crawl_site` and `crawl_with_sitemap` declare NO deadline of their own.
///
/// The ARGUMENT is the value below, not a summary of it: the registry guard
/// (`tests/mcp_tool_budget_registry_test.rs`) rejects an `unbounded` row whose
/// justification is empty or names no issue, so this text is the load-bearing
/// artifact and it lives next to the two rows that use it.
///
/// An earlier cut of #3253 derived a total budget here from `max_pages` times
/// the per-page ceiling, and deliberately did not arm it. That derivation is
/// retired (#3260): it described a ceiling no operator could act on, and the
/// per-operation ceilings are what make the wait finite.
const CRAWL_DEADLINE_JUSTIFICATION: &str = "a crawl is bounded by its own engine, not by the \
     dispatcher. `Engine::worker_wait_bound` already caps how long a run may go without a worker \
     completing anything: `(1 + max_retries + 1) * fetch_ceiling + worst_case_wait_sum + \
     delay_secs + margin` — one page's WHOLE retry ladder, which at the production defaults is \
     5 requests x 30 s (4 attempts plus the 403 UA rotation) plus 3 waits of up to 10 s each \
     (a 429's `Retry-After` cut at the scraping ceiling) plus a 1 s margin = 181 s — and \
     reaching it fails the run with a \
     typed \"crawl stalled\" error that still returns the partial results. A second clock at the \
     dispatch layer would sit ON TOP of a bound that already fires earlier: it could only cut a \
     crawl that the engine still considers healthy. That is why this row declares no total. The \
     waits that are genuinely unbounded live outside the crawl loop (the scraping semaphore, the \
     sitemap discovery prefix, the post-crawl conversion) and are tracked separately in #3260. `max_pages` \
     bounds how many fetches one call performs, and the advertised schema carries it (`minimum` 1, \
     `maximum` 100000, `default` 100) with the handler enforcing it.";

/// Why the four remaining rows declare NO deadline of their own.
///
/// Same shape as [`CRAWL_DEADLINE_JUSTIFICATION`]: the value is the argument the
/// guard checks, so it is stated once and the rows point at it.
const ITEM_COUNT_IS_CALLER_BOUND_JUSTIFICATION: &str = "the wall clock is the item count times \
     the one-fetch ceiling, and the item count is not this crate's to bound (#3253): \
     `scrape_batch` runs the caller's `urls` list, `download_assets` runs the page's own asset \
     count, and the discovery tools run a remote sitemap set that cannot be known before the \
     call. Every item is already bounded per attempt (30 s) and retried at most 4 times, so a \
     total here would be a guess about a number this crate does not own.";

/// What a row declares about its own deadline — the two shapes, and nothing
/// between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeclaredDeadline {
    /// A number of seconds, derived in a named `const` above.
    Bounded(Duration),
    /// No deadline of this tool's own, with the argument for the exception.
    ///
    /// `justification` is a plain field, not an `Option`: an unbounded budget
    /// without a justification is unrepresentable, not merely discouraged.
    Unbounded {
        /// Why the tool has no deadline, and which issue replaces the
        /// exception (`#` followed by digits, checked by the registry guard).
        justification: &'static str,
    },
}

/// One tool's declared call budget.
///
/// A row is always ONE of two shapes, and the second cannot be written without
/// its argument:
///
/// - [`ToolBudget::seconds`] — a number, derived in a named `const` above;
/// - [`ToolBudget::unbounded`] — no deadline of this tool's own, plus the
///   written justification the registry guard requires and reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolBudget {
    /// Tool name exactly as the router advertises it.
    tool: &'static str,
    /// What the row declares. The variant carries the invariant: an
    /// `Unbounded` row always holds its justification.
    declared: DeclaredDeadline,
}

impl ToolBudget {
    /// Declare a tool whose deadline is stated as a named constant.
    ///
    /// The indirection is the point: a number that needs a justification gets a
    /// `const` with the arithmetic on it (`LOCAL_BUDGET_SECS`,
    /// `ONE_FETCH_BUDGET_SECS`), so the reasoning and the value cannot drift
    /// apart.
    #[must_use]
    pub const fn seconds(tool: &'static str, secs: u64) -> Self {
        Self {
            tool,
            declared: DeclaredDeadline::Bounded(Duration::from_secs(secs)),
        }
    }

    /// Declare a tool that has no deadline of its own, with its justification.
    ///
    /// The justification is a REQUIRED argument on purpose: this table used to
    /// hold a bare `None`, which read as "no problem here" when the truth is
    /// "the total clock was the wrong instrument" (#3260). The registry guard
    /// rejects an empty text, or one that names no issue (`#` followed by
    /// digits).
    #[must_use]
    pub const fn unbounded(tool: &'static str, justification: &'static str) -> Self {
        Self {
            tool,
            declared: DeclaredDeadline::Unbounded { justification },
        }
    }

    /// The tool this budget belongs to.
    #[must_use]
    pub const fn tool(&self) -> &'static str {
        self.tool
    }

    /// The deadline this tool declares, if any.
    #[must_use]
    pub const fn deadline(&self) -> Option<Duration> {
        match self.declared {
            DeclaredDeadline::Bounded(deadline) => Some(deadline),
            DeclaredDeadline::Unbounded { .. } => None,
        }
    }

    /// The written justification of an unbounded row, or `None` when the tool
    /// declares a deadline of its own.
    #[must_use]
    pub const fn justification(&self) -> Option<&'static str> {
        match self.declared {
            DeclaredDeadline::Unbounded { justification } => Some(justification),
            DeclaredDeadline::Bounded(_) => None,
        }
    }
}

/// The declared budget of every registered tool.
///
/// Rows are grouped by tier, not alphabetically: the tier is what a reader has
/// to check, and the guard in `tests/mcp_tool_budget_registry_test.rs` fails
/// both when a registered tool is missing here and when a row names no
/// registered tool — a dead row or a typo is not a silent no-op.
///
/// The env-gated `test_panic_probe` (#1626, PC-3) is declared here too, because
/// it is a registered tool whenever an operator enables it: the guard builds the
/// full router with the probe forced on.
///
/// Every `unbounded` row states its own argument, because the constructor takes
/// it as an argument and the guard rejects an empty one.
pub const TOOL_BUDGETS: &[ToolBudget] = &[
    // ---- no network I/O (`LOCAL_BUDGET_SECS`) --------------------------------
    ToolBudget::seconds("validate_url", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("extract_domain", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("normalize_url", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("match_url_pattern", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("is_internal_link", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("url_to_file_path", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("clean_html", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("convert_html_to_markdown", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("extract_links", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("highlight_code_blocks", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("convert_wiki_links", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("generate_frontmatter", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("generate_rich_metadata", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("detect_waf", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("verify_waf_integrity", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("list_waf_providers", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("get_scrape_metrics", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("detect_obsidian_vault", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("build_obsidian_uri", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("open_in_obsidian", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("export_file", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("export_jsonl", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("export_vector", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("search_obsidian", LOCAL_BUDGET_SECS),
    ToolBudget::seconds("test_panic_probe", LOCAL_BUDGET_SECS),
    // ---- exactly ONE network fetch (`ONE_FETCH_BUDGET_SECS`) ----------------
    ToolBudget::seconds("scrape_url", ONE_FETCH_BUDGET_SECS),
    ToolBudget::seconds("scrape_with_options", ONE_FETCH_BUDGET_SECS),
    ToolBudget::seconds("detect_spa", ONE_FETCH_BUDGET_SECS),
    ToolBudget::seconds("get_accessibility_snapshot", ONE_FETCH_BUDGET_SECS),
    ToolBudget::seconds("semantic_cleaner", ONE_FETCH_BUDGET_SECS),
    ToolBudget::seconds("process_export_pipeline", ONE_FETCH_BUDGET_SECS),
    // ---- the item count is the caller's or a remote page's ------------------
    // Each row below declares NO deadline, and each carries the argument for
    // that exception. The two crawl rows are the exception #3260 retires with a
    // crawl watchdog; the other four are bounded by something this crate does
    // not own, so a total here would be a guess (#3253).
    ToolBudget::unbounded("crawl_site", CRAWL_DEADLINE_JUSTIFICATION),
    ToolBudget::unbounded("crawl_with_sitemap", CRAWL_DEADLINE_JUSTIFICATION),
    ToolBudget::unbounded("scrape_batch", ITEM_COUNT_IS_CALLER_BOUND_JUSTIFICATION),
    ToolBudget::unbounded("download_assets", ITEM_COUNT_IS_CALLER_BOUND_JUSTIFICATION),
    ToolBudget::unbounded("discover_urls", ITEM_COUNT_IS_CALLER_BOUND_JUSTIFICATION),
    ToolBudget::unbounded("discover_sitemap", ITEM_COUNT_IS_CALLER_BOUND_JUSTIFICATION),
];

/// The declared budget of `tool`, or `None` when the tool declares none.
///
/// The two "no" answers must not be confusable: `None` here means **no row**,
/// which the registry guard fails on, while a tool that deliberately has no
/// deadline answers `Some` with [`ToolBudget::deadline`] `== None`.
#[must_use]
pub fn declared_budget(tool: &str) -> Option<&'static ToolBudget> {
    TOOL_BUDGETS.iter().find(|budget| budget.tool == tool)
}

/// What the operator's single override says, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeadlineOverride {
    /// Nothing configured: every tool's own declaration is the answer.
    Absent,
    /// Cap every tool at this deadline, including one declared unbounded.
    Cap(Duration),
    /// No tool has a deadline: the pre-#3203 dispatch behaviour.
    Disabled,
}

impl DeadlineOverride {
    /// Parse a [`TOOL_DEADLINE_ENV`] value.
    ///
    /// Total by design: a server must not fail to start because an operator
    /// mistyped a cap. An unparseable value resolves to [`Self::Absent`] — the
    /// table's own numbers, the safe answer — plus ONE `warn!` naming the
    /// variable and the rejected value, so the mistake reaches the trace
    /// (`FileTraceLayer`) instead of silently reverting the operator's intent.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::Absent;
        };
        match value.parse::<u64>() {
            Ok(0) => Self::Disabled,
            Ok(secs) => Self::Cap(Duration::from_secs(secs)),
            Err(_) => {
                tracing::warn!(
                    variable = TOOL_DEADLINE_ENV,
                    value = %value,
                    "ignored a non-numeric MCP tool deadline override; every tool keeps \
                     its own declared budget"
                );
                Self::Absent
            },
        }
    }
}

/// Resolved budgets for one handler: the table, plus the operator's override.
///
/// `Debug` is derived because neither half is a credential — an operator
/// debugging "why did my crawl answer a deadline error" needs to see the cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolDeadlines {
    /// The operator's one global input, already parsed.
    overriding: DeadlineOverride,
}

impl Default for ToolDeadlines {
    fn default() -> Self {
        Self::with_override(DeadlineOverride::Absent)
    }
}

impl ToolDeadlines {
    /// Resolve from the process environment ([`TOOL_DEADLINE_ENV`]).
    ///
    /// Deliberately read per handler rather than cached in a `OnceLock`: a
    /// handler is built per MCP session, so caching would freeze the first value
    /// for the lifetime of the process and make the kill switch unsettable.
    #[must_use]
    pub fn from_environment() -> Self {
        let raw = std::env::var(TOOL_DEADLINE_ENV).ok();
        Self::with_override(DeadlineOverride::parse(raw.as_deref()))
    }

    /// Resolve from an explicit override — the seam tests drive, so a test never
    /// has to mutate the process environment.
    #[must_use]
    pub const fn with_override(overriding: DeadlineOverride) -> Self {
        Self { overriding }
    }

    /// The budget of `tool` under this handler's override.
    ///
    /// A tool that declares nothing still gets `Some(cap)` under
    /// [`DeadlineOverride::Cap`] — the cap is the only deadline such a tool
    /// could have — and `None` otherwise. The registry guard is what keeps that
    /// first case from being the normal one.
    #[must_use]
    pub fn deadline_for(&self, tool: &str) -> Option<Duration> {
        let declared = declared_budget(tool).and_then(ToolBudget::deadline);
        match self.overriding {
            DeadlineOverride::Absent => declared,
            DeadlineOverride::Disabled => None,
            // `min` of the two, except that an unbounded declaration is simply
            // the cap: `None` there means "no number of our own", never "no
            // deadline may ever apply".
            DeadlineOverride::Cap(cap) => Some(declared.map_or(cap, |own| own.min(cap))),
        }
    }
}

#[cfg(test)]
#[path = "tool_budget_tests.rs"]
mod tests;
