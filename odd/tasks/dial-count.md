# Dial counting per page (#3315)

Branch: `fix/dial-count-3315` · Delivery: one PR, left OPEN unmerged (owner
order 2026-12-08: batch merge at the end) · Test runner:
`cargo test -p webfang_core --lib`.

## Specs

S1 — "Every dial is counted where it can be observed: either a counter
carried on the fetch, or a structured field per hop, so a trace says how
many dials one page caused."

S2 — "The interaction between attempts and redirect hops is either bounded
explicitly (a total-dials budget per page) or written down where the ladder
is defined, with the number (55) stated."

S3 — "A test with a mock server that redirects N times answers 429 with
`Retry-After` asserts the total dial count for one page, so the number
stops being arithmetic nobody checks."

S4 — "No change to the redirect limit itself (10) and no change to the SSRF
check: this issue is about counting and bounding, not about loosening
either."

## Tasks

- T1 RED — dial-count integration test failing at HEAD `055edb971` (zero
  hop events observable).
- T2 GREEN — per-hop structured event in the redirect policy, limit named
  as a const, dial arithmetic (55) written at the ladder definition and
  pinned; limit and SSRF verdicts unchanged.
- T3 Close — verification battery + local gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Triage at HEAD `055edb971`: alive. `domain::ssrf_guard::redirect_policy`
delegates to `Policy::default()` (verified in wreq 0.16 source:
`Policy::limited(10)`); no dial counter or hop field exists anywhere in
`wreq_downloader/`; `RetryBudget::ladder_ceiling` charges requests
(`1 + max_retries + UA_ROTATION_ATTEMPTS` = 5), never dials (× 11 = 55).

L3 — Design: the acceptance's observable branch. A per-fetch dial counter
cannot live in the redirect policy (client-level, shared across concurrent
fetches), so S1 takes the structured-field-per-hop option: every redirect
response emits `redirect_hop` (1-based chain index) + redacted target +
status from inside the policy closure — beside the existing forbidden-host
WARN, in the extracted `ssrf_guard/redirect.rs` submodule. The limit becomes
`MAX_REDIRECT_HOPS = 10` (same value `Policy::limited` already used via
`default()`), and S2 takes the written-down branch: the ladder doc states
55 = 5 requests × 11 dials at production defaults, pinned by an arithmetic
test over `RetryBudget::default()`. No total-dials budget: enforcing one
needs per-fetch policy state the client cannot carry; stated in the PR.
