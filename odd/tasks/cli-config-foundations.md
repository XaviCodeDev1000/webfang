# cli-config-foundations (#3566)

**Objective:** one source of truth for CLI configuration — a single enforced retry cap, no dead validation, no silent defaults in the normalization pipeline. Two sequential phases, one PR each.

**Branch:** `refactor/cli-config-foundations-phase1` (phase 1). Phase 2 uses `refactor/cli-config-foundations-phase2`, cut from updated `main` after phase 1 merges (the repo has no stacked PRs).

**Delivery:** `ask-on-risk` (default). Forecast: phase 1 ≈ 40 removed lines, phase 2 ≈ 200 authored lines; both under 400, so no chain strategy question fires. PRs link the epic with `Closes part of #3566`; the epic closes manually after both phases are green.

**Runner:** `cargo nextest`.

## Specs

- **S1** Exactly one enforced retry bound of 10: `MAX_RETRIES` (`zero_valid_capped(10)`) plus `parse_max_retries`, the epic's «el cap de retries ya vive en la spec (…) reforzado por `parse_max_retries`». `Config::validate` and `ConfigError` do not exist. Proof: grep for `InvalidRetries` and `Config::validate` callers, `cargo check`, and the #3434 tests (`parse_max_retries_accepts_zero_and_values_up_to_the_cap`, `parse_max_retries_rejects_values_above_the_cap`) stay green untouched.
- **S2** Live `Config` surface intact: struct fields, `Config::new`, `Default`, `ContainerExt::from_config`. The MCP server compiles and its container path keeps reading `crawler` + `scraper`. No other public item changes.
- **S3** `stage_defaults` derives every spec-backed seed from its `OptionSpec` default. No silent fallback remains: no `default_*().unwrap_or(<literal>)`, no `_ =>` wildcard arm, no literal default restated next to the spec read, no `try_from(..).unwrap_or(..)`.
- **S4** A seed that cannot resolve against the spec produces `CliExit::ConfigError` (exit 78) naming the field and the conflicting values — the preflight's existing configuration error — never a panic and never an invented default.
- **S5** `sitemap_depth` is `3` in both the spec and the seed (single truth). Decision D1.
- **S6** No file crosses the 500-line hard limit (`scripts/check_file_size.sh`); touched files are split and the baseline is not widened.
- **S7** Each phase is one PR with one commit: conventional commit, `Closes part of #3566`, exactly one `type:*` label, no `CHANGELOG.md`, no `docs/` change (D1 = 3 keeps `scripts/gen-cli-reference.sh --check` green).
- **S8** Recorded, not fixed: `--sitemap-depth` / `WEBFANG_SITEMAP_DEPTH` is parsed, documented (`[default: 3]`) and ignored downstream — the real recursion depth is the literal `3` passed by `crawl_with_subpath_sitemaps`. Wiring the knob is a separate follow-up issue.
- **S9** Config-file `format` and `export_format` map strictly through the same helper as the seeds: an unknown token is a `CliExit::ConfigError` naming the field and the token, not a wildcard `_ => Markdown` / `_ => Jsonl`. Valid input keeps today's behavior.
- **S10** `cookie_jar_scope` seeds from `COOKIE_JAR_SCOPE` via `JarScope::from_str`, not `JarScope::default()`.
- **S11** Handoffs recorded, out of this epic: TOML `concurrency` silently degrades to `auto` (`ConcurrencyConfig::from(&str)`) and `0` clamps to `1`; config-file `max_pages` bypasses the spec cap (`validate_stage` only checks `> 0`); legacy `Config.http`/`.obsidian`/`.ai` have no production readers and `Container::from_config` reads only `crawler` + `scraper`; `SITEMAP_DEPTH` metadata says `uint_unbounded` while the parser is `u8` and it is not a config-file key.

## Tasks

| ID | Task | Specs | Route | Status | Commit |
| --- | --- | --- | --- | --- | --- |
| T1 | Worktree, feature document, Engram mirror, epic comment with the recorded decisions | — | inline | done | — |
| T2 | Phase 1: delete `Config::validate` + `ConfigError`; refresh the three stale doc comments that cite `Config::validate` (`http_client.rs` MAX_RETRIES, `cli/args/crawler.rs` `parse_max_retries`, `options_spec_tests.rs`); verify | S1, S2 | inline | done | local, pending push |
| T3 | Phase 2 RED: drift test (`stage_defaults` == every spec default, fails on `sitemap_depth`) + helper tests with fixture specs (missing default, wrong variant, unknown token, `u8` overflow) asserting `CliExit::ConfigError` names field + conflict | S3, S4, S5, S9, S10 | inline | pending | — |
| T4 | Phase 2 GREEN: strict domain-level accessors on `OptionSpec` (typed error, mapped to `CliExit::ConfigError` in preflight), split seed construction out of `normalization.rs`, `stage_defaults -> Result<FieldBook, CliExit>` propagated by `normalize`, delete `impl Default for FieldBook` (no callers), `sitemap_depth = 3`, strict `format`/`export_format` in both defaults and config-file staging, `cookie_jar_scope` derived | S3–S6, S9, S10 | inline; **Risk item 3** → independent verifier after checks | pending | — |
| T5 | Phase 1 verification: fmt, clippy (`-D warnings -W cognitive_complexity -W too_many_lines`), `cargo check`, #3434 tests, grep proof, fast-gate code lane | S1, S2 | inline | done | — |
| T6 | Phase 2 verification: unit + pipeline/budget + `args_test` + `config_default_contract_test` + MCP advertised-defaults test, `gen-cli-reference.sh --check`, fast-gate code lane, verifier + parent spot check | S3–S6, S9, S10 | inline + verifier | pending | — |
| T7 | Push, PR creation and merge | — | human decision | pending | — |

