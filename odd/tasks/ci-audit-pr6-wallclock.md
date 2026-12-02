# PR 6 — take the serialization out of the CI wall clock

Issues: #3206 + #3207 + #3208 (all `status:approved`). Branch `ci/wallclock-wave`, base `main` @ `1bfd57ee`, worktree `~/Projects/Rust/webfang-worktrees/ci-wallclock-wave`.

## Specs

S1 (#3206, `coverage`). "`coverage` declares `needs: [test-full]` (`ci.yml`) and consumes **nothing**
from it: zero `actions/download-artifact`, zero artifact references, no shared files. It is pure
serialization, and both are among the heaviest jobs in the repo."

```yaml
coverage:
  needs: [change-scope]
  if: needs.change-scope.outputs.run_code_jobs == 'true'
```

"The `if:` is not optional: `coverage` is a `gate.needs` producer and the gate's narrow branch
requires it **exactly `skipped`** on a docs-only diff. Today that `skipped` is inherited from
`test-full`; once `needs` changes, the condition has to say it explicitly or every docs-only PR reds
the gate." Everything else about the job stays identical: the `no rust-cache (#1171)` note, the tool
pins, the profile-outside-tree setup, the floor check.

S2 (#3207, `repo-guards`). "`repo-guards` runs its Cargo work on **every** event, including a
documentation-only diff. Measured on a docs-only run (`46452578177`): **`Repo guards` 350 s** while
every code job was `skipped`."

"Guard the Cargo/network steps with `if: needs.change-scope.outputs.docs_only != 'true'`, and keep
every cheap shell guard running unconditionally." "`!= 'true'` and not `== 'false'`: an unreadable or
missing output must run the steps, which is the fail-safe direction and matches the `docs_only`
default in #3191."

"Before the first edit, prove that no other step in `repo-guards` assumes `cargo fetch --locked`
already ran, and that `tools/intra-crate-lint` and its allowlist read nothing under `docs/`. If some
later step needs the registry, a per-step `if:` is not enough: that step moves with them or the whole
job gets the gate."

S3 (#3208, the lint-tool cache split — same PR as S2, same condition; the issue body is wrong on
three points, the shape below is authoritative):

```yaml
- name: Restore intra-crate-lint cache
  id: lint-cache
  if: needs.change-scope.outputs.docs_only != 'true'   # same condition as the build it serves
  uses: actions/cache/restore@<the existing 40-hex>

- ... build/test ...

- name: Save intra-crate-lint cache
  if: needs.change-scope.outputs.docs_only != 'true' && github.ref == 'refs/heads/main' && steps.lint-cache.outputs.cache-hit != 'true'
  uses: actions/cache/save@<same 40-hex>
  with:
    key: <identical to the restore key>
```

1. "`actions/cache` does NOT fail when the key already exists — it logs "Unable to reserve cache" and
   the post step still succeeds. So `cache-hit != 'true'` is not there to prevent a failure: it is
   there to skip a pointless upload of bytes that are already stored."
2. "Pair `actions/cache/restore` with `actions/cache/save`, not with `actions/cache`. The plain action
   re-runs a restore as its main step … The save step must sit AFTER the build step that populates
   `target/`, otherwise it saves nothing."
3. "`restore`, `save` and `cache` are subactions of the same repository, so the 40-hex SHA already
   pinned in this repo for `actions/cache` serves all three."

"Restore stays unconditional across refs INCLUDING `main` — the only branch that writes is also the
branch that must read, or `main` compiles cold forever. Only the save is `main`-only." And: "fix the
comment above the step that currently claims 'Saves are main-only, like every other rust-cache': it
describes `Swatinem/rust-cache`, not this step."

## Tasks

| ID | Task | Issue | Commit |
|---|---|---|---|
| T1 | `coverage` runs beside `test-full` behind an explicit plan condition; `scripts/test_ci_gate_structure.sh` gains assertion 8 + self-test 11 pinning that shape | #3206 | `ci: run coverage in parallel with test-full behind an explicit if:` |
| T2 | `repo-guards` takes `needs: [change-scope]` and skips its Cargo/network steps (lint build, lint tests, graph-hygiene fetch, the three extractor-consuming intra-crate steps) on a docs-only diff | #3207 | `ci: skip the Cargo work in repo-guards on a docs-only diff` |
| T3 | the lint tool's cache becomes `actions/cache/restore` + `actions/cache/save` (one pinned SHA, restore on every ref, save main-only, save after the build) | #3208 | `ci: split the intra-crate-lint cache into restore and save` |

## Log

L1 (the two issues and their measured evidence, verbatim). #3206: run `46442634172`,
`Coverage started 16:01:11 ended 16:20:34 (1163 s) <- last job before gate`, while
`Tests (all features)` — its only dependency — ended at 15:10:51, "so the job also waited ~50 min for
a runner". #3207: docs-only run `46452578177`, **`Repo guards` 350 s** with every code job `skipped`;
its own table names the three unscoped items (the lint build, `cargo fetch --locked`, the
`actions/cache` entry). #3208: the tool cache's key carries no ref component and plain
`actions/cache` saves on miss at job end, so a PR that moves either hash writes an entry; the comment
above it claimed a `save-if: main` the code did not have.

L2 (evidence — the ODD shape reference named in the handoff does not exist). The task pointed at
`odd/tasks/ci-audit-pr5-hygiene.md`; `git cat-file -p main:odd/tasks/ci-audit-pr5-hygiene.md` fails
(`main` @ `1bfd57ee`) and `odd/tasks/` carries only `ci-audit-pr3-setup-rust-env.md` and
`ci-audit-pr4-docs-only-slo.md`. The shape below follows PR 4's mission record (title, provenance
line, `## Specs` / `## Tasks` / `## Log`). Not a defect of this slice — recorded so the next handoff
does not repeat the dangling reference.

L3 (S2 precondition, clause a — nothing assumes the fetch). Resolved on the base tree: the job's
**only** registry download is `cargo fetch --locked` (~100 MiB, 658 registry packages) and it is the
first line of the `Build graph hygiene harness` step, whose next line
(`bash scripts/test_build_graph.sh`, `cargo tree --offline`) is its only consumer — the issue calls
it a separate step; it is not. The lint tool is a standalone cargo project resolving its own three
crates (`proc-macro2`, `syn`, `unicode-ident`). The other two cargo users need neither registry nor
network, measured, not reasoned: `scripts/check_dead_tests.sh` and
`scripts/check_dependency_direction.sh` (`cargo metadata --no-deps`, the latter also `--offline`)
both exit 0 with `CARGO_HOME=$(mktemp -d)` and `CARGO_NET_OFFLINE=true`, 0.04 s for the bare
`cargo metadata`. They stay unconditional (and are cheap) rather than moving into the guard.

L4 (S2 precondition, clause b — nothing under `docs/` is read). `tools/intra-crate-lint` walks
whatever `--root` it is given (`collect_rs_files`), and every caller pins that root to source:
`tests/common/real_tree_root()` → `crates/webfang_core/src`, `scripts/check_intra_crate_direction.sh`
→ `ROOT="${INTRA_CRATE_ROOT:-crates/webfang_core/src}"`. The allowlist
(`scripts/check_intra_crate_direction_allowlist.txt`, cap 5, currently the 2 permanent ADR-0011
entries) mentions `docs/adr/README.md` twice — as *reason text inside the entry*, which the gate
pattern-matches with a regex; it never opens a file under `docs/`. The tool's own suite
(`tests/real_tree.rs`, `tests/macro_bodies.rs`, …) drives the golden set over the same
`crates/webfang_core/src` root.

L5 (S2 blocking discovery — three later steps DO depend on the build, so per-step `if:` alone was not
enough). `scripts/check_intra_crate_direction.sh` resolves the extractor from
`tools/intra-crate-lint/target/{release,debug}/intra-crate-lint` (then `PATH`) and, when it finds
none, FAILS CLOSED with `prerequisite-missing:` — there is no fallback scanner by design. Measured on
this tree with no built extractor: `scripts/test_intra_crate_direction.sh` exits on
`prerequisite-missing: intra-crate lint extractor`, and `scripts/test_intra_crate_allowlist.sh`
reports the same inside six of its cases (it drives the real gate over fixture roots). So the three
extractor-consuming steps — `Intra-crate direction gate (strict)`, its semantics harness, the
allowlist semantics harness — move with the build under the same condition. Safe by construction:
the classifier's docs predicate rejects `crates/*`, `scripts/*`, `*.rs`, `Cargo.toml` and
`Cargo.lock`, so a docs-only diff cannot change the gate's only inputs; the verdict cannot differ.
Chosen over a job-level gate (which would remove a narrow-scope producer and require touching
`gate.needs`) and over keeping the build (which would reject S2's core requirement).

L6 (S1 TDD evidence). Assertion 8 in `scripts/test_ci_gate_structure.sh` — "every narrow-scope
skipped producer with its own `if:` gates on `run_code_jobs`" — was written first and run against the
base `ci.yml`: `FAIL: narrow-scope producer(s) with an if: that never reads the plan's run_code_jobs
…: coverage` (`18 passed`, rc=1). After the `needs:`/`if:` change: `30 assertions, 11 self-tests`,
rc=0. The harness's own case 11 removes the scope half of `coverage`'s condition from a throwaway
copy and asserts the red. `code-quality` (no `if:`, skipped with `needs: [clippy]`) is the accepted
remaining inheritance shape and is documented as such in the assertion.

L7 (S1 — the issue's `if:` is a shorthand, not a replacement). `coverage` already carried an
event-shaped `if:` (dispatch / pull_request / merge_group / schedule / push) that a long comment
justifies: a gate producer must run for every event, and the push condition is deliberately
unfiltered because `on.push.branches` lists main AND develop. Writing only
`if: needs.change-scope.outputs.run_code_jobs == 'true'` would have dropped that invariant, so the
plan condition is ANDed onto the existing list. Consequence, stated: a docs-only PUSH to main now
skips `coverage` (path-aware planner) where it used to run — the gate's narrow branch accepts exactly
`skipped`, and `merge_group`/`schedule`/`workflow_dispatch` still run it (full scope ⇒
`run_code_jobs=true`).

L8 (S3 — the three corrections are in the code, not only in this log). The restore/save pair reuses
the ONE 40-hex already pinned in this file (`caa29612…`, the `actions/cache` rev the three Miri
sysroot caches use) for both subactions. The save step sits directly after `Intra-crate lint tool
tests` (the step that finishes populating `target/`), is `main`-only, and is skipped on
`cache-hit == 'true'`. The comment states what the guard does (skip a pointless upload; an existing
key is "Unable to reserve cache", never a failure) and the composite's rust-cache comment now says it
describes `Swatinem/rust-cache` via `cache-save-if`, not this job-owned pair.

L9 (what the gate's narrow branch sees now). On a docs-only diff: `change-scope` success,
`repo-guards` **success** (it runs; only its Cargo/extractor steps skip), `artifact-guards`,
`merge-metrics-guards`, `security` success, `doc-quality` exactly `skipped`, and every code producer
— `fmt`, `clippy`, `code-quality`, `test-core`, `test-full`, `test-release-provenance`,
`obscura-hybrid`, `coverage` — exactly `skipped`. `coverage` no longer *inherits* that verdict: it
declares it, and assertion 8 keeps it declared.

L10 (scope surfaces evaluated and NOT needed). `scripts/ci_fast_gate_coverage.tsv` was authorised but
needed no row: its notes describe what each LOCAL lane verifies, and the local docs lane already runs
no cargo (`lane_docs`), so the table's `repo-guards` partial note stays true. `docs/ci-slo.md` is not
in the surfaces; the after-numbers of #3206/#3207/#3208 (per-job wait and total PR wall clock) can
only come from two comparable CI runs on this branch, and no run exists yet — that measurement is the
remaining work, not a claim made here.

L11 (tooling trap found while commit-splitting). Committing one issue per commit needs partial staging, and
`git apply --cached --unidiff-zero` (the only non-interactive way to stage selected hunks) MISPLACES
insert-only hunks when a patch carries several of them: the hunks were applied at their base line
numbers without tracking the offset the earlier hunks introduced, which put the build step's `if:`
INSIDE another step's comment block (and duplicated a key, i.e. invalid YAML) in the
`repo-guards` commit. Caught by running `actionlint`/`yaml.safe_load` on the extracted commit tree
before the next commit, fixed with `git commit --amend` while the commit was still local and
unpushed; every commit on this branch was then re-validated. Stage a whole file, or split the patch
per hunk in order, but never assume a multi-hunk zero-context patch lands where it reads.
