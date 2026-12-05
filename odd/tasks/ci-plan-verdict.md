# ci(plan): the Plan job decides scope but never prints its verdict (#3213)

Owner-ordered mission block 4. Worktree: `/home/xavi/Projects/Rust/webfang-worktrees/ci-plan-verdict`, branch `ci/plan-verdict`, based on `origin/main` = `23abe0f9`.

## Specs

**S1.** The Plan job prints its verdict in the step summary: `docs_only`, `run_code_jobs`, `needs_crossplatform` and `early_scope_reason`, so no future investigation has to infer it from skipped jobs.

**S2.** Synthetic tests in `ci_plan.rs` for `schedule`, `workflow_dispatch` and `merge_group` with an empty range, asserting the documented contract: `docs_only=false`, `run_code_jobs=true`. A `merge_group` case whose range contains only docs paths must assert whatever the real answer is, and that answer has to be written down. (Measured answer for the docs-only merge_group range: `run_code_jobs=false`, `docs_only=true` — already pinned by `scripts/test_ci_plan.sh`.)

**S3.** Reconcile the two rules: `early_scope_reason` says a diff-less event is full scope, `ci_crossplatform_scope.sh` maps an empty diff to `false`. One of them is the contract; the other is a hole. The reconciled contract: an empty range is no evidence of platform surface, so `needs_crossplatform=false` is correct for an empty range, and the *reason* must be printed (`empty-diff`) so the verdict is never inferred.

## Tasks

| ID | Spec | Route | Commit |
| --- | --- | --- | --- |
| T1 | S1 | inline: `ci_plan.rs` writes the four keys to `$GITHUB_STEP_SUMMARY` when set | `ci(plan): print the scope verdict in the Plan step summary` |
| T2 | S2 | inline: empty-range cases for `schedule`, `workflow_dispatch`, `merge_group` in `scripts/test_ci_plan.sh` | same commit |
| T3 | S3 | inline: `ci_crossplatform_scope.sh` prints `empty-diff` as the reason and stays `false`; `ci_plan.rs` forwards it as `early_scope_reason=empty-diff` | same commit |

## Log

**L1.** Owner order, verbatim: «**#3213 (huecos 2 y 3), ya, en worktree propio.** Mientras corre la cola, desarrolla y abre el PR, pero encólalo solo con la cola vacía. Lee el cuerpo completo del issue. El Plan imprime `docs_only`, `run_code_jobs`, `needs_crossplatform` y `early_scope_reason`. Tests sintéticos de `schedule`, `workflow_dispatch` y `merge_group` con rango vacío. Reconcilia `ci_crossplatform_scope.sh` vacío → false. Regresión que falle antes y pase después con `cat -n`, más el diff final de `test_ci_gate_structure.sh`. Prefijo `ci(plan):`, comprobado con `grep -E` contra la regex. `Closes part of #3213` si queda algún criterio no medible. Mide después un push con el veredicto impreso.»

**L2.** Measured at `23abe0f9`, before any edit:
- `bash scripts/ci_path_classifier.sh --base 23abe0f9 --head 23abe0f9 --format github` → `docs_only=false`, `run_code_jobs=true`, `all=true`, `classifier: 0 file(s)`.
- `bash scripts/ci_crossplatform_scope.sh --base 23abe0f9 --head 23abe0f9` → `crossplatform-scope: empty diff -> false`, stdout `false`, rc=0.
- `grep -n 'GITHUB_STEP_SUMMARY' .github/workflows/ci.yml` → no matches: the Plan job never prints its verdict.
