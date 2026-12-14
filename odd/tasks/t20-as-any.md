# T20 as_any — a default that panics is a latent outage

Branch `fix/t20-as-any` · worktree `~/Projects/Rust/webfang-worktrees/fix-t20-as-any`
· base `origin/main @ eb26f88d`. Issue #3010, slice T20 of the remediation plan.

## Specs

S1 — Verbatim from #3010: "`domain/embedding_port.rs::EmbeddingPort::as_any` has a default
implementation that panics. Telemetry in `webfang_cli/src/main/ai.rs::print_embedding_summary`
downcasts through it. Implementors that forget to override it break a diagnostic."

S2 — Verbatim: "2026-11-23 audit (Engram obs #3320): a default that panics turns an optional
telemetry optimization into a latent outage."

S3 — Verbatim acceptance: "`as_any()` can no longer panic for an otherwise valid implementor." and
"Object safety is preserved and all current implementors are covered by tests."

S4 — The owner's decision, 2026-12-04, verbatim answer to the closed question: **"Método requerido
(breaking)"**. `as_any` becomes a required method with no body. The owner accepted the consequence:
release-plz reads it as a breaking change on a public trait and bumps MAJOR. Do **not** add a
deprecation shim, and do not soften the signature to `Option` — the owner chose the plain required
method over both alternatives.

## Tasks

- T1 · S1,S4 · writer · make `as_any` a required method; every implementor in the tree writes it
- T2 · S3 · writer · object safety still holds: the trait is still usable as `dyn EmbeddingPort`,
  and the downcast site keeps working
- T3 · S3 · writer · a test that fails if a future implementor is left uncovered, plus the gates

## Constraints

- Every implementor in the repository must be covered, including test doubles and the benchmark
  harness. A missed one is a compile error, which is the point: the compiler becomes the guard.
- `print_embedding_summary` must keep its behaviour for an implementor that returns its own type.
- No production `.unwrap()`. Do not touch `.github/`, `docs/` or `CHANGELOG.md`.
- Do not bump the version yourself: a version bump is a release act, not part of a fix commit.

## Log

**L1** — Owner instruction, 2026-12-04, translated to English (the original lives in the session
transcript): "Let's finish everything that is pending; remember to delegate ODD, reviews and official
documentation."

**L2** — The issue asked for a decision ("immediate required-method change vs deprecation-first
(public trait, semver impact)"). It was put to the owner as a closed question on 2026-12-04 and
answered **"Método requerido (breaking)"**, with the MAJOR-bump consequence shown in the option's
preview. That answer is the authority for S4; do not re-litigate it.

**L3** — Measured 2026-12-04: `origin/main` moved from `8582338b` to `eb26f88d` (#3326 landed) while
the other slices were being written. This tree is cut from `eb26f88d`; the sibling slices merge
forward separately.
