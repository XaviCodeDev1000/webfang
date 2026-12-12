# AGENTS.md — WebFang

Production-ready web scraper. Clean Architecture, AI semantic cleaning, sitemap-based crawling.

**Stack:** Rust 1.100 · Tokio · wreq 6 (TLS fingerprint) · SQLite

> **How to use this file.** It is a **router**, not a manual: every block states a rule the
> compiler cannot catch, or points at where the detail lives (Engram, harness, scripts).
> **Nothing is documented twice** — a fact with a source of truth is linked, never copied;
> a copy in prose is a copy that rots.

## 🔎 Consulting Engram

Everything not here is searched in Engram: `mem_search` (MCP) or `engram search "<query>" --project webfang [--scope personal]`.

| I need | Query | Scope | Obs |
|---|---|---|---|
| Worktrees: bootstrap, seeds, cleanup, target dirs | `worktree target dir seed bootstrap envrc` | project | #2307 |
| Workstation build profile: mbx, mold, OOM, timings | `build profile mbx mold cargo target OOM` | personal | #2306 |
| Support lines, hotfix routing, versioning, governance | `support line routing hotfix branch taxonomy versioning` | project | #2308 |
| PR gates, pre-commit, merge, batch, CHANGELOG | `merge-when-green batch merge pre-commit changelog` | project | #2309 |
| Delivery gates: hooks, push to main, cloud verification | `delivery gates hooksPath main-push verify cloud timeout` | project | #2316 |
| Local gate coverage report (lane ↔ `gate.needs`) | `ci_fast_gate coverage report gate.needs lane partial` | project | #2980 |
| SSH :22 → :443 contingency | `ssh port 22 443 identity` | personal | #2311 |
| Contamination, immutable history, hard-deny | `contamination history immutable hard-deny governance` | project | #2312 |
| Native review (RDD): full cycle | `gentle-ai review assess start consent capture acknowledge` | project | #2213 + skill `rdd-defect-workflow` |
| Skill index with exact paths | `skill-registry skills paths` | project | #43 + `.atl/skill-registry.md` |
| State persistence, `--resume`, StateStore | `StateStore ExportState load_or_default version bak` | project | #216 + `docs/persistence-resume.md` |
| Where project knowledge lives (owner decision) | `knowledge architecture AGENTS.md decision` | project | #370 |
| AGENTS.md best practices | `agents md best practices` | project | #368 |
| Full block → obs index | `knowledge index bloque destino query verificada` | project | #2313 |

**Sources of truth in the repo — link them, do not copy them:**

| Fact | Source of truth |
|---|---|
| Engram project identity | `.engram/config.json` (`project_name`), ahead of git remote detection |
| Support-line state | `.github/support.json` (`jq`), rendered into `SUPPORT.md` |
| Inter-crate dependency graph | `cargo metadata` + `scripts/check_dependency_direction.sh` |
| MCP tool count | `crates/webfang_mcp/tests/common/mcp_contract.rs` (`PINNED_TOOL_COUNT`) |
| Admitted branch topology | `scripts/check-topology.sh` |
| PR rules CI enforces | `.github/workflows/pr-validation.yml` |
| Version pins in docs | `scripts/check_docs_version_pins.sh` |

## 🔧 Commands

```bash
# Verification (the full CI gate; --all-features is mandatory)
cargo check
cargo clippy --all-targets --all-features -- -D warnings \
  -W clippy::cognitive_complexity -W clippy::too_many_lines
cargo fmt --all -- --check          # --check verifies; bare fmt is a fixer
env "RUSTDOCFLAGS=-D warnings" cargo doc --workspace --all-features --no-deps

# Tests
cargo nextest run --test <name>
cargo insta review                  # review every snapshot diff

# Local gate (lanes: docs / CI / code / full)
bash scripts/ci_fast_gate.sh

# Manual checks
scripts/merge-when-green.sh <PR>            # wait green checks, then merge
scripts/ci_status.sh <PR>                   # read-only summary
scripts/ci_pr_overlap.sh <N1> <N2>          # disjoint files? (batch merge)
scripts/check_windows_platform.sh           # type-check cfg(windows) arms cross-target (needs: rustup target add x86_64-pc-windows-msvc)
```