## Log

- **L1** (user, verbatim): «vamos a analizar reflexionar y estructurar el plan odd para la impelementacion de la issue #3566»
- **L2** (user, verbatim): «Vamos con 3, pero de momento no implementamos solo planeamos y en otra sesion lo implementamos todo»
- **L3** (user, verbatim): «aparte de la issue ( knob sitemap_depth ) que mas cosas debemos analizar y planificar y tomar decisiones en esta issue?»
- **L4** (user, verbatim): «he revisado todas tus sugenrencias y soluciones y me parecen logicas y me gusta tus planeamiento y recomendaciones, vamos a implementalas tal como has dicho.»
- **D1** sitemap_depth default = 3. Evidence: spec declares 3, clap injects it into `--help` (`[default: 3]`), and the live sitemap recursion is the literal 3 in `crawl_with_subpath_sitemaps`; the seed 1 is stale and the value never reaches `CrawlOptions` (`into_crawl_options` omits it).
- **D2** Phase 1 deletes `Config::validate` and the whole `ConfigError` enum (the epic DoD says both must not exist). Evidence: zero callers repo-wide, `ConfigError` referenced only inside `validate`, and `webfang_core` is not published on crates.io.
- **D3** No `!` marker on the Phase 1 commit: the removal has no consumers outside the workspace and `breaking_surface_lib.sh` only enforces marker placement, not breaking semantics. Rationale goes in the PR body.
- **D4** Phase 2 absorbs the config-file `format`/`export_format` wildcard arms (same defect, same helper, no change for valid input). TOML `concurrency` coercion stays a follow-up (it would change warn-and-continue into exit 78).
- **D5** `cookie_jar_scope` derives from its spec entry via `JarScope::from_str` (S10).
- **D6** Strict accessors live on `OptionSpec` (domain) returning a domain error, mapped to `CliExit::ConfigError` in preflight, so config-file staging can reuse them without a domain → cli dependency.
- **D7** Epic #3566 gets a comment with D1–D3, the corrected premises (#3524/#3525 already closed; `sitemap_depth` unconsumed; phase 2 risk `medium` → `none`/item 3 only) and the recorded handoffs.
- **D8** Delivery: two sequential PRs, `Closes part of #3566`, manual epic close after green; push/PR/merge remain human decisions.
- **Evidence** (main @ `ffc944c50`): `crates/webfang_core/src/config.rs` `Config::validate`/`ConfigError` (zero callers); `cli/preflight/normalization.rs` `stage_defaults` (silent fallbacks); `cli/preflight/config_stages.rs` `stage_config_file_output` (wildcard arms) and `ConfigDefaults.concurrency` → `ConcurrencyConfig::from(&str)`; `cli/preflight/field_book.rs` `impl Default for FieldBook` (zero callers) and `into_crawl_options` omitting `sitemap_depth`; `application/crawler/sitemap_discovery.rs` `crawl_with_subpath_sitemaps(…, 3, …)`; `domain/options_spec/crawler.rs` `SITEMAP_DEPTH` (`uint_unbounded`) vs `cli/spec_command.rs` `value_parser!(u8)`; `domain/options_spec/config_file.rs` (no `sitemap_depth` binding); `scripts/gen-cli-reference.sh --check` (generated docs drift gate).
- **T2 evidence** (phase 1, worktree `refactor-cli-config-foundations-phase1`): `config.rs` loses `Config::validate` and the whole `ConfigError` enum; the module and struct docs drop the "validation" claim; the three stale comments citing `Config::validate` now state the bound without naming the deleted method. Verification observed: `rg '\bConfig::validate\b|\bConfigError\b'` → zero hits outside `CliExit::ConfigError`; `cargo check --workspace --all-features --all-targets` exit 0; `cargo clippy --all-targets --all-features -- -D warnings -W clippy::cognitive_complexity -W clippy::too_many_lines` exit 0; `cargo fmt --all -- --check` OK; `RUSTDOCFLAGS=-D warnings cargo doc --workspace --all-features --no-deps` exit 0; `cargo nextest run -p webfang_core -E 'test(/max_retries/)'` 5/5 green (`parse_max_retries_accepts_zero_and_values_up_to_the_cap`, `parse_max_retries_rejects_non_numeric`, `parse_max_retries_rejects_values_above_the_cap`, `max_retries_enforces_its_documented_upper_bound`, `real_crawl_explicit_max_retries_is_honored`); `check_file_size.sh` and `check_docs_version_pins.sh` OK. Test-first exception: pure deletion of unreachable code has no meaningful RED; the proportionality proof is the grep plus the pre-existing #3434 tests staying green untouched. Local commit on `refactor/cli-config-foundations-phase1` (the squash merge produces the landed SHA); RDD assessment `medium` / `review_due: false` / `under_budget` (no named high-risk item), so the boundary stays pending without a review.
- **Risk** (phase 1): none — zero callers, `webfang_core` unpublished, no surface consumed outside the workspace.
