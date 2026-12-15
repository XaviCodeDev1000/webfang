# CLI Crawler Behaviour — Fase 3: batch traverses the real ladder and --js-strategy stops degrading silently

Epic #3569 (`cli-crawler-behaviour`), local Fase 3 of 4. Closes #3488 and #3489 against
their named tests only. Branch `fix/cli-batch-fetch-ladder-js-strategy` · one PR · estimate
~400–600 changed lines (M–L): if the projected diff exceeds ~400 when the PR opens, cut at
sequential slices (slice A: factory injection, tasks 1–2, consuming the foundations cap;
slice B: `--js-strategy` + inert list + tests, tasks 3–5) or declare `size:exception`
consciously; never compress tests. Depends on: **cli-config-foundations Fase 1 merged**
(PR #3585; `Config::validate`/`ConfigError` deleted; retry cap source of truth
`crawler_specs::MAX_RETRIES` + `parse_max_retries`).

## Specs

- **S1** — factory injection (origin #3488). Verbatim requirement: "Inyectar en producción
  el mismo `DownloaderFactory` que crawl/scrape para que las URLs de batch recorran
  `fetch_inner`: retries 429/503, records PR-1a/1b, y `--user-agent`/`--max-retries`/backoff
  efectivos en batch (origen: #3488, #3489)".
  Criterios (verbatim): "`downloader_factory` deja de ser `None` en el wiring de producción
  (solo quedaba el caller de test); una corrida batch contra servidor loopback que responde
  429/503 produce múltiples requests por URL fallida, records de ladder en el trace (el
  analyzer de corpus deja de salir con exit 2 y el mensaje `no classified ladder records in
  input`) y exit/summary acordes; el seam `BatchManager` expone lo necesario sin romper la
  ownership privada de su `BatchProcessor`".
  Scope correction (L3): `--user-agent` stays inert even with injection — the engine-path
  spec pins `user_agent: None` under the rotating-emulation policy (#503/#890); making it
  effective is a separate, larger act and is EXCLUDED from this phase (follow-up). The static
  `fetch_url` path today violates guard-chain stages 4 and 5 (no retry classification; body
  read uncapped via `response.text()`), which is why injection is the chosen branch.
- **S2** — honor --js-strategy (origin #3489). Verbatim requirement (honor branch): "o se
  hila `opts.network.js_strategy` (con `obscura_binary`, `chrome_binary`, `post_load_wait`,
  `ignore_waf` y los escalares de backoff) hasta `build_batch_engine_options` y el factory
  inyectado lo hace híbrido/full real".
  Criterios (verbatim): "`webfang --batch-file <lista> --js-strategy hybrid|full` o exhibe
  escalamiento Hybrid/Full observable (subproceso/router sobre fixture SPA) o sale 78 con
  mensaje que nombra `--js-strategy`; jamás Static silencioso tras preflight verde".
  Registered decision (L3): **HONOR**. Threading path (no engine/domain changes):
  `opts.network.*` → CLI batch seam (`run_batch_route`/`run_batch_crawl`/
  `prepare_batch_manager`) → new `BatchManager` seam → `BatchProcessor` →
  `build_batch_engine_options` → existing `EngineOptions` fields → `TransportPolicy::from` →
  `Engine::from_session` → `with_js_strategy` (unchanged). Gotchas: thread `tls_emulation`
  and `cookie_jar_scope` explicitly (the engine spec reads `EngineOptions.tls_emulation`,
  NOT `CrawlerConfig.tls_emulation`); pin #1375
  (`batch_engine_options_transport_scalars_pin_the_audited_policy`) forces a re-audit by
  design when the scalars become live.
- **S3** — inert list exhaustiveness (origin #3489). Verbatim requirement: "Agregar
  `--js-strategy` a la lista de flags inertes de `warn_batch_crawl_flags_ignored` y dejar la
  lista exhaustiva contra `CrawlOptions.network` (origen: #3489)".
  Criterios (verbatim): "todo flag de red que batch no honre (en la rama elegida) es nombrado
  por el warning o rechazado; test unitario/auto-verificable que enumera los campos de
  `CrawlOptions.network` y afirma que ninguno cae en silencio (hoy solo se miran
  `max_depth`/`max_pages`/`sitemap`)".
  With HONOR + injection, the network knobs that remain inert (UA/headers/cookies under the
  pinned engine-spec policy) must be named by the warning or rejected; a full
  `NetworkOptions` sweep beyond this slice is a follow-up.
- **S4** — contract tests (origin #3489). Verbatim requirement: "Tests del contrato elegido
  para batch: escalamiento observado o refusal 78, más snapshot de stderr/JSONL (origen:
  #3489)".
  Criterios (verbatim): "behavioral (harness CLI + servidor loopback) para `--batch
  --js-strategy hybrid` con el desenlace elegido pineado; unit del warning/refusal; snapshot
  del mensaje; exit code de configuración = 78, nunca 0".
  Chosen outcome: observed escalation. Full-render E2E reuses the chromium-gated fixtures
  (`non2xx_browser_page_is_honest_error_exit_69`, `mcp_crawl_js_strategy_reaches_render`);
  Hybrid L2 has no local real-obscura fixture — reuse the `obscura-hybrid` CI job shape
  (real obscura, JS-shell fixture) or a spec-pinning unit test; wiring proof via the
  `FixedDownloaderFactory`/spy-factory pattern.

## Tasks

- **T1** (S1) — slice A. Route: inline. Inject `Container::downloader_factory()` at the two
  `BatchManager` construction sites (`prepare_batch_manager`, `filter_committed_batch`) +
  pass-through seam in `application/batch/manager.rs`; re-audit pin #1375. Commit: `635c023b7`.
- **T2** (S1) — slice A. Route: inline. wiremock 429/503→200 E2E: multiple requests per
  failed URL, ladder records in the trace (corpus analyzer no longer exits 2 with
  `no classified ladder records in input`), exit/summary per `batch_exit_code`; verify the
  `engine_stall_bound_test` invariant once the batch ladder becomes `fetch_inner`'s.
  Commit: `2f4b45f8d`.
- **T3** (S2) — slice B. Route: inline. Thread `js_strategy` + binaries + `post_load_wait` +
  `ignore_waf` + backoff scalars + `tls_emulation`/`cookie_jar_scope` through
  CLI → `BatchManager` → `build_batch_engine_options`. Commit: `2f4b45f8d`.
- **T4** (S3) — slice B. Route: inline. Exhaustive inert list against `CrawlOptions.network`
  + self-verifying unit test. Commit: pending.
- **T5** (S4) — slice B. Route: inline. Behavioral + unit + snapshot tests for the chosen
  outcome. Commit: `1ea3ca582` + `2efbd6ae5` (refusal pins + dedup below ratchet).

## Log

- **L1** (user, verbatim): "vamos a analizar en profundidad y planificar de manera inteligente la implementacion de la issue #3569 crear el odd para implementar cada fese"
- **L2** (evidence, worker analyses of #3488 and #3489 on main): the
  `with_downloader_factory` seam exists with a test-only caller; `fetch_url` violates guard
  stages 4–5; foundations Fase 1 merged (PR #3585); the HONOR path is proven by the pinned
  `build_discovery_engine_options`; preflight step 6c in `webfang_cli/src/main.rs` explains
  the silent downgrade (green preflight, then `js_strategy: JsStrategy::Static`).
- **L3** (decisions, user): "Inyectar factory" + "Honrar --js-strategy". Scope correction:
  `--user-agent` effective in batch re-scoped to a follow-up (pinned policy #503/#890).
- **L4** (evidence, implementation): all 5 tasks done across 4 commits on v14.0.0. Slice A: factory injection (635c023b7) + ladder E2E (1ea3ca582, RED verified by neutering the pass-through — the child exits with the unretried 429). Slice B: BatchTransport + inert-list exhaustiveness with the self-verifying classification sweep (2f4b45f8d) + contract behavioral pins (batch_hybrid/full refuse exit 78 naming --js-strategy; inert --user-agent is named, not silent) + shared SixNodeGauge/ladder_run/batch_transport_from extractions to 8117 duplicated lines, 17 BELOW origin/main's own 8134 (2efbd6ae5). CI deltas anticipated from F2's lessons: strict clippy (-D), help-text source of truth, golden refresh in same commit.
- **L5** (delivery shape): 4 commits, one PR, ~1200 authored lines — above the ~400 slice guide; cut as TWO recorded work-units (slice A wiring+tests, slice B honor+inert+tests) plus the anti-ratchet refactor, all sequential on one green tree. Reviewer gets the two-hats note in the PR body.