## 🚧 Project rules

What the compiler **cannot** catch; the rest comes from the harness or the tables above.

- **`cfg(windows)` arms are invisible to every Linux gate.** Run `scripts/check_windows_platform.sh`
  on any hand-touched `cfg(windows)` arm (the fast gate runs it when `infrastructure/platform/`
  changes): it type-checks for `x86_64-pc-windows-msvc` in a throwaway crate mirroring the
  workspace lint table — only the target's std needed (no MSVC, no linking); fails loudly naming
  the `rustup target add` command when missing.
- **A poisoned `std::sync::Mutex` is never fatal and never silent.** Recover with
  `PoisonError::into_inner()` (still grants exclusive access) and keep going; where a recovered
  write could corrupt an output stream and the function returns `Result`, propagate a typed
  error instead (`infrastructure::stream`). Banned in production: `.lock().expect(..)`/`.unwrap()`
  (one panic → process-wide outage) and `if let Ok(..) = mutex.lock()` (silently drops work).
  `MockClock` keeps its `expect`: a poisoned test clock is a test bug, not runtime state.
- **English only — every repository-facing artifact** (code, comments, docs, commits,
  errors, logs, tracing). Spanish still in the tree is a migration, not a precedent:
  never add new Spanish.
- **HTTP: always `wreq`, never `reqwest`** — TLS fingerprint impersonation for WAF evasion.
- **Do not unify conflicting dependencies** (dashmap 5/6, selectors 0.35/0.37/0.38): deliberate.
- **Do not cite line numbers.** Cite the symbol (`WreqDownloader::fetch_inner`) or the path;
  line citations rot on every edit above them.
- **Do not copy mutable state into prose.** If it changes on its own (versions, counts, support
  lines, labels), link the source.
- **Do not touch `CHANGELOG.md`** in a work PR — there is a single writer (the Release PR).
- **Do not touch `docs/`** unless explicitly asked.
- **`docs/` holds living decisions; `evidence/<mission>/` holds frozen mission records** —
  annotate, never rewrite. Gate-read artifacts (`baseline.json`, markers) stay next to their
  evidence; download audits live outside the repo (`/webfang-audit/`); ADRs: `docs/adr/`.

### The local gate mirrors `gate.needs`

`scripts/ci_fast_gate.sh` is the local equivalent of the PR fast gate, **not** of the whole
workflow. Every run ends with a coverage report naming which `gate.needs` jobs the lane covers,
covers in part, or never touches. **Read it before pushing:** when it names a job you touched,
run that job's check by hand — a green local gate is not evidence for what it does not cover.
The declaration is `scripts/ci_fast_gate_coverage.tsv`, kept in sync with `gate.needs` by
`scripts/test_ci_gate_structure.sh`. Deliberate local exceptions and the lane model: **obs #2980**.

## 🏗️ Architecture

### Workspace map (6 crates)

```text
webfang/                          # virtual workspace root (no [package])
├── crates/
│   ├── webfang_core/             # domain + application + infrastructure + cli
│   ├── webfang_mcp/              # MCP server (tool count pinned by mcp_contract.rs)
│   ├── webfang_cli/              # the `webfang` binary (main.rs)
│   ├── webfang_test_utils/       # shared test harness (not published)
│   ├── webfang_benchmark/        # benchmark harness (leaf, tooling)
│   └── webfang_sandbox_wrapper/  # sandbox seam (browser subprocess wrapper)
```

- **The CLI code lives in `crates/webfang_core/src/cli/`** (`error.rs`, `scrape_flow.rs`,
  `args/`, `preflight.rs`, `orchestrator.rs`). `crates/webfang_cli/src/main.rs` is the thin
  binary. Look for the module, not the crate.

### Dependency direction (POLICY, enforced by a gate)

- **`cli → core` and `mcp → core`; `core` depends on nothing internal.** `cli` must never import
  `webfang_mcp`, and nothing may depend back on `cli` or `mcp` — if the CLI needs something from
  the MCP server, that is an architecture decision, not an import. `sandbox_wrapper` and
  `test_utils` also sit on `core`.
