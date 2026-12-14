# 3161 — make `--cookie-jar-scope` live in the CLI (T2a-2 completion)

Issue #3161. Branch `fix/3161-cookie-jar-scope-cli`, based on `origin/main` `6ce02d30`.
One reviewable slice; one PR. `Risk: item 2` (security) + `item 3` (observable behavior of a documented flag changes).

## Specs

- **S1** — "`--cookie-jar-scope` is an inert flag in the CLI: the value is parsed, mapped into `CrawlOptions.network.cookie_jar_scope`, and then read by nobody. Every CLI run serves from a `shared` cookie jar whatever the operator asks for, so `--cookie-jar-scope session` is accepted and has no effect — accepted-but-unapplied, the same silence class #3129 closes for config keys."
- **S2** — "Apply the ranked scope to the run's container: `flag > config file > default`, at the engine's container assembly (`application/crawler/` — Lane B's surface; needs explicit lane authorization). Today every CLI run is `shared` regardless of the flag."
- **S3** — "The `cookie_jar_scope` config-file route deferred from #3129 (H6), deserialized through `JarScope::FromStr` — never the derived serde impl, never a literal list, so a fourth scope needs no edit — with an invalid value failing the run (exit 78, the contract #3129 lands). The file route is delivered *here*, in the same slice as its reader, never alone."
- **S4** — "The e2e pins for the newly live behavior: a `session` and an `operation` run each keep and drop the jar they are supposed to, through the binary."
- **S5** — "Behavioral, through the real binary (`webfang_path()`, TempDir + wiremock): a `session`-scoped run shows the isolation the scope names; an `operation`-scoped run does not survive the call; an invalid `cookie_jar_scope` in the config file exits 78; `flag` beats `config file` beats `default`, each rank pinned."
- **S6** — Non-goals, verbatim: "The MCP fail-open policy stays"; "Removing the flag"; "Any MCP source change."
- **S7** — Measured on `main` `6ce02d30`: `codedb callers with_cookie_jar_scope` → exactly 2 call sites, both in `crates/webfang_mcp/src/mcp_server/session_cookies.rs` (+1 test). No CLI caller exists.
- **S8** — Repository rules: English only; no `.unwrap()` in production; 500-line hard limit; the golden set `tools/intra-crate-lint/tests/fixtures/real_tree_sites.txt` is refreshed only by `bash scripts/refresh_real_tree_golden.sh` and its authority is `(cd tools/intra-crate-lint && cargo test --test real_tree)`.

## Lane authorization

The issue asks for explicit authorization to touch `application/crawler/` ("Lane B's surface"). **Granted** by the owner's delegation of this slice; the lane split of the remediation plan is closed and this branch owns the surface alone.

## Tasks

| # | Spec | What |
|---|---|---|
| T1 | S1, S7 | RED: a test through the binary that a `session`-scoped run isolates and an `operation`-scoped run does not survive the call. Today both behave as `shared` |
| T2 | S2 | GREEN: resolve the scope at the container assembly (`flag > config file > default`) and apply it via the existing `Container::with_cookie_jar_scope` seam — no second seam |
| T3 | S3 | The config-file route through `JarScope::FromStr`; an invalid value exits 78 |
| T4 | S4, S5 | The rank pins: flag beats config file beats default, one test per rank |
| T5 | S6 | Prove the non-goals stayed: no MCP source change (`git diff --stat` names no file under `crates/webfang_mcp/src/`) |
| T6 | S8 | `cargo check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo fmt --all -- --check`, file-size guard, golden refresh only if the lint golden legitimately moves, focused tests then the affected suite |

## Open question for the owner (relay, do not decide)

T2b made the jar default `session`. The CLI ignored the flag and ran `shared`. Making the flag live therefore changes the default behavior of **every** CLI run from `shared` to `session` — a `!`-class observable change, and the issue says "the `!` marker is the owner's call in this issue". The writer states in the PR body which behavior an operator sees today and which after; the owner decides the `!` before the PR is opened, and the marker must land on the surface the squash keeps (the PR title when there is more than one commit).

