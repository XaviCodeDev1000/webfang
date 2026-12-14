# PR 5 — drain the audit hygiene backlog

Slice 5 of the five-PR CI/CD audit remediation. Issue: #3155 (approved). Parent: #3149.
Branch `chore/ci-hygiene`, base `main` @ `7e8d2474`, worktree `~/Projects/Rust/webfang-worktrees/chore-ci-hygiene`.

This is the PR that "must not leave the two orphaned findings behind (S6 and the rest of S7)".

## Order is not negotiable

The issue states it plainly: the cleanup lands **before** the gate. "Gating before the cleanup lands a red gate —
that is why the order is not negotiable." Every mechanical fix is therefore a commit of its own that must be green
*before* the gate commit flips.

## Specs (verbatim)

S1 (commit 1a — shellcheck quoting). "Quote the variables behind the 30 shellcheck findings (`seed_recipe.sh` 6,
`ci_fast_gate.sh` 6, `test_seed_publish_atomicity.sh` 4, `test_artifact_llm_bundle.sh` 2, `seed_target.sh` 2, 8 more
with 1 each)."

S2 (commit 1b — SC-09). "Move the **19** SC-09 expressions out of `run:` into `env:`: `ci.yml:2479, 2657, 2810`;
`release.yml:298, 307, 1045`; `mutants.yml:229, 233, 287, 288, 290, 309, 310, 311, 364, 368, 373, 374, 375`.
Proof: `zizmor --offline` already reports two of them (`mutants.yml:229`, `:233`) as medium `template-injection`."

S3 (commit 2 — the gate). "`actionlint -no-color` into `repo-guards`, with a baseline file for anything not
mechanical (pattern: `scripts/check_intra_crate_direction_allowlist.txt`)."

S4 (orphan A — timeouts). "reach **22/22 jobs** with `timeout-minutes`: `ci.yml: clippy`; all four
`pr-validation.yml` jobs (`auto-label-type`, `auto-label-semantics`, `validate`, `breaking-surface`);
`sanitizers.yml: miri, lsan`; `bug-discovery.yml: poisoned-env, discovery-gate`; `mutants.yml: report`;
`stale.yml: stale`."

S5 (orphan A — concurrency). "**9/9** workflows with workflow-level `concurrency:`: `sanitizers.yml`, `stale.yml`,
`pr-validation.yml` (`cancel-in-progress: true` — it never cancels a superseded run today), `bug-discovery.yml`,
`external-link-report.yml`."

S6 (orphan B — permissions and fork labelling). "Add workflow-level `permissions:` to `benches.yml` and
`bug-discovery.yml` (only job-level today). Delete the dead global block in `pr-validation.yml:9-10`
(`pull-requests: read`, `issues: read`); all four jobs re-declare their own. Guard the
`POST repos/$REPO/issues/$PR_NUMBER/labels` in `scripts/auto_label_type.sh:175` for fork PRs, where the read-only
`pull_request` token makes the labeler fail silently under `continue-on-error: true` (`pr-validation.yml:44`)."

S7 (refuted sub-claim — must NOT be carried). "Do not carry this audit sub-claim: "`ci.yml:release` inherits implicit
permissions" is refuted — `ci.yml:2329` declares `permissions: contents: read`."

S8 (also here). "`sanitizers.yml`: pin `nightly` to the date `ci.yml:2455` uses, cache the Miri sysroot, drop the Miri
module set that `ci.yml:miri-infra-*` already covered three hours earlier. / Stagger the Monday crons: `mutants` /
`sanitizers` / `fuzz` all 03:00 UTC; `bug-discovery` / `stale` 06:00; `ci-health` / `external-link-report` 07:00. /
`gh issue list --limit 100` (`ci.yml:2175, 2179, 2186, 2190, 2200`; `ci-health.yml:425, 434, 542, 569`); `nasm nasm`
(`ci.yml:1807`); missing `apt-get update` (`sanitizers.yml:68`, `fuzz.yml:60`, `mutants.yml:208, 341`); the four stale
comments (`ci-health.yml:69`, `cache-hygiene.yml:9`, `stale.yml:9-10`, contradicted by `stale.yml:33`). / Guard
messages that name the `export` requirement (`scripts/githooks/identity-gate.sh:71` and the
`check_target_isolation.sh` caller) with their tests updated."