- **Dev tier:** any crate may target `webfang_test_utils` from `[dev-dependencies]`; the same edge
  from `[dependencies]` is forbidden.
- The enforced per-crate matrix (prod / dev / build) lives **only** in
  `scripts/check_dependency_direction.sh`; `scripts/test_dependency_direction.sh` proves its
  semantics. A new crate is added there, never as a second table in prose.

### Intra-crate layers (Clean Architecture)

```text
infrastructure → adapters → application → domain   (inward only)
```

Domain defines ports (traits) → Infrastructure implements them → Application orchestrates. Copy
the closest equivalent module: trait in `application/crawler/engine.rs`, domain entity in
`domain/entities/` (constructor + `TryFrom` + `Display`/`Debug`/`PartialEq`), adapter in
`infrastructure/`, new error in the layer's error file.

**Avoid giant components:** `pre-commit` enforces `scripts/check_file_size.sh` over
`find crates -name '*.rs' -not -path '*/tests/*'` (500-line hard limit + descending ratchet).
Split a touched file; never widen the baseline.

### Error stratification

The application error is `ScraperError` (`crates/webfang_core/src/error.rs`) — a **funnel**, not
a chain of wrappers: `DomainError`, `InfraError`, `CrawlError` and `DownloadError` each implement
`From<…> for ScraperError` (**inputs**; `domain/error/domain_error.rs` defines no `impl From`).

- `CliError` (`cli/error.rs`) is **independent** of `ScraperError`; it maps to exit codes
  (`EXIT_CONFIG = 78` for a configuration error).
- `HttpError` is a **domain** enum (`domain/http_error.rs`), not an `InfraError` variant.
  WAF: `DownloadError::WafChallenge` / `CrawlError::WafChallenge` in production;
  `FetchBehavior::WafError` is test-only. No `ParseError`.
- A new variant enters through `From` towards `ScraperError`; its user-facing message is in English.
  Full matrix and exit-code rules: `docs/error-classification-matrix.md`.

### Fetch guard chain (MANDATORY ORDER)

Every fetch path — CLI, engine, MCP tool, benchmark, future adapter — must wire the protections
**in this order**; each stage assumes the previous one filtered. Deviating is a **bug**, not a
style choice (pacing after a doomed request burns rate budget; retry classification after the
body read wastes a full read of a response that will never be accepted).

```text
ValidUrl (entry) → rate limit (pacing) → per attempt:
    timeout → redirect policy → SSRF at the socket dial (every hop)
→ retry classification → body read
```

| # | Stage | Reference implementation | Why |
|---|---|---|---|
| 1 | Entry validation | `ValidUrl` / `try_from_url` (`domain/value_objects.rs`), built at the argv boundary | Untrusted URL text becomes a validated domain type before entering any flow. Never accept a raw `Url`/`String` as a fetch target. |
| 2 | Rate limit (pacing) | Scrape: token bucket in `scrape_urls` (`cli/scrape_flow.rs`, `build_scrape_rate_limiter`), with cancel-aware pacing via `until_ready_or_cancel_observed` (`application/rate_limiter.rs`). Crawl: `RateLimiterConfig` (`application/rate_limiter.rs`), constructed in `application/crawler/engine.rs` from `delay_ms` + budget burst | The wait happens **before** the network is touched: a cancelled wait counts as skipped, never as a blocked fetch. |
| 3a | Timeout | `Client::builder()` in `infrastructure/downloader/wreq_downloader.rs`: request timeout + connect timeout (the connect one is clamped in `infrastructure/downloader/fetch_router.rs`) | Per-request ceiling. |
| 3b | Redirect policy | `redirect_policy()` (`domain/ssrf_guard.rs`): 10-hop limit + synchronous stop when the redirect target is a forbidden literal IP | Every redirect hop re-enters the chain: it is a new dial, not a free pass. |
| 3c | SSRF at the dial | `ssrf_guard()` wrapping the `Client` (`infrastructure/downloader/wreq_downloader.rs`, implementation in `domain/ssrf_guard.rs`): resolver-level check on **every** connection; private / link-local / loopback ranges rejected before the socket exists | Nothing may connect to a forbidden address, neither by DNS name nor through a redirect hop. E2E in `crates/webfang_core/tests/ssrf_rfc1918_e2e_test.rs`: pre-socket rejection of RFC1918/CGNAT/NAT64/mapped targets, exit 69, zero outbound packets. |
| 4 | Retry classification | `fetch_inner` (`infrastructure/downloader/wreq_downloader.rs`): mid-body transients (`ConnectionReset`/`UnexpectedEof`) retry; 429 → `max(Retry-After, exponential backoff)`; 5xx → exponential; 403 → one retry with a rotated UA **only** if the UA is not pinned, capturing the rotated status; **timeouts also retry**; terminal 4xx and builder errors are reported as-is; once retries are exhausted the **last observed status** is reported, never a hardcoded one; WARN only when a retry actually happened | The classification decides the spend: sleep, rotate or fail. It runs **before** the body is read. |
| 5 | Body read | `read_body_capped` (`WreqDownloader` method, `infrastructure/downloader/wreq_downloader/wreq_body.rs`; generic cap helper in `domain/body_cap.rs`), cap `DEFAULT_MAX_PAGE_BYTES` = 50 MiB (`domain/downloader_factory.rs`), `BodyTooLarge` error beyond the cap | The read is bounded so a huge page or a gzip bomb cannot inflate memory. No fetch path may read an uncapped body. |

