# WebFang remediation plan — prepared ODD mission record (revision 2)

Objective: keep ONE prepared mission worktree whose ODD record reflects the revised plan after cross-checking PRs, issues and `main @ 34166917`; this phase changes no source code and opens no PR or issue.
Branch: `feat/remediation-plan` · Worktree: `~/Projects/Rust/webfang-worktrees/feat-remediation-plan` (creation base `ca9bbeeb`, currently behind `origin/main` by 2) · Delivery: sequential slices from `main`, one phase per PR, no stacked PRs; a fresh worktree per slice · Runner: `env -u RUSTC_WRAPPER RUSTUP_TOOLCHAIN=1.100.0 CARGO_TARGET_DIR=<tree-target> CARGO_INCREMENTAL=0 cargo nextest run -p <crate> --locked --retries 0`.

## Specs

**S1.** Scope and verbatim authorization. The original request was:

> creame un worktree con odd para implementar el siguiente Plan de remediación de WebFang debemos adaptar el plan a las pliticas de nuestro repositorio

bounded by:

> pero no lo implementamos lo dejamos preparado solamente

The revision request opens:

> # Ya lo tengo claro: plan revisado tras cruzar PRs, issues y `main @ 34166917`

and closes with the conditional offer:

> Si confirmas D9 y me dices cuáles de D1–D8 quieres cerrar ya, convierto PR-4B, PR-1, PR-2 y PR-3B en tareas ejecutables para el agente de código, cada una con su test rojo.

No decision was confirmed in that message, so no slice is opened here. The revision source is the inline chat message of 2026-11-27; the earlier plan stays at `/home/xavi/Projects/Rust/plan-de-remidiacion-de-webfang.md`.

**S2.** Plan shape after revision: the 20-PR plan is still the backbone, plus three new slices (PR-3B, PR-4B, PR-7b) and one split (PR-7a/7b) = 24 tasks `T0`…`T20`, `T3B`, `T4B`, `T7A`, `T7B`. Findings E1–E14 and decisions D1–D9 are preserved. Items marked inference or not verified in the revision keep that status.

**S3.** Test-first, verbatim from the original plan:

> 1. **Rojo primero.** El commit 1 añade el test que reproduce el hallazgo y falla. El commit 2 lo arregla. Así el revisor ve que el test detecta el problema y que el arreglo lo resuelve. El gate se evalúa sobre el último commit.

Revision 2 adds: the deleted `zz_probe_*` probes become each PR's RED commit (PR-0 is reduced accordingly), and before opening each PR its RED test must be re-confirmed against that day's HEAD, because HEAD moved twice during the audit (`4158450c` → `34166917`). RED must fail for the defect's reason; six-node diagnostic and `insta` snapshots with `redact_nondeterministic()` remain mandatory.

**S4.** Additive-first, verbatim:

> 3. **Cambios aditivos antes que rupturas.** Campos nuevos opcionales (`serde(default)`, `skip_serializing_if`) y flags nuevos con el default actual. Los cambios de default van en su propia PR o commit, para poder revertirlos solos.

Default changes (T2 cookie jar, T5 query policy, T7B exit code, T10 browser opt-in, T11 robots policy) get their own commit/PR so each can be reverted alone.

**S5.** Permanent probes, verbatim:

> 4. **Reproducir los hallazgos como tests permanentes.** Los `zz_probe_*` se borraron. Cada PR reconstruye su probe como test de la suite.

Revision 2 extends this to every executed probe from P25–P40: E13 checkpoint loss, E14 masked backend error, the `wreq 0.16.0` invariants, the SSRF hatch scope, and the five HTTP MCP cases from P40. A finding without a named permanent test is not closed.

**S6.** Process tests, verbatim:

> 5. **Tests de proceso real** cuando el hallazgo es de CLI (`--resume`, señales, exit codes). Hoy `webfang_cli` tiene 6 tests y ninguno ejecuta el binario; los de binario viven en `webfang_core/tests`. Se siguen escribiendo allí y PR-20 decide si se migran.

Real-binary tests stay in `crates/webfang_core/tests/` until T20 decides otherwise; resolve the binary with `Command::new(webfang_path())`, never `cargo_bin("webfang")`. T4B adds the first binary test for checkpoint + crash; T7A adds signal lifecycle tests.

