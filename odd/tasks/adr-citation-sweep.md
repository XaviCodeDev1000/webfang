# adr-citation-sweep — repoint the citations the retired ADR corpus left behind

Umbrella: #3142. Source of the citations: the 21 records retired by #3143, now recoverable with
`git log --diff-filter=D --name-only -- docs/adr/`. The surviving index is `docs/adr/README.md`.

## Specs

**S1 (issue #3142, "Task", verbatim).** "Repoint or remove the ~439 `ADR-NNNN` citations that
live inside `crates/**` — code comments, doc comments and two operator-facing strings — so each
one names a source that still exists or states the fact inline."

**S2 (issue #3142, "Acceptance criteria", verbatim).** "No `ADR-` citation in `crates/**` points
at a file that no longer exists without saying so; prefer the enforcing source (a symbol, an
`AGENTS.md` section, a gate script) over a number."

**S3 (issue #3142, "Acceptance criteria", verbatim).** "The two operator-facing strings are
rewritten so they stand on their own."

**S4 (issue #3142, "Acceptance criteria", verbatim).** "`cargo fmt --all -- --check`, `cargo
clippy --all-targets --all-features -- -D warnings` and the touched test targets stay green."

**S5 (issue #3142, "Acceptance criteria", verbatim).** "Delivered as reviewable slices: one
candidate of this size exceeds the reviewer context budget, so it has to be chained."

Measured population at #3143 (citations inside `crates/**`): `ADR-0004` 179, `ADR-0012-B` 83,
`ADR-002` 47, `ADR-0021` 44, `ADR-0012` 25, `ADR-0010` 24, `ADR-0016` 16, `ADR-0014` 14,
`ADR-0020` 3, `ADR-0013` 3, `ADR-0023` 1.

## Tasks

- T1 · S1, S3 · inline · one PR: the three operator-facing strings
  (`cli/args/ai/ai_notices.rs`, `cli/commands/show.rs`) rewritten so they stand on their own, with
  their pinned tests and snapshots updated.
- T2 · S1, S2 · writer · `cli/` comment citations (ADR-0004, ADR-002, ADR-0021 clusters), **plus the
  leftovers no slice owned** — `cli/args/{crawler,export,obsidian}.rs`, `crawler_args.rs`,
  `crawler_spec_parity_tests.rs` and `webfang_mcp/**` — so both crates land at zero. T7 was folded
  into this slice instead of opening another PR.
- T3 · S1, S2 · writer · `domain/` comment citations, including the 47 `ADR-002` in `options_spec`.
- T4 · S1, S2 · writer · `application/` comment citations (ADR-0012-B matrix, ADR-0016 lifecycle).
- T5 · S1, S2 · writer · `infrastructure/` comment citations (ADR-0012-B, ADR-0021, ADR-0023).
- T6 · S1, S2 · writer · `crates/webfang_mcp/**` and `crates/*/tests/**`.

Each task is one PR with `Closes part of #3142` (the umbrella stays open), delivered sequentially
from a fresh `main`, and each needs its own worktree because a branch never changes inside one.

## Log

- L1 — user, verbatim: "ya esta merge queue, arrancamos con los follow-up ?" → the follow-up work
  authorized was #3142 and #3147; #3147 shipped in #3158.
- L2 — user, verbatim: "Parte local lista: copié el .envrc al worktree, corrí direnv allow y
  verifiqué que las cuatro variables cargan con el CARGO_TARGET_DIR correcto. El repo sigue
  limpio." + refusal to apply `status:approved` to #3142 because it would be self-approval.
  Consequence recorded: no slice PR can open until that protected label exists.
- L3 — the `.envrc` bootstrap block printed by `scripts/ci_batch_branch.sh` omits
  `PATH_add $HOME/.local/share/mbx/bin`, so a tree bootstrapped from it builds without the
  compiler cache. The parent's first template inherited that omission; recorded, not fixed here.
- L4 — user, verbatim: "y porque no empezar ahora T7 ? ya tienes localizado los cambios hacerlo
  directamente en alguna pr abierta y asi nos ahorramos tiempo y trabajo, ? no tiene sentido abrir
  otra pr para algo que lo tenemos y solo falta atacarlo ? que opinas?" → T7 folded into #3165:
  same crate, same rationale, one PR, one CI cycle and one merge fewer.