## Log

- **L1** (owner request): "Delegate the implementation, then verify each delivery yourself, and enqueue nothing without my permission." Rendered in English per this repository's English-only rule for repository-facing artifacts; the owner wrote it in Spanish and the original lives in the session transcript.
- **L2** (2026-12-04, coordinator) — Slice opened from `origin/main` `6ce02d30`. The independent audit of the remediation plan found T2a-2 half-landed for exactly this reason: the MCP half merged, the CLI consumer never did, and three separate status reports counted the task as done.
- **L3** (coordinator) — The issue body is a complete spec and is quoted rather than restated; it was written before the slice existed and carries its own measurements. Note that its evidence was measured at `b68e67f3`; S7 re-measured at `6ce02d30` and the conclusion is unchanged.
- **L4** (writer, measured at `6ce02d30`) — **S2 is amended by measurement, not by preference.** The premise
  it inherited from the issue — that applying the ranked scope to "the run's container" through
  `Container::with_cookie_jar_scope` reaches a CLI run — is false in this tree. `with_cookie_jar_scope`
  has exactly 2 call sites, both MCP (`mcp_server/session_cookies.rs::apply_configured_scope` + its
  test), and the facade it rebuilds (`ScopedHttpClient`) is consumed only where the code asks the
  container for an `HttpClientPort`: 12 `http_client()` call sites, all `crates/webfang_mcp/` plus
  `application/container/tests.rs`, none under `cli/`. A CLI run fetches through **two** wreq stacks
  built from `domain::DownloaderSpec` — the scrape phase
  (`cli/scrape_flow.rs` → `Container::build_scrape_downloader` → `DefaultDownloaderFactory` →
  `build_fetch_router` → `WreqDownloader`, which installs a **client-level** jar in `new`) and the
  discovery crawl (`cli/url_discovery.rs` → `Container::downloader_factory()`;
  `application/crawler/engine.rs::with_js_strategy` builds its spec with `initial_cookie_jar: None`).
  `DownloaderSpec` carries no scope, so the flag cannot reach either stack: **S2's apply point is the
  downloader stack, not the container facade.** Consequence: `crates/webfang_core/src/cli/scrape_flow.rs`,
  `cli/url_discovery.rs`, `domain/downloader_factory.rs`, `infrastructure/downloader/fetch_router/` and
  `infrastructure/downloader/wreq_downloader.rs` are wiring surfaces, and S3's file route needs
  `cli/config.rs`, `cli/config_report.rs`, the four `cli/preflight/` rank-pipeline files and one
  projection line in `crates/webfang_cli/src/main.rs` (another crate).
  **Refinement, same measurement session:** `cli/scrape_flow.rs` is NOT a wiring surface after all —
  the scrape phase hands `opts` (which already carries `network.cookie_jar_scope`) to
  `Container::scrape_downloader_spec`, so that stack is wired entirely inside
  `application/container/`. The discovery stack is the one that needs `cli/url_discovery.rs`
  (it builds the run's `EngineOptions`) plus `application/crawler/{engine.rs,engine/options.rs,
  engine/build.rs,session.rs}`, whose `TransportPolicy` is already `pub(crate)` inside
  `application/crawler/`. The residual set outside the original delegation is therefore 12 paths:
  `cli/url_discovery.rs`, `domain/downloader_factory.rs`,
  `infrastructure/downloader/fetch_router/mod.rs`,
  `infrastructure/downloader/wreq_downloader.rs`, `cli/config.rs`, `cli/config_report.rs`,
  `cli/preflight/{field_book,normalization,config_stages,env_cli_stages}.rs`, and
  `crates/webfang_cli/src/main.rs`.
- **L5** (writer, RED observed before any wiring) — `crates/webfang_core/tests/cookie_jar_scope_cli_test.rs`
  drives the real binary (`webfang_path()`, wiremock + TempDir) over a site whose `/seed` answers
  `Set-Cookie: probe=1; Path=/` and links to `/page2`, and reads the **server's** observation of each
  arrival's `Cookie` header. `cargo nextest run -p webfang_core --test cookie_jar_scope_cli_test` →
  rc=100, `29 tests run: 24 passed, 5 failed` (29 = 6 cases + 23 harness unit tests pulled in by
  `common/mod.rs`; retries=2). The three cookie failures are the inert flag itself, each
  `left: [Some("probe=1")]` vs `right: [None]`: `operation` still serves `/seed`'s cookie at `/page2`,
  with the flag, with the flag over a config file, and with the config file over the default. The
  config route fails twice more: `declares cookie_jar_scope but this version does not apply them`, and
  `left: Some(0)` vs `right: Some(78)` for an invalid value. `session_scope_keeps_the_jar_inside_the_run`
  is GREEN today and is a PRESERVE pin, not a RED — one CLI process is one session, so the `session`
  scope already describes what a single run does. That measurement is what makes the `!` relay honest:
  the observable change lands on `operation` runs and on the config route, not on a default run.
- **L6** (writer, GREEN + the ratchet) — the wiring landed and the focused suite is green:
  `cargo nextest run -p webfang_core --test cookie_jar_scope_cli_test` → **rc=0, `31 tests run: 31
  passed, 0 skipped`** (8 cases of mine + 23 harness unit tests), with the five cases that were RED
  now passing and both `session` pins still green. The wiring, as measured: the scrape stack learns
  the scope from `Container::scrape_downloader_spec` (which already receives `opts`); the discovery
  stack through `cli/url_discovery.rs` → `EngineOptions.cookie_jar_scope` → `TransportPolicy` →
  `Engine::with_cookie_jar_scope` → the spec `with_js_strategy` builds; and `WreqDownloader`
  installs `cookie_provider` from `application::http_client::operation_jar` — the SAME function the
  MCP facade uses, not a copy. `Shared`/`Session` never install a request-level jar, so MCP is
  unchanged: `webfang_mcp` lib 392/392 and both MCP cookie suites 5/5 green.
  **Two findings from the size ratchet, both resolved by extraction, never by widening:**
  (a) four files had zero headroom (`cli/config.rs` 787/787, `cli/url_discovery.rs` 599/599) or a
  500 hard limit (`application/crawler/engine.rs` 495, `crawl_options/mod.rs` 498): the scope builder
  moved out of `engine.rs` into `engine/build.rs`, the scope behaviour out of `wreq_downloader.rs`
  into the new `wreq_downloader/scope.rs`, the config-file parser out of `config.rs` into
  `cli/args/crawler.rs` (the module that owns the flag's other two routes), and the field docs were
  trimmed; final counts: `config.rs` **787** (unchanged), `url_discovery.rs` **599** (unchanged),
  `engine.rs` **500**, `crawl_options/mod.rs` **499**, `wreq_downloader.rs` **624/632**. Green:
  `bash scripts/check_file_size.sh` → `OK: the file-size ratchet holds.`
  (b) the intra-crate golden moved **2540 → 2564 (+24, zero removed)**, all inward references
  (`crate::domain::JarScope*` plus one `infrastructure → application` link for the shared
  `operation_jar` rule); refreshed only with `bash scripts/refresh_real_tree_golden.sh`,
  `tools/intra-crate-lint --test real_tree` 2/2 green, `check_intra_crate_direction.sh` green
  (strict, inward-only).
  **One file outside the delegation remains:** `DownloaderSpec` gained the scope field, so
  `crates/webfang_benchmark/src/runner.rs` — which builds a spec literal for its RAM proxy — stops
  compiling (`error[E0063]: missing field cookie_jar_scope`, runner.rs:173). The fix is one line
  (`cookie_jar_scope: webfang_core::domain::JarScope::Shared`, the historical stack it measures) and
  that file is not in the granted surfaces, so it is reported, not edited.

- **L7** (writer, final gates) — the one-line blocker is closed with exactly one added line and no
  other change: `crates/webfang_benchmark/src/runner.rs` (`cookie_jar_scope:
  webfang_core::domain::JarScope::Shared,`, the client-level jar the RAM proxy measures today; a
  comment line was drafted and then removed, because the grant was one initializer line and nothing
  else). Workspace gates, all exit 0: `cargo check --workspace --all-targets`; `cargo clippy
  --workspace --all-targets --all-features -- -D warnings -W clippy::cognitive_complexity
  -W clippy::too_many_lines`; `cargo fmt --all -- --check`; `RUSTDOCFLAGS="-D warnings" cargo doc -p
  webfang_core -p webfang_cli --all-features --no-deps`; `check_file_size.sh` (ratchet holds);
  `tools/intra-crate-lint --test real_tree` 2/2; `check_intra_crate_direction.sh` (strict, inward).
  Suites: focused 31/31, `webfang_core --lib` 3289/3289 (6 skipped), the five affected integration
  suites + two MCP cookie suites 86/86, `webfang_mcp --lib` 392/392, `webfang_benchmark` 97/97.
  Authored size: source 307 changed lines (289 added, incl. the 47-line `wreq_downloader/scope.rs`),
  tests 464 (463-line new integration file + 1 fixture line), mission doc +~50, and the intra-crate
  golden 106/82 lines changed by the refresh script (generated, not authored; 2540 → 2564 sites, zero
  removed). Files pinned at a ceiling after this slice, named for the next author:
  `application/crawler/engine.rs` **500/500** and `application/crawl_options/mod.rs` **499/500**;
  `cli/config.rs` stays at its **787** baseline and `cli/url_discovery.rs` at **599**, both of which
  bought room by compressing comment prose (no behaviour, no assertion) instead of widening a
  baseline. No commit, no push, no PR, no `!`.

- **L8** (writer, the duplication ratchet — the only CI failure on #3319) — measured, attributed,
  removed. The +54 was MINE, not pre-existing: the same detector over `git archive 6ce02d30 crates/`
  (the slice base) reads **8212 / 790 clones / 950 rust files**, and over `origin/main` (`cf60b0e6`)
  reads **8212** too, so the merge was not the cause; the branch read 8266. Two causes, both
  deduplicated by extraction: (a) the five `build_fetch_router(...)` literals in
  `fetch_router/router_tests.rs` were pre-existing self-clones that my `JarScope::Shared` line
  lengthened (16L→19L and friends, ~+9 lines), fixed by extracting `router_for(strategy,
  post_load_wait, chrome_binary)` — one eighteen-argument literal instead of five, which also
  removes ~91 pre-existing duplicated lines; (b) the three assertion blocks my new CLI e2e file
  repeated verbatim (15L each, 45 lines), fixed by four shared helpers (`assert_run_succeeded`,
  `page2_arrivals`, `assert_no_cookie_crossed`, `sitemap_arrivals`). After: `bash
  scripts/check_duplication.sh` → **`Duplicated lines (rust): 8121  (baseline: 8212)`** and
  `OK: duplication at or below baseline.` — a DESCENDING step (8266 → 8121), no baseline touched.
  Re-verified after the edit: `cargo check --workspace --all-targets` rc=0, `cargo clippy
  --workspace --all-targets --all-features -- -D warnings -W clippy::cognitive_complexity
  -W clippy::too_many_lines` rc=0, focused 31/31, core lib 3289/3289, the five integration suites +
  two MCP cookie suites 86/86, `webfang_mcp --lib` 392/392, `webfang_benchmark` 97/97, fmt,
  file-size and `real_tree` 2/2 green (the golden did not move: the extractor excludes test regions,
  and both files this edit touches are test regions).
  Authored size after the dedup: source unchanged in shape (that edit touched only tests), tests
  424-line new file (down from 463) + 1 fixture line, plus `router_tests.rs` −51 lines.
