# T1B — the crash-injection harness behind the crash-injection feature gate

Objective: a release build must not carry the self-kill crash harness (the A0 execution finding: the mechanism was live and armed from env in release, and an unparseable `WEBFANG_CRASH_AT` spec was discarded silently). Compile gate + runtime guard + the invalid-spec warn. Issue: opened from the plan record's `T1B` line (PR-1b, S9/S15) — linked below.

Branch: `chore/t1b-crash-points-feature` @ `3ab24a31` (ff from `99471ded`; the pre-existing mission worktree — never duplicated). Delivery: one PR, red-first where a behaviour change exists (the invalid-spec warn), mechanical/structural for the gate. Test runner: `cargo nextest run`, feature combos via `--all-features` (fast gate) and plain (inertness).

## Specs

- **S1** (record, Tasks T1B, verbatim): "crash points behind `crash-injection` feature + test that fails if crash matrix runs without it; touches the CI crash matrix (`.github/`), coupled with T3; T4B and T9 do NOT depend on it (both use the current unconditional mechanism); T1B must later cover the T4B `crawl_loop` point and the T9 crash-matrix points once crash points move behind the feature; placed after T4B; if T1B merges before T9, T9 writes against the gated mechanism, otherwise T1B covers T9; the second merge owns the adaptation; gates feature flag".
- **S2** (owner decision, 2026-11-29): the minimum route — "T1B para crash points (feature gate + `warn!` en spec inválida)"; and the envseal lesson: "feature gate + guard de runtime, no solo el feature … 'That feature gate is *not* sufficient on its own'".
- **S3** (A0 execution evidence, obs 3655): the mechanism was live in release — valid `WEBFANG_CRASH_AT=post_fetch_pre_extract:1` self-killed the release binary (rc 137); `garbage-no-colon` and `pre_first_persist:notanumber` completed with zero output about the spec (silent discard).
- **S4** (S9): `.github/` authorized FOR THIS MISSION ONLY and only for the gate of that feature — no job reordering, no `needs` changes. Amendment (L4, owner 2026-11-29): `mutants.yml` is now IN scope too, because the mutation aggregator fails closed on any survivor (`mutants.yml:299-301`) and both `cargo mutants` invocations ran without the feature, so the PR would have gone red on its own gate. Still off-limits: any other workflow, any `needs:` change, any job reordering.
- **S5** (S11 gate commands + test-inventory): full gate set on the last commit; `docs/test-inventory.json` updated for new tests (regenerated).

## Decisions

- **Feature** `crash-injection` declared on `webfang_core`, default OFF.
- **Runtime guard via no-op stubs** (zero call-site churn): the module's internals (`ARMED`, `SEEN`, `parse_spec`, `kill_self`, `die_diagnostically`) are `#[cfg(feature = "crash-injection")]`; with the feature off, `hit`, `arm_from_env` and `is_armed_for` are no-op stubs — the env var is never read, nothing can self-kill. The 18 `hit()` call sites across 10 files and the single `arm_from_env()` in `main.rs` stay byte-identical.
- **Invalid-spec warn** (feature-on `arm_from_env`): a non-empty spec that fails to parse emits a structured `warn!` naming the variable — fail-visible, not fail-closed (the crash matrix keeps booting; the operator learns the spec was thrown away). Feature-off: no read, no warn.
- **Matrix test files** (`crash_matrix_test.rs`, `checkpoint_resume_crash_test.rs`, `resume_message_test.rs`): `#![cfg(feature = "crash-injection")]` — the matrix skips when the mechanism is not compiled in.
- **Inertness contract test** `#[cfg(not(feature = "crash-injection"))]` (new, unit-level + real-binary): with `WEBFANG_CRASH_AT` set to a VALID spec, the feature-off build must NOT self-kill and `is_armed_for` must stay false. This is the regression guard for the A0 finding: if anyone re-activates the module without the gate, this test fails.
- **CI gate (.github, limited to that gate)**: `ci.yml` test invocations at the two plain `--tests --profile ci` steps get `--features crash-injection`; the `--all-features` steps already carry it. Local fast gate: runs tests with `--all-features` already → no `scripts/` change (Lane D surface avoided by design).
- **Design decision D-T1B-1 (declared for the maintainer)**: the record's "test that fails if crash matrix runs without it" is honoured as the inertness contract + same-commit CI wiring, NOT as always-compiled matrix rows failing without the feature — the literal reading would fail every feature-off test build (including plain local `cargo nextest run` and the lib-only lane) and force a `scripts/` change outside this lane's surfaces.

## Tasks

- T1 · S2-S4 · inline · RED: real-binary inertness test (feature-off default build: env set, valid spec, no SIGKILL, structured silence) — fails at HEAD because the mechanism is live · commit RED
- T2 · S1-S4 · inline · GREEN: feature declaration + module gating + stubs + invalid-spec warn + matrix-file cfg gates + inertness unit tests · commit GREEN
- T3 · S1, S4 · inline · `.github/workflows/ci.yml`: `--features crash-injection` on the two plain `--tests --profile ci` invocations · commit (same PR, separate commit — CI only)
- T4 · S5 · inline · full gate set + `docs/test-inventory.json` regenerated + PR open (never merged by lane A)

## Log

- L1 — Owner's lane order: "DALE" (2026-11-29) after the A1 delivery; the owner's minimum route from the A0 correction stands (S2). `.github/` authorization is mission-scoped (S4).
- L2 — Worktree `chore-t1b-crash-points-feature` ff'd `99471ded` → `3ab24a31` (clean, ff-only; identity + `.envrc` verified, `reason=own-registered-target`); codedb reindexed (head matches), codegraph initialized (was missing).
- L3 — Map (CodeGraph): 18 `hit()` call sites across 10 files (incl. T4B's `AFTER_PERIODIC_CHECKPOINT` in `crawl_loop.rs` — the record's "T1B must later cover the T4B crawl_loop point" is automatic under module-wide gating); single `arm_from_env()` caller in `webfang_cli/src/main.rs`; 3 test files exercise the mechanism; CI runs the suite via `cargo nextest run --tests --profile ci` (two sites) and `--all-features` (two sites); the local fast gate runs tests with `--all-features` (no scripts/ change needed).
- L4 — Owner authorization for A3/T1B (verbatim): `.github/workflows/ci.yml` and `.github/workflows/mutants.yml` only, nothing else under `.github/`. Verified map from the owner: `ci.yml` needs exactly 5 hunks (test-core pre-build `:1447`, test-core nextest `:1472`, test-full helper-spec pre-build `:1541`, test-crossplatform nextest `:1668`, flake-detection helper-spec `:2785`), no `needs:` touched so `gate.needs` and `ci_fast_gate_coverage.tsv` do not move; and `mutants.yml:226`/`:362` run `cargo mutants` without the feature while the aggregator fails on any survivor (`:299-301`), so both invocations gain `--features crash-injection` or the PR turns its own gate red. The WIP (8 files, 219 insertions) was committed in two slices and the branch rebased `4655d758` → `a6bc9f7e` onto `origin/main` (clean, no conflicts); it was never pushed before the rebase, so no public history was rewritten.
