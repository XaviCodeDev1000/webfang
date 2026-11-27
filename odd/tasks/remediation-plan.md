# WebFang remediation plan — prepared ODD mission record

Objective: adapt the 21-PR remediation plan at `/home/xavi/Projects/Rust/plan-de-remidiacion-de-webfang.md` to repository policy and leave ONE prepared mission worktree; this phase changes no source code and opens no PR.
Branch: `feat/remediation-plan` · Worktree: `~/Projects/Rust/webfang-worktrees/feat-remediation-plan` (base `origin/main` @ `ca9bbeeb`) · Delivery: sequential slices from `main`, one phase per PR, no stacked PRs; a fresh worktree per slice · Runner: `env -u RUSTC_WRAPPER CARGO_TARGET_DIR=<tree-target> CARGO_INCREMENTAL=0 cargo nextest run -p <crate> --retries 0`.

## Specs

**S1.** Scope and verbatim authorization. The owner asked:

> creame un worktree con odd para implementar el siguiente Plan de remediación de WebFang debemos adaptar el plan a las pliticas de nuestro repositorio

and then bounded it explicitly:

> pero no lo implementamos lo dejamos preparado solamente

Therefore this phase produces the worktree, the indexes, the identity manifest and this ODD document. No Rust source, no `.github/`, no `Cargo.toml`, no PR, no push. The source plan itself is the input artifact and stays outside the repo.

**S2.** Plan shape is preserved. The source is titled "# Plan de remediación de WebFang: una fase = una PR" and defines PR-0 … PR-20 with a size (S/M/L), findings (E1–E12), dependencies and decision IDs (D1–D8). All 21 phases are carried into `## Tasks` as `T0` … `T20` with their finding IDs and decisions intact. Findings marked **(hipótesis)** in the plan stay hypotheses here.

**S3.** Test-first is kept verbatim:

> 1. **Rojo primero.** El commit 1 añade el test que reproduce el hallazgo y falla. El commit 2 lo arregla. Así el revisor ve que el test detecta el problema y que el arreglo lo resuelve. El gate se evalúa sobre el último commit.

