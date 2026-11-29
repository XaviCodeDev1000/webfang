# C1 — #3129: report the configuration the system did not apply (axis 1 first)

Objective: one parse contract (exit 78 however the file was found), then warn-and-name
reporting of every key the run did not apply, then the `cookie_jar_scope` config route.
Branch: `fix/config-report-3129` @ origin/main `3ab24a31` · Delivery: 3 work-unit commits
on this branch, one PR → `main` · Test runner: `cargo nextest run` (+ `scripts/ci_fast_gate.sh`).
The owner-approved issue body is the full spec: #3129 (re-scoped 2026-11-28).

## Specs

Quotes from the approved issue (verbatim fragments):

- S1 (axis 1 / decision 1): "exit 78 for any config file that exists but cannot be parsed,
  however it was found" — discovered or `WEBFANG_CONFIG`, startup or reload
  (`load_proxy_registry` included). "A **missing** discovered file still degrades
  silently"; "an **empty** file stays valid".
- S2 (decision 2): "the PR carries the `!` breaking marker and the policy change gets
  **its own commit**".
- S3 (axis 2 / decision 3): H1 is "a report, not a rejection"; "warn-and-name"; technique
  without new dependencies ("`serde_ignored` included"); drift fixture; differential
  "byte-identical output to today" for a clean config; surfaces = root keys +
  `[[proxies]]` + `[[model_profiles.profiles]]` (owner confirmed in scope).
- S4 (axis 3 / decision 4): `cookie_jar_scope` deserialized "through `JarScope::FromStr`
  (never the derived serde impl, never a literal list)"; invalid value = exit 78;
  precedence below the CLI flag; plus the test pinning
  `mcp_cookie_jar_scope_value_rejected` in `crates/webfang_mcp/tests/` (decision 5).
- S5 (verification): "Every gate pastes the command and its literal output with `rc=`";
  behavioral pins: discovered malformed → 78; `WEBFANG_CONFIG` malformed → 78; unknown root
  key → 0 + named; unknown `[[proxies]]` key → 0 + named; valid `cookie_jar_scope` →
  applied; invalid → 78; drift fixture fails on a missing allowlist entry; clean-config
  differential byte-identical.

## Tasks

- T1 (S1, S2): axis 1 — fail-closed run path, reload sites converge, degrading
  `ConfigDefaults::load` deleted, tests re-homed, doc comments corrected. Route: inline.
  Commit: `fix(cli)!: exit 78 when a config file exists but cannot be used`.
- T2 (S3): axis 2 — unknown-key reporting + drift fixture + differential. Route: inline.
  Commit: `feat(cli): name every config key the run did not apply`.
- T3 (S4): axis 3 — `cookie_jar_scope` route + MCP event pin. Route: inline.
  Commit: `feat(cli): route cookie_jar_scope from the config file`.
  **Re-scoped by the owner (L7): the file route is deferred to #3161, together with the
  consumption it needs; this slice ships the MCP event pin only.**

## Log

- L1 (2026-11-28, verbatim): "Leé /home/xavi/Projects/Rust/webfang-worktrees/feat-remediation-plan/odd/tasks/lane-C.md
  y su README-4-lanes.md antes de tocar nada. Sos la Lane C. Empezá por C1 re-scopeando
  #3129 con los tres ejes medidos del dossier, y pedime aprobación antes de escribir código.
  Una misión a la vez."
- L1b: owner approved the re-scope (edit issue + proceed to code) and confirmed
  `[[model_profiles.profiles]]` IN for axis 2.