**S7.** Breaking-surface rule. The original plan's per-PR CHANGELOG requirement is adapted: `CHANGELOG.md` has a single writer (the Release PR) and stays untouched in work PRs; observable changes are stated in the PR title/description. Revision 2 adds, verbatim:

> - Un cambio de contrato lleva `!` en el título. #3073 falló una vez `Breaking-change invariant`. Afecta a PR-2, PR-4, PR-5 y PR-7b.

ADAPTED to the repo's decision matrix: the `!` must land on the surface the chosen merge strategy keeps. The queue squash-merges, so for a one-commit PR it goes on the commit subject (`type!:` / `type(scope)!:`); for a multi-commit PR it goes on the PR title. A bare `BREAKING CHANGE:` footer is not enough. Maintainer decides the merge strategy; the agent never self-approves.

**S8.** Dependency map: `Depende de` is an ordering constraint, never a branch target (no stacked PRs; `scripts/check-topology.sh`). Revised delivery order, recorded in `## Log` L10. Parallel marks mean independent slices but still merged one by one through the queue, each cut from an updated `main`. A slice blocked by an unmerged predecessor stays `BLOQUEADO`, not retargeted.

**S9.** Authorization gates (ask first). Still blocked: release builds and benchmarks (T0, T8), `.github/` edits (T3), feature flag `crash-injection` (T1), new dependency for keyed rate limiting (T12), deletions, merge/publish, new files outside `crates/`, `crates/*/tests/`, `benches/`, `examples/` (`odd/` mission docs are the ODD-authorized exception). Revision 2 adds: opening the umbrella issue "runtime hardening, ronda 2" is a proposal only, not executed; D9 confirmation and any D1–D8 change are owner decisions. `docs/test-inventory.json` is explicitly authorized for new tests by the revision, overriding the general "do not touch `docs/`" rule for that single file. `odd/tasks/runtime-hardening.md` belongs to another mission/worktree (#3050 program) — cross-reference only, never edit from this branch without coordination.

**S10.** English-only new artifacts per `AGENTS.md`; Spanish strings in both plans are quoted source material, not new text. No new Spanish in code, messages, docs or commits.

**S11.** Gate commands (authoritative): `cargo check`; `cargo clippy --all-targets --all-features -- -D warnings -W clippy::cognitive_complexity -W clippy::too_many_lines`; `cargo fmt --all -- --check`; `env "RUSTDOCFLAGS=-D warnings" cargo doc --workspace --all-features --no-deps`; `bash scripts/ci_fast_gate.sh` with its coverage report read; `cargo nextest run ... --locked --retries 0`; `cargo insta review`. Revision 2 requires `RUSTUP_TOOLCHAIN=1.100.0` explicitly (observed environment: `1.91.1` via env override) and `docs/test-inventory.json` updated for every new test. Static guards unchanged: no new `#[allow(dead_code)]`, no production `.unwrap()`, no `domain → infra` imports, `unsafe_code = deny` + SAFETY comments, 500-line descending file-size ratchet (#2584: keep new modules small), `cargo-deny`/`cargo-audit` clean, mutation-gate assertions on new logic (surviving mutant = exit 2).

**S12.** Fetch guard chain binding on T1, T3B, T10, T12, T13, T18, T19: `ValidUrl` → pacing before dial → timeout → redirect policy → SSRF at every dial/hop → retry classification → capped body read (50 MiB). `wreq` only. Revision 2 adds T3B invariants for `wreq 0.16.0`: keep-alive reuse means one `Resolve` call for three requests, a new client means one, connections go to the returned `SocketAddr`, the cookie jar is shared by `Client`, and `RetryLayer` works against real `wreq`. Known 0.16.0 change: TCP timeout now shared across attempts (Happy Eyeballs). Decompression, `.no_proxy()` and `redirect_policy` are already covered by real tests. The keep-alive IP question is closed as informative: a reused connection goes to an already-validated dial IP; only a test is missing.

**S13.** PR gates: linked issue with `Closes part of #N` for umbrella slices, maintainer-set `status:approved` (never self-approved), exactly one `type:*` label, conventional branch name, no AI attribution. Proposed umbrella issue "runtime hardening, ronda 2" linking these PRs is an owner decision; no issue is created here. Slices in program #3050 leave an entry in `odd/tasks/runtime-hardening.md`, coordinated with its owner worktree. No PR, push, issue or merge in this phase.

**S14.** Measurement before behavior, revised. PR-0 is almost done; only the permanent `RecordStore::update` benchmark in `webfang_benchmark` remains, and the probes become each PR's RED commit. E12 figures measured in release at HEAD: 17,7 ms/update at 1k records, 163,8 ms at 10k; `strace` shows 2 full reads per update = 4 per commit. The ~27 min at 10k pages and hours at 50k are extrapolations, not measurements, and must be labelled as such. The original debug figures are not comparable. T8's acceptance is a measurable drop from those release numbers with the crash matrix still green. Corrections from the revision (S19) are treated as verified by execution; remaining "no verificable" items stay open in S20.

**S15.** Risk and review. Every code task closes with `Risk: item N (reason)` or `Risk: none`; high-risk items get their own commit and an independent verifier after the change's own checks. Native review is an outside view under the user-owned RDD switch and per-candidate consent; candidate = one work-unit commit, never the accumulated branch.

**S16.** Pinned surfaces and explicit non-goals. Keep: MCP tool count pinned by `crates/webfang_mcp/tests/stdio_handshake.rs` (T14 also pins the 36 tool names next to schemas — #1817 flags a weak assert in `server.rs`); `RecordStore` backward compatibility via `serde(default)`; `canonical_key` bit-for-bit for the `drop` query policy; `Exported → Committed` crash transition and crash matrix; `EmbeddingPort`; JSON/SQLite separation; SPA detection; MCP stdio/stderr discipline; crate layout; `webfang_test_utils` dev-only. Explicitly NOT done: no `Origin`/`Host` validation in HTTP MCP, no CDP `Fetch.enable` interception in Chromiumoxide while undistributed, no removal of the SSRF entry hatch, no keep-alive IP revalidation. T10 must respect #2722: no cookie injection in L2, no duplicate robots, no stealth build required in the gate. T7B must update `cancelled_maps_to_success_exit_0_before_classification` (#840). `docs/` stays untouched except the explicitly authorized `docs/test-inventory.json`.

**S17.** Decision defaults, none confirmed: D1 warn with endpoint host; D2 truthful message + tests now, `--refresh` later; D3 exit 130/143 in own commit T7B; D4 RFC 9309 with `--robots-unreachable`; D5 no MCP resume; D6 browsers depend on the PR-10 step-2 deny-set result; D7 macOS Intel only with real users (#1821 covers signing); D8 keep `drop` with counter and optional policy; D9 no login → jar disabled, with login → jar per session. A different choice needs an explicit owner decision appended to `## Log` and rewrites only the affected slice.

**S18.** Observability: structured `tracing`, `#[instrument(skip(...), fields(...))]` on hot paths, `log_scrape_error` on error paths, correlation IDs propagated per unit of work, final structured summary; no bare `warn!`/`eprintln!` on error paths, no `span.enter()` across `.await`.

**S19.** Corrections to earlier findings (verbatim substance from the revision, all executed unless marked): the SSRF entry hatch "desarma **solo** el rechazo de IP literal en la entrada. `ValidatingResolver` y `redirect_policy` siguen armados"; the other two hatches are confined to `cfg(test)` per S9 (#3051) and inert in release; DNS rebinding in HTTP MCP is downgraded (foreign `Host` → 403, preflight → 401 without CORS headers, no token → 401, startup without token → exit 1); browser SSRF downgraded to medium (Chromiumoxide in no artifact, `obscura` operator-installed with its own guard, CI needs `OBSCURA_ALLOW_PRIVATE_NETWORK=1`, RFC1918/metadata unverified); the discarded query is a deliberate decision (#517) fixed since `90481b91` by `normalize_url_strips_query_for_dedup`, and the earlier exit 69 was insufficient seed content or `localhost` without the resolver hatch; `--resume` repeats discovery also in default `Full` mode because the checkpoint is deleted on completion.

**S20.** Severity re-evaluation: E13 high (new, executed, silent loss with exit 0); E9, E5/E6, E1 (conditional on D9), E11 high; E12 and E8 medium-high; E10, E14, browser SSRF medium; E2 low-medium; E3 low; Origin/Host informative. New E14: `js_strategy: full`/`hybrid` without backend returns `isError:false` with `error_breakdown:{network:1}`; the real reason (`FeatureGated` or missing binary) only appears on stderr. New E13: with interval 2, run 1 SIGKILL left `visited` with 11 URLs, `queued: []`, `pages_crawled: 6`; resume asked only `/robots.txt` and `/`, exported 1 of 11 lines with exit 0, because `visited` is marked at dispatch while content lives in memory until export. The default-interval case (>100 pages) is inference, not executed. Still not verifiable: real `obscura` vs RFC1918/metadata, E13 at default interval, Windows/macOS, SIGHUP, real embeddings in `--clean-ai`, batch with sidecar and spool.

## Tasks

Default route is inline, re-evaluated per slice. `PREPARED` = planned only, no implementation. `BLOQUEADO` = awaiting authorization or decision.

- `T0` · PR-0 (reduced) · S14,S9,S3 · inline · PREPARED · commit `-` · only permanent `RecordStore::update` benchmark in `webfang_benchmark`; probes move to each PR's RED commit; release build needs authorization
- `T1` · PR-1 (reduced) · S4,S9,S12,S15 · inline · BLOQUEADO · commit `-` · one-time stderr `warn!` for SSRF entry hatch stating literal-IP-only scope; keep hatch in release; crash points behind `crash-injection` feature + test that fails if crash matrix runs without it; test localhost and 302→metadata still exit 69 with hatch on; gates feature flag
- `T2` · PR-2 (reoriented) · S4,S7,S17,S18 · inline · BLOQUEADO · commit `-` · step 1 `cookie_store(config.enable_cookies)` with false in shared `Container`; step 2 jar per session only if D9=yes; permanent two-`McpState` test for `scrape_url` and `scrape_batch` plus log assertion for `discover_urls`; `!` surface if observable change
- `T3` · PR-3 (unchanged) · S9,S13 · inline · BLOQUEADO · commit `-` · release `needs:` gate, SSRF mutation globs, coverage floor; gates `.github/`
- `T3B` · PR-3B (new) · S5,S12 · inline · PREPARED · commit `-` · permanent `wreq 0.16.0` invariants: `Resolve` counts (3 keep-alive → 1, new client → 1), connect to returned `SocketAddr`, shared cookie jar, `RetryLayer` on real `wreq`; note Happy Eyeballs timeout change
- `T4B` · PR-4B (new, top priority) · S20,S5,S16 · inline · PREPARED · commit `-` · E13: on resume `pendientes = (visited − committed) ∪ queued` with `committed` from `RecordStore` by `canonical_key`; new crash point in `crawl_loop` after periodic checkpoint; truthful resume count; binary tests: interval 2 + SIGKILL → 11 pages no duplicates, default interval >100 pages to confirm inference; duplicate risk if `canonical_key` collides with T5
- `T4` · PR-4 (expanded) · S3,S5,S6,S7,S16,S17 · inline · PREPARED · commit `-` · E5/E6: binary tests with default checkpoint, honest discovery message, D2; `--output` mismatch exit 64
- `T5` · PR-5 (unchanged) · S4,S7,S16,S17 · inline · PREPARED · commit `-` · visibility first, query policy after; E8/D8; `drop` key bit-for-bit identical; needs T4 keys
- `T6` · PR-6 (unchanged) · S4,S11,S16,S17,S18 · inline · PREPARED · commit `-` · degradation marker in JSONL and `RecordStore`, correct WARN per variant, D1
- `T7A` · PR-7a (new, no break) · S3,S12,S18 · inline · PREPARED · commit `-` · `sleep_before_retry` via `select!` on cancellation token (HEAD: 29,1 s after SIGINT), second signal forces exit, stderr interruption summary; coordinate #2948 and #2823 in `fetch_inner`
- `T7B` · PR-7b (new, depends on D3) · S7,S16,S17 · inline · BLOQUEADO · commit `-` · `CliExit::Interrupted` 130/143 in own commit, update `cancelled_maps_to_success_exit_0_before_classification` (#840), `!` surface
- `T8` · PR-8 (corrected figures) · S14,S15,S16 · inline · BLOQUEADO · commit `-` · pass `created_at` from `load_under_lock` → 2 reads/update → 1, 4/commit → 2; optional compact JSON in separate commit; benchmark release 17,7 / 163,8 ms must drop, crash matrix green; code in `record_store_file.rs` after `b80247e1`
- `T9` · PR-9 (reduced) · S9,S15,S16 · inline · PREPARED · commit `-` · first re-verify four corruption policies in HEAD (inventory predates #3051); remove items S12 already did (sidecar fsync, unique tmp, `.v1.bak`, `filter_committed` fail-closed); keep batch vs append-only decision
- `T10` · PR-10 (redesigned) · S5,S12,S16,S17,S18,S20 · inline · PREPARED · commit `-` · E14 honest `feature_unavailable`/`backend_missing` with `isError:true`; Obscura deny-set contract test in `obscura-hybrid` job without `OBSCURA_ALLOW_PRIVATE_NETWORK` for loopback, `10.0.0.1`, `169.254.169.254`; `VersionVerdict::Unknown` fail-closed in MCP; `starts_with("http")` → `matches!(http|https)`; CDP interception postponed; #2722 limits; D6 depends on step 2
- `T11` · PR-11 (unchanged, D4 open) · S4,S7,S12,S17 · inline · PREPARED · commit `-` · robots typed result, TTL/cap, real UA; fail-open on 5xx/429 not discussed in #794
- `T12` · PR-12 (unchanged) · S9,S12,S17 · inline · PREPARED · commit `-` · crawl-delay + per-host limiter; needs T11; gates new dependency
- `T13` · PR-13 (unchanged) · S12,S15,S18 · inline · PREPARED · commit `-` · global deadline, link/URL caps, `HashSet` links, binary pre-filter, decompression bomb test
- `T14` · PR-14 (expanded) · S5,S11,S16,S18,S20 · inline · PREPARED · commit `-` · MCP contract with E14 and 36 pinned tool names beside schemas (#1817 weak assert in `server.rs`); additive `outputSchema`; tool count pinned
- `T15` · PR-15 (unchanged) · S3,S17,S18 · inline · PREPARED · commit `-` · MCP cancellation/deadlines/semaphores, D5; needs T7A pattern
- `T16` · PR-16 (reduced) · S4,S15,S18,S20 · inline · PREPARED · commit `-` · no Host/Origin validation; pin five P40 cases; token from file/env with argv warning; rmcp allowed-hosts config hypothesis; measure TCP connection limit before implementing
- `T17` · PR-17 (coordinated) · S7,S10,S11,S18 · inline · PREPARED · commit `-` · config/CLI honesty with #3074 vendor fields in `[[providers]]`; respect its `extra` table; typo warning, proxy notice, inert flags, options test, stdout/stderr split; needs T2
- `T18` · PR-18 (unchanged) · S9,S12,S15,S18 · inline · PREPARED · commit `-` · canonical-path writes, Obsidian/asset root gate, proxy+host normalization, secret-leak tests
- `T19` · PR-19 (unchanged) · S12,S18 · inline · PREPARED · commit `-` · charset BOM → Content-Type → meta charset → UTF-8; decode-substitution warning
- `T20` · PR-20 (unchanged + #3010) · S6,S11,S13,S16 · inline · PREPARED · commit `-` · hygiene, dead-code guard, process-test migration decision, `EmbeddingPort::as_any` default-that-panics (#3010); needs all prior slices

## Log

**L1** — Original request, verbatim:

> creame un worktree con odd para implementar el siguiente Plan de remediación de WebFang debemos adaptar el plan a las pliticas de nuestro repositorio

**L2** — Scope correction, verbatim:

> pero no lo implementamos lo dejamos preparado solamente

**L3** — Adaptation decisions (original plan → repo policy): per-PR CHANGELOG → Release PR only; PR dependency graph → sequential slices from `main`; abbreviated DoD → exact `--all-targets --all-features` / `--check` forms plus rustdoc and local gate coverage; Spanish user-facing strings → English-only new artifacts; release builds, `.github/`, feature flags, dependencies and new files outside allowed dirs → explicit owner authorization. Kept: red-first, additive-first, permanent probes, real-binary tests, mutation assertions, hypothesis discipline, D1–D8 defaults.

**L4** — Original delivery order, superseded by L10: T0 → (T1,T2,T3) → T4 → T6 → T5 → T7 → T8 → T10 → T11 → T12 → T13 → T14 → T15 → T16 → T17 → T18 → T19 → T9 → T20.

**L5** — Bootstrap evidence (observed): worktree created from `origin/main` @ `ca9bbeeb`; identity proxy OK; `.envrc` exactly 5 lines with `$TREE` substituted; direnv active with own `CARGO_TARGET_DIR`; `.env` copied; `.worktree-identity` written; CodeGraph 982 files; CodeDB reindexed after the doc commit to 1741 files with matching root/head `bda3c835`; three isolation checks passed (activation, indexes, identity gate exit 0). Main worktree untouched.

**L6** — Original blockers: release builds/benchmarks, `.github/` edits, `crash-injection` feature flag, keyed dependency, D1–D8 changes. No PR, push or merge was performed.

**L7** — Original next step (superseded): start T0 from updated `main` with a named RED test.

**L8** — Base drift during the first preparation: `origin/main` advanced `ca9bbeeb` → `4158450c` (`chore(toolchain)!: bump workspace to Rust 1.100.0 and finish F1 (#3072)`). The worktree intentionally stayed at its creation base; no ff-only update or branch switch was performed.

**L9** — Revision 2 request, verbatim opener and closer:

> # Ya lo tengo claro: plan revisado tras cruzar PRs, issues y `main @ 34166917`

> Con P31–P40 no necesito más preguntas. El cruce con las PRs y las issues **redujo la gravedad de cuatro hallazgos, confirmó otros y añadió dos nuevos**. El plan de 20 PRs sigue en pie, pero cambia el orden y el contenido de varias.

> Si confirmas D9 y me dices cuáles de D1–D8 quieres cerrar ya, convierto PR-4B, PR-1, PR-2 y PR-3B en tareas ejecutables para el agente de código, cada una con su test rojo.

The substantive revision (corrections, E13/E14, severity table, changed PR details, new rules, D1–D9, limits) is carried into S19, S20, the Tasks list and L10–L12.

**L10** — Revised delivery order, now a merge sequence on `main`: T1 ∥ T2 ∥ T3/T3B → T4B → T4 → T6 → T7A → T5 → T8 → T14 → T10 → T11 → T12 → T13 → T15 → T16 → T17 → T18 → T19 → T7B (when D3 is decided) → T9 → T20. Parallel marks are independent slices, still merged one by one. T4B has top priority because E13 was executed and loses pages silently with exit 0. T9 stays late but is justified by the release benchmark.

**L11** — Revision 2 adaptation: three new slices and one split raise the count from 20 to 24; the `!` rule is reconciled with the repo decision matrix (squash keeps PR title for multi-commit, commit subject for one-commit); `RUSTUP_TOOLCHAIN=1.100.0` and `--locked --retries 0` added to the runner; `docs/test-inventory.json` update is explicitly authorized for new tests despite the general docs rule; the umbrella issue "runtime hardening, ronda 2" and edits to `odd/tasks/runtime-hardening.md` stay proposals/cross-references because both have other owners; every RED test must be re-confirmed against the day's HEAD.

**L12** — Verification of this revision: `origin/main` confirmed at `34166917` (`chore(http)!: move wreq to supported release line (#3073)`), two commits ahead of the creation base; active toolchain observed as `1.91.1` via `RUSTUP_TOOLCHAIN` override, matching the revision's warning; `docs/test-inventory.json` and `odd/tasks/runtime-hardening.md` both exist in this tree. No source, CI, manifest, issue or PR was touched in this update.

**L13** — Open decisions and next step (not executed): D9 is unresolved and none of D1–D8 was closed, so T2 step 2 and T7B stay blocked and no slice was converted to executable work. When the owner confirms D9 and the desired D1–D8 closures, T4B, T1, T2 and T3B become executable, each with its named RED test re-confirmed against the HEAD of that day.
