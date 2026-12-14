# Merge queue on `main`

Merge to `main` through GitHub's native merge queue. The tracked mirror in
`.github/merge-queue.json` records the queue for `main` as `SQUASH`; the
merge script cross-checks that mirror against the live queue configuration
and refuses to merge when they diverge.

## Quick path: one PR

```bash
scripts/merge-when-green.sh <PR> --queue
```

That command is the whole normal route:

1. It waits until every required status-check context has reported and
   passed. A subset reported so far is not green.
2. It applies the breaking-surface guard. The `!` must sit on the subject
   the queue's method keeps: the commit subject for a one-commit PR, the PR
   title for a multi-commit PR under squash. A malformed marker
   (`type!(scope):`) or a footer-only `BREAKING CHANGE:` is refused.
3. It enqueues with a bare `gh pr merge <PR>` — no strategy flag, no
   `--auto`, no `--admin`. The queue owns the merge method and builds the
   entry against the current base, so `BEHIND` is not fatal in queue mode.
4. It polls until the PR is `MERGED`, then deletes the remote head branch.
   The branch is only deleted after GitHub reports `MERGED`.

Useful variants, all from `scripts/merge-when-green.sh --help`:

- `--dry-run` polls and reports without merging or enqueueing.
- `--timeout=<seconds>` bounds the check watcher (default `600`).
- `--queue-timeout=<seconds>` bounds the wait for the merge to land
  (default `7200`).

### Exit codes worth knowing

The full contract is in `--help`. These are the ones that change the next
action:

| Code | Meaning | Next action |
| --- | --- | --- |
| `1` | Bad arguments, no queue configured on the base, a strategy flag that conflicts with the queue method, or live/mirror divergence | Fix the invocation, or reconcile `.github/merge-queue.json` with the live ruleset |
| `2` | A required check failed/cancelled/skipped, or the queue ejected the PR (a merge-group check failed) | Inspect `gh pr checks <PR>`; do not retry blind |
| `3` | Green but not mergeable (`BLOCKED`, `CONFLICT`, …), or the PR closed without merging | Resolve the state; the remote head branch was kept |
| `4` | `gh` failure, or the merge had not landed by the deadline | See the watcher fallback below before retrying |
| `5` | The breaking marker would be dropped by the kept surface | Move the canonical `!` to the kept subject, or drop it if the change is not breaking |

### Watcher fallback

Only when the script exits `4` **and** `mergeStateStatus` is `CLEAN` **and**
every required context is green in the rollup: enqueue directly and poll to
`MERGED`.

```bash
gh pr merge <PR>   # enqueue on a queue-protected base
gh pr view <PR> --json state,mergedAt
```

The fallback replaces the waiting, never the verification. An unreported
required context means the rollup is incomplete — that is the false-green
mode the script exists to prevent.

## Batching multiple PRs

### 1. Overlap check (always first)

```bash
scripts/ci_pr_overlap.sh <PR-N1> <PR-N2> [...]
```

Exit `0` = disjoint file sets, safe to batch. Exit `1` = overlap printed —
do not batch. Exit `2` = a PR is not open, does not target `main`, or `gh`
failed. The check compares exact paths (no rename resolution), and
`CHANGELOG.md` must never appear in a work PR list.

The queue does not resolve conflicts. Overlapping PRs merge one at a time:
enqueue the first with `--queue`, wait for `MERGED`, then deal with the next
one against the updated base.

For disjoint PRs on the same base, each PR enqueues individually with
`--queue` and the queue tests them as a group. That is the normal batch
shape.

### 2. Local integration branch (optional)

When several slices must land as one reviewed unit, build the integrated
branch locally first:

```bash
gh pr view <N> --json headRefOid --jq .headRefOid   # remote head SHA, already fetched
scripts/ci_batch_branch.sh --dry-run fix/batch-<topic> <SHA1> [<SHA2> ...]
scripts/ci_batch_branch.sh fix/batch-<topic> <SHA1> [<SHA2> ...]
```

The script creates the branch from current `main` in a sibling worktree
under `~/Projects/Rust/webfang-worktrees/`, bootstraps that tree, and merges
each SHA with `git merge --no-ff`. It stops on the first conflict and leaves
the worktree in place; it never auto-resolves. It is local-only: no push, no
PR creation.

Then, in the new worktree:

```bash
cd ~/Projects/Rust/webfang-worktrees/fix-batch-<topic>
direnv allow   # convenience: the script already wrote .envrc
bash scripts/ci_fast_gate.sh
```

Write the CHANGELOG entries there — the one place they are written — then
push and open the batch PR manually, linking ALL issues (`Closes #A`,
`Closes #B`) and closing the originals as superseded. The batch PR merges
through the same normal route as any other PR to `main`:

```bash
scripts/merge-when-green.sh <batch-PR> --queue
```

Do not pass `--merge` or `--squash` here: on a queue-protected base the
queue owns the method, and a strategy flag that conflicts with it is refused.

## Post-merge runbook

From the main checkout after the merge lands:

```bash
gh pr view <N> --json state,mergeCommit          # state: MERGED
git fetch origin && git merge --ff-only origin/main
git worktree remove ~/Projects/Rust/webfang-worktrees/<dir>
git branch -D <branch>
git worktree prune
git worktree list    # only the main checkout remains
git status --short   # empty
```

The script already deleted the remote head branch after `MERGED`; the
runbook owns the local worktree and branch cleanup.

## Quick status

Read-only, any time:

```bash
scripts/ci_status.sh <PR-N>   # required-check buckets + mergeStateStatus
```

## Sources

- `scripts/merge-when-green.sh --help` — flags and exit-code contract.
- `.github/merge-queue.json` — tracked mirror of the queue method per base.
- `.agents/skills/webfang-ci-gate/SKILL.md` — merging decision, watcher
  fallback, and breaking-surface rule.