- L2 (route note): the three reload sites live in `crates/webfang_cli/src/{main.rs, main/ai.rs,
  proxy_wire.rs}` — outside Lane C's listed row but claimed by no lane, and the owner-approved
  issue scopes them explicitly ("All production call sites of the degrading
  `ConfigDefaults::load` converge"). Recorded here; owner can override.
- L3 (bootstrap): the `.envrc` needs `export` on its assignments — obs #2307's 5-line sketch
  omits `export` and a plain assignment is NOT exported by direnv (measured:
  `reason=target-unset` until fixed). Seed: cold (none published). codedb 2320 files @
  `3ab24a31`; codegraph indexed; warm build `cargo check --workspace --all-targets
  --all-features` rc=0.
- L4 (T1 progress): RED observed first — `malformed_platform_default_config_exits_78`
  failed with `left: Some(0), right: Some(78)` and the degrade line still on stderr; after
  the fix the same run exits 78 and the reviewed snapshot pins
  `Error: the configuration file <OUT_DIR>/webfang/config.toml could not be loaded: …`.
  Target green: nextest `config_default_contract_test` → `25 tests run: 25 passed, 0 skipped`
  (the per-test "24 filtered out" lines are the libtest child-process noise, not a filter).
  Orphan snapshot `…_malformed_warns.snap` removed; `…_exits_78.snap` reviewed then accepted.
  Degrading `ConfigDefaults::load` deleted (zero production callers remained after the
  repoints — the "MCP stays on load" doc comment named no live call site, as measured).
  `config.rs` 855 → 779 lines; ratchet descent recorded in `scripts/quality-baselines.json`.
  Gates so far: check rc=0, clippy -D warnings rc=0, fmt --check rc=0 (fixer applied once).
- L5 (T2): detector lands as `cli/config_report.rs` — two-pass on `toml::Value` diffed
  against per-surface allowlists (root, `[[proxies]]`, inline `proxy`,
  `[[model_profiles.profiles]]`), no new dependency; wired into `read_and_parse` via
  `inspect` so every loader reports alike. Five behavioral tests added (target now 30):
  root/proxy/model-profile/inline typos named with exit 0, and the drift fixture
  `EVERY_DECLARED_KEY` silent end-to-end (byte-identical stderr snapshot). All snapshots
  reviewed then accepted. The first jscpd run measured +64 (the full fixture was cloned
  between the unit test and the behavioral one) — deduplicated: the drift fixture lives
  once, `PROVIDER_ENTRY_BODY` is one shared const, and `run_with_config` hands back the
  config dir for the redactor → 8212 == baseline. `config.rs` baseline bumped 779 → 787
  (the `inspect` wire + module decl; far below the historical 855, recorded here).
  Gates: fmt rc=0, clippy rc=0, doc rc=0, golden already matching, unit 26/26.
- L6 (T3 BLOCKED — the owner decision recorded in `BLOQUEO.md`): mid-T3 the measured
  tree contradicted the issue's premise — `--cookie-jar-scope` is a DEAD flag in the
  CLI: `CrawlOptions.network.cookie_jar_scope` has zero consumers (only the MCP
  composition roots apply scopes). The full precedence route I built (FieldBook slot,
  ConfigFile stage, Cli stage via ArgSources, projection + merge) routes into a slot
  nobody reads — reverted: shipping it would be accepted-but-unapplied, the silence
  class this mission closes. What shipped from axis 3: the MCP event pin (decision 4)
  — `mcp_cookie_jar_scope_event_test.rs`, 2/2 green, WARN level + value + fallback
  pinned through the real composition root (`build_container`). The consumption
  (flag AND config route together) is the owner's split-or-cross call; C1 stops here
  per the lane blocking protocol.
- L7 (2026-11-29, owner decision): **SPLIT**. C1 delivers axes 1 + 2 plus the MCP event pin
  (`b084a365`); the consumption and the `cookie_jar_scope` file route go to their own issue,
  opened as **#3161** (`fix(cli)!: --cookie-jar-scope is inert`), with `Risk: item 2` + `item 3`
  declared there. The decision is recorded on #3129 as a comment, so the approved body cannot be
  misread as still promising the file route. Lane B's assembly point is NOT crossed.
- L8 (gates on merged main, `d0bfdaac`): fmt rc=0, check `--workspace --all-targets
  --all-features` rc=0, clippy `-D warnings` rc=0, `mcp_cookie_jar_scope_event_test` 2/2 rc=0.
  `config_default_contract_test` rc=100 at the LINK step, not at a test: `rust-lld: relocation
  R_X86_64_32 cannot be used against local symbol; recompile with -fPIC` in the cached
  `btls-sys` BoringSSL objects while linking the `webfang` binary. Cache artefact, not this
  slice; the same target compiled the binary green at `3ab24a31` (L4). Remedy: drop the
  `btls-sys` build output for this tree and relink before recording the gate.
- L9 (native review, lineage `review-331c5b67288ec424`): assess → **high** (item 3 escalation
  accepted), 4 lenses + refuter ran, and the review **stopped terminally** with
  `native_stop_required` (`escalation.cause=unknown_causality`) on R3-1, R3-4, R3-5, R3-6,
  R3-7, R3-8, R3-11, R3-14, R4-1; refuter outcome R3-10 `corroborated`. The envelope delivers
  the ids but no claim text for those nine, so they are unresolved and unreportable from here.
  Nothing approved, nothing burned, no delivery. 19 non-blocking findings were delivered with
  claims and are recorded in the lane report.
- L10 (build gate, blocked): the worktree's target links `webfang` against non-PIC BoringSSL
  objects from the compiler cache — `rust-lld: relocation R_X86_64_32 … recompile with -fPIC`
  in `btls-sys`. Reproduced with the wrapper disabled and after `cargo clean -p btls-sys`
  served nothing (0 hits, 1 miss). Rebuild in progress with the real `cargo` (mbx removed from
  `PATH`) so no cached object reaches the link; the behavioural gate stands on that result.
- L11 (S3 differential, executed): pre-slice binary built from a detached worktree of `origin/main`
  (`b68e67f3`) in its own `CARGO_TARGET_DIR` under `TMPDIR`, never committed. 14 probes
  (7 config states × `show` + run path), `env -i` with isolated `HOME`/`TMPDIR`/`XDG_CONFIG_HOME`,
  stderr and stdout normalized only for the temp path, timestamps and trace ids.
  **10 IDENTICAL** (rc + stdout + stderr): clean config explicit and discovered (both commands),
  missing discovered, empty explicit, malformed explicit (78 both), malformed discovered via
  `show` (78 both — the diagnostics already refused it). **3 DIFFERS, all intended**:
  (a) `typo-explicit`, both commands: only the new `Warning: … declares formt but this version
  does not apply them` line, rc unchanged; (b) `malformed-discovered` on the RUN path: rc 2 → 78,
  `Warning:` → `Error:`, and the "The file is ignored and defaults are used" line is gone — the
  `!` change, measured against the real pre-slice binary. No unintended difference exists.
  The differential is evidence in this document, not a committed test: committed tests never read
  git history or a fixed commit.
- L12 (independent verifier, `gentle-ai-verify`, `Risk: item 3`): S1 PASS, S1-completeness PASS
  (`ConfigDefaults::load(` zero live call sites; MCP binaries build `Config::default()` and never
  read `config.toml`), S3 PASS, S3 anti-rot **executed** (removing `"format",` from `ROOT_KEYS`
  turns the drift fixture red, restored byte-identically), S4 PASS. Advisories acted on: the
  `config_error.rs` doc named the deleted `ConfigDefaults::load` (fixed, `19b4ccf3`); the stale
  `docs/test-inventory.json` the gate caught (regenerated, `7f835fcb`). Recorded, not acted on:
  `load_config_defaults` stays `pub` with no in-tree caller (its re-export lives in `lib.rs`,
  outside this lane's surfaces), and the file-size ratchet widened +8 on `config.rs` (787, still
  far below the 855 baseline).
