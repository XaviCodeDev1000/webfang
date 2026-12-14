---
name: webfang-worktree-ops
description: "Trigger: worktree, bootstrap, .envrc, identity gate, manifest, target dir, orphan sweep, post-merge cleanup, residue classification, contamination. Run webfang worktree lifecycle safely; complement Engram #2307."
license: Apache-2.0
metadata:
  author: webfang
  version: "1.4"
---

## Activation Contract

Activate when creating or bootstrapping a worktree, writing `.envrc` or the identity manifest,
choosing a `CARGO_TARGET_DIR`, committing in a worktree, diagnosing a fail-closed identity gate,
classifying or collecting orphan target dirs, deciding whether a worktree is a merged residue or
live work to preserve, running post-merge cleanup, handling a
branch/directory mismatch or suspected contamination, or when a worktree's build or
intelligence tools appear to resolve to `main`. Skip for trivial in-place edits.

## Hard Rules

- Sibling dir under `~/Projects/Rust/webfang-worktrees/`; never in-repo, never `/tmp` (tmpfs
  quota kills the build with an empty log).
- `.envrc` is exactly 5 lines, written from the tree's own name with `$TREE` substituted; a
  literal `$TREE` left in the file makes the isolation guard reject the build.
- `.envrc` is **gitignored** (`.gitignore`): it is per-worktree and never travels with the
  branch. A worktree without one inherits the parent shell's `CARGO_TARGET_DIR` — almost always
  `main`'s — and silently compiles into main's target. Isolation is never inherited.
- `direnv allow` is part of bootstrap, not optional: without it direnv blocks the rc and the
  worktree builds unisolated. Verify with `direnv export bash` (see Isolation Verification) —
  not with `direnv status`, which prints `Found RC allowed 0` even in `main`.
- `.codegraph/` and the codedb snapshot are **per-worktree**. Missing, both resolve to `main` in
  silence: a green answer from either tool is not evidence that the branch's tree was read.
- One worktree per session. Never `git checkout`/`switch`, `git stash` (shared `refs/stash`),
  `git worktree add --force` (defeats the guard against a branch already checked out in another
  worktree), `git worktree move`/`lock`; use `git worktree add`/`remove`/`prune`. `.git/worktrees/`
  is Git's internal state: never edit it by hand (`repair` is the tool).
- **The mission record travels with the branch.** `odd/tasks/<feature>.md` is written inside the
  mission worktree, never in main: orphaned there, the finished work never reaches the tree
  (#1972).
- Identity proxy before every commit: `basename "$PWD"` == `git branch --show-current | tr '/' '-'`.
  It is also enforced by `scripts/githooks/identity-gate.sh`, wired **before** `review-gate.sh` in
  `pre-commit` and fail-closed. Bootstrap writes the ignored per-tree `.worktree-identity` via
  `scripts/worktree_identity.sh`; without it feature-worktree commits are denied. In non-interactive
  shells load the tree env (`eval "$(direnv export bash)"`) or an inherited `CARGO_TARGET_DIR` is
  denied. A mismatch is a hard stop unless a valid owner-issued attestation exists
  (`../../../docs/worktree-identity-exception.md`); the four trailers are audit only. Main
  requires the canonical root **and** branch `main`; rebase/cherry-pick defer; a detached HEAD
  denies.
- Four reserved identities under `~/.cache/cargo-target/`: `seeds/`, `seeds-webfang/`,
  `quarantine/`, `quarantine-webfang/` — canonical identity, never a build target, never collected.
- `scripts/sweep_orphan_targets.sh` is dry-run by default. Its live registry is the
  `CARGO_TARGET_DIR` declarations in live worktrees' `.envrc`, never worktree root paths. It
  protects the four reserved identities, uses `lsof` and newest-file mtime, and rechecks all guards
  at delete time. `--execute` requires `SWEEP_CONFIRM_TOKEN` from the owner
  (a WebFang-local confirmation defined by the sweep scripts themselves, not a
  requirement of codedb or any external tool); never run it ad hoc.
- **Residue classification is by exact commit identity, never by inference.** A worktree is a
  removable residue only when it is clean **and** its branch's PR is `MERGED` **and** the PR's
  recorded `headRefOid` is exactly the worktree's current `HEAD` **and** the PR is not
  cross-repository. `git cherry` (per-commit patch-ids, false `+` negatives under multi-commit
  squash merges) and tree-diff against today's `origin/main` (false positives when main later
  edits the same files) are corroboration at most — neither decides alone. Full protocol:
  Residue Classification below.
- Contamination: STOP, do not clean up, report worktree + intruder, await human instructions.
- Pushed history is immutable; corrections land on top as a new commit, never reset/rebase. The
  gate is asymmetric: `git reset --hard` is hard-denied while a bare `git reset HEAD~N` is not
  gated — you walk into a rewrite and only find out at the push.

## Shared vs per-worktree resources

