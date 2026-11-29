# T7B — `CliExit::Interrupted`, exit 130/143 (#3162)

Mission A2 of Lane A. `status:approved` on #3162 (2026-11-29). Branch `fix/t7b-interrupted-exit-codes`, cut from `main` @ `b68e67f3`.

## Specs

**S1.** The interruption exit contract. Owner decision D3, selected verbatim: "A — Sí: 130 en SIGINT, 143 en SIGTERM". `SIGINT` → exit `130`, `SIGTERM` → exit `143`.

**S2.** Surface, from the plan record: "`CliExit::Interrupted` 130/143 in own commit, update `cancelled_maps_to_success_exit_0_before_classification` (#840), `!` surface". Code surface is the exit mapping in `crates/webfang_core/src/cli/error.rs` plus `crates/webfang_core/src/cli/shutdown.rs`, and nothing else. The interruption marker in `RecordStore` is NOT part of this slice. `--shutdown-grace` is NOT part of this slice.

Amendment (Lane A decision, L3): `shutdown.rs` is included because S1 is unreachable without it. `cancelled_exit(bool)` receives only a boolean, and the delivered signal's name is produced and then discarded in `ShutdownGuard`'s listener (`TerminationOutcome::Event(name)` is logged, then dropped). No surface limited to `error.rs` can tell SIGINT from SIGTERM. `shutdown.rs` IS Lane A's own row ("`cli/` — signal handling and exit mapping"); the earlier `error.rs`-only wording was over-narrow, not a boundary of the lane.

**S3.** Breaking-signal rule (`S7`): "Un cambio de contrato lleva `!` en el título." The `!` goes on the surface the lander keeps — the PR title — and this slice is its own commit so it stays independently revertible. `CHANGELOG.md` is untouched: single writer is the Release PR.

**S4.** `S16`: "T7B must update `cancelled_maps_to_success_exit_0_before_classification` (#840)." Update the test to the new contract; never delete it silently.

**S5.** Verification: a real-signal binary test asserting `130` for `SIGINT` and `143` for `SIGTERM` once the drain concludes, unix only. Windows and `SIGHUP` are declared as unverifiable limits in the PR body, not as pending work. `SIGHUP` keeps draining with no distinct code: D3 named only 130/143, so no `129` is assumed.

**S6.** Lane A surfaces only: signal handling and exit mapping. NOT `cli/config.rs`, NOT `cli/args/`, NOT `cli/commands/` (Lane C), NOT `application/`, NOT `webfang_mcp/`. A file outside them is read-only: stop and report.

## Tasks

- T1 · S1,S4,S5 · RED: real-signal binary test asserting 130/143; update the #840 test to the new expectation · commit RED
- T2 · S1,S2,S3 · GREEN: `CliExit::Interrupted` + exit mapping in `cli/error.rs` · commit GREEN
- T3 · S1-S6 · full gate set + PR title carries `!` · commit

## Log

- L1 — Owner's instruction (verbatim): "A2/T7B espera decisión D3 del dueño." Decision D3 answered by the owner selecting: "A — Sí: 130 en SIGINT, 143 en SIGTERM". Then: "status:approved aplicado" on #3162. Plan record `T7B`: "`CliExit::Interrupted` 130/143 in own commit, update `cancelled_maps_to_success_exit_0_before_classification` (#840), `!` surface".
- L2 — Worktree `fix-t7b-interrupted-exit-codes` fast-forwarded `99471ded` → `b68e67f3` (ff-only, `FF_RC=0`), clean tree, direnv resolves, isolation reports `reason=own-registered-target`. `.codegraph` present; `.codedb` absent — index before exploring.
- L3 — The delegated writer stopped before editing with a correct diagnosis: S1 needs the delivered signal's NAME at exit time, and that name exists only in `cli/shutdown.rs`, where `TerminationOutcome::Event(name)` is logged and then dropped; `cancelled_exit(bool)` carries no identity, and both call sites (`cli/orchestrator/mod.rs`, `cli/batch_flow.rs`) pass only `cancel.is_cancelled()`. `Interrupted` in `error.rs` today is `std::io::ErrorKind::Interrupted` (transient-Io grouping), nothing signal-related. Lane A decision: one-extra-file route — record the observed event in `shutdown.rs`, add `CliExit::Interrupted(TerminationEvent)` in `error.rs` with SIGINT->130, SIGTERM->143, SIGHUP->0, keeping `cancelled_exit(bool)`'s signature so the two call sites stay untouched. Rejected the explicit-data variant (three files plus a signature change) and rejected collapsing SIGTERM to 130, which would contradict the owner's D3 verbatim. Programmatic cancellation (MCP, nested engine token) must keep exit 0: the mapping fires only for a real observed signal, never for token cancellation in general.
