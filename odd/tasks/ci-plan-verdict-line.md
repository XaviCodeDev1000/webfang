# ci(plan): the ci-plan line must carry the four verdict fields (#3213)

Follow-up of #3261. The four fields reach `$GITHUB_STEP_SUMMARY`, but the machine-readable
`ci-plan:` line on stderr still prints only `run_code_jobs` and `needs_crossplatform`, so a log
reader cannot see `docs_only` or `early_scope_reason` without opening the step summary.

Worktree `/home/xavi/Projects/Rust/webfang-worktrees/ci-plan-verdict-line`, branch
`ci/plan-verdict-line`, base `origin/main` = `d17e5962`.

## Specs

**S1.** Both `ci-plan:` verdict lines name `docs_only`, `run_code_jobs`, `needs_crossplatform` and
`early_scope_reason`:
- full-scope branch: `ci-plan: event=<e> -> docs_only=false run_code_jobs=true needs_crossplatform=true early_scope_reason=<reason> (full scope)`
- path-aware branch: `ci-plan: event=<e> base=<b> head=<h> -> docs_only=<v> run_code_jobs=<v> needs_crossplatform=<v> early_scope_reason=<reason>`

**S2.** `$GITHUB_STEP_SUMMARY`, `$GITHUB_OUTPUT`, exit codes and every other stderr line stay as
they are.

**S3.** `scripts/test_ci_plan.sh` asserts the four fields on the line for a `push` path-aware case,
a `schedule` full-scope case and an empty `merge_group` range, so a regression fails there.

## Tasks

| ID | Spec | Surface |
| --- | --- | --- |
| T1 | S1, S2 | crates/webfang_benchmark/src/bin/ci_plan.rs |
| T2 | S3 | scripts/test_ci_plan.sh |

## Log

**L1.** Owner order, verbatim: «Pega `grep -n 'ci-plan:' crates/webfang_benchmark/src/bin/ci_plan.rs scripts/*.sh .github/workflows/ci.yml`, con lo que imprime hoy. Haz que el Plan imprima `docs_only`, `run_code_jobs`, `needs_crossplatform` y `early_scope_reason`.»

**L2.** Measured at `d17e5962`: the path-aware line is
`ci-plan: event={event} base={} head={} -> run_code_jobs={run_code_jobs} needs_crossplatform={crossplatform}`
and the full-scope line is `ci-plan: event={event} -> full scope ({reason})`. Neither carries
`docs_only` nor names the reason as a key.