ODD form: observe RED precisely (fails for the defect's reason), then GREEN, then refactor. Each test asserts every observable effect of the rule (output, exit code, persisted data) through the public interface, using the six-node diagnostic (observable behavior, ephemeral adapters, semantic assertions, effort distribution, simple arrange, absolute determinism). Snapshots via `insta` with `redact_nondeterministic()`; never `.snap.new` in a commit.

**S4.** Additive-first is kept verbatim:

> 3. **Cambios aditivos antes que rupturas.** Campos nuevos opcionales (`serde(default)`, `skip_serializing_if`) y flags nuevos con el default actual. Los cambios de default van en su propia PR o commit, para poder revertirlos solos.

A default change (cookie store PR-2, resume exit codes PR-7, query policy PR-5, robots policy PR-11, browser opt-in PR-10) is its own commit/PR so it can be reverted alone.

**S5.** Permanent probes are kept verbatim:

> 4. **Reproducir los hallazgos como tests permanentes.** Los `zz_probe_*` se borraron. Cada PR reconstruye su probe como test de la suite.

No throwaway probe scripts. A finding without a named permanent test is not closed.

**S6.** Process tests are kept verbatim:

> 5. **Tests de proceso real** cuando el hallazgo es de CLI (`--resume`, señales, exit codes). Hoy `webfang_cli` tiene 6 tests y ninguno ejecuta el binario; los de binario viven en `webfang_core/tests`. Se siguen escribiendo allí y PR-20 decide si se migran.

Until T20 decides otherwise, real-binary tests stay in `crates/webfang_core/tests/` and resolve the binary with `Command::new(webfang_path())`, never `cargo_bin("webfang")`.

**S7.** CHANGELOG adaptation. The plan says:

> 2. **Una PR, un contrato.** Si una PR cambia una conducta observable (exit code, formato JSONL, flags), lo dice en el título y en el CHANGELOG, según la política del repo.

and its DoD repeats:

> - [ ] CHANGELOG actualizado si hay cambio observable.

ADAPTED: `CHANGELOG.md` has a single writer (the Release PR) and must stay untouched in work PRs. Observable changes go in the PR title/description; the Release PR writes the changelog line. For a breaking surface, the maintainer decides the merge strategy first and the `!` marker goes on the surface that strategy keeps (`type!:` / `type(scope)!:` on a one-commit subject, on the PR title for a multi-commit squash); a bare `BREAKING CHANGE:` footer is not enough.

**S8.** Dependency map adaptation. The plan's `Depende de` column and recommended order are ordering constraints only, never branch targets: this repo has no stacked PRs and `scripts/check-topology.sh` forbids a working branch targeting another working branch. Each slice is cut from an updated `main`, delivered as a normal PR, merged through the queue, and the next slice starts from the new `main`. The order in `## Log` is the delivery order; a slice blocked by an unmerged predecessor stays `BLOQUEADO`, not retargeted.

**S9.** Authorization gates (repo policy: ask first). These actions are recorded as blockers in their tasks and must not be executed without explicit owner authorization: editing `.github/workflows/release.yml` and `.github/workflows/mutants.yml` (T3); `cargo build --release` and benchmark runs in release (T0, T1, T8); adding or removing dependencies, e.g. keyed `governor` for per-host limiting (T12); changing feature flags or profiles, e.g. `crash-injection` gating (T1); new files outside `crates/`, `crates/*/tests/`, `benches/`, `examples/` (the `odd/` mission document is the sole exception, authorized by the ODD workflow itself); deleting files; merging or publishing anything. No dependency unification: dashmap 5/6 and selectors 0.35/0.37/0.38 are deliberate.

**S10.** English-only artifacts. Repo rule: "English only — every repository-facing artifact (code, comments, docs, commits, errors, logs, tracing)". All new warnings, summaries, flags, docs, tests and commits are authored in English. Spanish strings in the source plan (`"SSRF entry guard DESACTIVADO..."`, `"INTERRUMPIDO: N URLs sin procesar"`, `"nada pendiente — N URL(s)"`, etc.) are quoted source material, not new text. T17 item 6 ("decidir un idioma") is resolved by this policy: English.

**S11.** Gate commands (authoritative, not the plan's abbreviated DoD): `cargo check`; `cargo clippy --all-targets --all-features -- -D warnings -W clippy::cognitive_complexity -W clippy::too_many_lines`; `cargo fmt --all -- --check` (bare `fmt` is a fixer, not evidence); `env "RUSTDOCFLAGS=-D warnings" cargo doc --workspace --all-features --no-deps`; `bash scripts/ci_fast_gate.sh` with its coverage report read before push; `cargo nextest run ... --retries 0` on touched crates; `cargo insta review` for every snapshot diff. Static guards: no new `#[allow(dead_code)]`, no production `.unwrap()`, no `domain → infrastructure/application/adapters` imports, no new `std::env` in `domain`, `unsafe_code = deny` with SAFETY comments on any local allow, 500-line descending file-size ratchet, `cargo-deny`/`cargo-audit` clean, and mutation-gate assertions on every new logic path (a surviving mutant in the diff is exit 2).

**S12.** Fetch guard chain is binding on T10, T12, T13, T18 and T19: `ValidUrl` → rate limit (pacing before dial) → timeout → redirect policy → SSRF at every dial/hop → retry classification → capped body read (`DEFAULT_MAX_PAGE_BYTES` = 50 MiB). Browser backends, robots fetching, charset detection and asset downloads are fetch paths and do not get an exception. Obtain explicit owner authorization before using a new HTTP stack; `wreq` only, never `reqwest`.

**S13.** PR gates and ownership. Before any PR is opened: a linked issue carrying `Closes part of #N` (for a slice of an umbrella, so it does not auto-close it mid-plan) with `status:approved` set by the maintainer (never self-approved), exactly one `type:*` label, a conventional branch name, and no AI attribution in commits. No PR, push or merge in this phase; the maintainer owns all delivery decisions.

**S14.** Measurement before behavior. T0 confirms E2, E3, E12, the release feature matrix and Obscura inclusion in distributed artifacts before any behavior change; T8/T10 re-confirm their read-only findings at slice start. A finding is not "confirmed" until reproduced against HEAD. T0 and the benchmark it adds are the only repository changes allowed for measurement.

**S15.** Risk and review. Every code task closes with a `Risk: item N (reason)` or `Risk: none` line per the ODD high-risk list (data/irreversible effects, security, consumed contracts, concurrency, delivery/environment, no test catches it). High-risk items get their own commit and an independent verifier after the change's own checks. Native review is an outside view only, driven by the user-owned RDD switch and per-candidate consent; candidate = one work-unit commit, never the accumulated branch.

**S16.** Pinned surfaces. Do not change them without a dedicated decision: MCP tool count pinned by `crates/webfang_mcp/tests/stdio_handshake.rs` (T14 adds `outputSchema`, not tools); `RecordStore` backward compatibility under `serde(default)` (T5, T6, T8, T9) — a `drop` query policy must keep `canonical_key` bit-for-bit identical, and a changed policy must abort resume with a clear message; crash-recovery transition `Exported → Committed` and the crash matrix (T8); `EmbeddingPort`, JSON/SQLite separation, SPA detection, MCP stdio/stderr discipline, crate layout, and `webfang_test_utils` as dev-only (explicitly out of scope by the source plan). `docs/` stays untouched unless explicitly asked; `evidence/<mission>/` is annotated, never rewritten.

**S17.** Decision defaults. D1 warning-with-endpoint-host, D2-a truthful message plus tests with `--refresh` deferred, D3 exit 130/143 in a separate commit with changelog noted in the PR description, D4 RFC 9309 with `--robots-unreachable`, D5 no MCP resume, D6 browsers blocked by default with operator opt-in, D7 macOS Intel only with real users, D8 keep `drop` with visibility and optional policy. A different choice requires an explicit owner decision appended to `## Log` and rewrites only the affected slice.

**S18.** Observability. Every behavior change ships structured `tracing` fields, `#[instrument(skip(...), fields(...))]` on hot paths, `log_scrape_error` on error paths, correlation IDs propagated to each unit of work, and a final structured summary. No bare `warn!`/`eprintln!` for error paths, no `span.enter()` across `.await`.

## Tasks

Route is the default inline route; it is re-evaluated per slice against the delegation triggers. Status `PREPARED` means planned only — no implementation in this phase.

- `T0` · PR-0 · S14,S9,S11 · inline · PREPARED · commit `-` · baseline measurement, release benchmark, feature matrix; no behavior change; gates release build
- `T1` · PR-1 · S4,S9,S15 · inline · PREPARED · commit `-` · SSRF hatch warning + crash points behind feature gate; E2/E3; needs T0; gates feature flag
- `T2` · PR-2 · S4,S7,S18 · inline · PREPARED · commit `-` · cookie isolation via `enable_cookies`, default false for shared client; E1
- `T3` · PR-3 · S9,S13 · inline · PREPARED · commit `-` · release CI `needs:` gate, SSRF mutation globs, coverage floor; gates `.github/`
- `T4` · PR-4 · S3,S5,S6,S7,S16 · inline · PREPARED · commit `-` · honest `--resume` in crawl DOM, E4–E7, decision D2; result struct instead of breaking `filter_committed` signature
- `T5` · PR-5 · S4,S7,S16,S18 · inline · PREPARED · commit `-` · URL identity and query policy, E8, D8; needs T4 keys; `drop` key bit-for-bit identical
- `T6` · PR-6 · S4,S11,S16,S18 · inline · PREPARED · commit `-` · visible semantic degradation, E9, D1; additive JSONL marker + `serde(default)` store field
- `T7` · PR-7 · S3,S7,S12,S15,S18 · inline · PREPARED · commit `-` · cancelable backoff, second signal, exit 130/143 (D3) in its own commit; E10/E11
- `T8` · PR-8 · S14,S15,S16 · inline · PREPARED · commit `-` · surgical persistence fix, E12 part 1; needs T0; crash matrix must stay green
- `T9` · PR-9 · S9,S15,S16 · inline · PREPARED · commit `-` · structural persistence + single corruption policy, E12 part 2; needs T8 and T0 go/no-go; may split A/B/C
- `T10` · PR-10 · S9,S12,S17,S18 · inline · PREPARED · commit `-` · browser SSRF, D6; needs T0; commits: MCP opt-in → scheme filter → byte cap → CDP interception → Obscura status
- `T11` · PR-11 · S4,S7,S12,S17,S18 · inline · PREPARED · commit `-` · robots.txt typed result, TTL/cap, real UA, D4; `--ignore-robots` in MCP
- `T12` · PR-12 · S9,S12,S17 · inline · PREPARED · commit `-` · crawl-delay + per-host limiter; needs T11; gates new dependency
- `T13` · PR-13 · S12,S15,S18 · inline · PREPARED · commit `-` · crawler robustness: global deadline, link/URL caps, `HashSet` links, binary pre-filter, decompression bomb test
- `T14` · PR-14 · S5,S11,S16,S18 · inline · PREPARED · commit `-` · MCP contract: 36 inputSchema snapshots, additive outputSchema, contract version, error slugs; tool count pinned
- `T15` · PR-15 · S3,S17,S18 · inline · PREPARED · commit `-` · MCP cancellation/deadlines/semaphores, D5; needs T7 pattern; `ct` propagation
- `T16` · PR-16 · S4,S15,S18 · inline · PREPARED · commit `-` · MCP HTTP hardening: Host/Origin validation, token from file/env, connection cap
- `T17` · PR-17 · S7,S10,S11,S18 · inline · PREPARED · commit `-` · honest config/CLI: typo warning, proxy notice, inert flags, options test, stdout/stderr split; needs T2; language = English
- `T18` · PR-18 · S9,S12,S15,S18 · inline · PREPARED · commit `-` · canonical-path writes, Obsidian/asset root gate, proxy+host normalization, secret-leak tests
- `T19` · PR-19 · S12,S18 · inline · PREPARED · commit `-` · charset detection order BOM → Content-Type → meta charset → UTF-8; decode-substitution warning
- `T20` · PR-20 · S6,S11,S13,S16 · inline · PREPARED · commit `-` · hygiene and process tests; dead-code guard; decide `webfang_cli` test migration; needs all prior slices

## Log

**L1** — Original request, verbatim:

> creame un worktree con odd para implementar el siguiente Plan de remediación de WebFang debemos adaptar el plan a las pliticas de nuestro repositorio

**L2** — Scope correction, verbatim:

> pero no lo implementamos lo dejamos preparado solamente

**L3** — Adaptation decisions (source plan → repo policy). The plan has five direct conflicts with `AGENTS.md`, resolved in Specs S7–S11: (a) per-PR CHANGELOG edits → Release PR only; (b) PR dependency graph as branch targets → sequential slices from `main`, no stacked PRs; (c) abbreviated DoD (`cargo clippy`, `cargo fmt`) → the exact `--all-targets --all-features` / `--check` forms plus rustdoc and the local gate with its coverage report; (d) Spanish user-facing strings → English-only new artifacts, source strings quoted only; (e) release builds, `.github/`, feature flags, dependencies and new files outside allowed dirs → explicit owner authorization recorded as blockers. Kept unchanged: red-first, additive-first, permanent probes, real-binary tests, mutation-gate assertions, hypothesis discipline, D1–D8 defaults.

**L4** — Delivery order from the source plan, now a merge sequence on `main`: T0 → (T1, T2, T3) → T4 → T6 → T5 → T7 → T8 → T10 → T11 → T12 → T13 → T14 → T15 → T16 → T17 → T18 → T19 → T9 → T20. Parentheses mark slices that are mutually independent but still merged one by one. T9 is last unless T0/T8 release benchmarks justify promoting it.

**L5** — Bootstrap evidence (observed, not assumed): worktree created with `git worktree add …/feat-remediation-plan -b feat/remediation-plan origin/main` at `ca9bbeeb`; identity proxy `feat-remediation-plan` ↔ `feat/remediation-plan` OK; `.envrc` is exactly 5 lines with `$TREE` substituted; `direnv allow` active, `CARGO_TARGET_DIR=$HOME/.cache/cargo-target/feat-remediation-plan`; `.env` copied; `.worktree-identity` written by `scripts/worktree_identity.sh`; `codegraph init` indexed 982 files; `codedb reindex` indexed 1740 files, root and head matched `ca9bbeeb`. Three isolation checks passed: activation target pointed at this tree, both indexes named this tree with matching HEAD, identity gate exit 0. No source file was modified.

**L6** — Blockers awaiting an explicit owner decision before the corresponding slice starts: release builds and benchmarks (T0, T1, T8), `.github/` edits (T3), feature-flag change (T1), new dependency for keyed rate limiting (T12), and the eight D1–D8 defaults if any is to change. No PR is opened, nothing is pushed, and the maintainer owns merge.

**L7** — Next step (not executed in this phase): when authorized, start T0 from an updated `main` in a fresh worktree, observe a named RED test first, and record the baseline table outside the repo with only the benchmark committed.

**L8** — Base drift observed at close: `origin/main` advanced from `ca9bbeeb` to `4158450c` (`chore(toolchain)!: bump workspace to Rust 1.100.0 and finish F1 (#3072)`) while this mission record was being prepared. The worktree intentionally stays at its creation base; no ff-only update or branch switch is performed here. Every implementation slice starts from a freshly updated `main`, so T0 must re-confirm the release feature matrix on the toolchain current at its start.
