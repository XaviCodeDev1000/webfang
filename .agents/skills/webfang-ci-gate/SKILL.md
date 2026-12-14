---
name: webfang-ci-gate
description: "Trigger: ci_fast_gate, local gate, coverage report, pre-commit, identity gate, PR metadata gates, merge queue, breaking surface, hooks, gate.needs, lane. Run the webfang local gate and the PR/merge runbook; complement Engram #2980/#2309/#2316."
license: Apache-2.0
metadata:
  author: webfang
  version: "1.2"
---

## Activation Contract

Activate before pushing or opening a PR, when running `scripts/ci_fast_gate.sh`, interpreting
its coverage report, replicating the pre-commit gate, or deciding which CI job to run by hand.
Skip for read-only exploration.

## Hard Rules

- `--all-features` is mandatory for clippy/check: `chromium`-gated code otherwise looks dead and
  `clippy --fix` would delete it. Never run `clippy --fix` against a narrower feature set.
- A bare `cargo fmt` is a fixer (rewrites the tree, exits 0 regardless); green from it is not
  evidence. Verify with `cargo fmt --all -- --check`.
- Read the coverage report before pushing: for every `NOT covered` job you touched, run that
  job's check by hand. The local gate mirrors `gate.needs`, not the whole workflow.
- `pre-commit` has three gates: `identity-gate.sh` first and `static-guards.sh` second (both
  **fail-closed**; missing `.worktree-identity`, inherited `CARGO_TARGET_DIR`, detached HEAD or
  any static-guard violation deny the commit), then `review-gate.sh`, fail-open for review verdicts.
  A green review gate is not a green commit.
- Run the four cargo commands by hand before push — the hook does NOT run them:
  `cargo check` + `cargo clippy --all-targets --all-features -- -D warnings
  -W clippy::cognitive_complexity -W clippy::too_many_lines` + `cargo fmt --all -- --check` +
  `env RUSTDOCFLAGS=-D warnings cargo doc --workspace --all-features --no-deps`.
- Shell harnesses in `scripts/tests/` are not wired into `ci_fast_gate.sh` lanes. When scripts or
  hooks change, run `bash -n`, `shellcheck` and the relevant harnesses by hand.
- Deliberate local exceptions (toolchain, artifact-guards, full security, test-full depth) are
  partial/never-covered by class; do not treat a local GREEN as full CI equivalence.

## Decision Gates

| Situation | Action |
| --- | --- |
| Docs-only change | docs lane; still read the coverage report |
| Code change | code lane runs nextest for selected crates only (`test-core` partial); run affected module tests |
| `--all-features` workspace run needed | full lane (`test-full`) |
| Coverage names a job you touched as NOT covered | run that job's check by hand before push |
| Identity gate denies the commit | write the manifest with `scripts/worktree_identity.sh` or load direnv; never bypass the hook |
| Scripts or hooks changed | run the `scripts/tests/` harnesses by hand, alongside the normal gate |
| Opening or fixing a PR | five metadata gates below; the linked issue must carry `status:approved` first |
| Merging | `scripts/merge-when-green.sh <PR> --queue`; never `--auto`, `--admin` or a strategy flag |

## PR gates and merge runbook

The required job `Validate PR metadata` enforces five gates:

1. **Linked issue** in the body: `Closes #N` / `Fixes #N` / `Resolves #N`. A partial slice of an
   umbrella uses `Closes part of #N`: it passes validation and does NOT close the issue (a bare
   `Closes #N` auto-closes it mid-plan).
2. **The linked issue carries `status:approved`** before the PR opens. Protected label: never
   self-approve. If the PR opened first, validation does not re-evaluate on its own:
   `gh run rerun <id> --failed`.
3. **Exactly one `type:*` label**, from the map in `scripts/auto_label_type.sh` (`--map` prints
   it), applied from the PR title by the auto-label job.
4. **Conventional branch name**; the regex lives in `pr-validation.yml`, never restate it.
5. **No AI attribution** in any commit of the PR.

Before the PR: the gate GREEN with its coverage read, `git diff --stat main...HEAD` reviewed, one
`type:*` label, an approved linked issue, English only, `CHANGELOG.md` untouched.

**Merge:** `scripts/merge-when-green.sh <PR> --queue` waits for the required checks, enqueues and
polls to `MERGED`. The queue is the normal path to `main` (no direct merge); never `--auto`,
`--admin` or a strategy flag. `BEHIND` is not fatal. Batches are queue groups: same base, disjoint
files (`scripts/ci_pr_overlap.sh`); the queue does not resolve conflicts.

**Watcher fallback:** on exit 4 with `mergeStateStatus` CLEAN and every required context green in
the rollup, enqueue with a bare `gh pr merge <N>` and poll to `MERGED`. It replaces the waiting,
never the verification — an unreported context is the #1011 false-green mode.

**Breaking change:** the `!` must sit on the surface the lander keeps (the commit subject for one
commit, the PR title for several). `merge-when-green.sh` refuses `type!(scope):` (exit 5) and a
footer-only `BREAKING CHANGE:`. The `breaking-surface` CI check and the local guard share
`scripts/breaking_surface_lib.sh`; the merge method is read from `.github/merge-queue.json`.

**Hooks:** `git config core.hooksPath scripts/githooks` on a fresh clone; `pre-commit` = identity +
static guards + review, `pre-push` = review + main-push gate. Wait for CI with `gh run list
--workflow=ci.yml …`, never `gh run watch` under a short timeout; a timed-out push may have landed
(verify with `git ls-remote`).

## Execution Steps

1. Run `bash scripts/ci_fast_gate.sh`; let the classifier pick the lane.
2. Read the ending coverage report (covered / partial / never, per `gate.needs`).
3. Run every NOT-covered job you touched by hand; run affected-module nextest.
4. Run the full pre-commit gate (four commands above) before committing.
5. Re-read `git diff --stat main...HEAD`: only expected symbols/files changed.

## Output Contract

Return: lane run, gate verdict (GREEN/RED), the coverage report's covered/partial/never breakdown
for jobs you touched, and the hand-run checks performed for NOT-covered jobs.

## References

- `references/sources.md` — Engram #2980/#2309/#2316 queries + local sources of truth.
- `../../../scripts/ci_fast_gate.sh` — lane-aware local gate.
- `../../../scripts/ci_fast_gate_coverage.tsv` — coverage declaration mirrored to `gate.needs`.
- `../../../scripts/test_ci_gate_structure.sh` — drift guard (TSV ↔ `gate.needs`).
- `../../../scripts/githooks/identity-gate.sh` — fail-closed first gate in `pre-commit`.
- `../../../scripts/merge-when-green.sh`, `../../../scripts/ci_pr_overlap.sh`,
  `../../../scripts/auto_label_type.sh`, `../../../scripts/breaking_surface_lib.sh`,
  `../../../.github/workflows/pr-validation.yml` — PR gates, batching, labels, breaking surface.