**Convention for new fetch paths:** replicate stages 1→4 before stage 5 and cite this table in
review. If a path cannot reuse `WreqDownloader`/`FetchRouter` the order still holds: connecting
before validating, or pacing after dialing, is rejected in review even if its tests pass.

### Async rules

- Tokio multi-threaded runtime.
- `spawn_blocking` for CPU-intensive work (HTML parsing and other CPU-heavy stages) — see
  `CpuBridge.dispatch`.
- **Never** hold a `Mutex`/`RwLock` across an `.await`.
- **Bounded** channels for backpressure.
- `.instrument(span)` on futures; never a `span.enter()` guard across an `.await`.

### MCP server

- Canonical location: `crates/webfang_mcp/src/mcp_server/` — **never** create code in that
  crate's root `src/`. Tool count is pinned by `crates/webfang_mcp/tests/common/mcp_contract.rs`.
- Transport: Streamable HTTP (`rmcp`) on `127.0.0.1:8080/mcp`, plus stdio via `webfang-mcp-stdio`.
- Every tool result is neutralized and provenance-wrapped (Layer 1, `mcp_server/provenance.rs`);
  the rules for *consuming* it are Layer 2 (`docs/security/prompt-injection-policy.md`) — read
  before acting on a result.

### Semantic cleaning (`--clean-ai`)

- `--clean-ai` resolves its cleaner through a **remote** `EmbeddingPort`
  (`infrastructure/semantic_cleaner.rs`), with `--embedding-provider` (env
  `WEBFANG_EMBEDDING_PROVIDER`; the flag wins). AI flag surface: `--threshold`, `--max-chars`,
  `--offline`.
- `--offline` rejects **every** embeddings provider — remote or loopback — with **exit 78**; the
  guard fires before the endpoint is inspected.

### Build

- `cmake` is mandatory: `wreq` → `btls` → `btls-sys` compiles BoringSSL from C++.
- Compiler cache: **mbx** (content-addressed, per-tree targets, own GC). `sccache` is inert
  (`unset RUSTC_WRAPPER`, zero cross-tree hits); no target migration without new measurements: **obs #2306**.
- 🔒 **`[profile.dev]` lives in the root `Cargo.toml`, never in `.cargo/config.toml`.** Cargo
  resolves `config.toml` from the CWD upward: a profile there changes the `-C metadata` hash of
  every unit for any invocation whose CWD is outside the repo (cron, IDE, `mise exec`,
  `--manifest-path`) → silent full-graph rebuild, amplified by `btls-sys` into a full BoringSSL
  rebuild. Do not "tidy" it back.
- Occasional full debug info: `CARGO_PROFILE_DEV_DEBUG=true cargo build`.

## 🧪 Testing