| Shared by every tree | Per worktree |
| --- | --- |
| `.git/`, hooks/config, `Cargo.lock`, `refs/stash` (never `git stash`) | `target/`, `.envrc`, `.env`, `.codegraph/`, the codedb index |

`seeds/` is read-only; `quarantine/` is never a build target. Commit after every completed step (a
`git mv`, a bulk replace, a passing `cargo check`, green tests); the pattern is in the
`work-unit-commits` skill.

## Decision Gates

| Situation | Action |
| --- | --- |
| New branch needed | `git worktree add <sibling> -b <type/desc> origin/main`; bootstrap + index + identity manifest |
| Proxy mismatch | Verify the owner attestation and its three conditions (`../../../docs/worktree-identity-exception.md`); if any fails, hard stop |
| Commit denied by identity gate | Write the manifest with `scripts/worktree_identity.sh`; load direnv in non-interactive shells. Never bypass the hook |
| Orphan target dirs after merges | Run the sweep dry-run; reserve the four identities; execute only with explicit owner token |
| Orphan codedb indexes (`~/.codedb/projects`) | Dry-run `scripts/sweep_orphan_codedb_indexes.sh` (add `--path <abs-removed>` right after a merge); execute only with explicit owner token; a dir without `project.txt` is never a candidate |
| Merge landed | Classify first (Residue Classification below), then run post-merge cleanup from main (verify MERGED + head-match → ff-only sync → remove worktree → delete branch → prune → remove target dir by ownership → sweep codedb indexes) |
| Unknown: residue or live work? | Run the Residue Classification protocol and emit the audit CSV before touching anything; clean alone proves nothing, and `git cherry` / content-diff alone decide nothing |
| Operated outside worktree / unexpected stash | Contamination protocol: stop + report, no corrective action |

## Execution Steps

1. Create the sibling worktree off `origin/main`; confirm branch ↔ dir name.
2. Bootstrap `.envrc` (5 lines, `$TREE` substituted) + `direnv allow` + `cp .env` from main +
   `scripts/worktree_identity.sh` (writes the ignored manifest; the shared pre-commit gate needs it).
