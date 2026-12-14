---
name: webfang-worktree-ops
description: "Trigger: worktree, bootstrap, .envrc, identity gate, manifest, target dir, orphan sweep, post-merge cleanup, residue classification, contamination. Run webfang worktree lifecycle safely; complement Engram #2307."
license: Apache-2.0
metadata:
  author: webfang
  version: "1.5"
---

## Activation Contract

Activate on: worktree create/bootstrap, `.envrc`/manifest, `CARGO_TARGET_DIR`, worktree
commits, identity-gate diagnosis, orphan sweeps, residue classification, post-merge cleanup,
mismatch/contamination, tools resolving to `main`. Skip trivial in-place edits.

## Hard Rules

- Place: sibling under `~/Projects/Rust/webfang-worktrees/`; never in-repo, never `/tmp`. One
  per session; never `checkout`/`switch`/`stash`, `worktree add --force`/`move`/`lock`; never
  edit `.git/worktrees/` by hand.
- Bootstrap only via producer: `bash scripts/lib/worktree_bootstrap.sh <abs-tree>`. Never
  hand-write `.envrc` or derive it from another tree. Append
  `PATH_add $HOME/.local/share/mbx/bin` if absent (policy = 5 lines). Re-run `direnv allow`
  after any `.envrc` edit.
- `.envrc`/`.env`/`.worktree-identity`: gitignored, per-tree. Missing `.envrc` ⇒ inherits parent
  `CARGO_TARGET_DIR` (usually main's) — isolation is never inherited. `cp .env` from main.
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
| New branch | `git worktree add <sibling> -b <type/desc> origin/main` → Execution Steps |
| Producer refuses / detached HEAD | `--force` only if deliberate re-bootstrap; detached = hard stop |
| Commit denied / proxy mismatch | Re-run producer + load direnv, retry / verify attestation; never bypass |
| Merge landed / residue? | Residue protocol + audit CSV first |
| Orphan targets / indexes | Dry-run sweep, read report; execute only with owner token |
| Tools see `main` / wrong target | Isolation Verification; fix the failing check |

## Execution Steps

1. `git worktree add <sibling> -b <type/desc> origin/main`; confirm branch↔dir identity.
2. `bash scripts/lib/worktree_bootstrap.sh <abs-tree>`; append PATH_add line if absent;
   `cp -n <main>/.env <tree>/.env` (never overwrite an existing per-tree `.env`);
   `(cd <tree> && direnv allow)`.
3. `(cd <tree> && codegraph init)`; `codedb <abs-tree> reindex && codedb <abs-tree> status`.
4. Isolation Verification. No exceptions.
5. Optional `bash scripts/seed_target.sh` (direnv-loaded): `cold` normal, `refused` = stop.
6. Commit after every completed step.
7. On merge: residue protocol incl. removal sequence, then codedb-index sweep (dry-run → token).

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

Return: path + branch; producer/index/seed status; 3 isolation values; identity-gate result;
sweep report if any; on cleanup: CSV path, counts, `worktree list`/`branch -vv`/clean status.

## References

- `references/residue-classification.md`, `references/sources.md` (Engram + sources of truth).
- `../../../AGENTS.md` § Worktree policy (normative).
- `../../../scripts/lib/worktree_bootstrap.sh` · `worktree_identity.sh` ·
  `githooks/identity-gate.sh` · `seed_target.sh` · `sweep_orphan_targets.sh` ·
  `lib/worktree_paths.sh` · `sweep_orphan_codedb_indexes.sh` (all under `scripts/`).
