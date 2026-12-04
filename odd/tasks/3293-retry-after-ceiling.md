# 3293 — bound Retry-After on the scraping stack

Issue #3293. Branch `fix/3293-retry-after-ceiling`, based on `origin/main` `6ce02d30`.
One reviewable slice; one PR. `Risk: item 3` (a bound another component now assumes).

## Specs

- **S1** — `application/http_client/retry.rs` maps a server `Retry-After` straight to a sleep, unclamped, while the LLM path clamps at 30 s (`LLM_RETRY_AFTER_MAX_MS`) and the embeddings path at 60 s (`RETRY_AFTER_MAX_MS`).
- **S2** — "A ceiling exists for the scraping stack, in the same shape as the other two paths, with a RED test for a hostile value."
- **S3** — "The crawl bound and the retry ladder agree about the worst case a single page may spend, or the disagreement is written down where the bound is defined. Either way the two numbers are compared by a test, not by a comment."
- **S4** — "Scrape, asset and embeddings paths keep their current ceilings."
- **S5** — `wreq_downloader.rs` sleeps `max(Retry-After, backoff)`; the crawl engine's no-progress bound from #3271 (`RetryBudget::ladder_ceiling`, `domain/site/mod.rs`) counts only the 1+2+4 s ladder — 127 s at production defaults. A 429 carrying `Retry-After: 180` therefore trips `crawl stalled`.
- **S6** — Repository rules: English only; no `.unwrap()` in production; 500-line hard limit per file; errors carry a typed variant, never a `warn!` alone; a new hot path ships observability.

## Tasks

| # | Spec | What |
|---|---|---|
| T1 | S1, S2 | RED: one test per affected ceiling. A hostile `Retry-After` must not be honoured verbatim; the scrape, asset and embeddings ceilings stay what they are today |
| T2 | S2 | GREEN: the ceiling for the scraping stack, in the same shape as the other two paths, named where they are named |
| T3 | S3 | The crawl bound and the retry ladder compared **by a test**: raising the ceiling without raising the bound, or the reverse, must fail |
| T4 | S4 | Differential check: the three existing ceilings unchanged in value |
| T5 | S6 | Observability: one structured event when a value is clamped, naming the requested and applied values |
| T6 | — | `cargo check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo fmt --all -- --check`, file-size guard, focused test then the affected suite |

## Log

- **L1** (owner request): "Delegate the implementation, then verify each delivery yourself, and enqueue nothing without my permission." Rendered in English per this repository's English-only rule for repository-facing artifacts; the owner wrote it in Spanish and the original lives in the session transcript.
- **L2** (2026-12-04, coordinator) — Slice opened from `origin/main` `6ce02d30`. This is the highest-risk of the ten pending issues: the no-progress bound added by #3271 assumes a worst case a hostile or merely slow server can exceed. Recorded by the independent audit of the remediation plan.
- **L3** (coordinator) — No dependency is added. The three ceilings already exist twice in the tree; the slice unifies the *shape*, not the numbers (S4).
- **L4** (coordinator, round 2) — The original S2/S5 premise was wrong twice, and both errors were found by measurement rather than by review. First, the page ladder already slept `min(Retry-After, backoff_max_ms)`, so the **bound** was the lie: `ladder_ceiling` charged `1+2+4 s` of exponential backoff while a 429-heavy page could spend 10 s per sleep. Second, the bound also never charged the **403 UA-rotation request**: `fetch_inner` guards the rotation on `attempt == 0` and, on a non-2xx rotated answer, falls through into the 429/5xx branch instead of `continue`-ing, so one page can issue **5** requests, not 4.
- **L5** (coordinator, round 3) — The owner refused to accept a policy before measurement and was right: clamp-and-retry is *a* policy, the one the tree already implied. It is now recorded in the code as **provisional**, pointing at #3313, with the three alternatives (mark-rate-limited, defer-to-end-of-crawl) and the instrumentation that would decide between them. The ceiling itself is defensible on its own terms: an untrusted header must never park a run unbounded (#1956, closed for embeddings, open here).
- **L6** (coordinator, verification) — The property test's model is derived from the protocol, **not** from `ladder_ceiling`, so it is not a tautology; and that was proven rather than claimed: setting `UA_ROTATION_ATTEMPTS = 0` turns **five** tests red (150 s against 180 s), and restoring it turns them green. A test that cannot fail is not a test, and this one was made to fail on purpose.
- **L7** (coordinator) — The bound's doc names what it does **not** cover, because a number read as a request budget is worse than no number: cross-run re-drive (#3314), redirect dials (#3315, up to 5 x 11), and the MCP one-fetch race (#3309). `RetryBudget` also carries a named `per_host_wait` term at zero so #3312 must set it rather than remember it.
- **L8** (coordinator, correction) — The parse table needed one correction: `Retry-After: 0` is honoured as **0 ms**, not 1 s — `.parse::<u64>()` yields `Some(0)`, so `unwrap_or(1)` never fires and the ladder falls back to `max(0, backoff)`. A future or past **HTTP-date** is the real gap: `parse::<u64>` fails, so it becomes 1 s and a server asking for an hour is retried a second later. The parser is left untouched here (#3311).