3. Index: `codegraph init`; `codedb "$PWD" reindex && codedb "$PWD" status` (root + head must match).
4. Verify isolation with the checks below. A worktree that skips them is unisolated and blind.
5. Optionally `bash scripts/seed_target.sh`; commit after every completed step.
6. On merge: classify with the Residue Classification protocol (audit CSV first), then run the
   post-merge cleanup runbook from main; remove the target dir by ownership
   (standalone `rm` with the literal absolute path, after a moving-window liveness check).
   Before removing the worktree, confirm no codegraph daemon is bound to its path
   (`codegraph daemons` is interactive — check, don't script it). After removal, reclaim the
   codedb index it stranded outside the tree: dry-run
   `scripts/sweep_orphan_codedb_indexes.sh --path <abs-removed-worktree>`, read the candidates,
   and execute only with the owner token (`SWEEP_CONFIRM_TOKEN`).
7. To reclaim space, run `scripts/sweep_orphan_targets.sh` in dry-run and read the JSON report;
   execute only after explicit owner authorization and `SWEEP_CONFIRM_TOKEN`.

## Residue Classification (mandatory before any cleanup)

Decide "residue to remove" vs "live work to preserve" for **every** worktree with one unifying
pass, never with per-subset criteria. Snapshot the result as an auditable CSV (one row per
worktree in the list being classified, primary tree included):
`worktree, branch, head, status(present/deleted), dirty_count, pr_number, pr_state, headRefOid,
head_match, isCrossRepository, classification, note`. Close the arithmetic: the category counts
must sum to `git worktree list | wc -l` before the classification is trusted.

1. **Fresh reference first.** Refresh the remote-tracking ref explicitly and verify it against
   the server: `git fetch origin '+refs/heads/main:refs/remotes/origin/main'`, then compare
   `git rev-parse origin/main` with `git ls-remote origin refs/heads/main`. Do not assume a
   bare fetch updated the remote-tracking ref (depending on refspec configuration it may only
   update `FETCH_HEAD`) — classifying against a stale local ref silently corrupts every row.
2. **Dirty veto.** `git -C <tree> status --porcelain` non-empty (tracked modifications or
   untracked, non-ignored files) => **PRESERVE**, whatever the PR state. Uncommitted work dies
   with the tree; a merged PR does not rescue it. Symmetrically, clean proves nothing by itself.
3. **Decisive test — exact identity.** Residue iff the tree is clean **and** a PR for its branch
   is `MERGED` **and** that PR's `headRefOid` == the tree's current `HEAD` **and**
   `isCrossRepository` is false. This asks GitHub's recorded merged SHA, so it infers nothing:
   squash merges and later evolution of `main` cannot produce a false result in either direction.
4. **Why the older signals do not decide.** `git cherry <upstream> <head>` compares patch-ids
   per commit; a squash merge combines several commits into one with a different patch-id, so
   each original commit reads `+` (not found) although its content landed — mass false
   "preserve" verdicts on multi-commit branches. A content diff of the branch's touched files
   against **today's** `origin/main` fails the opposite way: any later PR touching those files
   makes the diff non-empty although the branch merged cleanly. Content-empty (diff restricted
   to touched files is empty) is strong corroboration only.
5. **Head mismatch after a merged PR (`headRefOid` != HEAD) is its own case.** Inspect
   `git log --oneline <headRefOid>..<HEAD>` and `git show <sha> --stat` for each extra commit.
   Real post-merge commits => **PRESERVE** (unreviewed logic is live work). Only descendants
   made solely of post-merge merges of `origin/main` or of the squash commit itself — proven by
   an empty net diff `git diff <merge-base>..<HEAD>` — may be reclassified residue, with that
   evidence recorded in the CSV `note`.
6. **Everything else preserves:** PR `OPEN` with head-match, branch with no PR, and detached
   HEADs carrying unique commits. Age and cleanliness never downgrade these.
7. **Removal, per item, after re-verification.** Immediately before removing each residue,
   re-check clean status, branch name, and HEAD against the CSV row; check target ownership
   (the tree's `.envrc` declares it, no other live tree declares it, never a reserved identity).
   Then, from `main`: ff-only sync, `git worktree remove <abs>` (never `--force`), `git branch -d`
   (`-D` only when squash makes `-d` refuse, with the `MERGED` PR as backup), `git worktree prune`,
   and the target dir by ownership (literal absolute `rm`, after a liveness check). Remote
   branches are a separate, explicitly authorized operation — local cleanup never deletes them.

## Isolation Verification (mandatory after bootstrap)

Three checks: content+activation, the indexes, and the identity gate.

```bash
W=<abs-worktree>
# 1. CONTENT + ACTIVATION. `direnv export bash` is what the shell hook runs, and it
#    prints the rc's exports only when the rc is ALLOWED. Empty output = blocked.
(cd "$W" && direnv export bash 2>/dev/null) | grep -o "CARGO_TARGET_DIR=\$'[^']*'"
#    must be .../cargo-target/<tree>

# 2. indexes. Each must name the worktree and match its HEAD.
(cd "$W" && codegraph status | head -8)                      # Project: <tree> + Files: N, never "Not initialized"
codedb "$W" status | grep -E 'root|files|head'               # root=<tree>, head == git -C "$W" rev-parse --short HEAD

# 3. identity gate: exit 0 from a direnv-loaded shell with the manifest present.
(cd "$W" && eval "$(direnv export bash)" >/dev/null 2>&1 && scripts/githooks/identity-gate.sh)
```

Two traps in the check itself:

- `direnv exec "$W" …` loads the rc only when it is already allowed; a blocked rc prints
  `is blocked` and runs the command WITHOUT it. Its output therefore never proves the rc is
  active in your shell — check 1 is the activation proof.
- `direnv status` is not a discriminator: it prints `Found RC allowed 0` in `main` too, which is
  loaded and working.

| Symptom | Cause | Fix |
| --- | --- | --- |
| `main` recompiles after a worktree build | worktree has no `.envrc`; it inherited main's `CARGO_TARGET_DIR` | write the 5-line `.envrc` from the tree's name + `direnv allow` |
| `.envrc` exists, target is still main's | rc not allowed by direnv (check 1 prints nothing) | `direnv allow` |
| `codegraph explore` returns files that do not exist in the worktree | codegraph not initialized there; the bare name resolved to `main` | `codegraph init`, then restart the MCP connection |
| `codedb status` head ≠ branch head | stale index | `codedb "$W" reindex && codedb "$W" status` |
| intelligence tools "find nothing" in the worktree | both indexes missing | run the bootstrap steps 2-4 |
| commit denied: missing identity manifest | bootstrap skipped `scripts/worktree_identity.sh` | write the manifest in that worktree; never bypass the hook |
| commit denied: `CARGO_TARGET_DIR` mismatch | non-interactive shell inherited main's target | `eval "$(direnv export bash)"`, then retry |

## Output Contract

Return: worktree path + branch, bootstrap/index status, the isolation verdict (three checks with
their observed values), manifest and identity-gate result per commit, sweep dry-run report when
space was reclaimed, and (for cleanup/classification) the audit CSV path, its category counts
(add up to the worktree count), and the verified handoff (`git worktree list`, `git branch -vv`,
clean `git status`).

## References

- `references/sources.md` — Engram #2307 query + local sources of truth.
- `../../../AGENTS.md` — § Worktree policy (normative rules).
- `../../../scripts/seed_target.sh` — target seed contract.
- `../../../scripts/worktree_identity.sh` — writes the ignored `.worktree-identity` manifest.
- `../../../scripts/githooks/identity-gate.sh` — fail-closed pre-commit identity gate.
- `../../../scripts/sweep_orphan_targets.sh` + `../../../scripts/lib/worktree_paths.sh` — orphan sweep.