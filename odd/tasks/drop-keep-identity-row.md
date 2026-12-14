# Drop→Keep identity row (#3390)

Branch: `test/drop-keep-identity-row` · Delivery: one PR, left OPEN
unmerged (owner order 2026-12-08: batch merge at the end). NOTE: this
issue was created by the agent under that order and carries no
`status:approved` label by design (never self-approve) — the PR metadata
gate stays red until the maintainer labels it. ·
Test runner: `cargo nextest run -p webfang_core --test resume_identity_binary_test`.

## Specs

S1 — "A Drop→Keep row drives the real binary end to end and asserts the
stored keys are resolved (not re-driven), expectations derived from the
policy values, never literals."

## Tasks

- T1 RED — row 5 test failing at HEAD `055edb971` if the alignment is
  one-directional (recorded either way: pass = machinery symmetric,
  test-only slice; fail = product fix in the same slice).
- T2 GREEN — row lands green (product fix only if the row exposes a gap).
- T3 Close — verification battery + local gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Triage at HEAD `055edb971`: `resume_identity_binary_test.rs` pins
Drop→Drop (row 1), Keep→Drop resolution (row 2), Keep→Drop collapse
(row 3) and the misdeclared control (row 4). The reverse direction —
a checkpoint written under Drop (the shipped default) resumed under an
explicit `--dedup-query-policy keep` — has no row: whether the alignment
re-keys in that direction through the binary is unproven, and it is the
direction an operator hits when they OPT INTO keep on an existing
checkpoint.

L3 — Design: mirror row 2 with policies exchanged. Run 1 under the
default identity; seed the same records back under Drop keys declaring
Drop (truthful precondition); resume with `--dedup-query-policy keep`
and a trace; assert no re-drive of committed pages, one alignment report
(stored=drop, active=keep, rekeyed=stale count, merged=0), the written
checkpoint declaring keep with no stale Drop keys, and committed
lifecycle preserved under the new identity. Expectations derive from
`DedupQueryPolicy` values (`moved_keys`, `dedup_key`), never literals.

L4 — Measured, not assumed: row 5 PASSES on current code (commit 1) —
the alignment machinery is already symmetric Drop→Keep through the
binary (rekeyed from each record's own `url`, no re-drive, stale aliases
resolved on disk, report emitted). This slice is therefore coverage
completion only: no product change was needed and none is claimed. The
row's teeth are the same as rows 2–4 (hits unchanged, alignment fields
exact, declared policy flips to keep on disk). Full file: 28/28.
Local gate + PR body record the observed result. Risk: item 6 — a
test-only change; the risk it retires is the unproven direction itself.

L5 — First gate attempt: the slice's test commit made the generated
inventory's per-file test_count stale (4→5); `python3
scripts/ci_test_inventory.py` regenerated `docs/test-inventory.json`
in the same slice, `check_test_inventory.sh` exits 0. The nextest leg
did NOT run any test failure: the build died on `No space left on
device` (plus a linker bus error from the full disk); no test verdict
existed. Disk pressure cleared without touching repository files;
re-running the full gate.

L6 — Full gate re-run (commit 3): PASS=49 FAIL=1 SKIP=3; every step
green except nextest integration, whose only 2 failures are the known
fail-if-flaky `common::spawn_latency_budget::a_failing_attempt_reports_
its_own_verdict` + `a_healthy_attempt_returns_without_paying_the_budget`
(`ssrf_rfc1918_e2e_test`, repo-documented spawn-latency flake under
load; nextest retried both into passes but `flaky-result = fail`
rejects a test that only passes on retry). The generated-inventory drift
is resolved. NO test related to this slice failed. The two failed tests
pass in isolation: 2 passed, 23 skipped, both verdicts reproduced.
Recorded honestly; no retry-until-green. Known environmental failures
for any re-check: those two exact test names on
`cargo nextest run -p webfang_core --test ssrf_rfc1918_e2e_test`.
Every other leg, including fmt, clippy -D warnings, full nextest
integration with 5610 passed, and cargo check per the gate, is observed
green. Rustdoc was SKIPPED by the gate (no crates/*/src change); no
doc verdict is claimed.

L7 — Native assess over the committed range (base 055edb971,
committed-only, before the trailing doc commit): **high** /
`review_due=true` (`high_risk`, shell_process on
`crates/webfang_core/tests/resume_identity_binary_test.rs` — the test
drives the real binary). Lifecycle not entered and no consent requested,
per the owner's batch order (deferred to the merge moment, as with
#3312/#3314/#3323/#3335/#3389/#3388). `cargo check` + `cargo fmt
--all -- --check` green (warnings only, no errors); inventory drift
green. Full-gate exception above stands; not claiming a full-gate pass.
PR opened unmerged.

L8 — Native review lifecycle completed: fresh consent granted this
candidate only; `review-reliability` capture completed on first launch
(reviewer model per owner config `nvidia/nemotron-3-ultra-550b-a55b`);
state **approved** with zero findings. Exact acknowledgement burned
the authority (`gentle-ai.review-acknowledged/v1`, `authority:
burned`, lineage `review-bcb5bcdec6f07c40`, consumed revision
`e65ea703...`). Review is informational only; delivery stays under
ordinary repository policy. PR remains open unmerged for batch merge.
