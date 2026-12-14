---
name: webfang-worktree-ops
description: "Trigger: worktree, bootstrap, .envrc, identity gate, manifest, target dir, orphan sweep, post-merge cleanup, residue classification, contamination. Run webfang worktree lifecycle safely; complement Engram #2307."
license: Apache-2.0
metadata:
  author: webfang
  version: "1.6"
---

## Activation Contract

Activate on: worktree create/bootstrap, `.envrc`/manifest, `CARGO_TARGET_DIR`, worktree
commits, identity-gate diagnosis, orphan sweeps, residue classification, post-merge cleanup,
mismatch/contamination, tools resolving to `main`. Skip trivial in-place edits.

## Hard Rules

- Place: sibling under `~/Projects/Rust/webfang-worktrees/`; never in-repo, never `/tmp`. One
  per session; never `checkout`/`switch`/`stash`, `worktree add --force`/`move`/`lock`; never
  edit `.git/worktrees/` by hand.
- Bootstrap only via the entrypoint: `scripts/worktree_add.sh <abs-sibling> -b <type/desc>
  [base-ref]` from the repo root (creates + producer + indexes + verification; nonzero
  naming the stage on failure). Never hand-write `.envrc`, never a bare
  `git worktree add`. The producer (`scripts/lib/worktree_bootstrap.sh`) owns the artifact:
  full 5-line policy incl. `PATH_add $HOME/.local/share/mbx/bin`, `cp -n` of main's `.env`,
  conditional `direnv allow`. `ci_batch_branch.sh` calls the producer directly.
- `.envrc`/`.env`/`.worktree-identity`: gitignored, per-tree. Missing `.envrc` ⇒ inherits parent
  `CARGO_TARGET_DIR` (usually main's) — isolation is never inherited.
- Non-interactive shells: `eval "$(direnv export bash)"` before cargo/commit. `direnv status`/
  `exec` never prove activation.
- `.codegraph/`/codedb per-tree; missing ⇒ silently `main`. Absolute paths only; codedb is
  positional (`codedb <abs-tree> status`).
- Identity: `basename "$PWD"` == branch (`/`→`-`) + manifest present. Mismatch/detached = hard
  stop absent valid attestation (`docs/worktree-identity-exception.md`). Never bypass
  `scripts/githooks/identity-gate.sh`.
- `odd/tasks/<feature>.md` inside the mission worktree, never main.
- Reserved `seeds/`, `seeds-webfang/`, `quarantine/`, `quarantine-webfang/`: never targets,
  never collected.
- Sweeps dry-run by default; `--execute` only with owner `SWEEP_CONFIRM_TOKEN`. Registry =
  `.envrc` declarations, never root paths.
- Residue iff clean + PR `MERGED` + `headRefOid` == HEAD + not cross-repo; dirty ⇒ preserve;
  `git cherry`/tree-diff never decide; ignored files inventoried before removal
  (`references/residue-classification.md`).
- Contamination (outside-tree work, unexpected stash pop): STOP, no cleanup, report + await.
  Pushed history immutable: fix forward only, never reset/rebase it.

## Decision Gates

| Situation | Action |
| --- | --- |
| New branch | `scripts/worktree_add.sh <abs-sibling> -b <type/desc>` (default base `origin/main`) → Execution Steps |
| Producer refuses / detached HEAD | `--force` only if deliberate re-bootstrap; detached = hard stop |
| Commit denied / proxy mismatch | Re-run producer + load direnv, retry / verify attestation; never bypass |
| Merge landed / residue? | Residue protocol + audit CSV first |
| Orphan targets / indexes | Dry-run sweep, read report; execute only with owner token |
| Tools see `main` / wrong target | Isolation Verification; fix the failing check |

## Execution Steps

1. `scripts/worktree_add.sh <abs-sibling> -b <type/desc> [base-ref]`; it refuses invalid
   placement/identity before touching git, creates the tree, runs the producer, initialises
   both indexes when present, and verifies isolation. Nonzero ⇒ stop, fix the named stage.
2. Isolation Verification (the wrapper already ran it; re-run on any doubt).
3. Optional `bash scripts/seed_target.sh` (direnv-loaded): `cold` normal, `refused` = stop.
4. Commit after every completed step.
5. On merge: residue protocol incl. removal sequence, then codedb-index sweep (dry-run → token).

## Isolation Verification

Mandatory after bootstrap; all three pass with observed values:

```bash
W=<abs-worktree>
(cd "$W" && direnv export bash 2>/dev/null) | grep -o "CARGO_TARGET_DIR=\$'[^']*'"   # …/cargo-target/<tree>; empty=blocked
(cd "$W" && codegraph status | head -8)                                               # Project: <tree>
codedb "$W" status | grep -E 'root|files|head'                                        # root=$W, head=HEAD
(cd "$W" && eval "$(direnv export bash)" >/dev/null 2>&1 && scripts/githooks/identity-gate.sh)  # exit 0
```

Traps: `direnv exec` runs blocked; `direnv status` also passes in main. Fixes: inherited
target ⇒ `.envrc`; `Not initialized` ⇒ init; stale head ⇒ reindex; denial ⇒ producer.

## Output Contract

Return: path + branch; wrapper/index/seed status; 3 isolation values; identity-gate result;
sweep report if any; on cleanup: CSV path, counts, `worktree list`/`branch -vv`/clean status.

## References

- `references/residue-classification.md`, `references/sources.md` (Engram + sources of truth).
- `../../../AGENTS.md` § Worktree policy (normative).
- `../../../scripts/worktree_add.sh` · `lib/worktree_bootstrap.sh` ·
  `worktree_identity.sh` ·
  `githooks/identity-gate.sh` · `seed_target.sh` · `sweep_orphan_targets.sh` ·
  `lib/worktree_paths.sh` · `sweep_orphan_codedb_indexes.sh` (all under `scripts/`).
