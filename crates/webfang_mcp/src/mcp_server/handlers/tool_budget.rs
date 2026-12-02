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
//! ([`declared_tool_router`](super::declared_tool_router)) and fails when a
//! registered tool has no row, so a tool added without a budget is a red test
//! instead of a review catch (`tests/mcp_tool_budget_registry_test.rs`).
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
//! [`scope_dispatch`](super::call_cancel::scope_dispatch): the timer fires the
//! call's OWN cancellation token, the dispatch is awaited to completion, and the
//! earlier authority (a client `notifications/cancelled`) still wins. This
//! module only says *how long*; it changes nothing about *how*.

use std::time::Duration;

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
/// The ceiling is the default client's, from `HttpClientConfig::default()`:
/// `max_retries` 3 attempts x `timeout_secs` 30 s, plus exponential backoff
/// (`backoff_base_ms` 1 s doubling to `backoff_max_ms` 10 s -> 1 + 2 + 4 = 7 s) —
/// **97 s** worst case for one fetch. 120 s keeps the deadline behind the
/// fetch's own typed error for every call that can still succeed, which is what
/// makes a deadline that does not fire the common case.
const ONE_FETCH_BUDGET_SECS: u64 = 120;

/// Budget of `crawl_site` and `crawl_with_sitemap`: **unbounded by default**.
///
/// # The derivation, not a chosen number
///
/// A crawl's wall clock is bounded by the tool's own parameters:
///
/// ```text
/// budget_secs = max_pages * (fetch_ceiling_secs * (1 + max_retries) + crawl_delay_cap_secs)
///             + max_pages * parse_allowance_secs
/// ```
///
/// | Term | Value | Source |
/// | :--- | :--- | :--- |
/// | `max_pages` (default) | **100** | `handlers/scraping.rs:39` (`CRAWL_SITE_DEFAULT_MAX_PAGES`), the same default the advertised schema carries (`schema_bridge/overrides.rs:25`); the caller may raise it to 100,000 |
/// | `fetch_ceiling_secs` | **30** | `webfang_core/src/domain/http_config.rs:76` (`timeout_secs`), the per-ATTEMPT downloader timeout. Not `ServerOptions::request_timeout_secs` (`server/options.rs:116`): that field bounds the router's request future. The two coincide at 30 today |
/// | `max_retries` | **3** | `webfang_core/src/domain/http_config.rs:72`, so one page costs `1 + 3 = 4` attempts |
/// | `crawl_delay_cap_secs` | **0** | honouring is OFF on this tree and no cap is defined anywhere: the crawler paces from `CrawlerConfig::delay_ms` (`webfang_core/src/application/crawler/engine.rs:290-292`, default 500 ms at `domain/site/crawler_config.rs:178`). The robots parser exists (`infrastructure/crawler/robots_utils.rs:83`) but `RobotsCache::get_crawl_delay` (`robots_utils.rs:357`) has NO production caller |
/// | `parse_allowance_secs` | **1** per page | an allowance, never measured: parsing runs on `spawn_blocking` over a body capped at 50 MiB (`http_config.rs:83`), and 1 s/page covers a 100-page run with margin |
///
/// Filled with those constants:
///
/// ```text
/// crawl_site         = 100 * (30 * (1 + 3) + 0) + 100 * 1
///                    = 100 * 120 + 100
///                    = 12,000 + 100 = 12,100 s  ~= 3 h 21 min 40 s
///
/// crawl_with_sitemap = 12,100 + discovery prefix
///     discovery      = 7 fetches * 30 s * (1 + 3)     (robots.txt + 4 fallback + 2 sub-path)
///                    = 7 * 120 = 840 s
///     total          = 12,100 + 840 = 12,940 s        ~= 3 h 35 min 40 s
/// ```
///
/// # Why that number is NOT armed
///
/// Two reasons, and the second decides it.
///
/// First, 12,100 s is ~3 h 21 min of ceiling against a typical run of 100 pages
/// answering in 200 ms (about 70 s). A deadline that far out is not a deadline an
/// operator can reason about — it is "no deadline" plus a slower error path. Any
/// number small enough to mean something cuts a crawl that is behaving exactly as
/// declared, which is the #3203 regression #3253 exists to remove.
///
/// Second, the formula is finite ONLY because `crawl_delay_cap_secs` is 0 today.
/// The robots `Crawl-delay` is a value the SITE chooses (`robots_utils.rs:83`,
/// seconds, no upper bound in the parser), and it is readable only AFTER
/// robots.txt has been fetched — i.e. after dispatch, deep inside the run, so it
/// cannot enter a budget armed before the call starts. The moment honouring lands
/// uncapped, the delay term is `max_pages * delay` for an unbounded `delay` and
/// no finite budget can be derived at all. Two bounded alternatives exist, and
/// both belong to that slice (T12), not to this one: a documented cap on the
/// honoured delay (`crawl_delay_cap_secs = 10`, say), or an over-estimate using
/// the maximum permitted delay. Until one of them exists, the honest derivation
/// is unbounded by construction — so `crawl_*` declares NO deadline here.
///
/// What keeps this from being unbounded in practice is the pair of knobs a
/// caller and an operator already have: `max_pages` is caller-visible (advertised
/// range 1..=100,000) and [`TOOL_DEADLINE_ENV`] caps the call when the operator
/// wants one.
const CRAWL_BUDGET: Option<Duration> = None;

/// One tool's declared call budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolBudget {
    /// Tool name exactly as the router advertises it.
    tool: &'static str,
    /// `None` means the tool declares no deadline of its own.
    deadline: Option<Duration>,
}

impl ToolBudget {
    /// Declare a tool whose deadline is stated as a named constant.
    ///
    /// The indirection is the point: a number that needs a justification gets a
    /// `const` with the arithmetic on it (`CRAWL_BUDGET`), so the reasoning and
    /// the value cannot drift apart.
    #[must_use]
    pub const fn declared(tool: &'static str, deadline: Option<Duration>) -> Self {
        Self { tool, deadline }
    }

    /// Declare a tool that has no deadline of its own.
    #[must_use]
    pub const fn unbounded(tool: &'static str) -> Self {
        Self::declared(tool, None)
    }

    /// Declare a tool with an explicit deadline in seconds.
    #[must_use]
    pub const fn seconds(tool: &'static str, secs: u64) -> Self {
        Self {
            tool,
            deadline: Some(Duration::from_secs(secs)),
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
        self.deadline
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
    // Each item costs one page/fetch ceiling, so the wall clock is
    // `items x 97 s` with `items` bounded by something this crate does not own:
    // `max_pages` for the crawls (justified on `CRAWL_BUDGET`), the caller's
    // `urls` list for `scrape_batch`, the page's own asset count for
    // `download_assets`, and the remote sitemap set for the discovery tools.
    // Declaring a number here would be a guess (#3253).
    ToolBudget::declared("crawl_site", CRAWL_BUDGET),
    ToolBudget::declared("crawl_with_sitemap", CRAWL_BUDGET),
    ToolBudget::unbounded("scrape_batch"),
    ToolBudget::unbounded("download_assets"),
    ToolBudget::unbounded("discover_urls"),
    ToolBudget::unbounded("discover_sitemap"),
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
