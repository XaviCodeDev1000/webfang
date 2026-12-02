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
| S1 — the deadline lives where the call runs | `McpHandler::call_tool` (`mcp_server::mod`), armed by `McpHandler::with_call_deadline` from the same `request_timeout_secs` the router reads |
| S2 — cooperative cancellation, never an abort | `handlers::call_cancel::scope_dispatch` → `with_deadline`: the timer fires the call's OWN token (the `notifications/cancelled` one), the dispatch future is awaited to completion and only its output is discarded. `tokio::time::timeout` around the tool future appears nowhere. |
| S3 — the caller learns what happened | `handlers::call_cancel::deadline_exceeded_error`: Channel A `-32603`, `data = {reason: "deadline_exceeded", tool, deadline_ms}`. Distinguishable from a tool failure (Channel B, `isError`, no `error` member) and from a client cancellation (which answers whatever the tool produced and logs `cancellation = "client_cancelled"`). |
| S4 — the file has no room | `mcp_server/mod.rs` went 499 → 450 lines: its inline `mod tests` moved verbatim to `mcp_server/mod_tests.rs`, the crate's existing `<module>_tests.rs` seam. `scripts/check_file_size.sh` holds. |

## Decisions

- **Which authority fired.** The deadline cancels the token, so `is_cancelled()` alone cannot
  tell a deadline from a client cancellation. Whoever cancelled FIRST wins: if the token is
  already cancelled when the timer expires, the dispatch drains and answers as a client
  cancellation (`Answered`), and only the server-caused case reports the deadline. Pinned by
  `a_client_cancellation_is_not_reported_as_a_deadline`.
- **`biased` select.** A dispatch that finished at the same instant the timer expired is
  reported as an ANSWER, never as a timeout.
- **Same knob, no second option.** `request_timeout_secs` is the call budget for both the
  router layer and the dispatch. Consequence for the PR body: the 30 s default now ends a
  `crawl_site` call that used to keep running; an operator raises `--request-timeout-secs`.
- **The suite that outlives the budget.** `scraping_coverage_test` deliberately names
  unroutable sitemap targets and disarms the guard, so its calls legitimately take 30 s+; its
  harness states an explicit `SUITE_CALL_BUDGET_SECS` instead of inheriting the default.

## Out of scope (for the PR body)

- The stdio transport's deadline: `McpHandler::new` leaves `call_deadline = None`, so stdio
  keeps the pre-#3203 behaviour. Arming one there is a separate decision (one client, one
  process, no operator-tunable budget on that transport).
- `request_timeout_secs`'s default value, and the `docs/` row for the new `-32603` deadline
  answer (`docs/src/mcp-error-contract.md` — outside this mission's edit surfaces).

## Evidence

- `crates/webfang_mcp/tests/mcp_call_deadline_test.rs` (RED before the fix: a success result
  with `total_pages: 2`; GREEN after).
- `cargo nextest run -p webfang_mcp --all-features`: 683 passed.