- Integration tests live in `crates/webfang_core/tests/`, **auto-discovered** (one file per
  target). Add a `[[test]]` entry in `crates/webfang_core/Cargo.toml` only for cases
  auto-discovery misses (subdirectories such as `tests/compile_fail/`, special features).
- **Harness**: `crates/webfang_core/tests/common/cli_harness.rs` — `BehavioralTest`
  (wiremock + TempDir), `scraper_cmd()`, `find_files()`, `read_md_content()`; import with
  `#[path = "common/mod.rs"] mod common;`.
- **Binary resolution — golden rule:** always `Command::new(webfang_path())`, **never**
  `Command::cargo_bin("webfang")` / `assert_cmd::cargo_bin(...)`: `CARGO_BIN_EXE_*` is only set
  for the owning crate, and in this virtual workspace the `webfang` binary is built by the
  sibling `webfang_cli` — tests under `webfang_core` cannot resolve it with `cargo_bin`.

- **Snapshots (`insta`)**: every test producing Markdown/JSON/stderr uses snapshots, never
  `assert!(output.contains("..."))`. Cycle: `cargo nextest run` (fails with `.snap.new`) →
  `cargo insta review` (every diff) → `cargo nextest run` (green). Never commit `.snap.new`.
- **Mandatory sanitization**: `redact_nondeterministic()` normalizes TempDir paths, timestamps,
  wiremock ports and ANSI; extras via `insta::Settings::clone_current()` + `add_filter()` + `.bind()`.
- **Six-node diagnostic** for every test you write or modify:
  1. **Observable behavior** — exercise public ports, never internal state.
  2. **Ephemeral adapters** — wiremock for HTTP, TempDir for the filesystem. No real network.
  3. **Semantic assertions** — business invariants through snapshots, not data dumps.
  4. **Effort distribution** — maximum investment in the stable domain logic.
  5. **Arrange simplicity** — an Arrange over 5 lines is a production design defect, not a
     test defect: fix the design, not the test.
  6. **Absolute determinism** — injected time and randomness, zero flakiness.

## 🌭 Observability

**Iron rule:** every feature, hot path or behavior change ships with observability — untraceable
code is not finished. Stack: `tracing` + **FileTraceLayer** (`--trace-file out.jsonl`) + native
correlation IDs. **No external metrics backend**: emit a structured `tracing` event, query the
JSONL (`docs/src/debugging.md`, `analyze_trace` workspace binary).

| Situation | Requirement |
|---|---|
| New hot path / operation | `#[instrument(skip(...), fields(url = %url, ...))]` with the fields that identify the operation |
| Error path | `log_scrape_error(&err, url, stage, correlation_id, "context")` — never a bare `warn!`/`eprintln!` |
| New crawl/batch flow | Generate a `CorrelationId` at the entry point and propagate it; each unit of work gets a `.child()` |
| Long-running operation | Periodic progress log + final structured summary (`total`, `succeeded`, `errors`, `duration`, `trace_id`) |
| Async spans | `.instrument(span)` on futures; never a `span.enter()` guard across an `.await` |

- **Structured fields, not string soup:** `tracing::info!(pages = n, url = %url, "msg")`.
- **Correlation:** every event carries a 16-hex `trace_id`, **ephemeral within the run** (never
  persist or join across runs; durable identity = the `CorrelationId` UUID), at **top level** —
  not `.fields.trace_id` (error path only). Per-stage counts exclude `.record == "span_close"`
  (those records share the `.span` name).
- **Deterministic snapshots:** `correlation_id`/`trace_id` are internal, `#[serde(skip)]`.

## 🔬 Intelligence Stack

Two intelligence tools (**MCP servers with a matching CLI**, **not skills**) **mandatory** for all source-level work, replacing `grep`/`rg`,
`find`/`fd`, `cat`/`head`/`tail` and `Read` on source code — pick by mission, never classical tools first.

