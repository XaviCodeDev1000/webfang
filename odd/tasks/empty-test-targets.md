# Empty test targets wired (#3335)

Branch: `chore/empty-test-targets` · Delivery: one PR, left OPEN unmerged
(owner order 2026-12-08: batch merge at the end). NOTE: this issue carries
no `status:approved`/`type:*` labels at HEAD — the PR metadata gate stays
red until the maintainer labels it at merge time. · Test runner:
`bash scripts/check_empty_test_targets.sh` +
`bash scripts/test_empty_test_targets.sh` + local gate.

## Specs

S1 — "`bash scripts/check_empty_test_targets.sh` exits 0 on `main` with
all four declared or explicitly justified."

S2 — "A new file gated on a non-default feature without
`required-features` turns the wired gate red, with the file and feature
named."

S3 — "The local gate's coverage report classifies the job as covered, in
part, or never touched — not silently absent."

S4 — "`scripts/test_empty_test_targets.sh` still passes (it is the guard's
own semantics harness)."

## Tasks

- T1 RED — guard wired into the gate failing at HEAD `055edb971` (six
  targets compile to zero tests in the default build).
- T2 GREEN — declare the gated targets, fix the guard's negation
  blindness, state the lane in the coverage TSV.
- T3 Close — verification battery + local gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Measurement at HEAD `055edb971`: the guard exists, is pure text
(offline, <1s), is run by no gate, and FAILS today naming SIX targets —
the four from the issue plus `ledger_spelling_identity_test.rs`
(crash-injection) and `mcp_feature_gated_tool_test.rs` (chromium,
webfang_mcp). Two of the six are guard false positives on negation:
`crash_injection_inertness_test.rs` is `#![cfg(not(feature =
"crash-injection"))]` (it HAS tests in the default build — declaring it
would break its purpose), and the MCP target is
`cfg(all(feature = "mcp", not(feature = "chromium")))` (tests present in
default). The guard's `gate_features` discards polarity.

L3 — Design: teach the guard polarity — `not(feature = "F")` is a
negative gate (empty in default iff F ∈ default; `required-features`
cannot express it, so the failure message names the real fix), bare
`feature = "F"` keeps today's rule byte-for-byte. Declare the four
positive-gated core targets (`checkpoint_resume_crash`,
`crash_matrix` completion, `ledger_spelling_identity`,
`sqlite_durability`) with `required-features` matching their gates;
the MCP target needs no declaration once polarity is read correctly.
Wire the guard into the gate's code lane beside the other repo guards
and name that lane in the TSV repo-guards note (S3).

L4 — RED observed (commit 1 `a3c1a707`): guard wired into the gate and
failing at HEAD naming six targets (the issue's four plus
`ledger_spelling_identity_test` and the MCP chromium target).
GREEN: polarity-aware gate (`not(feature)` is a negative gate — empty in
default iff the feature IS in default; the inertness and MCP shapes now
pass on their merits, harness cases 5–7 pin both directions); four
`required-features` declarations in webfang_core's manifest (crash_matrix
completed, resume-crash + ledger-spelling on crash-injection,
sqlite_durability on persistence); TSV repo-guards note names the lane.
Verified: guard exits 0 (37 gated targets checked); harness cases 1–8
pass; default build compiles with the declared targets excluded;
crash-injection/persistence feature builds compile the declared targets;
the inertness target RUNS in the default build (25 tests). Local gate
GREEN (PASS=52 FAIL=0 SKIP=4, exit 0, docs+CI lanes; the first run caught
the TSV note naming a script ci.yml does not wire — reworded without the
path token, harness green since). Risk: item 6 — the defect class itself
(a test target silently compiling to zero tests); the guard going red is
the failure mode, never a false green. Native assess over the committed
range: **high** / `review_due=true` (`high_risk`, shell_process on the
guard script) — lifecycle not entered and no consent requested, per the
owner's batch order (deferred to the merge moment, as #3312/#3314/#3323).
PR opened unmerged.

L8 — Native review lifecycle completed: fresh consent granted this
candidate only; `review-reliability` capture completed on first launch
(reviewer model per owner config `nvidia/nemotron-3-ultra-550b-a55b`);
state **approved**, findings R3-001/R3-002 (WARNING) and R3-003/R3-004
(SUGGESTION) all informational/non-blocking by the final capture — no
correction opened. Exact acknowledgement burned the authority
(`gentle-ai.review-acknowledged/v1`, `authority: burned`, lineage
`review-06d5acde7c0b616c`, consumed revision `77c2319f...`).
Review is informational only; delivery stays under ordinary
repository policy. PR remains open unmerged for batch merge.
