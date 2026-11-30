# WebFang remediation plan — prepared ODD mission record (revision 2)

Objective: keep ONE prepared mission worktree whose ODD record reflects the revised plan after cross-checking PRs, issues and `main @ 34166917`; this phase changes no source code and opens no PR or issue.
Branch: `feat/remediation-plan` · Worktree: `~/Projects/Rust/webfang-worktrees/feat-remediation-plan` (creation base `ca9bbeeb`, currently behind `origin/main` by 2) · Delivery: sequential slices from `main`, one phase per PR, no stacked PRs; a fresh worktree per slice · Runner: `env -u RUSTC_WRAPPER RUSTUP_TOOLCHAIN=1.100.0 CARGO_TARGET_DIR=<tree-target> CARGO_INCREMENTAL=0 cargo nextest run -p <crate> --locked --retries 0`.

## Current state / handoff (authoritative)

- Status: EXECUTING. "Solo preparado" was lifted by the owner and 12 of the 27 slices are merged (`main = 3b2aad3b`). D3 is decided and exercised (SIGINT 130, SIGTERM 143, SIGHUP 0 — #3162); D6 is decided (obs 3660: no third deny-set, the deliverable is proof — issue #3179); `docs/` is unfrozen for the four anchors in #3181; T1B is authorized for `.github/workflows/ci.yml` and `mutants.yml`.
- Plan-owner decisions (L19): T2a/T2b split accepted; T2a split into T2a-1/T2a-2 accepted; D1, D2, D5, D7 and D8 closed as working defaults; `session` confirmed as the target, with the default flip in T2b. D3, D4 and D6 remain open until their own slice.
- Governance: these are plan-owner decisions, NOT maintainer approval. Every slice still needs a linked issue with maintainer-set `status:approved`; if the maintainer disagrees, only the affected slice is rewritten. T2b is presented in the issue as a proposal with its revert cost: own PR, revertible alone.
- Task count: 27 (`T0`, `T1A`, `T1B`, `T2a-1`, `T2a-2`, `T2b`, `T3`, `T3B`, `T4`, `T4B`, `T5`, `T6`, `T7A`, `T7B`, `T8`, `T9`, `T10`–`T20`). Detailed now: nine.
- Authoritative order: `T4B ∥ T1A` first; then `T2a-1 ∥ T3B`; then `T2a-2`; then `T2b` (blocked until T2a-2 is merged and proven). `T4`'s issue text and design may be drafted once T4B's commit-1 decision exists; `T4` code is cut from `main` only after T4B is merged (no stacked PRs; both touch the resume/discovery path — inference, confirm at T4's first commit). The remaining tramo keeps L10's sequence with the new IDs: `T4` → `T6` → `T7A` → `T5` → `T8` → `T14` → `T10` → `T11` → `T12` → `T13` → `T15` → `T16` → `T17` → `T18` → `T19` → `T7B` (when D3 is decided) → `T9` → `T20`. `T1B` is placed after T4B. If T1B merges before T9, T9's crash-matrix tests are written against the gated mechanism; otherwise T1B covers them. Whichever of T1B/T9 merges second owns the adaptation. `T3` stays blocked by `.github/` authorization and keeps its L10 position when unblocked. This is the authoritative adaptation of L10.
- Interleaving: no ordering constraint between the `T2a-2`/`T2b` chain and the `T4` → `T6` → `T7A` chain beyond the listed dependencies; one merge at a time, in the order maintainer approvals arrive.
- Step 0 before code: update the base and reconfirm HEAD; draft the issue texts (do NOT open issues without the owner's permission); reconfirm each RED against that day's HEAD. No slice opens without a linked issue carrying maintainer `status:approved`; none exists today.
- "Solo preparado" is dated to the 2026-11-27 session. It is NOT lifted for the next session; the owner must lift it explicitly before any implementation.
- Execution worktree: each slice starts in a NEW worktree cut from updated `main`. This preparation worktree is behind `origin/main` and pins `wreq 6.0.0-rc.29`, so it is ONLY the record — do not implement slices here.
- Login reality: NOT verified by the owner. WebFang tools are GET-only, so `session` covers `Set-Cookie` on GET; a POST login is not covered and remains `--cookie`. Do not invent the owner's flow.
- Superseded for status/count/order: L10, L11, L13, L15, L16, L17, and L18's closing handoff order; L18's T2 split and wreq conclusions stand, and its "Accepted" is confirmed by L19. Log entries themselves are not edited.

## Specs

**S1.** Scope and verbatim authorization. The original request was:

> creame un worktree con odd para implementar el siguiente Plan de remediación de WebFang debemos adaptar el plan a las pliticas de nuestro repositorio

bounded by:

> pero no lo implementamos lo dejamos preparado solamente

The revision request opens:

> # Ya lo tengo claro: plan revisado tras cruzar PRs, issues y `main @ 34166917`

and closes with the conditional offer:

> Si confirmas D9 y me dices cuáles de D1–D8 quieres cerrar ya, convierto PR-4B, PR-1, PR-2 y PR-3B en tareas ejecutables para el agente de código, cada una con su test rojo.

No decision was confirmed in that message; L19 now confirms the decisions, and no slice is opened in this session anyway. The revision source is the inline chat message of 2026-11-27; the earlier plan stays at `/home/xavi/Projects/Rust/plan-de-remidiacion-de-webfang.md`.

**S2.** Plan shape after revision and design critique: the 20-PR plan is still the backbone, plus three new slices (PR-3B, PR-4B, PR-7b), the accepted T2a-1/T2a-2/T2b split, and two other splits (PR-7a/7b, PR-1a/1b) = 27 tasks: `T0`, `T1A`, `T1B`, `T2a-1`, `T2a-2`, `T2b`, `T3`, `T3B`, `T4`, `T4B`, `T5`, `T6`, `T7A`, `T7B`, `T8`, `T9`, `T10`–`T20`. Findings E1–E14 and decisions D1–D9 are preserved. Items marked inference or not verified keep that status. Nine slices are detailed now (`T1A`, `T2a-1`, `T2a-2`, `T2b`, `T3B`, `T4B`, `T4`, `T6`, `T7A`); the rest are a short backlog with an issue stub, detailed when their turn arrives, because the bottleneck is maintainer approval and HEAD already moved twice (see S9 and Log L14).

**S3.** Test-first, verbatim from the original plan:

> 1. **Rojo primero.** El commit 1 añade el test que reproduce el hallazgo y falla. El commit 2 lo arregla. Así el revisor ve que el test detecta el problema y que el arreglo lo resuelve. El gate se evalúa sobre el último commit.

Revision 2 adds: the deleted `zz_probe_*` probes become each PR's RED commit (PR-0 is reduced accordingly), and before opening each PR its RED test must be re-confirmed against that day's HEAD, because HEAD moved twice during the audit (`4158450c` → `34166917`). RED must fail for the defect's reason; six-node diagnostic and `insta` snapshots with `redact_nondeterministic()` remain mandatory.

**S4.** Additive-first, verbatim:

> 3. **Cambios aditivos antes que rupturas.** Campos nuevos opcionales (`serde(default)`, `skip_serializing_if`) y flags nuevos con el default actual. Los cambios de default van en su propia PR o commit, para poder revertirlos solos.

Default changes (T2b cookie jar, T5 query policy, T7B exit code, T10 browser opt-in, T11 robots policy) get their own PR, not merely a separate commit: the queue squash-merges, so only the whole PR is revertable. A commit inside a multi-commit PR is not an independently revertible unit.

**S5.** Permanent probes, verbatim:

> 4. **Reproducir los hallazgos como tests permanentes.** Los `zz_probe_*` se borraron. Cada PR reconstruye su probe como test de la suite.

Revision 2 extends this to every executed probe from P25–P40: E13 checkpoint loss, E14 masked backend error, the `wreq 0.16.0` invariants, the SSRF hatch scope, and the five HTTP MCP cases from P40. A finding without a named permanent test is not closed.

**S6.** Process tests, verbatim:

> 5. **Tests de proceso real** cuando el hallazgo es de CLI (`--resume`, señales, exit codes). Hoy `webfang_cli` tiene 6 tests y ninguno ejecuta el binario; los de binario viven en `webfang_core/tests`. Se siguen escribiendo allí y PR-20 decide si se migran.

Real-binary tests stay in `crates/webfang_core/tests/` until T20 decides otherwise; resolve the binary with `Command::new(webfang_path())`, never `cargo_bin("webfang")`. T4B adds the first binary test for checkpoint + crash; T7A adds signal lifecycle tests.

**S7.** Breaking-surface rule. The original plan's per-PR CHANGELOG requirement is adapted: `CHANGELOG.md` has a single writer (the Release PR) and stays untouched in work PRs; observable changes are stated in the PR title/description. Revision 2 adds, verbatim:

> - Un cambio de contrato lleva `!` en el título. #3073 falló una vez `Breaking-change invariant`. Afecta a PR-2, PR-4, PR-5 y PR-7b.

Source of truth remains `scripts/breaking_surface_lib.sh`: the `!` must land on the surface the chosen merge strategy keeps (`type!:` / `type(scope)!:`; a footer alone is refused). Operational simplification for THIS plan: red-first gives every fix slice at least two commits (RED + GREEN), so the queue's squash keeps the PR title and the `!` goes on the PR title for `T2b`, `T4`, `T5` and `T7B`; `T2a-1` and `T2a-2` are additive and carry no `!`. The one-commit branch of the matrix stays recorded but is not exercised by these slices. Maintainer decides the merge strategy; the agent never self-approves.

**S8.** Dependency map: `Depende de` is an ordering constraint, never a branch target (no stacked PRs; `scripts/check-topology.sh`). The authoritative delivery order is in `## Current state / handoff`; L10 is superseded. Parallel marks mean independent slices but still merged one by one through the queue, each cut from an updated `main`. A slice blocked by an unmerged predecessor stays `BLOQUEADO`, not retargeted.

**S9.** Authorization gates (ask first). Still blocked: release builds and benchmarks (T0, T8), `.github/` edits (T3), feature flag `crash-injection` (T1B), new dependency for keyed rate limiting (T12), deletions, merge/publish, new files outside `crates/`, `crates/*/tests/`, `benches/`, `examples/` (`odd/` mission docs are the ODD-authorized exception). Revision 2 adds: opening the umbrella issue "runtime hardening, ronda 2" is a proposal only, not executed; D9 is now = yes with configurable jar scope (S17, L17); L19 closes D1, D2, D5, D7 and D8 with their defaults, while D3, D4 and D6 stay open until their own slice. `docs/test-inventory.json` is explicitly authorized for new tests by the revision, overriding the general "do not touch `docs/`" rule for that single file. `odd/tasks/runtime-hardening.md` belongs to another mission/worktree (#3050 program) — cross-reference only, never edit from this branch without coordination.

**S10.** English-only new artifacts per `AGENTS.md`; Spanish strings in both plans are quoted source material, not new text. No new Spanish in code, messages, docs or commits.

**S11.** Gate commands (authoritative): `cargo check`; `cargo clippy --all-targets --all-features -- -D warnings -W clippy::cognitive_complexity -W clippy::too_many_lines`; `cargo fmt --all -- --check`; `env "RUSTDOCFLAGS=-D warnings" cargo doc --workspace --all-features --no-deps`; `bash scripts/ci_fast_gate.sh` with its coverage report read; `cargo nextest run ... --locked --retries 0`; `cargo insta review`. Revision 2 requires `RUSTUP_TOOLCHAIN=1.100.0` explicitly (observed environment: `1.91.1` via env override) and `docs/test-inventory.json` updated for every new test. Static guards unchanged: no new `#[allow(dead_code)]`, no production `.unwrap()`, no `domain → infra` imports, `unsafe_code = deny` + SAFETY comments, 500-line descending file-size ratchet (#2584: keep new modules small), `cargo-deny`/`cargo-audit` clean, mutation-gate assertions on new logic (surviving mutant = exit 2). Verified: `scripts/githooks/static-guards.sh` runs six static checks and no test execution, so a deliberately RED commit is not rejected at commit time. That evidence covers the local pre-commit hook only; CI-on-PR and the mutation gate were checked later by reading the workflows (see L16), not by executing them. `docs/test-inventory.json` comes from the owner's adopted revision (verbatim: "Los tests nuevos actualizan `docs/test-inventory.json`"); it was a derived authorization, now explicitly confirmed by the owner on 2026-11-27; the provisional mark is removed. CI verified by reading `.github/workflows/ci.yml` and `mutants.yml` (no edits): `ci.yml` triggers on `pull_request`, `merge_group`, `push` to main/develop, schedule and dispatch; `mutants.yml`'s required `cargo-mutants (PR diff)` job runs on `pull_request` and `merge_group`, builds the diff against the checked-out head's first parent, and always reports. So CI and the mutation gate evaluate the PR HEAD, not each commit; `cancel-in-progress` may cancel superseded runs. A RED first commit is safe locally; an early push shows red by design and must be superseded by a green head run before the candidate is frozen.

**S12.** Fetch guard chain binding on T1A, T3B, T10, T12, T13, T18, T19: `ValidUrl` → pacing before dial → timeout → redirect policy → SSRF at every dial/hop → retry classification → capped body read (50 MiB). `wreq` only. Revision 2 adds T3B invariants for `wreq 0.16.0`: keep-alive reuse means one `Resolve` call for three requests, a new client means one, connections go to the returned `SocketAddr`, the cookie jar is shared by `Client`, and `RetryLayer` works against real `wreq`. Known 0.16.0 change: TCP timeout now shared across attempts (Happy Eyeballs). Decompression, `.no_proxy()` and `redirect_policy` are already covered by real tests. The keep-alive IP question is closed as informative: a reused connection goes to an already-validated dial IP; only a test is missing.

**S13.** PR gates: linked issue with `Closes part of #N` for umbrella slices, maintainer-set `status:approved` (never self-approved), exactly one `type:*` label, conventional branch name, no AI attribution. Proposed umbrella issue "runtime hardening, ronda 2" linking these PRs is an owner decision; no issue is created here. Slices in program #3050 leave an entry in `odd/tasks/runtime-hardening.md`, coordinated with its owner worktree. No PR, push, issue or merge in this phase.

**S14.** Measurement before behavior, revised. PR-0 is almost done; only the permanent `RecordStore::update` benchmark in `webfang_benchmark` remains, and the probes become each PR's RED commit. E12 figures measured in release at HEAD: 17,7 ms/update at 1k records, 163,8 ms at 10k; `strace` shows 2 full reads per update = 4 per commit. The ~27 min at 10k pages and hours at 50k are extrapolations, not measurements, and must be labelled as such. The original debug figures are not comparable. Reading cost is linear per update and quadratic in total, so reducing 2 reads to 1 changes the constant, not the order: "must drop" is not an acceptance criterion. T8 gets a numeric threshold fixed after T0, plus an explicit go/no-go decision against going straight to batch commits in T9. The crash matrix must stay green. Corrections from the revision (S19) are treated as verified by execution; remaining "no verificable" items stay open in S20.

**S15.** Risk and review. Every code task closes with `Risk: item N (reason)` or `Risk: none`; high-risk items get their own commit and an independent verifier after the change's own checks. Native review is an outside view under the user-owned RDD switch and per-candidate consent; candidate = one work-unit commit, never the accumulated branch.

**S16.** Pinned surfaces and explicit non-goals. Keep: MCP tool count pinned by `crates/webfang_mcp/tests/stdio_handshake.rs` (T14 also pins the 36 tool names next to schemas — #1817 flags a weak assert in `server.rs`); `RecordStore` backward compatibility via `serde(default)`; `canonical_key` bit-for-bit for the `drop` query policy; `Exported → Committed` crash transition and crash matrix; `EmbeddingPort`; JSON/SQLite separation; SPA detection; MCP stdio/stderr discipline; crate layout; `webfang_test_utils` dev-only. Explicitly NOT done: no `Origin`/`Host` validation in HTTP MCP, no CDP `Fetch.enable` interception in Chromiumoxide while undistributed, no removal of the SSRF entry hatch, no keep-alive IP revalidation. T10 must respect #2722: no cookie injection in L2, no duplicate robots, no stealth build required in the gate. T7B must update `cancelled_maps_to_success_exit_0_before_classification` (#840). `docs/` stays untouched except the explicitly authorized `docs/test-inventory.json`.

**S17.** CLOSED as working defaults by the plan owner (L19), NOT as maintainer approval: D1 warn with endpoint host (T6); D2 truthful message + tests now, `--refresh` later (T4); D5 no MCP resume; D7 macOS Intel only with real users (#1821 covers signing); D8 keep `drop` with counter and optional policy. Every slice still needs a linked issue with maintainer-set `status:approved`; a disagreement rewrites only the affected slice. T2b is presented as a proposal with its revert cost: own PR, revertible alone. OPEN until their own slice, decided at the last responsible moment: D3 exit 130/143 (contract change, T7B); D4 robots-unreachable default (RFC 9309 treats 5xx as full disallow; fail-closed would break many users, T11); D6 browsers (depends on the unmeasured PR-10 deny-set result, T10). **D9 = yes, conditioned**: jar scope is configurable (`operation`, `session`, `shared`); `session` is the target, but the default stays `shared` in additive T2a-1/T2a-2 and flips to `session` in T2b, its own PR with `!`. The real value is consent, WAF and load-balancing cookies reused between calls to the same site, plus GET-based logins; a POST login is not covered by `session` and remains `--cookie`. The owner's real flow is NOT verified; the code is GET-only. `docs/test-inventory.json` authorization is confirmed. "Solo preparado" is in force for this session (2026-11-27): it ends with the record up to date and slices ready; no implementation here. It is NOT lifted for the next session; the owner must lift it explicitly. See L19.

**S18.** Observability: structured `tracing`, `#[instrument(skip(...), fields(...))]` on hot paths, `log_scrape_error` on error paths, correlation IDs propagated per unit of work, final structured summary; no bare `warn!`/`eprintln!` on error paths, no `span.enter()` across `.await`.

**S19.** Corrections to earlier findings (verbatim substance from the revision, all executed unless marked): the SSRF entry hatch "desarma **solo** el rechazo de IP literal en la entrada. `ValidatingResolver` y `redirect_policy` siguen armados"; the other two hatches are confined to `cfg(test)` per S9 (#3051) and inert in release; DNS rebinding in HTTP MCP is downgraded (foreign `Host` → 403, preflight → 401 without CORS headers, no token → 401, startup without token → exit 1); browser SSRF downgraded to medium (Chromiumoxide in no artifact, `obscura` operator-installed with its own guard, CI needs `OBSCURA_ALLOW_PRIVATE_NETWORK=1`, RFC1918/metadata unverified); the discarded query is a deliberate decision (#517) fixed since `90481b91` by `normalize_url_strips_query_for_dedup`, and the earlier exit 69 was insufficient seed content or `localhost` without the resolver hatch; `--resume` repeats discovery also in default `Full` mode because the checkpoint is deleted on completion.

**S19a.** A0 (#3134) executed the hatch clause of S19 on a release `webfang` 9.2.4 built from `main` @ `b68e67f3` (owner disposition 2026-11-29: accept the entry hatch as shipped, no product change). Executed evidence: `WEBFANG_DISABLE_SSRF_RESOLVER=1` against `http://localhost:9/` still exits 69 (`Forbidden address in DNS answer rejected (SSRF validating resolver)`), and `WEBFANG_DISABLE_SSRF_REDIRECT_GUARD=1` against `http://127.0.0.1:9/` still exits 69 (`SSRF literal-IP target rejected at entry`) — both inert in release, exactly as S19 states, now measured instead of inferred from `cfg`. Sharper than S19's wording: with `WEBFANG_DISABLE_SSRF_ENTRY_GUARD=1` the release binary does not merely skip the literal-IP entry rejection, it **completes** a loopback scrape — rc 0, `/` and `/robots.txt` served by a local listener, `export.jsonl` written — and it announces itself (`notice: "ssrf_entry_hatch_armed"`, `cli/ssrf_hatch_notice.rs`). That is S16's "no removal of the SSRF entry hatch" and T1A's "keep hatch in release" observed from outside; the residue to keep in view is that the shipped guard is one environment variable away from off. `WEBFANG_DISABLE_SSRF_REDIRECT_GUARD` could not be exercised at all (a redirect chain needs an origin this host can bind, and every bindable address is loopback/RFC1918, itself forbidden at entry), so its inertness rests on the `cfg(test)`/`cfg(not(test))` twin pair plus the sibling's identical shape — declared as a limit, never claimed as executed. Same report: `WEBFANG_CRASH_AT=bogus` is silently discarded (`arm_from_env`'s `.ok().and_then(parse_spec)` yields `None` with no diagnostic), so a mistyped crash point looks armed and never fires. Full table: `odd/tasks/a0-ssrf-hatches.md`.

**S20.** Severity re-evaluation: E13 high (new, executed, silent loss with exit 0); E9, E5/E6, E1 (conditional on D9), E11 high; E12 and E8 medium-high; E10, E14, browser SSRF medium; E2 low-medium; E3 low; Origin/Host informative. New E14: `js_strategy: full`/`hybrid` without backend returns `isError:false` with `error_breakdown:{network:1}`; the real reason (`FeatureGated` or missing binary) only appears on stderr. New E13: with interval 2, run 1 SIGKILL left `visited` with 11 URLs, `queued: []`, `pages_crawled: 6`; resume asked only `/robots.txt` and `/`, exported 1 of 11 lines with exit 0, because `visited` is marked at dispatch while content lives in memory until export. The default-interval case (>100 pages) is inference, not executed. Still not verifiable: real `obscura` vs RFC1918/metadata, E13 at default interval, Windows/macOS, SIGHUP, real embeddings in `--clean-ai`, batch with sidecar and spool.

## Tasks

Default route is inline, re-evaluated per slice. Nine slices are detailed (`T1A`, `T2a-1`, `T2a-2`, `T2b`, `T3B`, `T4B`, `T4`, `T6`, `T7A`); `T2b` is detailed but `BLOQUEADO` until T2a-2. `PREPARED` = detailed and executable now. `BLOQUEADO` = awaiting authorization or decision. `BACKLOG` = short stub with an issue stub, detailed only when its turn arrives; no code is written for it now.

- `T0` · PR-0 (reduced) · S14,S9,S3 · inline · BACKLOG · commit `-` · stub: permanent `RecordStore::update` benchmark; probes move to each PR's RED commit; release build needs authorization; detailed when its turn arrives
- `T1A` · PR-1a (new, executable) · S4,S9,S12,S15 · inline · PREPARED · commit `-` · one-time warning for SSRF entry hatch stating literal-IP-only scope; keep hatch in release; test localhost and 302→metadata still exit 69 with hatch on; verified: `arm_from_env()` runs at CLI main before `init_logging_dual`, so the warning must be emitted after subscriber install or via stderr, never a bare early `warn!`; independent of T4B, can run in parallel with it
- `T1B` · PR-1b (new) · S9,S15 · inline · BLOQUEADO · commit `-` · crash points behind `crash-injection` feature + test that fails if crash matrix runs without it; touches the CI crash matrix (`.github/`), coupled with T3; T4B and T9 do NOT depend on it (both use the current unconditional mechanism); T1B must later cover the T4B `crawl_loop` point and the T9 crash-matrix points once crash points move behind the feature; placed after T4B; if T1B merges before T9, T9 writes against the gated mechanism, otherwise T1B covers T9; the second merge owns the adaptation; gates feature flag
- `T2a-1` · PR-2a-1 (ADDITIVE: option + decorator + `operation`/`shared`, default `shared`, zero observable change) · S4,S7,S16,S17,S18 · inline · PREPARED · commit `-` · server-level config + flag only, never a per-tool parameter (T14 pins inputSchema) and never a 37th tool (T14 pins 36); FIRST COMMIT IS THE RED VERIFICATION, before fix code: (1) decide the `ScopedHttpClient` decorator — implements `HttpClientPort` around the shared client, injects the scoped jar, jar type lives in infra while `domain` sees only the trait, no signature change to crawler/robots/sitemap/adapters/mocks, `repo-guards` verifies the direction; (2) `cookie_provider` compiles against the version pinned that day — 0.16.5 release notes cite "Request specific cookie store override (#171)", but the PINNED 0.16.0 SOURCE already exposes `RequestBuilder::cookie_provider` (`src/client/request.rs`) and `ClientBuilder::cookie_provider` (`src/client.rs`), so the note is cumulative, not a version bump; the "both jars act at once" hypothesis is READ AS NOT HOLDING in `client/layer/client.rs`, but NOT EXECUTED — label it "read, not executed" until this test confirms it; (3) a `Set-Cookie` on a 302 hop reaches the next hop with the per-request provider; (4) `RetryLayer` resends with the same provider; (5) the operator `--cookie` seed and a server `Set-Cookie` coexist in the chosen scope — `fresh_scrape_cookie_set` returns its own `wreq::cookie::Jar` (`crates/webfang_core/src/application/container.rs`), so the decorator must merge, not replace, that seed; (6) strict `value_enum` plus an explicit warning/error for an unknown value of THIS key while T17 is pending; (7) measure how many handlers/consumers obtain the HTTP client from the `Container` and must receive the scoped client (robots, sitemap, crawler, MCP handlers); if the plumbing exceeds one PR's 500-line/review budget, split T2a-1 again before writing fix code; tools are GET-only, so a login cookie must arrive via `Set-Cookie` on a GET response — the owner's real flow is NOT verified; named tests: `operation` does not survive a call, `shared` matches current behavior, 302 hop, retry, intra-crawl page-1→page-2, `--cookie`+server cookie; no `!` because additive
- `T2a-2` · PR-2a-2 (ADDITIVE: `session` scope) · S4,S7,S16,S17,S18 · inline · PREPARED · commit `-` · `Mcp-Session-Id` via `http::request::Parts` in tool extensions (rmcp 3.9.0 `transport-streamable-http-server` implies the session feature); no `Mcp-Session-Id` → behavior fixed by test (hypothesis: `operation` or `shared`) and logged at startup; jar LRU cap, per-jar size cap and expiry aligned with rmcp; tests: negative A→B for `scrape_url` and `scrape_batch`, positive call-1→call-2 inside one session, no-session-id, jar release/cap/expiry, `--cookie`+server cookie in `session`; stdio = one session per process (document the long-lived IDE process; `operation` is the deterministic escape); no `!`
- `T2b` · PR-2b (default flip `shared` → `session`, OWN PR) · S4,S7,S17 · inline · BLOQUEADO · commit `-` · blocked until T2a-2 is merged and proven; the observable change lands here, with `!` on the PR title per the repo decision matrix; revert T2b alone if it harms users; no plumbing in this slice — only the default and its test; maintainer confirms the breaking marker here, not at T2a-1/T2a-2
- `T3` · PR-3 (unchanged) · S9,S13 · inline · BLOQUEADO · commit `-` · release `needs:` gate, SSRF mutation globs, coverage floor; gates `.github/`
- `T3B` · PR-3B (new) · S5,S12 · inline · PREPARED · commit `-` · permanent `wreq 0.16.0` invariants: `Resolve` counts (3 keep-alive → 1, new client → 1), connect to returned `SocketAddr`, shared cookie jar, `RetryLayer` on real `wreq`; note Happy Eyeballs timeout change; write these tests at the `wreq` level, not through the `Container`, so the T2b flip cannot break them
- `T4B` · PR-4B (new, top priority) · S20,S5,S16 · inline · PREPARED · commit `-` · E13: starting formula `pendientes = (visited − committed) ∪ queued` with `committed` from `RecordStore` by `canonical_key`; PRE-DESIGN DECISION before coding: if `visited` does mix terminal failures, choose a terminal marker or a different source of truth (the checkpoint format is frozen); the first RED commit carries that decision, either as a short design note or as test plus decision in commit 1; VERIFIED CONFLICT: `next_url` marks a URL visited at dispatch (`next_url_marks_returned_as_visited`) while `CrawlCheckpoint.visited` claims "fully processed", so the formula also re-drives terminal non-success URLs; first RED question is whether `visited` mixes terminal failures, with a 404 URL that must not be retried; the checkpoint format is frozen, so if it does, the fix needs a terminal marker or a different source of truth; new crash point in `crawl_loop` after periodic checkpoint using the CURRENT unconditional `arm_from_env()` mechanism (verified: no feature gate today); T1B must later cover this point when crash points move behind `crash-injection`; truthful resume count; binary tests: interval 2 + SIGKILL → 11 pages no duplicates, default interval >100 pages to confirm inference; T5 must revalidate old `canonical_key` values if identity changes, otherwise `committed` stops matching on resumed runs; OWNS the definition of what counts as pending and the truthful resume count; T4 owns only the user-facing text and breakdown; T4 code is cut from `main` only after T4B merges (no stacked PRs)
- `T4` · PR-4 (expanded) · S3,S5,S6,S7,S16,S17 · inline · PREPARED · commit `-` · E5/E6: binary tests with default checkpoint, user-facing discovery message text and breakdown only (pending-count semantics belong to T4B; T4 code is cut from `main` only after T4B merges, no stacked PRs), D2; `--output` mismatch → exit 64 is the contract change carried by the `!`
- `T5` · PR-5 (backlog stub) · S4,S7,S16,S17 · inline · BACKLOG · commit `-` · visibility first, query policy after; E8/D8; `drop` key bit-for-bit identical; CONDITION FROM T4B: any identity change requires revalidating `canonical_key` values stored by older runs, or T4B's `committed` set no longer matches and pages are re-driven; detail when its turn arrives
- `T6` · PR-6 (unchanged) · S4,S11,S16,S17,S18 · inline · PREPARED · commit `-` · degradation marker in JSONL and `RecordStore`, correct WARN per variant, D1
- `T7A` · PR-7a (new, no break) · S3,S12,S18 · inline · PREPARED · commit `-` · HYPOTHESIS restored as a RED gate: the cancellation token may not reach `WreqDownloader::fetch_inner`; the first RED test must prove that before changing `sleep_before_retry` via `select!` (HEAD: 29,1 s after SIGINT); then second signal forces exit and stderr interruption summary; coordinate #2948 and #2823 in `fetch_inner`
- `T7B` · PR-7b (new, depends on D3) · S7,S16,S17 · inline · BLOQUEADO · commit `-` · `CliExit::Interrupted` 130/143 in own commit, update `cancelled_maps_to_success_exit_0_before_classification` (#840), `!` surface
- `T8` · PR-8 (backlog stub, corrected figures) · S14,S15,S16 · inline · BACKLOG · commit `-` · pass `created_at` from `load_under_lock` → 2 reads/update → 1, 4/commit → 2; optional compact JSON in separate commit; acceptance is a NUMERIC threshold fixed after T0, not "must drop" — decide T8 vs going straight to T9 batch commits once T0's release numbers are known; crash matrix green; code in `record_store_file.rs` after `b80247e1`
- `T9` · PR-9 (backlog stub) · S9,S15,S16 · inline · BACKLOG · commit `-` · first re-verify four corruption policies in HEAD (inventory predates #3051); remove items S12 already did (sidecar fsync, unique tmp, `.v1.bak`, `filter_committed` fail-closed); keep batch vs append-only decision; crash-matrix tests use the CURRENT unconditional mechanism and do NOT depend on T1B; T1B later covers these points when they move behind the feature; details when its turn arrives
- `T10` · PR-10 · BACKLOG · stub: E14 honest error, Obscura deny-set contract, D6 after step 2; CDP postponed; issue stub required
- `T11` · PR-11 · BACKLOG · stub: robots typed result, TTL/cap, D4; issue stub required
- `T12` · PR-12 · BACKLOG · stub: crawl-delay + per-host limiter, new dependency; issue stub required
- `T13` · PR-13 · BACKLOG · stub: crawler robustness; issue stub required
- `T14` · PR-14 · BACKLOG · stub: MCP contract, E14, 36 pinned tool names; issue stub required
- `T15` · PR-15 · BACKLOG · stub: MCP cancellation/deadlines, D5, needs T7A; issue stub required
- `T16` · PR-16 · BACKLOG · stub: token from file/env, pin P40 cases, no Host/Origin work; issue stub required
- `T17` · PR-17 · BACKLOG · stub: config/CLI honesty with #3074, needs T2a-1 (the new option/config key); issue stub required
- `T18` · PR-18 · BACKLOG · stub: writes, secrets, proxy; issue stub required
- `T19` · PR-19 · BACKLOG · stub: charset detection; issue stub required
- `T20` · PR-20 · BACKLOG · stub: hygiene, process tests, #3010; needs all prior slices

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

**L11** — Revision 2 adaptation: three new slices and two splits raise the count from 20 to 25; the `!` rule follows `scripts/breaking_surface_lib.sh` and, because red-first gives every fix slice at least two commits, the `!` goes on the PR title for these slices while the one-commit branch of the matrix stays recorded but unused here; `RUSTUP_TOOLCHAIN=1.100.0` and `--locked --retries 0` added to the runner; `docs/test-inventory.json` update is explicitly authorized for new tests despite the general docs rule; the umbrella issue "runtime hardening, ronda 2" and edits to `odd/tasks/runtime-hardening.md` stay proposals/cross-references because both have other owners; every RED test must be re-confirmed against the day's HEAD.

**L12** — Verification of this revision: `origin/main` confirmed at `34166917` (`chore(http)!: move wreq to supported release line (#3073)`), two commits ahead of the creation base; active toolchain observed as `1.91.1` via `RUSTUP_TOOLCHAIN` override, matching the revision's warning; `docs/test-inventory.json` and `odd/tasks/runtime-hardening.md` both exist in this tree. No source, CI, manifest, issue or PR was touched in this update.

**L13** — Real blockers and next step (not executed): the governing blocker is the owner's original instruction "pero no lo implementamos lo dejamos preparado solamente", still in force; no slice is opened. Delivery also needs a linked issue with maintainer-set `status:approved`. None of the seven detailed slices needs a release build, `.github/` edit or new dependency — those gates affect T0, T1B, T3 and T8. D9 = no by the owner's rule, so T2 step 2 is dropped; T7B stays pending D3; T1B stays pending feature/CI authorization. D1 and D2 remain unconfirmed for T6/T4: starting with their defaults is viable but risks rework in the warning text and resume message, not a hard block. Eight slices are detailed (`T1A`, `T2a`, `T2b`, `T3B`, `T4B`, `T4`, `T6`, `T7A`); the rest are backlog stubs. D9 is now YES with configurable jar scope (L17); the `docs/test-inventory.json` authorization is confirmed; "solo preparado" is in force for this session (2026-11-27). The three items are no longer provisional.

**L14** — Design critique received and disposition (verbatim highlights):

> 1. T4B tiene un fallo de diseño probable (hipótesis, sin verificar en código). `pendientes = (visited − committed) ∪ queued` trata como pendiente todo lo visitado que no se comprometió. Eso incluye las páginas que nunca se comprometerán: 404, filtradas por robots, binarios, contenido insuficiente.

> 2. T2 paso 1 puede introducir una regresión. ... la pregunta correcta no es "jar sí/no" sino "jar con qué alcance". Un jar por operación ... elimina la fuga A→B y conserva la semántica intra-crawl.

> 4. T8 es media medida y el plan lo presenta como arreglo. ... "Debe bajar" no es criterio de aceptación. Fija un umbral y decide tras T0 si T8 vale la pena o si hay que ir directo al commit por lotes de T9.

> 6. Proceso: 24 tareas al mismo nivel de detalle es un error. ... Congela como ejecutables solo T1a, T2, T3B, T4B, T4, T6 y T7A.

Disposition: (1) accepted and verified — `next_url_marks_returned_as_visited` marks visited at dispatch while `CrawlCheckpoint.visited` claims "fully processed"; the 404 RED case and the T5 `canonical_key` condition are now in T4B/T5. (2) accepted — step 1 unblocked and reframed as a per-operation jar; verified `.cookie_store(true)` hardcode, inert `enable_cookies` and shared `Arc<Container>` in MCP. (3) accepted — T1 split into T1A/T1B; verified `arm_from_env()` precedes `init_logging_dual` in the CLI, so the hatch warning cannot be an early `warn!`; T1B is coupled to T3; L15 later removed its dependency from T4B (which uses the current unconditional crash mechanism) and from T9. (4) accepted — numeric threshold after T0 and explicit T8-vs-T9 decision. (5) accepted — T7A's token-delivery hypothesis restored as its first RED gate. (6) accepted — seven frozen slices, three blocked by authorization/decision, fifteen backlog stubs. (7a) simplified — red-first implies ≥2 commits per fix PR, so the `!` goes on the PR title; repo matrix kept as source of truth. (7b) CORRECTED: the phrase "Los tests nuevos actualizan `docs/test-inventory.json`" is verbatim in the owner's adopted revision, so the authorization derives from adopting the plan and is not a standalone literal instruction; calling the critique 'refuted' was overstated — it is treated as confirmed by that adoption. (7c) verified only for the LOCAL pre-commit hook: `scripts/githooks/static-guards.sh` runs six static checks with no test execution, so a RED commit is not rejected at commit time; CI-on-PR and the mutation gate over the PR diff were NOT checked — confirm when CI runs (PR head) before relying on a RED first commit.

Verification evidence for L14: CodeGraph on the mission worktree returned `build_wreq_client` with `.cookie_store(true)`, `HttpClientConfig.enable_cookies`, `next_url_marks_returned_as_visited`, `BincodeCheckpoint`, `arm_from_env` at CLI main and `init_logging_dual` in `__main`, and `seed_guard_refusal` reading `DISABLE_ENTRY_GUARD_ENV` at call time. `scripts/breaking_surface_lib.sh` documents the squash N=1 vs N=2+ matrix; `scripts/githooks/static-guards.sh` lists its six guards. No source file was changed by this critique pass.

**L15** — Second critique pass and decisions, verbatim:

> **1. T4B está marcado como ejecutable pero su diseño sigue abierto.** ... Esa es una decisión de diseño sin tomar, no un detalle de implementación.

> **2. T2 paso 1 afirma un patrón que no está verificado.** ... Según mis notas, `CookieBridge` es un mecanismo distinto (puente CDP). No veo evidencia de que exista un jar por operación.

> **4. La regla de "commit/PR separado para poder revertir" no sobrevive al squash.** Con squash-merge no se revierte un commit suelto, solo la PR entera.

Decisions and disposition (L15 as written at the time; L16 supersedes the closed wording): D9 = no by the owner's rule "Sin ejemplo concreto, D9 = no" — no real cross-call login flow was presented, so T2 step 2 was dropped, then marked PROVISIONAL in L16. `docs/test-inventory.json`: confirmed as authorization derived from the owner adopting the revision; the earlier word "refuted" is corrected to "derived and confirmed by adoption". "Solo preparado" remains in force — the next useful step is correcting the record, not opening slices. (1) applied: T4B now carries a pre-design decision in its first RED commit and no longer depends on T1B (verified: `arm_from_env()` is unconditional today); T1B must cover that point later. (2) applied: per-operation jar marked HYPOTHESIS with three checks (pool loss, guard chain, `wreq 0.16.0` cookie provider) and a positive intra-crawl cookie test added beside the negative A→B test. (4) applied: S4 now says "own PR", not "commit/PR". (3)/(5) applied: L13 records the real blockers (no-implement instruction, linked issue and maintainer approval) and S11 records that hook verification does not cover CI-on-PR or the mutation gate. No slice was opened and no source file was changed in this pass.

**L16** — Owner's correction on unconfirmed decisions, verbatim:

> Yo dije "sin ejemplo concreto, D9 = no" como condición sobre tu respuesta. Tú no has dicho que no tengas ese flujo. Es una ausencia de respuesta, no una decisión.

> Dijo "confirmado por adopción". Sigue siendo una autorización derivada. Yo te pedí una línea tuya.

> "Solo preparado". Lo declaró vigente sin que lo confirmaras.

> marcar D9 = no, la autorización del inventario y "solo preparado" como provisionales, pendientes de confirmación del propietario, y no como cerrados.

Disposition applied at the time: the three items were PROVISIONAL (L17 supersedes — D9 is now yes, the inventory authorization confirmed, "solo preparado" dated). Those provisional values were closed in L17: D9 = yes with configurable scope, the inventory authorization confirmed, and "solo preparado" dated to this session. No decision was fabricated on the owner's behalf.

Technical work done in this pass (read-only, no `.github/` edits): `.github/workflows/ci.yml` triggers on `pull_request`, `merge_group`, `push` to main/develop, schedule and dispatch; `mutants.yml`'s required `cargo-mutants (PR diff)` job runs on `pull_request`/`merge_group`, builds the diff against the checked-out head's first parent and always reports the context. Conclusion: CI and the mutation gate evaluate the PR head, not each commit, so a RED first commit is safe locally and an early red run must be superseded by a green head run. T2 hypotheses: (a) a fresh `wreq::Client` loses its per-client pool; (b) redirect policy + `.no_proxy()` + `ValidatingResolver` live in `DefaultSsrfGuard::secure_client` and pacing lives outside the client, so a fresh client built through the factory keeps the chain; (c) `wreq 0.16.0` has `RequestBuilder::cookie_provider` for a per-request store, avoiding a fresh client. Caveat recorded: this prep tree pins `wreq 6.0.0-rc.29` and `origin/main` pins `=0.16.0` (#3073), so T2 commit 1 re-verifies on the slice's day. T2's first commit is now that verification, before fix code.

**L17** — Final decisions of this session and handoff for the next one. Verbatim opener:

> Opinión: D9 pasa a "sí", y eso cambia el diseño de T2

and the instruction:

> dame las recomendaciones como respuestas a las preguntas pero investiga la documentación oficial para lo técnico

Decisions closed: **D9 = yes, conditioned** — some users need cookies across calls, others do not, so jar scope is configurable (`operation`, `session`, `shared`) with recommended default `session` and `shared` as explicit opt-in; T2 step 2 is active again. `docs/test-inventory.json` is authorized by the owner (no longer derived/provisional). "Solo preparado" is in force **for this session, 2026-11-27**: the session ends with the record up to date and the slices ready; no implementation here.

Official documentation consulted (read-only): wreq release notes at `https://github.com/0x676e67/wreq/blob/v0.16.5/RELEASE.md` list "Request specific cookie store override (#171)"; `RequestBuilder::cookie_provider` at `https://docs.rs/wreq/latest/wreq/struct.RequestBuilder.html` sets a per-request store, and the pinned 0.16.0 source (`src/client/layer/client.rs`) fetches ONE store per request, so the request-level override replaces the client-level jar — the "both jars act at once" hypothesis is refuted. rmcp `StreamableHttpService` docs at `https://docs.rs/rmcp/latest/rmcp/transport/streamable_http_server/tower/struct.StreamableHttpService.html` state that `Mcp-Session-Id` is available through `http::request::Parts` injected into tool extensions, and `rmcp 3.9.0`'s own `Cargo.toml` shows `transport-streamable-http-server` implies `transport-streamable-http-server-session`; session scope is implementable in the pinned version. WebFang code confirms the scraping tools are GET-only (`scrape_url` → `scrape_with_readability` → `HttpClientPort::get`; `discover_urls` → `port.get`), so a login cookie must arrive via `Set-Cookie` on a GET response.

Recommendations given to the owner's three questions: (1) default `session`, because stdio has one session per process so the flow is unchanged, HTTP MCP closes the A→B leak, and only cross-session behavior changes; (2) the login route is GET + `Set-Cookie` in this codebase, and both transports are covered by the same server-level setting — confirm against the real flow; (3) close D1–D8 with their defaults, so the next session starts with them unless the owner says otherwise.

Next-session startup and handoff: update the base first — this worktree is behind `origin/main` and pins `wreq 6.0.0-rc.29` while main pins `=0.16.0` (#3073) — then re-verify `cookie_provider` and the RED test against that day's HEAD before touching T2. Start **T4B first**, then **T2a and T3B in parallel**, then **T2b** (only after T2a is proven), then **T1A**. Per first commit: T4B carries the pre-design decision (terminal marker vs different source of truth) plus the 404 RED case; T2 carries the four verifications (session-id access, stdio session definition, jar cap/expiry, GET-only login) plus the named tests; T3B pins the `wreq` invariants; T1A pins the post-subscriber warning and hatch scope. Open questions: maintainer decision on the `!` marker for T2, the owner's real login flow if it differs from GET + `Set-Cookie`, and any D1–D8 default change.

**L18** — Two-PR split accepted and wreq version inconsistency resolved. Verbatim decision request:

> Solo una decisión: ¿aceptas el reparto en dos PR (T2a con `shared` ahora, T2b con `session` después)? Es la forma de no imponer a usuarios desconocidos un cambio de comportamiento sin haber probado antes el plumbing.

Accepted: T2a is additive with default `shared` (zero observable change, no `!`); T2b flips the default to `session` in its own PR with `!`, so it is revertible alone. This enforces S4 rather than bending it. The maintainer decides the breaking marker at T2b, not "after seeing the change".

Investigation of the version inconsistency: the Context7 wreq documentation served release notes from v0.16.5 with the entry "Request specific cookie store override (#171)"; `origin/main`'s `Cargo.lock` resolves wreq to exactly `0.16.0`. The pinned 0.16.0 crate source in the registry already contains `RequestBuilder::cookie_provider` (`src/client/request.rs`) and `ClientBuilder::cookie_provider` (`src/client.rs`), both behind the `cookies` feature that WebFang enables. Conclusion: the release note is cumulative; the API does NOT require 0.16.5, and the pinned version has it. The registry crate has no bundled `RELEASE.md`, so the note could not be cross-read at v0.16.0 — the SOURCE is the evidence, and T2a's first commit must still compile a real test against the version pinned that day. The "both jars act at once" hypothesis stays refuted by `client/layer/client.rs`, which fetches one store per request; the 302 and `RetryLayer` cases remain to be pinned by tests, not by reading.

Other design points accepted into T2a: the `ScopedHttpClient` decorator (same `HttpClientPort`, jar in infra, `domain` untouched) is decided before code; behavior without `Mcp-Session-Id` is fixed by a test and reported at startup; jar LRU cap, size cap and expiry handle abandoned sessions; strict `value_enum` plus an warning/error for an unknown value of this key while T17 is pending; long-lived stdio behaves like `shared` and is documented, with `operation` as the deterministic escape. D1, D2, D5, D7 and D8 are CLOSED with their defaults; D3, D4 and D6 stay OPEN until their own slice. Handoff order updated to T4B → (T2a ∥ T3B) → T2b → T1A. No source, CI, issue or PR was touched in this session.

**L19** — Owner reply to the post-L18 critique, relayed by the agent at the owner's request (2026-11-27); the quoted block is the owner's answer, not an agent inference:

> 1. Sí, acepto el reparto T2a/T2b y cierro D1, D2, D5, D7 y D8 con sus defaults. Confirmo `session` como destino, con el flip en T2b. D3, D4 y D6 quedan abiertos hasta su slice.
> 2. No lo he verificado; no puedo afirmar GET ni POST. Los tools de WebFang son GET-only, así que `session` cubre `Set-Cookie` en GET; si mi flujo real es POST, `session` no lo resuelve y sigo usando `--cookie`. El registro debe decir eso, sin inventar mi flujo.
> 3. Sí, partí T2a en T2a-1 y T2a-2. T2b queda BLOQUEADO hasta que T2a-2 esté probada y mergeada.

Record corrections applied: added the authoritative Current state/handoff section; S2 count 27 and nine detailed slices; S7 `!` only on T2b; S9 and S17 aligned with L19; Tasks header aligned; T2a split into T2a-1 (option/decorator/`operation`/`shared`, client tests, `--cookie` coexistence) and T2a-2 (`session`, id, cap/expiry, no-id); T2b `BLOQUEADO` until T2a-2; L10/L11/L13/L15/L16 marked superseded for status/count/order; "both jars" is "read, not executed" until the T2a-1 test; D9 justification corrected (consent/WAF/load-balancing + GET logins; POST remains `--cookie`); T1A runs in parallel with T4B. No source, CI, issue or PR was touched.

**L20** — Final coherence retouch requested by the reviewer. Applied: (1) authoritative order completed — `T4B ∥ T1A` → `T2a-1 ∥ T3B` → `T2a-2` → `T2b`; `T4` may start after T4B's commit-1 decision; the remaining tramo keeps L10 with the new IDs (`T4` → `T6` → `T7A` → `T5` → `T8` → `T14` → `T10` → `T11` → `T12` → `T13` → `T15` → `T16` → `T17` → `T18` → `T19` → `T7B` when D3 → `T9` → `T20`); `T1B` and `T3` stay blocked. (2) T9/T1B contradiction resolved: T4B and T9 use the current unconditional mechanism and do NOT depend on T1B; T1B later covers their points. (3) Resume-message ownership: T4B owns the pending-count semantics; T4 owns only the user-facing text and breakdown and starts after T4B's commit-1 decision. (4) Handoff step 0 added: update base/reconfirm HEAD, draft issue texts without opening them, reconfirm RED; no slice opens without maintainer `status:approved`; "solo preparado" is not lifted and needs explicit owner action. T2a-1's first commit now measures handler/consumer plumbing and splits the slice again if too large; T3B tests at the `wreq` level, not through the `Container`. Cosmetic: S11 quote/backtick fixed; S2 lists all 27 IDs explicitly and names the T2a-1/T2a-2/T2b split. L18's closing handoff order is superseded by this entry; its T2 split and wreq conclusions stand. No source, CI, issue or PR was touched.

**L21** — Final order-only retouch requested by the reviewer. Applied: (1) T4 drafting may start once T4B's commit-1 decision exists, but T4 code is cut from `main` only after T4B merges (no stacked PRs; both touch the resume/discovery path — inference, confirm at T4's first commit). (2) T1B is placed after T4B; if T1B merges before T9, T9 writes its crash-matrix tests against the gated mechanism; otherwise T1B covers them; whichever merges second owns the adaptation. (3) No ordering constraint between the T2a-2/T2b chain and the T4 → T6 → T7A chain beyond the listed dependencies; one merge at a time, in maintainer-approval order. (4) T4's `!` now names its contract change: `--output` mismatch → exit 64. L20's "T4 may start after T4B's commit-1 decision" is refined: drafting yes, code no. No source, CI, issue or PR was touched.

**L22** — Owner decisions (2026-11-29), each recorded with its slice: T1B authorized (`.github/workflows/ci.yml` 5 hunks + `mutants.yml`, because gating crash points behind `--features crash-injection` reds the required mutation check unless both `cargo mutants` invocations carry the feature); D2 = fix the concurrency window inside #3174; `docs/` unfrozen; T17b split in two (config honesty vs wire shape); #3168 = upgrade, not measured ignore; T10 = the recommendation given at L23.

**L23** — T10/D6 recovered from Engram rather than re-decided: obs 3660 records that D6 was already decided on 2026-11-28 (no third deny-set; shared content = Obscura upstream version-pinned + webfang's entry guard; bounded widening, never unbounded; never propagate `--allow-private-network`). Its deliverable is PROOF: E2E rejection by range through the browser backend, preflight refusal when the operator's Obscura carries the relaxation, and a pinned version assertion. The floor is `0.2.5` because v0.2.5 added rejection of Teredo carrying a forbidden IPv4 destination. Issue #3179. Owner chose the exception mechanism for the required `obscura-hybrid` CI job: the declaration in `OBSCURA_ALLOW_PRIVATE_NETWORK` itself, no new flag.

**L24** — #3176 (T7B) merge resolution: merging `origin/main` surfaced a semantic conflict, not a text conflict. T7A's `single_sigint_drains_instead_of_dying_instantly` asserted `status.success()` after a drain, while D3/#3162 makes a SIGINT-interrupted run exit 130; T7A's own comment already deferred the exit codes to T7B. The assertion now demands `status.code() == Some(130)` — strictly stronger, since a signal death reports `None`. The merge also pushed `shutdown.rs` to 536 lines (T7A 427 + T7B 413), past the 500-line hard limit and outside the ratchet: split into `cli/shutdown/mod.rs` (472) and `cli/shutdown/forced_exit.rs` (82). The intra-crate golden was regenerated before the split instead of after and reddened CI's "Intra-crate lint tool tests" step; corrected in its own commit on top, never by rewriting pushed history.

**L25** — Docs catch-up needs its own linked issue: #3169 covers jar scopes only, while the slice corrects four anchors across three files. Issue #3181 (`status:approved`, `type:docs`) is the linked target; #3169 is closed by the same PR only if the slice really covers it. The docs slice is cut from `main` AFTER the code train finishes: all six code PRs regenerate the shared intra-crate golden, so an early cut would be ejected from the queue.

**L26** — Merge discipline learned the hard way: a queue runner that read an empty GraphQL response as "already enqueued" slept 60 minutes on a PR it had never enqueued. Empty is not an answer — retry the query, and enqueue unless the entry is genuinely `QUEUED`/`AWAITING_CHECKS`. The shared golden means the train is strictly serial: each PR needs `git merge origin/main` plus `./scripts/refresh_real_tree_golden.sh` immediately before its own turn.

## Ledger — verified against `origin/main` (2026-11-30)

The per-task lines above still carry their PRE-EXECUTION status (`PREPARED`,
`BLOQUEADO`, `BACKLOG`). They were never updated as slices merged, so they no
longer answer "what is left". This table is the answer, and it is the one to
read. Every MERGED row was confirmed from the squash subject of a commit on
`origin/main`; every IN PR row from an open pull request; every OPEN row from
an issue carrying `status:approved`.

### MERGED (18)

`T0` #3094 · `T1A` #3088 · `T2a-1` #3102 · `T2a-2` #3127 · `T2b` #3146 ·
`T3` #3114 · `T3B` #3089 · `T4` #3106 · `T4B` #3086 · `T6` #3122 ·
`T7A` #3145 · `T7B` #3176 · `T8` #3113 · `T11` #3156 · `T14` #3100 ·
`T20a` #3121 · `T20b` #3177 · `T20c` #3170

### IN PR (4 slices, 5 pull requests)

| Slice | PR | State |
|---|---|---|
| `T1B` | #3180 | `clean`, native review running |
| `T10` | #3186 + #3189 | #3186 queued, #3189 open |
| `T13` | #3188 | resyncing after a 10-commit drift |

### OPEN — issue approved, no code yet (9)

| Slice | Issue | Note |
|---|---|---|
| `T5` | #3185 | full slice: visibility **and** policy; the policy half carries the T4B identity condition |
| `T9` | #3184 | re-verification plus the batch-vs-append-only go/no-go |
| `T12` | #3138 | per-origin politeness; no new dependency needed (governor `keyed`) |
| `T15` | — | MCP cancellation: no issue yet |
| `T16` | — | token source: no issue yet |
| `T17b` | #3173 | `show`/`doctor` report the effective wire values |
| `T19` | #3183 | the charset label parse defect |
| docs | #3181 | the four anchors; cut from `main` after the code train |
| — | #3178 | the T13 disproof record |
| `T18` | — | folded into `T17` by owner decision, no code of its own |

### What actually gates the finish

Not effort. Two things:

1. **The shared golden is serial by construction.** `tools/intra-crate-lint/tests/fixtures/real_tree_sites.txt` is regenerated by every slice, so two PRs that both touch `crates/` conflict on it and the queue ejects the second. One entry at a time, 6-45 minutes each.
2. **Nine slices have no code**, and three of those (`T15`, `T16`, `T18`) have no issue at all. They cannot finish without an owner decision on scope.

The count is therefore: **18 merged, 4 in flight, 9 to start.**

**L27** — Worktree bootstrap is delegated to the `opencode` agent, by owner instruction (2026-11-30). Every new worktree needs its per-tree environment declaration plus the copied env file, and the agent safety policy forbids the implementation lanes — and the coordinator — from reading or writing that declaration. The recipe, proven on `fix-3183-charset-label` in about two minutes:

- Start or reuse an `opencode` pane, name it `bootstrap` so the status vigil can see it, and give it one flat instruction.
- Template: copy the declaration of an already-bootstrapped sibling worktree, then **substitute the tree identity with the destination directory's literal name** — both the tree variable and the target-dir path. Never derive it from `main`: a `sed` over main's file silently points at main's target, the identity gate then denies every commit in that tree, and the symptom appears far from the cause.
- State every time: exactly five lines, only `$HOME` stays literal, and the target-dir must end in `/<tree-directory>`. Then `direnv allow` inside that worktree, and copy main's env file to its root.
- Ask for three things only in the report: the file exists, the resulting target-dir line, and the `direnv allow` exit. Never ask it to print the contents of either file.
- The lane then polls for the declaration's existence itself instead of waiting for a message: an existence check is not a read, so it does not violate the guard, and it removes a round trip per worktree.

**L28** — Mission split by owner instruction (2026-11-30): the coordinator orchestrates implementation up to an open, green pull request; a separate agent owns the merge mission and the queue. The handoff record is `odd/tasks/merge-handoff.md`, and the merge agent runs in its own pane. The coordinator does not enqueue, does not track the queue and does not perform post-merge cleanup.

**L30** — Two owner decisions that make `T15` and `T16` writable, both taken 2026-11-30 after an evidence inventory:

- **D5 means "no new resume surface", not "remove resume".** The plan recorded "no MCP resume", but MCP already resumes and the behaviour is documented (`params.rs:505-507`) and green-tested (`mcp_crawl_checkpoint_resume_roundtrip`). Removing it would be a breaking change colliding with T4B, which owns what counts as pending. So `checkpoint_dir` stays exactly as it is, and the rule is testable instead of rhetorical: no tool input schema gains a `resume` field and the 36-tool count does not move. Issue #3196.
- **`T16` pins the four S19 behaviours, not five.** The plan asks to "pin P40 cases", but no P40 enumeration exists in `docs/`, `odd/`, `.atl/` or `scripts/`, and S19 names four behaviours, not five: no token → 401, foreign Host → 403, preflight → 401 without CORS headers, startup without a token on a non-loopback bind → exit 1. The fifth is not invented. Issue #3195.

Both issues carry their own evidence: the cancellation token arrives on `RequestContext.ct` and is ignored today; `McpState.cancel_token` feeds only axum's graceful shutdown; the existing `TimeoutLayer` cannot bound a streaming body and its own comment says so; HTTP MCP reads its token from the flag or the env and has no file source anywhere. Cooperative cancellation is chosen for both, because T7A's S7 records that wrapping the whole future loses the drain of the item in flight.

**L29** — Scope rule, owner instruction (2026-11-30): anything that is not in the plan and is not related to the plan is declared OUT of the plan; anything related to implementing the plan is declared INSIDE it. Applied:

- **INSIDE, already merged (18):** `T0`, `T1A`, `T2a-1`, `T2a-2`, `T2b`, `T3`, `T3B`, `T4`, `T4B`, `T6`, `T7A`, `T7B`, `T8`, `T11`, `T14`, `T20a`, `T20b`, `T20c`.
- **INSIDE, in flight (4 slices / 5 PRs):** `T1B` #3180, `T10` #3186 + #3189, `T13` #3188 and its record #3178.
- **INSIDE, issue approved, no code (7):** `T5` #3185, `T9` #3184, `T12` #3138, `T17a` #3129, `T17b` #3173, `T19` #3183, docs #3181.
- **INSIDE, no issue yet (2):** `T15` and `T16`. The plan's own lines say "issue stub required", so they are inside the plan and the missing artefact is the issue, not a scope decision. An inventory is running to write both with a testable acceptance criterion.
- **OUT:** every other open issue in the repository — the CI refactor #3187 that landed unasked, the mbrustdoc/mbx toolchain items, the file-size programme #2584, the staleness sweep #1817, and the rest of the backlog. None of them block this plan.
- **INSIDE as recorded debt, not as slices:** the two process defects the plan's own execution exposed — the per-tree environment declaration that the agent safety policy forbids agents to write (solved procedurally, L27), and the merge-runner defects (empty API response read as an answer, silent watcher, verify-before-last-change). They block delivery, so they belong inside the plan; they are recorded in `odd/tasks/merge-handoff.md` rather than opened as slices, because each is already paid for.
