# Merge handoff — what the merge owner needs to know

Written 2026-11-30 by the implementation coordinator. The merge mission is
separate from implementation from now on: implementation ends when a pull
request is open and green; merging, enqueueing and post-merge cleanup belong
to whoever owns the queue.

## The inventory at handoff

| PR | Slice | State at handoff |
|---|---|---|
| #3186 | T10 range deltas | in the queue, `AWAITING_CHECKS` |
| #3174 | D2 session-jar window | open, native review running |
| #3180 | T1B crash gate | open, `clean`, native review running |
| #3188 | T13 crawler robustness | open, resyncing after a 10-commit drift |
| #3189 | T10 browser-backend proof | open, `blocked` |

## The constraint that makes this serial

`tools/intra-crate-lint/tests/fixtures/real_tree_sites.txt` is a golden that
enumerates lint sites per file. Every slice that touches `crates/` regenerates
it, so **any two open PRs that both touch `crates/` conflict on that file** and
the queue ejects the second one. The consequence is not a preference: **one
entry at a time**.

Before each PR's turn: `git merge origin/main`, then
`./scripts/refresh_real_tree_golden.sh`, then `git add` that fixture, then push.
Never resolve the fixture by hand — it is derived.

## Queue facts measured on this repo

- Ruleset `main-protection-migrated`; merge queue `SQUASH` / `ALLGREEN`.
- Required contexts: `Validate PR metadata`, `cargo-mutants (PR diff)`,
  `CI Gate`, `breaking-surface`.
- `gh pr merge <N>` enqueues; there is no `--auto` or `--admin` in this repo.
- A PR reads `BLOCKED` while checks run; that is not a failure.
- Timings observed: 6, 7, 24 and 44 minutes. The long job is `Coverage`.
- `scripts/merge-when-green.sh` returns `rc=4` as a watcher abandonment, not a
  verdict. It reported `rc=4` both for a PR that had already merged and for one
  that had not. **Decide from PR state, never from that exit code.**

## Four defects already paid for

1. **An empty API response is not an answer.** A runner read an empty GraphQL
   response as "already enqueued" and slept an hour on a PR it had never
   enqueued. Retry the query; enqueue unless the entry is genuinely `QUEUED` or
   `AWAITING_CHECKS`.
2. **A watcher that prints nothing has not succeeded.** A second runner spun 30
   minutes without emitting a line. Print a heartbeat or bound the loop.
3. **Verify after the last change, not before.** A golden regenerated before a
   file rename reddened CI's "Intra-crate lint tool tests" step on the pushed
   head.
4. **A transient transport error lies with authority.** A push failed with
   "check your access permissions and that the repository exists" and succeeded
   on an immediate retry. Retry before diagnosing credentials.

## What the implementation side will keep doing

Slices will arrive as open PRs with their linked approved issue, the gate green
locally and the golden already refreshed. The implementation side does not
enqueue. When a slice merges, the next one needs the resync above — the
implementation side will not pre-empt that, because it does not know the order
the queue picks.
