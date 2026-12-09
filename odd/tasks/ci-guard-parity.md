# CI/local guard parity (#3323 remainder)

Branch: `chore/ci-guard-parity` · Delivery: one PR, left OPEN unmerged
(owner order 2026-12-08: batch merge at the end) · Test runner:
`bash scripts/test_ci_gate_structure.sh` + local gate.

## Specs

S1 — "`scripts/ci_fast_gate.sh` runs the test-inventory check in the lane
that mirrors `repo-guards`, in a `--check` mode that does not write"
(measured at HEAD: already landed by #2559 — `check_test_inventory`
invoked in the gate; verified, not re-done).

S2 — "A test compares the guards the workflow jobs invoke with the guards
the local gate invokes, and fails when one is missing."

S3 — "The coverage report keeps naming what a lane covers **and** what it
does not, so a green local run is never read as more than it is."
(already true; unchanged)

## Tasks

- T1 RED — parity checker + harness section failing at HEAD naming the
  guards CI runs that the local gate does not.
- T2 GREEN — wire the cheap genuine gaps into the gate's code lane;
  remaining CI-only scripts become named, reasoned exceptions.
- T3 Close — verification battery + local gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Measurement at HEAD `055edb971`: acceptance 1 already landed (#2559).
Per-job extraction over the TSV-scoped (mirrored) jobs: `repo-guards`
invokes 104 scripts in CI, 48 of them absent from `scripts/ci_fast_gate.sh`;
`security` adds `check_advisory_policy` (already declared never-local in
the TSV). Genuine cheap gaps measured locally: `check_migration_evidence`
(0.5s), `check_toolchain_drift` (pure local text analysis) and their
harnesses, `test_no_ai_attribution` (8s), `test_miri_lane_invariants`
(11s), `test_topology` (0.06s), `test_eol_line` (0.4s),
`test_empty_test_targets` (0.15s), `test_external_link_workflow` (0.3s).
`test_guard_coverage` exceeds 120s locally — heavyweight exception.

L3 — Design: `scripts/check_guard_parity.py` (stdlib-only) computes, per
TSV-scoped job, the `scripts/*.sh` tokens its ci.yml block invokes, and
fails when one is neither invoked by `ci_fast_gate.sh` nor in the named
exceptions table (grouped by reason: security-audit (TSV-declared never
local), TSV-declared ci-only, release-flow machinery, harness-of-a-local
guard, heavyweight, merge-queue semantics, gate self-test, pr-validation
context). Stale exceptions fail too (exception no longer in CI, or now
wired locally), so the table cannot rot silently. Wired into
`test_ci_gate_structure.sh` as section S9 + a mutation self-test, per
that harness's every-guard-must-fail discipline. The lane-truth residual
the harness already declares (a lane column naming the wrong lane) is
unchanged; this closes the guard-inventory half.

L4 — RED observed (commit 1): checker named the 10 unmirrored guards
(`check_migration_evidence`, `check_toolchain_drift` + harnesses,
`test_no_ai_attribution`, `test_miri_lane_invariants`, `test_topology`,
`test_eol_line`, `test_empty_test_targets`,
`test_external_link_workflow`); mutation self-test 25 green from the
start (the checker can fail). GREEN: the 10 wired into the gate's code
lane (measured ≤12s each, ≈24s added); the other 35 CI-only scripts are
named exceptions by category (security-audit per TSV declaration,
TSV-declared ci-only, release-flow path-gated machinery,
harness-of-a-local-guard, heavyweight measured >120s, merge-queue
semantics, gate self-test, pr-validation context) — each stale-proofed
by the checker's second assertion. Harness: 62 assertions + 24
self-tests green. Local gate GREEN on the auto-selected docs+CI lanes
(PASS=20 FAIL=0 SKIP=24 — a scripts-only diff classifies non-code, so the
code lane's new invocations were verified by direct timed runs, all exit
0, while S9 + self-test 25 ran in-gate via the structure harness). Risk: item 5 —
CI configuration/tooling only (no product code); a parity false-positive
class would fail the gate loudly, never silently green. Native assess
over the committed range: **high** / `review_due=true` (`high_risk`,
shell_process on the new checker + gate script) — lifecycle not entered
and no consent requested, per the owner's batch order (deferred to the
merge moment, as #3312/#3314). PR opened unmerged.

L10 — Native review lifecycle completed: fresh consent granted this
candidate only; `review-reliability` capture completed on first launch
(reviewer model per owner config `nvidia/nemotron-3-ultra-550b-a55b`);
state **approved**, findings R3-001..005/R3-007 (WARNING) and
R3-006/R3-008 (SUGGESTION) all informational/non-blocking by the
final capture — no correction opened. Exact acknowledgement burned
the authority (`gentle-ai.review-acknowledged/v1`, `authority:
burned`, lineage `review-6d6db29ad8b3d106`, consumed revision
`b55601ac...`). Review is informational only; delivery stays under
ordinary repository policy. PR remains open unmerged for batch merge.
