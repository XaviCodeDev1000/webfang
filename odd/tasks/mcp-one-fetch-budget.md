# #3309 — derive the MCP one-fetch budget from the hardened client's worst case

Branch `fix/mcp-one-fetch-budget` · worktree `~/Projects/Rust/webfang-worktrees/fix-mcp-one-fetch-budget`
· based on `origin/main` `af10a7d5a` (#3374). Issue #3309, `status:approved` + `type:bug` verified with `gh` at triage.

## Measured problem (re-confirmed at this HEAD)

`ONE_FETCH_BUDGET_SECS = 120` (`crates/webfang_mcp/src/mcp_server/handlers/tool_budget.rs`) while its doc claims a 97 s worst case built from 3 sends. The hardened client ladder (`application/http_client/retry.rs::retry_with_backoff`, reached after the initial send in `get_inner`) runs `1 + max_retries` sends total with `max_retries` sleeps; at production defaults (`HttpClientConfig::default()`: retries 3, timeout 30 s, backoff cap 10 s) and the Retry-After clamp (`RETRY_AFTER_CEILING_MS = 10_000`, `domain/site/mod.rs`), a hostile-but-legitimate fetch can spend `(1+3)*30 + 3*10 = 150 s` — over the budget. The exponential-only path spends `120 + (1+2+4) = 127 s`, also over. The current doc's 97 s undercounts sends (3 assumed, 4 real).

Scope honesty: the named formula covers the retry ladder the issue measured (initial send + `max_retries` retries). The 403 UA-rotation second cycle in `get_inner` is a pre-existing compounding outside that measurement and is not claimed by the formula; it is declared here and in the PR body rather than silently absorbed.

## Specs

S1 — Verbatim from #3309: "The single-fetch budget is derived from the worst case rather than asserted next to it, in the shape #3271 used for the crawl bound: a named formula both values read, so raising one alone fails a test."

S2 — Verbatim: "A test pins that the budget is **strictly greater** than the worst case it names, at production defaults and at the clamp value — the same discipline #3266 established."

S3 — Verbatim: "`ONE_FETCH_BUDGET_SECS`'s doc no longer states a worst case the code cannot produce."

S4 — Verbatim: "The deadline still answers a structured error; nothing about #3253's behaviour is weakened to buy the margin."

## Tasks

- T1 · S2 · inline · RED: test in `tool_budget_tests.rs` computing the ladder worst case from `HttpClientConfig::default()` + the 10 s Retry-After clamp and asserting budget > worst (defaults and clamp scenarios). Observed failing for the right reason (120 > 150 is false).
- T2 · S1,S3 · inline · fix: named formula in core (`domain::site::single_fetch_worst_case_secs`, next to `RetryBudget` whose defaults it reads; `RETRY_AFTER_CEILING_MS` widened to `pub`), stale "EQUALS the budget / tracked by #3309" doc updated; MCP budget derived as worst(defaults) + one-fetch-ceiling margin (30 s → 180 s) with the 97 s claim replaced by the formula's own numbers. Test updated to read the core formula.
- T3 · S2,S4 · inline · full verification battery; registry guard + deadline semantics suites green (S4: only the one-fetch rows' value changes).

Risk: item 3 candidate — `RETRY_AFTER_CEILING_MS` becomes public API (additive widening, no existing consumer breaks) and the MCP one-fetch deadline value changes (120 → 180 s at defaults; operator override via `WEBFANG_MCP_TOOL_DEADLINE_SECS` unchanged). Re-assessed at close.

## Log

L1 — Owner instruction (2026-12-07): implement the two open bags slice by slice, RED first, one slice per PR, verifying each item alive at HEAD; #3372 confirmed merged by owner; order proposed at triage (#3320 done and merged via PR #3374, then this slice).

L2 — Triage + design measurement at `af10a7d5a`: ladder worst 150 s at defaults (RA at clamp), 127 s exponential-only; both over the 120 s budget and over the doc's claimed 97 s. Formula home chosen: `domain::site` (already owns `RetryBudget::default()` reading `HttpClientConfig::default()` and the ceiling const; `pub mod site` is reachable from `webfang_mcp`).
