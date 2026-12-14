# Sources — webfang-worktree-ops

Normative rules live in the repo; depth/diagnosis lives in Engram. Do not copy either into
SKILL.md.

## Engram (depth / diagnosis)

| Topic | Query | Obs | Scope |
| --- | --- | --- | --- |
| Worktree bootstrap, seeds, cleanup, target dirs, `.envrc` traps | `worktree target dir seed bootstrap envrc` | #2307 | project |
| Isolation gaps: missing/unallowed `.envrc`, indexes resolving to `main` | `worktree isolation envrc direnv codegraph codedb` | #3144 | project |
| Recurring env failures: `/tmp` leaks, false rustdoc ICE (mbx), CI state | `env failures tmp rustdoc mbx` | #3141 | project |
| Workstation build profile (mbx, mold, OOM, timings) | `build profile mbx mold cargo target OOM` | #2306 | personal |
| Contamination, immutable history, hard-deny | `contamination history immutable hard-deny governance` | #2312 | project |
| Identity-exception protocol (`../../../docs/worktree-identity-exception.md`) | `identity exception protocol external anchor ancestry` | #3201 | project |
| ODD feature: sweep + identity gate | `ODD worktree-cache-gc tasks` | #3199 | project |
| Verified guard gaps / audit findings | `sweep hook audit fail-open namespace` | #3192, #3202 | project |

Resolve with `engram search "<query>" --project webfang [--scope personal]` or `mem_search`.

## Activation source of truth (non-Engram)

- `direnv export bash` in the worktree — must print the rc's exports (e.g.
  `CARGO_TARGET_DIR=$'.../<tree>'`); empty output means the rc is blocked, then `direnv allow`.
  `direnv status` is NOT a discriminator: it prints `Found RC allowed 0` in `main` too, which is
  loaded and working.
- `codedb <abs-worktree> status` — `root` must be the worktree and `head` its `git rev-parse --short HEAD`.
  The codedb CLI is positional-first; `status` with a trailing path acts on the cwd project.
- `codegraph status` with the worktree as cwd — `Project:` must name the worktree; `Not initialized`
  means it silently falls back to `main`.

## Repo sources of truth (normative)

- `../../../scripts/worktree_add.sh` — single create+bootstrap entrypoint: validates
  placement/identity (refuses before touching git), `git worktree add`, producer, index
  init when present, isolation verification with a named stage on failure.
- `../../../scripts/lib/worktree_bootstrap.sh` — bootstrap producer (invoked by the wrapper
  and directly by `ci_batch_branch.sh`): writes per-tree `.envrc` (full 5-line policy incl.
  `PATH_add $HOME/.local/share/mbx/bin`) and `.worktree-identity`, `cp -n`-copies main's
  `.env`, conditional `direnv allow`. Never hand-write `.envrc`.
- `../../../AGENTS.md` — § Worktree policy: iron rules, placement/naming, identity proxy +
  exception protocol, per-worktree bootstrap, frequent commits, post-merge cleanup, shared vs
  per-worktree resources, reserved namespace, contamination, immutable history.
- `../../../docs/worktree-identity-exception.md` — three conditions, four audit trailers,
  attestation record and the guards it never bypasses.
- `../../../scripts/seed_target.sh` — seed contract (`cold` normal, `refused` not a build).
- `../../../scripts/worktree_identity.sh` — manifest bootstrap; `../../../scripts/githooks/identity-gate.sh`
  — fail-closed commit gate; `../../../scripts/sweep_orphan_targets.sh` — dry-run orphan classifier.