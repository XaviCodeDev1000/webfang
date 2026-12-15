# CLI Crawler Behaviour — Fase 1: CrawlDelaySpacing reserves its slot

Epic #3569 (`cli-crawler-behaviour`), local Fase 1 of 4. Closes #3505 against its named
tests only. Branch `fix/crawler-crawl-delay-slot-reservation` · one PR · estimate ~250
changed lines (M, under the 400 budget).

## Specs

- **S1** — reservation before sleep (behavior, origin #3505). Verbatim requirement:
  "Reservar la ventana al entrar a `CrawlDelaySpacing::wait`: estampar atómicamente el
  next-release del origen (`max(now, last_release + declared)`) antes del `sleep`, sin
  sostener ningún lock durante la espera, con rollback si la espera se cancela y la reserva
  sigue siendo nuestra (origen: #3505)".
  Criterios (verbatim): "el contrato «una espera cancelada no consume ventana» se preserva
  (rollback solo cuando el stamp reservado sigue siendo el nuestro); workers concurrentes del
  mismo origen reciben instantes de liberación distintos y separados por el `Crawl-delay`
  declarado; orden de pacing verificado intacto (per-origin floor → crawl-delay → bucket
  global en `crawl_task.rs`)".
  Likely file: `crates/webfang_core/src/application/crawler/crawl_delay.rs`. Risk: medium
  (rollback race under concurrent cancellation).
- **S2** — concurrent-worker test (origin #3505). Verbatim requirement:
  "Test de workers concurrentes que pinea liberaciones distintas por origen (origen: #3505)".
  Criterios (verbatim): "N workers concurrentes contra un origen con `Crawl-delay` declarado
  liberan en instantes separados ≥ declarado (nunca en ráfaga simultánea), determinista
  (tiempo inyectado/pausado, cero red, cero sleeps reales largos); un caso de cancelación
  verifica que no se consumió ventana".
  Likely files: tests next to `crawl_delay.rs`. Risk: low (deterministic test, well mounted).

## Tasks

- **T1** (S1) — route: inline. Reserve the slot in `CrawlDelaySpacing::wait`: atomic
  next-release stamp (`max(now, last_release + declared)`) before the sleep, no lock held
  during the wait, rollback only when the reserved stamp is still ours. Commit: pending.
- **T2** (S2) — route: inline. Deterministic concurrent-worker test (injected clock, zero
  network, zero long real sleeps) pinning distinct release instants per origin plus one
  cancellation case proving no window was consumed. Commit: pending.

## Log

- **L1** (user, verbatim): "vamos a analizar en profundidad y planificar de manera inteligente la implementacion de la issue #3569 crear el odd para implementar cada fese"
- **L2** (evidence, at planning time): anchors re-verified on `origin/main` @ `d16ea9967` —
  `CrawlDelaySpacing::wait` still copies the release instant before the sleep and
  `record_release` runs only after the granted wake (burst bug present); the other epic
  anchors (batch `downloader_factory: None` + `js_strategy: JsStrategy::Static`,
  `warn_batch_crawl_flags_ignored` without `--js-strategy`, scrape global-bucket-only
  limiter, `remaining_budget` recycling) also confirmed unchanged by the 8 newer commits.
- **L3** (decision): Fase 1 carries no open question from the epic; the four exclusive
  branches (#3488/#3489/#3507/#3506) gate Fases 2-4 only and stay under worker analysis
  before any decision.- **L4** (slice boundary): delivery slice is 443 authored changed lines across 2 commits
  (`7d7d6b327` fix + this docs commit); boundary between them is the fix commit alone,
  which native review takes by itself per the high-risk (concurrency) Risk line. Delivery
  shape decided at publish: one PR, both commits, PR title as changelog line.
