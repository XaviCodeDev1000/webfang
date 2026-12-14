# Residue Classification — protocol (load before any cleanup)

Decisive test — exact identity. A worktree is removable residue **iff all four hold**:

1. clean (`git -C <tree> status --porcelain` empty; tracked or untracked changes ⇒ PRESERVE;
   porcelain hides ignored files, so removal also requires the step-5 inventory),
2. a PR for its branch is `MERGED`,
3. that PR's `headRefOid` == the tree's current `HEAD`,
4. `isCrossRepository` is false.

Everything else preserves: PR `OPEN`, branch with no PR, detached HEAD with unique commits,
head mismatch with real post-merge commits. Age/cleanliness never downgrade these.

## Procedure

1. Fresh reference: `git fetch origin '+refs/heads/main:refs/remotes/origin/main'`, then compare
   `git rev-parse origin/main` with `git ls-remote origin refs/heads/main`. Never classify
   against a possibly stale remote-tracking ref.
2. Snapshot one auditable CSV row per worktree (primary tree included):
   `worktree, branch, head, status(present/deleted), dirty_count, pr_number, pr_state,
   headRefOid, head_match, isCrossRepository, classification, note`.
   Category counts must sum to `git worktree list | wc -l` before trusting it.
3. Dirty veto first: any dirty tree is PRESERVE regardless of PR state.
4. Head mismatch after a merged PR: inspect `git log --oneline <headRefOid>..<HEAD>` and
   `git show <sha> --stat` per extra commit. Real commits ⇒ PRESERVE. Only descendants made
   solely of post-merge merges of `origin/main` or of the squash commit (proven by empty net
   diff `git diff <merge-base>..<HEAD>`) may reclassify as residue; record that in `note`.
5. Removal, per item, immediately before removing: re-check clean status, branch, HEAD against
   the CSV row; check target ownership (this tree's `.envrc` declares it, no other live tree
   declares it, never a reserved identity). Inventory ignored files with
   `git -C <tree> ls-files --others --ignored --exclude-standard`: anything beyond the
   regenerable baseline (`.envrc`, `.worktree-identity`, `.env` byte-identical to main's,
   `.codegraph/`) ⇒ PRESERVE pending explicit disposition — `worktree remove` deletes them
   silently. Then from main: ff-only sync, `git worktree remove
   <abs>` (never `--force`), `git branch -d` (`-D` only when squash makes `-d` refuse, MERGED
   PR as backup), `git worktree prune`, target dir by ownership (literal absolute `rm` after a
   liveness check). Remote branches are a separate, explicitly authorized operation.

## Signals that never decide alone

- `git cherry`: compares per-commit patch-ids; a multi-commit squash merge changes every
  patch-id, so merged content reads `+` (false PRESERVE).
- Tree-diff against today's `origin/main`: later PRs touching the same files make a merged
  branch look unmerged (false PRESERVE). Content-empty is corroboration only.