| Moment | Tool | Why |
|---|---|---|
| "What is this task about?" — first orientation | **CodeDB** `context` | 1 call: keywords + symbol defs + ranked files + snippets. |
| "Show me the code of X" — explore and understand | **CodeGraph** `explore` | Verbatim source + call paths + blast radius in ONE call. |
| "Where is X defined?" — lookup | **CodeDB** `word` / `symbol` | Inverted index, O(1). |
| "Who calls X?" — tactical check | **CodeDB** `callers` | 1 round-trip: fuses the word index with the outline scope. |
| "How does X flow through the code?" — deeper | **CodeGraph** `explore` / `impact` | Call paths + blast radius summary. |
| Post-edit diagnostics | `cargo check` / `cargo clippy` | codedb has no diagnostics tool: the compiler is the gate. |
| Query a public GitHub repo (no clone) | **DeepWiki** MCP (`read_wiki_structure`, `ask_question`) | Remote MCP registered by the codedb installer; codedb is local-only. |

**Access route.** Reach both tools through their MCP servers. CodeDB must be registered with
`CODEDB_TOOLS_PROFILE=full` so every tool the binary offers is callable: a surface of only
`context`, `explain`, `callpath`, `list_dir` and `status` means the profile fell back to `mini`,
and then every other verb goes through the CLI (`codedb <abs-root> <cmd>`). Both routes return
the same payloads; the CLI is not a reduced fallback.

### Non-negotiable gates

- **Mandatory instead of classical tools:** query `codedb` (`word`, `symbol`, `callers`, `find`,
  `glob`) or `codegraph explore` for any source definition, usage or flow. `grep`/`rg`,
  `find`/`fd`, `cat`/`head`/`tail` and `Read` are **prohibited** on source code.
- Before editing a symbol → `CodeGraph explore` (callers + impact); **never** edit blind. Before
  renaming → check **all** usages (`codedb callers` / `CodeGraph explore`).
- Before committing → `cargo check` + `cargo clippy` + `cargo fmt --all -- --check`, re-read the diff.
- **Legitimate exceptions to `grep`/`rg`:** logs, CI output, `.env`/config text, files outside the
  index — never source code.

### Absolute paths in worktrees (CRITICAL)

In a worktree **both** tools need its **absolute path** (`project=` for CodeDB MCP,
`projectPath=` for CodeGraph MCP) — the bare name silently resolves to main. **CodeDB CLI is
POSITIONAL-FIRST:** `codedb <abs-root> <cmd>`; only `mcp` reverses. `status`/`reindex` **ignore a
trailing path** and act on the cwd project (exit 0): verify with `codedb <abs-root> status` —
`root` must be the worktree, `head` must match `git -C <abs-root> rev-parse --short HEAD`.

## 🌳 Worktree policy

Every branch lives in its own **sibling** directory under `~/Projects/Rust/webfang-worktrees/`,
never inside the repo and never under `/tmp`. The full lifecycle — bootstrap, isolation checks,
indexes, orphan sweep, post-merge cleanup — is the `webfang-worktree-ops` skill; the history is
**obs #2307**.

- **The CWD is the absolute boundary.** Never reach a sibling worktree through `../<other>/`.
- **One worktree per session.** Never `git checkout`/`switch`, `git stash` (shared `refs/stash`),
  `git worktree add --force`, `move` or `lock`; move branches with `git worktree add`.
