# 3203 — a MCP tool call gets a deadline it can actually honour

**Issue:** #3203 · **Branch:** `feat/t15-mcp-cancellation` · **Base:** `main` (merged after
v10.0.0) · **Depends on:** #3196 (T15 cancellation half).

## Situation

`ServerOptions::request_timeout_secs` is mounted as a `tower_http::TimeoutLayer`
(`mcp_server::server::build_mcp_router`), and that layer's own comment states its limit: it
bounds the REQUEST future, so once rmcp has answered with an SSE stream the tool keeps
running past it. The stdio transport has no timeout at all. T15 (#3196) shipped the client
cancellation half and left the deadline half conditional; the observed failure before this
slice: `request_timeout_secs = 1` against a 3 s fetch answered a SUCCESS result after 3 s and
followed the crawl's second link.

## Specs and where they are satisfied

| Spec | Where |
| :--- | :--- |
| S1 — the deadline lives where the call runs | `McpHandler::call_tool` (`mcp_server::mod`), armed with the budget of the tool it is about to dispatch (`handlers::tool_budget::ToolDeadlines::deadline_for`, #3253). The number is the tool's OWN declaration, not `request_timeout_secs`: one server-wide value ended a `crawl_site` that legitimately runs for minutes. |
| S2 — cooperative cancellation, never an abort | `handlers::call_cancel::scope_dispatch` → `with_deadline`: the timer fires the call's OWN token (the `notifications/cancelled` one), the dispatch future is awaited to completion and only its output is discarded. `tokio::time::timeout` around the tool future appears nowhere. |
| S3 — the caller learns what happened | `handlers::call_cancel::deadline_exceeded_error`: Channel A `-32603`, `data = {reason: "deadline_exceeded", tool, deadline_ms}`. Distinguishable from a tool failure (Channel B, `isError`, no `error` member) and from a client cancellation (which answers whatever the tool produced and logs `cancellation = "client_cancelled"`). Documented as row **A18** of `docs/src/mcp-error-contract.md` (#3253). |
| S4 — the file has no room | `mcp_server/mod.rs` went 499 → 450 lines: its inline `mod tests` moved verbatim to `mcp_server/mod_tests.rs`, the crate's existing `<module>_tests.rs` seam. `scripts/check_file_size.sh` holds. |
| S5 — every registered tool declares a budget (#3253) | `handlers::tool_budget::TOOL_BUDGETS`, one row per tool, next to the registry that registers it. `tests/mcp_tool_budget_registry_test.rs` iterates the REAL router (`handlers::declared_tool_router(true)`, probe forced on) and fails when a registered tool has no row or a row names no registered tool. |
| S6 — the crawl budget is DERIVED, not chosen (#3253) | `handlers::tool_budget::CRAWL_BUDGET`: unbounded by default, with the filled formula (`100 × (30 × 4 + 0) + 100 × 1 = 12,100 s ≈ 3 h 21 min`) and every constant's `path:line` on the doc comment. |

## Decisions

- **Which authority fired.** The deadline cancels the token, so `is_cancelled()` alone cannot
  tell a deadline from a client cancellation. Whoever cancelled FIRST wins: if the token is
  already cancelled when the timer expires, the dispatch drains and answers as a client
  cancellation (`Answered`), and only the server-caused case reports the deadline. Pinned by
  `a_client_cancellation_is_not_reported_as_a_deadline`.
- **`biased` select.** A dispatch that finished at the same instant the timer expired is
  reported as an ANSWER, never as a timeout.
- **Same knob, no second option — SUPERSEDED by #3253.** `request_timeout_secs` was the call
  budget for both the router layer and the dispatch, so the 30 s default ended a `crawl_site`
  that used to keep running. #3253 removed that: the dispatch budget is now the TOOL's own
  declaration (`handlers::tool_budget`), `request_timeout_secs` bounds only the request future,
  and the single global override is `WEBFANG_MCP_TOOL_DEADLINE_SECS` (cap or `0` = disable).
- **The crawl budget is DERIVED from the tool's own parameters (#3253).** The formula, filled
  with constants read from the code:

  ```
  budget_secs = max_pages * (fetch_ceiling_secs * (1 + max_retries) + crawl_delay_cap_secs)
              + max_pages * parse_allowance_secs
  ```

  | Term | Value | Source |
  | :--- | :--- | :--- |
  | `max_pages` | 100 | `handlers/scraping.rs:39` `CRAWL_SITE_DEFAULT_MAX_PAGES` (schema default, `schema_bridge/overrides.rs:25`; caller may raise to 100,000) |
  | `fetch_ceiling_secs` | 30 | `webfang_core/src/domain/http_config.rs:76` `timeout_secs` — the per-ATTEMPT downloader timeout, NOT `ServerOptions::request_timeout_secs` (`server/options.rs:116`, which bounds the request future; both are 30 today) |
  | `max_retries` | 3 | `webfang_core/src/domain/http_config.rs:72` ⇒ `1 + 3 = 4` attempts per page |
  | `crawl_delay_cap_secs` | 0 | honouring OFF, no cap anywhere: engine paces from `CrawlerConfig::delay_ms` (`application/crawler/engine.rs:290-292`; default 500 ms, `domain/site/crawler_config.rs:178`); the robots parser `parse_crawl_delay` (`infrastructure/crawler/robots_utils.rs:83`) and `RobotsCache::get_crawl_delay` (`robots_utils.rs:357`) have NO production caller |
  | `parse_allowance_secs` | 1/page | stated allowance (not measured); parse runs on `spawn_blocking` over a 50 MiB-capped body (`http_config.rs:83`) |

  ```
  crawl_site         = 100 * (30 * 4 + 0) + 100 * 1 = 12,000 + 100 = 12,100 s  ≈ 3 h 21 min
  crawl_with_sitemap = 12,100 + 7 * 30 * 4         = 12,100 + 840 = 12,940 s  ≈ 3 h 36 min
  ```

  **No defendable finite budget, so `crawl_*` declares UNBOUNDED with an opt-in cap**
  (`WEBFANG_MCP_TOOL_DEADLINE_SECS`). Two reasons: a 12,100 s ceiling is ~3 h 21 min against a
  ~70 s typical run — unusable as a deadline, and every smaller number cuts a legitimate crawl;
  and the derivation is finite ONLY because `crawl_delay_cap_secs` is 0. The robots
  `Crawl-delay` is site-chosen and unbounded in the parser, and it is known only AFTER
  robots.txt is fetched — i.e. after dispatch — so it cannot enter a pre-armed budget. When
  honouring lands, the term becomes `max_pages * delay` for an unbounded `delay`. Bounded
  alternatives, both T12's decision: cap the honoured delay (e.g. 10 s), or over-estimate with
  a maximum permitted delay.
- **The suite that outlives the budget.** `scraping_coverage_test` deliberately names
  unroutable sitemap targets and disarms the guard, so its calls legitimately take 30 s+; its
  harness states an explicit `SUITE_CALL_BUDGET_SECS` instead of inheriting the default.

## Out of scope (for the PR body)

- The stdio transport's deadline: `McpHandler::new` leaves `call_deadline = None`, so stdio
  keeps the pre-#3203 behaviour. Arming one there is a separate decision (one client, one
  process, no operator-tunable budget on that transport).
- `request_timeout_secs`'s default value, and the `docs/` row for the new `-32603` deadline
  answer (`docs/src/mcp-error-contract.md` — outside this mission's edit surfaces).

## Follow-ups (recorded, NOT implemented)

- **A crawl interrupted mid-flight answers an error, not a partial run.** When the deadline (or
  a client cancellation) fires during `crawl_site` / `crawl_with_sitemap`, the drained run's
  output is discarded and the caller gets the A18 error. Two questions to settle before changing
  that: (a) should `crawl_*` answer a PARTIAL result — the pages collected so far plus a
  `deadline_exceeded` warning in the body — instead of a protocol error? (b) does the T4B
  checkpoint make the interruption RESUMABLE, i.e. is the discarded part actually recoverable by
  re-running with `checkpoint_dir`? Both are contract decisions (Channel B vs A, and what
  "resumable" promises), and neither is in #3253's surfaces.
- **The stdio transport resolves budgets the same way as HTTP now** (both go through
  `McpHandler::new`), so `--request-timeout-secs`' absence on that transport no longer means
  "no deadline anywhere": every tool keeps its declared budget there too. Whether stdio should
  be able to arm `WEBFANG_MCP_TOOL_DEADLINE_SECS` is unchanged — it can, because it reads the
  same environment.

## Evidence

- `crates/webfang_mcp/tests/mcp_call_deadline_test.rs` (RED before the fix: a success result
  with `total_pages: 2`; GREEN after).
- `cargo nextest run -p webfang_mcp --all-features`: 683 passed.
- #3253: `tests/mcp_tool_budget_registry_test.rs` — RED proven by removing ONE row
  (`download_assets`): `every_registered_tool_declares_a_call_budget` failed with
  `these registered MCP tools declare no call budget: ["download_assets"]` and the 37-tool list;
  restored, 3/3 green.
- #3253: `cargo nextest run -p webfang_mcp --all-features --test mcp_call_deadline_test` — 3/3
  green with the budget armed through `WEBFANG_MCP_TOOL_DEADLINE_SECS` (the operator's knob),
  not through a test-only builder.
