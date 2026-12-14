# Retry outcome instrumentation (#3313 phase 1)

Branch: `feat/retry-outcome-instrumentation` · Delivery: one PR, left OPEN
unmerged (owner order 2026-12-08: batch merge at the end) · Test runner:
`cargo test -p webfang_core --lib`.

## Specs

S1 — "Emit per retry on the page path: `requested_ms`, `honored_ms`,
`clamped`, `attempt`, `host`, and the outcome of each attempt. Presence
only — no policy change, no default change."

Scope note (issue): "**Instrument, do not decide.**" Phases 2 (corpus
measurement) and 3 (policy choice clamp / mark-rate-limited / defer) are not
this slice; this slice is deliverable 1 only.

## Tasks

- T1 RED — instrumentation-presence tests failing at HEAD `055edb971`
  (requested/clamped/host/outcome fields absent).
- T2 GREEN — parser returns the reading (requested + honored), per-retry
  structured record at the decision site, per-attempt outcome records;
  waits identical (existing delay suites stay green).
- T3 Close — verification battery + local gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Triage at HEAD `055edb971`: the page path emits only a post-`max()`
`delay_ms` on retry (requested and honored indistinguishable, no host, no
outcome); the parser discards the pre-clamp ask. Embeddings already carries
`raw / requested_ms / honored_ms` — the precedent to align with. #3311
(shared parser, open PR #3380) reworks the same functions; this slice
instruments against main and the batch merge reconciles the overlap.

L3 — Design: `cookies::parse_retry_after_ms` returns
`ParsedRetryAfter { requested_ms: Option<u64>, honored_ms: u64 }` (waits
unchanged); `retry.rs` gains `log_retry_decision` (the existing warn,
enriched: host, requested, honored, clamped — `Option` fields render
presence-honestly) and `log_attempt_outcome` (success at each 2xx return,
terminal, retries_exhausted at ladder end). The existing warn block is
replaced by a one-line helper call so the grandfathered
`wreq_downloader.rs` does not grow.

L4 — RED observed (commit 1 `24a129a7e`): retry record carried only the
post-`max()` `delay_ms` — no `requested_ms`/`honored_ms`/`clamped`/`host`,
no outcome. GREEN: `cookies::ParsedRetryAfter { requested_ms: Option<u64>,
honored_ms }` (waits byte-identical: retry_after 27/27 incl. bound sums),
`log_retry` enriches the existing warn in place (same message, same gate:
only when a retry actually runs), `log_attempt_outcome` at every ladder
conclusion (`success` at both 2xx returns, `terminal`, `retries_exhausted`
— the last via a `last_attempt` tracker so cancelled ladders report the
attempt they actually reached). `Option` fields render by omission, so
"what fraction carry Retry-After" is countable as presences; pinned by
capture tests (clamped ask 3600000→10, garbage ask absent, outcomes
joined by attempt). Declared gap: the permanent-fatal early return inside
the loop concludes without an outcome record (no retry decision is made
there; its status is not recoverable at that site without reshaping the
error path). Suites: outcome 2/2, retry_after 27/27, wiremock 27/27.
Golden regenerated. Local gate GREEN (PASS=51 FAIL=0 SKIP=2, exit 0).
Risk: item 3 —
new INFO/WARN fields on existing events (trace volume); waits unchanged.
Native assess over the committed range: medium / `under_budget`,
`review_due=false` — no review lifecycle. PR opened and left unmerged per
the owner's batch order; phases 2–3 (corpus + policy decision) remain
open in #3313 by design.

L5 — Unblock (#3382, 2026-12-09): #3380 (shared parser) is still OPEN, so
its head was merged into this branch — a merge commit, never a rebase — and
the instrumentation was reworked onto `infrastructure::retry_after`:
`RetryAfterReading { requested_ms, honored_ms }` + `requested_ms_of`
(`DeltaSecs(n)` → `n*1000` saturating, `FutureDate` → ms, `PastDate` → 0,
`Overflow` → `u64::MAX`, absent/empty/unparsable → `None`);
`retry_after_ms`/`retry_after_for` return the reading;
`status_retry_delay_ms` keeps its signature (`reading.map(honored_ms)`), so
`max(Retry-After, backoff)` is untouched. `cookies::{ParsedRetryAfter,
parse_retry_after_ms}` deleted. One WARN per retry: `log_retry` keeps the
WARN, every `retry_after_case` event dropped to `debug!` (a second WARN
doubled each clamped retry). Tests: header→reading table in
`retry_after_3311_tests`, one-WARN test in `retry_outcome_tests`, and
`LogBuffer::capture_debug` (the fmt builder defaults to INFO, so a
downgraded event was invisible). Verified: fmt clean, clippy `-D warnings`
clean, `retry_after` 38/38, `retry_outcome` 3/3, file-size ratchet OK
(`wreq_downloader.rs` 630, baseline 632). Open: #3380 not yet in main —
this merge is the reconciliation and becomes a no-op merge base once it
lands; the review's medium finding (jitter pinned to `DefaultHasher`'s
unstable output) belongs to #3380 and was not changed here.


L6 — Naming and ceiling correction (2026-12-09): the type production
returns is `RetryAfterVerdict { reading: Option<RetryAfterReading>,
case, clamped }` (`retry_after_ms -> RetryAfterVerdict`,
`retry_after_for -> Option<RetryAfterVerdict>`); `RetryAfterReading
{ requested_ms, honored_ms }` is the field it wraps, so "returns the
reading" above should be read as "returns the verdict wrapping the
reading". The `LogBuffer` ceiling is *stated* (`with_max_level(INFO)`,
which equals the `fmt` default `DEFAULT_MAX_LEVEL=INFO` in
tracing-subscriber 0.3.23) — a mutation removing it keeps
`capture_keeps_info_and_drops_debug` green, so the test pins the ceiling
against widening, not against the default. The FNV attempt-endianness
pin (`retry_after_3311_tests`, #3380 `853d5873`) arrived through the same
merge pending in #3382.