- **Never edit `.git/worktrees/`**; use `worktree add` / `remove` / `prune` / `repair`.
- **The mission record travels with the branch.** `odd/tasks/<feature>.md` is written INSIDE the
  mission worktree, never in main (#1972).
- **The identity gate is fail-closed**, and a real mismatch is a hard stop: `basename "$PWD"` must
  equal the branch with `/ → -` (owner attestation only via
  `docs/worktree-identity-exception.md`).
- **Contamination is a STOP**, no cleanup: work outside the worktree or an unexpected
  `git stash pop`.
- **Pushed history is immutable.** Corrections land on top as new commits; never reset/rebase a
  commit already on `origin/<branch>`. The gate is asymmetric: `reset --hard` is hard-denied, a
  bare `git reset HEAD~N` is not — you find out at the push.

## 🏷️ Branching, releases and support lines

- **Taxonomy — only these exist:** `main` (development; bases `feat/*`, `fix/*`, `refactor/*`,
  `perf/*`, `docs/*`, `test/*`, `chore/*`, `ci/*`, `build/*`, `style/*`, `revert/*`) ·
  `release/X.Y` (temporary MINOR/MAJOR stabilization, cut by the maintainer from an explicit main
  SHA; accepts only `fix/*`; deleted when `vX.Y.0` ships; a PATCH never creates one) ·
  `support/X.Y` (maintenance line, created on demand from the line's latest tag when it needs a
  patch while main is ahead; accepts only `hotfix/*`; deleted at EOL — `support.json` is the
  source of truth) · `hotfix/*` (MUST be based on `support/X.Y`; PR base = `support/X.Y`, never main).
- **The state of the lines is not here.** Read `.github/support.json` (jq). The full model, the
  hotfix routing and the governance scripts: **obs #2308**.
- **Forbidden (review-blocking, CI-enforced):** merging `main` INTO `support/*` · cherry-picking
  `main` → `support/*` without an approved issue · tagging `vX.Y.Z+1` from `main` while ahead ·
  a hotfix PR with base `main` · creating `support/*` "just in case" · hand-editing `SUPPORT.md` ·
  `release-plz` on a support branch · batching PRs with different `baseRefName` (disjoint files is not enough).
- **Versioning:** version bumps are release acts, never part of a feature/fix commit.
  Inter-crate pins stay at `^old`; only `[workspace.package]` moves. `release-plz` governs
  `main`; on `support/*` the PATCH is manual, inside the hotfix PR.

## 🔒 Permissions and limits

### Allowed without asking

- Read any file in the repo.
- `cargo check`, `cargo clippy`, `cargo fmt`, `cargo nextest run`.
- Both intelligence tools (CodeDB, CodeGraph).
- Edit inside `crates/`, `crates/*/tests/`, `benches/`, `examples/`.
- Worktree management: `git worktree add`, `remove`, `list`, `prune`.
- Read-only cross-branch inspection: `git show <branch>:<file>`, `git log <branch>`.

### Ask first

- Adding or removing dependencies (`Cargo.toml`).
- Changing feature flags or profiles.
- Deleting files.
- `cargo build --release` or `cargo llvm-cov`.
- Modifying CI/CD (`.github/`).
- New files outside `crates/`, `crates/*/tests/`, `benches/`, `examples/`.
- Merging a PR (the maintainer decides the merge).

### Never

- Commit secrets, `.env` or credentials.
- Force-push to main.
- Modify `target/`, `dist/`, `build/`.
- `git checkout` / `git switch` to change branches (use `git worktree add`).
- `git stash` in any form.
- Reach sibling worktrees through relative paths (`../feat-auth/...`).
- Commit in a worktree with a branch/directory mismatch without the exception protocol.
- Use the bare repo name for the intelligence tools in a worktree.
- Rewrite pushed history (`git reset` / `rebase` over commits already on
  `origin/<branch>`).

### Hard-deny: there is no approval path

Some command classes open an approval dialog; **hard-deny** classes never show one —
conversational authorization cannot change them (there is no dialog to press).

| Class | Examples |
|---|---|
| **Confirm** (dialog → approve → runs) | `git push`, `git rebase`, forced `git branch -D`, `npm publish`, `pi remove` |
| **Hard-deny** (nothing is approvable) | force-push (`--force`, `--force-with-lease`, `-f`), `git reset --hard`, `git clean -f -d`, `rm -rf /` or `~`, `chmod -R 777`, `chown -R` |

When a hard-deny blocks: **do not re-ask in conversation** (structurally useless) and **do not
route around the pattern** (splitting, reordering flags, wrapping in a script — the list is
deliberately non-configurable). **Report the block once**, with the exact command for the human
and a non-destructive equivalent you can run yourself.

## 📝 Commits, PRs and CI

**Format:** `type(scope): description` — type: `feat` | `fix` | `refactor` | `test` | `docs` |
`perf` | `chore` | `revert` — scope: `cli` | `crawler` | `ai` | `mcp` | `exporter` | `http` |
`domain` | `infra`.

**The 5 PR gates** (job `Validate PR metadata`): a linked issue (`Closes #N`; `Closes part of #N`
for a slice of an umbrella, which passes validation without closing it), that issue already
carrying `status:approved` (never self-approve), exactly one `type:*` label — the map lives in
`scripts/auto_label_type.sh` (`--map` prints it) — a conventional branch name, and no AI
attribution.

**The changelog line is the squash subject, and that is not always the PR title.** One commit →
that commit's subject (the title is ignored); two or more → the PR title. Set the one-commit
subject to the line you want in the changelog — renaming the PR changes nothing.

**The `!` marker must sit on the surface the lander keeps**: the commit subject for one commit, the
PR title for several. `type!(scope):` is malformed and a `BREAKING CHANGE:` footer alone does not
satisfy the gate.

**There are no stacked PRs in this repo.** Sequential delivery only: slice → merge → next slice
from the new `main`. Never retarget an open PR onto a working branch;
`scripts/check-topology.sh` owns the admitted pairs.

Local gate, pre-push checks, merge queue, watcher fallback, hooks and the breaking-surface matrix:
`webfang-ci-gate` + **obs #2309**/#2316.

## 🧾 Native review (RDD)

The native review is an **outside view**, never a delivery authorization: after the
acknowledgement, commit / push / PR / release stay under ordinary repository policy.

- The **candidate** is one reviewable slice (a work-unit commit or PR slice) — never a TODO,
  never the accumulated branch. **Consent is per candidate**, not the global switch's kill
  switch: never fabricate an approval or re-enable the switch for the user.
- The full cycle, the 4 lenses, failure envelopes and recovery paths: **obs #2213** + the
  `rdd-defect-workflow` skill.

## 🗺️ Skills and CLIs

- **Skill index:** `.atl/skill-registry.md` — generated **per tree**, gitignored (run
  `gentle-ai skill-registry refresh` in a fresh clone); an **index** for delegators: the
  `SKILL.md` is the source of truth — **inject exact paths**, not summaries. Skips
  `_shared` and `skill-registry` by contract. **CodeDB/CodeGraph are intelligence tools
  (MCP server + CLI), not skills** (§ Intelligence Stack).
- **Loading the right rules is mandatory:** before any Rust change, load the applicable skill's
  `SKILL.md` (or installed `<id>`) **before** editing (the registry names the path), forwarding
  the exact rule set to any delegated writer. One owner per mission: `rust-best-practices` when
  writing or changing code, `rust-review` for a cited review report. `rust-skills` is an opt-in
  granular reference — open it only when a specific rule needs a citation; it is not the
  default. Where a skill and this file disagree, this file wins. Also: `branch-pr`,
  `work-unit-commits`, `chained-pr`, `rdd-defect-workflow`, `cognitive-doc-design`,
  `codebase-refactoring`, `dry-refactoring`, `jscpd`, `webfang-architecture`,
  `webfang-worktree-ops`, `webfang-ci-gate`, `webfang-testing`, `webfang-fetch-path`, `webfang-file-splits`.
- **Every delegation to a subagent must include:** the skill paths to read, the intelligence
  mandate (explore impact before editing; `cargo check` before returning), the exact verification
  commands, and the absolute worktree path.

## 💾 Engram (correct usage)

The server resolves the active session from the working directory; concurrent sessions can
make `mem_save` / `mem_judge` fail with `multiple active runtime sessions match…`.

- **Never invent a `session_id`.** Register with `mem_session_start`, pass that same ID to every
  `mem_save`/`mem_judge`, **close when done** (`mem_session_end(id, summary)`): each registration
  writes a 30-minute runtime lease; an expired lease drops out of candidate resolution by itself.
- If `mem_save` returns `judgment_required: true`, judge **each** candidate with **its own**
  `judgment_id` (from `candidates[]`), never the top-level one.
- On **any** engram error run `engram --help` first (then `engram <cmd> --help`) before retrying
  or inventing flags; the CLI (`engram save|search|context`) is the MCP fallback. Collision
  diagnosis: `engram doctor --check ambiguous_active_runtime_sessions --project webfang`
  (diagnostic only) — two genuinely-alive sessions colliding is by design: end the finished one
  or pass `session_id`.
- **Project knowledge lives here**, not in the repo: decisions, direction, audit findings,
  reasoning. The repo holds the **rules** and their sources of truth (owner decision: obs #370).
