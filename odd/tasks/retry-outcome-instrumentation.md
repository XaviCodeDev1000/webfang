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
