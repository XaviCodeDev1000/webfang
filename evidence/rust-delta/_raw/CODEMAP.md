# CODEMAP — webfang (generado en Fase 0, solo nombres)

Mapa de módulos con número de archivos `.rs` por directorio bajo `src/`. Sirve para orientar la
búsqueda; **no** sustituye a la cita `archivo:línea` que exige el esquema del reviewer.
Total indexado en este worktree: 2372 archivos.

## webfang_core (621 archivos) — el producto

```
application/                26    orquestación: scraper_service, http_client, batch, pipeline
  adaptive_engine/           4
  batch/                    12
  container/                 2
  crawl_options/             2
  crawler/                  59    engine, crawl_loop, crawl_scheduler, crawl_task, bounded_sink
  export_factory/           12
  extraction/                5
  http_client/              17    client/, session_jars/
  llm_extraction/            1
  pipeline/                  5    stages/
  rate_limiter/              6    jitter/sensitivity/
  scraper_service/           5
  url_filter/                1
cli/                        41    fuente de verdad del CLI (no webfang_cli)
  args/                     13    ai/
  commands/                 12    connect/
  llm_wire/                  2
  orchestrator/              6
  preflight/                18    js_strategy/
  shutdown/                  2
domain/                     64    puertos y tipos
  budget/                    5
  crawler_port/              5
  downloader_port/           1
  entities/                  9    export/
  error/                    14    cause/, crawl_error/, crawl_error_category/, mapping/
  html_extraction/           4
  llm/                       2
  model_profile/             2
  options_spec/             11
  page_state/                3
  pattern_matching/          1
  providers/ proxy_config/ repository/ result/ site/     1+1+1+2+2
  ssrf_guard/               11
adapters/                    2    detector/, downloader/ (10), extractor/
infrastructure/             13
  axtree/ 2   content_processing/ 4   converter/ 7   crawler/ 29   downloader/ 31
  export/ 17  http/ 17                llm/ 22       network/ 7
  observability/ 8  obsidian/ 6  output/ 5  persistence/ 13  platform/ 2
  scraper/ 6  semantic_cleaner/ 2  ssrf/ 3  stream/ 3  wizard/ 3
error/                       8    funnel ScraperError
extractor/                   1
```

## webfang_mcp (85)

```
mcp_server/                 20    provenance.rs, schemas, tools
  handlers/                 38
  metrics/                   9
  schema_bridge/             2
  server/                    9
  state/  validation/        1+2
bin/ (stdio + mcp_server_http)
```

## Otros

- `webfang_cli` (8): `main.rs` + `main/`.
- `webfang_benchmark` (21): `bin/analyze_trace`, `competitor/`, `cost/`.
- `webfang_test_utils` (9): harness compartido.
- `webfang_sandbox_wrapper` (1).

## Rutas de referencia para citar

- Guard chain de fetch: `crates/webfang_core/src/infrastructure/downloader/` y
  `crates/webfang_core/src/domain/ssrf_guard/`.
- Rate limit / pacing: `crates/webfang_core/src/application/rate_limiter/`.
- Crawl engine: `crates/webfang_core/src/application/crawler/engine/`.
- Errores: `crates/webfang_core/src/error.rs`, `domain/error/`, `cli/error.rs`.
- Persistencia/estado: `crates/webfang_core/src/infrastructure/persistence/`.
- Observabilidad: `crates/webfang_core/src/infrastructure/observability/`, `stream/`.
- MCP tools: `crates/webfang_mcp/src/mcp_server/handlers/`.