S9 (carried from PR 2's review, R3-02). Fail closed when `.github/support.json` is missing, and name the **actual**
source of the derived lineage instead of always claiming `support.json`. Measured cost of the fatal path in
`scripts/test_release_provenance.sh`: PASS=89 FAIL=0 → PASS=83 FAIL=6 (rows I.1, I.2, I.7 build synthetic repos
without the inventory). Owner decision: fail closed.

S10 (born from a real failure — PR #3187). A static guard that fails when a job uses `./.github/actions/*` **before**
`actions/checkout`. The runner resolves a local action's files before any step runs, so such a composite can never
supply its own source; CI caught it in 4 seconds only because three jobs adopted the composite in the same push.

## Tasks

| ID | Task | Spec | Commit |
|---|---|---|---|
| T1 | Quote the 30 shellcheck findings | S1 | `chore(scripts): quote the variables shellcheck flagged` |
| T2 | Move the 19 SC-09 expressions into `env:` | S2 | `ci: move template expressions out of run blocks` |
| T3 | `actionlint` gate in `repo-guards` + baseline file | S3 | `ci: gate actionlint with a shrinking baseline` |
| T4 | 22/22 timeouts | S4 | `ci: complete the per-job timeout inventory` |
| T5 | 9/9 workflow concurrency | S5 | `ci: give every workflow a concurrency policy` |
| T6 | Permissions + dead block + fork labelling guard | S6 | `ci: scope permissions and stop the fork labeler failing silently` |
| T7 | Misc hygiene (S8) | S8 | `chore(ci): stagger crons and fix the small documented defects` |
| T8 | R3-02 fail-closed inventory | S9 | `fix(release): refuse to guess the lineage when the inventory is missing` |
| T9 | Local-action ordering guard + wiring + tests | S10 | `ci: guard that no local action runs before checkout` |

## Constraints

- **Anchors in this document come from the issue** and were written against a base that has since moved (PRs #3187
  and #3191 changed `ci.yml` substantially: `toolchain` retired, `release` deleted, `doc-quality` scoped). Every line
  number above must be re-resolved in the tree before editing, and the resolved anchor recorded in the Log.
- **PR 4 (#3191) is unmerged while this branch starts.** Its `ci.yml` edits overlap T3/T4/T5/T7. Work in this order:
  T8 and T9 first (they touch `scripts/` only, plus the guard wiring), then rebase on the merged main and take the
  `ci.yml`-touching tasks. Rebasing unpushed commits is allowed; rewriting pushed history is not.
- Do not touch `CHANGELOG.md`, `docs/` (unless a task names it) or `evidence/` frozen records.
- English only in every artifact.

## Log

L1 (user, verbatim): "ok"
L2 (bootstrap): worktree created from `origin/main` `7e8d2474`; identity manifest written; name proxy MATCH. `.env`
not copied (host refuses agent access); `.envrc` written by the owner per tree.

L3 (T8, S9 — R3-02). `scripts/check_release_provenance.sh`, L1.3: the inventory is now MANDATORY for a
non-prerelease tag. The `if [[ -f "$support_inventory" ]]` guard — validate only when the file exists, else fall
back to `main` in silence — is now an unguarded failure:
`::error::L1.3 Lineage: .github/support.json is missing or unreadable, so the lineage for tag $PROV_TAG cannot be
derived without the inventory. Fix (or restore) the inventory; refusing to assume main.`
The malformed-`lines` failure is byte-for-byte unchanged and still fires after it. `EXPECTED_LINE_SOURCE` names the
ROUTE that produced the lineage — `support.json:<branch>`, `default:main`, `default:main (rc channel)` — and it is
printed in the proceed banner (`source=`), written to `GITHUB_OUTPUT` (`expected_line_source=`) and named in the
L1.3 ancestry failure, which no longer claims a support.json reading for a default:
`... (expected line $EXPECTED_LINE for tag $PROV_TAG, source: $EXPECTED_LINE_SOURCE) ...`.
Fixtures: `write_support_inventory <minor>` in `scripts/test_release_provenance.sh` writes the `branch: null` line a
proceed-path row needs. The brief named I.1, I.2 and I.7; the fatal path also aborts I.11, I.13, I.14 and I.15
(each must reach the lineage block, and I.11's `validated_commit` extraction kills the whole file under `set -e`
when its preflight fails), so all seven carry the fixture — no assertion was changed. New row I.18 pins absence:
exit 1, L1.3 clause, message names `.github/support.json` + missing/unreadable, no `not an ancestor` verdict, empty
`GITHUB_OUTPUT`, no proceed banner.
Counts: 89/0 before → 90/5 RED with the tests alone → 95/0 after. The sixth assertion the spec counts
(`no lineage verdict printed`) PASSES on the pre-fix code: the silent path exits 0 and prints no verdict at all, so
it is the other five assertions that carry the failure.

L4 (T9, S10). New `scripts/check_local_action_order.sh` + `scripts/tests/test_local_action_order.sh` (17
assertions: correct order, local action before checkout, local action with no checkout, no local action, an
unreadable `steps:` shape, `.github/actions/*/action.yml` not scanned, zero workflows).
Scanner shape: one `awk` pass per workflow (a pre-commit guard cannot require a YAML tool), EXACT about GitHub's
columns instead of guessing — `jobs:` at column 0, `<job-id>:` at 2, `steps:` at 4 (block form only), one `- `
step item per step at 6, a step's `uses:` either inline there or on its own 8-space line, continuations at 8
(`key:`) and nested values at >= 10. Per job it records the step ordinal of the first `actions/checkout@…` and of
the first `./.github/actions/…`; a local action whose ordinal is not AFTER the checkout one (including "no
checkout at all") is a violation naming file, job, action and both ordinals. Scope is declared in the header:
`.github/workflows/*.yml|*.yaml` only — a composite under `.github/actions/` is not a workflow and is resolved
before the calling job's first step.
Fail-closed (exit 1, naming the file): missing `.github/workflows`, zero workflow files found, unreadable file, no
`jobs:` block at column 0, an inline/flow `steps:` value, or a line inside `steps:` that is neither a 6-space `- `
item nor a continuation. Non-vacuity measured against the real files: deleting every `actions/checkout` line from
copies of `ci.yml` + `cross-platform-sandbox.yml` in a temp fixture made the guard name all five real local-action
jobs (rc 1); the untouched tree is 19 workflows, rc 0.
Wiring: `scripts/githooks/static-guards.sh` GUARDS (pre-commit, unconditional); `scripts/ci_fast_gate.sh` lane_ci
(unconditional — the lane a `.github/workflows/**`-only change lands in) and lane_fmt_and_guards (guard + its
harness — a `scripts/**` change classifies as code, so it never reaches lane_ci; the FULL lane runs both); and the
`repo-guards` row of `scripts/ci_fast_gate_coverage.tsv`. `scripts/test_ci_gate_structure.sh` green (28 assertions,
10 self-tests); `scripts/test_ci_fast_gate.sh` 98 ok / 0 fail.
OPEN, needs a surface outside this leg: `scripts/test_guard_coverage.sh` (run by the required `repo-guards` CI job)
enumerates `scripts/check_*.sh` reachable from a workflow/justfile/mise.toml. This guard is wired only in
pre-commit and the local fast gate, so it now reports `unwired-guard: check_local_action_order.sh`. The only
completions are naming it in `.github/workflows/ci.yml` (PR #3191 owns those files in this leg) or one
`unwired-guard` line in `scripts/guard_coverage_baseline.txt` (outside this leg's allowed surfaces). Parent
decision pending; the guard and its harness are complete and green.

L5 (decision — the T9 guard is sequenced behind #3191, not baselined). Wiring the order guard only into
pre-commit and the local fast gate leaves it invisible to `scripts/test_guard_coverage.sh`, which the required
`repo-guards` job runs: `unwired-guard: check_local_action_order.sh is reachable from no workflow, justfile or
mise.toml task`. Three completions were offered — a baseline line, a `ci.yml` step now, or a red CI. None is taken:

- A baseline line would create a gate-acknowledged exception for a guard whose entire purpose is to run in CI. That
  is the blind spot this guard was born from.
- A `ci.yml` step now collides with unmerged #3191, which owns that file.

So the work is committed locally and **not pushed** until #3191 merges; then this branch rebases on the merged
`main` and adds the `ci.yml` step in the same leg, so the guard lands wired in one move. Nothing red is exposed, and
no exception is registered.

L6 (T1, S1 — the spec's premise is factually false, so the task was re-scoped to the measured tree).
S1 says "Quote the variables behind the 30 shellcheck findings". Measured with the same invocation CI uses
(`shellcheck -x -f gcc scripts/*.sh scripts/tests/*.sh scripts/githooks/*.sh`, shellcheck 0.11.0), the 30 findings are:

| code | before | what it actually is | after |
|---|---|---|---|
| SC2034 | 18 | assigned-but-never-read variable — **not** a quoting defect | 10 |
| SC2046 | 4 | "quote this to prevent word splitting" — the only quoting findings | 0 |
| SC2012 | 4 | "use find instead of ls" | 4 |
| SC2010 | 4 | "don't use `ls \| grep`" | 0 |
| **total** | **30** | | **14** |

Three further arithmetic facts the spec gets wrong: the per-file breakdown it gives sums to **28**, not 30 (there are
**10** single-finding files, not 8); `test_artifact_llm_bundle.sh` — named by the spec — is **outside this leg's
allowed edit surfaces** (as are `breaking_surface_lib.sh`, `check_miri_lane_invariants.sh`, `seed_recover.sh`), which
is 5 findings; and the repo's live gate lints **`scripts/*.sh` only** (`ci.yml`'s "Lint GitHub Actions workflows and
shell scripts" step), never `scripts/tests/` or `scripts/githooks/` — that is why this leg's wider invocation is safe
here: those two directories hold **0** of the 30 findings today.

Worse than the arithmetic: **all four codes are already ignored wholesale** by the gate
(`SHELLCHECK_IGNORE=(SC2010 SC2012 SC2027 SC2034 SC2046 SC2086 SC2126 SC2129)`, declared in `ci.yml`, mirrored in
`ci_fast_gate.sh` twice and in `.pre-commit-config.yaml`). A "quoted" or "unquoted" SC2046 therefore changes **no gate
verdict** until the ignore list shrinks. That is what the new baseline file is for, and it is why the entries are
per-finding instead of per-code.

Fixed (16). SC2046 4 (`ci_fast_gate.sh`, `targeted_cargo`): the four call sites spelled
`cargo … $(printf -- '-p %s ' ${pkgs[@]})` and relied on word splitting to fan the substitution back out into
`-p <pkg>` pairs — the fan-out lived in the string, not at the call site. Replaced by ONE explicit `pkg_args=()`
array built with `for pkg in "${pkgs[@]}"; do pkg_args+=(-p "$pkg"); done` (the semantically identical fix, stated
instead of implied), which also made the four `# shellcheck disable=SC2068` guards unnecessary and they are gone.
SC2010 4 (`test_seed_publish_atomicity.sh`): `ls -A <dir> | grep -qv '^\.'` and `| grep -c '^\.retired'` replaced by
one `count_entries <dir> <prefix>` helper that counts what a glob sees (`for entry in "$dir/$prefix"*`, rejecting the
literal pattern via `-e`/`-L`, so no `nullglob` state is touched). An empty prefix is exactly the "not a dotfile" set
a bash glob can reach. Equivalent by construction on the fixture names, and measured beyond the harness: on a scratch
tree holding dotfiles, a real seed, `.retired` ×2, `.retiredfoo`, names with spaces and a **broken symlink**, the
helper and the old idiom agree at every step (0, 0, 0/1, 1, 4, 5/2, 6/6). SC2034 8: dead variables deleted (below).

Baselined (14) in `scripts/shellcheck_baseline.txt`, one entry per finding, keyed `path:SCxxxx:symbol` (never a line
number — line citations rot), in the pattern of `check_intra_crate_direction_allowlist.txt`. Two camps:
**consumed indirectly** (6): the five `SEED_RECIPE_*` values `seed_recipe.sh` parses and `seed_publish.sh` /
`seed_target.sh` read after sourcing it (not exported on purpose: they must not leak into the build environment), and
`SUPPORT_JSON` in `test_support_drift.sh`, which the `declared_minors` function extracted from `check_support_drift.sh`
and `eval`'d by `run_producer` reads (that gate cannot be sourced as a whole, it *runs* when sourced). **Correct but
unfixable in this leg** (4): `subject`, `end`, `SCRIPT_DIR`, `out` are genuinely dead, in four files outside the
allowed edit surfaces; each reason names its one-line removal so the entry is removable. SC2012 4 are deliberately
left: the `seed_target.sh` pair is a `LC_ALL=C sort`-normalised comparison whose only `find` equivalent needs **GNU
`find -printf '%f\n'`** (absent on BSD/macOS — the replacement would cost portability, not gain it), and the two test
sites count entries in fixtures the test itself created, where the number is the assertion. Verified no uncovered and
no stale entry: 14 findings, 14 entries, per-`path:code` counts equal (`seed_recipe.sh:SC2034` 5/5,
`seed_target.sh:SC2012` 2/2, the rest 1/1).

Deletions, each with the evidence nothing reads it: `ai_changed` and `lock_changed` from the 14-key pre-initialisation
in `ci_fast_gate.sh` (`grep '\${*ai_changed\|\${*lock_changed'` on the file → none); both stay in `CLASS_KEYS`, so the
MISSING_KEYS assertion still proves the classifier emits the whole contract — only the dead assignments went.
`local h` in `seed_recipe_resolve_homes` (`h` appears nowhere in the function). `n1` in `test_breaking_surface.sh`
(`grep -rn '\bn1\b'` → none; the case uses `many`). `t2` in `test_ci_metrics.sh` (`grep -rn '\bt2\b'` → none; the
control row uses `t1` twice). `header` from `check_ci_wiring`'s `local` list in `test_release_pins_wiring.sh`
(`grep '\$header\b'` → none; `script` is the one read). `CARGO_INCREMENTAL=0` in `test_seed_clone_modes.sh` and
`test_seed_partial_clone.sh` (`grep -n CARGO_INCREMENTAL` → none afterwards): a bare, **unexported** assignment on the
line after `KEY=...`, read by nothing in the script and invisible to every child process — while the sibling
harnesses (`test_seed_publish_atomicity.sh`, `test_seed_contamination.sh`) spell it `export CARGO_INCREMENTAL=0`, and
`seed_compat_key.sh` states the recipe pins the value for the build it runs. So the intent was probably a lost
`export`; making it one is a real behaviour change (a child env that has none today), so this leg deletes the dead
assignment and records the divergence instead of choosing for it.

Inline suppressions: **0 added**. 4 removed (`# shellcheck disable=SC2068` ×4 in `ci_fast_gate.sh`, obsolete once the
array replaced the unquoted expansion). Suppression count in that file: 5 → 1.

Baseline-file contract, stated in its header: every entry is REMOVABLE (a finding that is gone must take its entry
with it) and a **NEW finding not listed must fail the gate** — no line may be added merely to restate the message.
The wire-in is NOT in this leg: it means dropping SC2010/SC2012/SC2034/SC2046 from `SHELLCHECK_IGNORE`, which is
declared in `.github/workflows/ci.yml` (forbidden here) and `.pre-commit-config.yaml`; it belongs to S3, which is why
the header names it as the replacement for those four codes rather than pretending the file gates anything today.

Verification (all foreground, absolute worktree):
- `shellcheck -x -f gcc scripts/*.sh scripts/tests/*.sh scripts/githooks/*.sh` → rc 1, **30 → 14 findings**, drop = the
  16 fixed above, 0 new; the 14 remaining are exactly the 14 baseline entries.
- `bash -n` on all 8 edited scripts → rc 0 each.
- `bash scripts/test_ci_gate_structure.sh` → rc 0 (28 assertions, 10 self-tests).
- `bash scripts/githooks/static-guards.sh` → rc 0 (8 guards).
- `bash scripts/ci_fast_gate.sh --dry-run` → rc 0, GREEN, PASS=0 FAIL=0 SKIP=3. It classified this change as
  `code changed outside known crates -> workspace scope`, so it never reached `targeted_cargo`; the harness does.
- `bash scripts/test_ci_fast_gate.sh` → rc 0, **98 ok / 0 fail**, and its stub log records the argv under test
  (`cargo check -p webfang_core --all-targets --all-features`, `clippy -p webfang_core …`, `nextest run -p
  webfang_core --all-features --lib`). Differential check outside the tree, never committed: the HEAD expression and
  the new array produce the SAME argv for 1, 2 and 3 packages.
- `bash scripts/test_seed_publish_atomicity.sh` → rc 0, PASS=31 FAIL=0 (includes the three rewritten assertions).
- `bash scripts/test_seed_clone_modes.sh` → rc 0, 8/0. `bash scripts/test_seed_partial_clone.sh` → rc 0, PASS=6 FAIL=0.
- `bash scripts/test_seed_recipe_coherence.sh` (the harness of `seed_recipe.sh`) → rc 0, 46 ok / 0 fail.
- `bash scripts/test_breaking_surface.sh` → rc 0, PASS=63 FAIL=0. `bash scripts/test_ci_metrics.sh` → rc 0, PASS=20
  FAIL=0. `bash scripts/test_release_pins_wiring.sh` → rc 0, 7/7. `bash scripts/test_support_drift.sh` → rc 0, 69/0.
- Not run: `scripts/test_seed_contamination.sh` — a second harness of `seed_recipe.sh`, but it performs a real
  `cargo build --workspace` inside a clone of the repo; the edit it would exercise is a deleted unused local.
  `scripts/test_split_tests.sh` — the file is unchanged (its one SC2012 is baselined).
