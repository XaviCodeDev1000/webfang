# CLI Crawler Behaviour — Fase 2: per-origin pacing in the scrape phase

Epic #3569 (`cli-crawler-behaviour`), local Fase 2 of 4. Closes #3506 against its named
tests only. Branch `fix/cli-scrape-per-origin-pacing` · one PR · estimate ~450–550 changed
lines (L): if the projected diff exceeds ~400 when the PR opens, cut at sequential slices
(slice A: per-origin stage + deterministic loopback tests; slice B: bound/summary line) or
declare `size:exception` consciously; never compress tests. Depends on: **Fase 1 merged**
(slot-reservation semantics in `CrawlDelaySpacing`).

## Specs

- **S1** — per-origin stage in scrape (behavior, origin #3506). Verbatim requirement:
  "Darle a la fase scrape una etapa de pacing per-origin equivalente al floor de discovery,
  decidiendo cómo aplica ahí el `Crawl-delay` declarado (origen: #3506)".
  Criterios (verbatim): "`scrape_urls` deja de depender solo del token bucket global
  (`build_scrape_rate_limiter`); bajo concurrencia por defecto, el scrape respeta el
  per-origin floor y el espaçamento declarado (medición loopback con servidor grabador: sin
  ráfagas por encima de lo declarado); si la decisión registrada fuera documentar en vez de
  cablear, esta tarea se cierra por la siguiente sin cablear nada a medias".
  Registered decision (L3): **WIRE** (cablear), not document-only. Design from the worker
  analysis: mirror discovery's order inside the `scrape_urls` stream (per-origin floor →
  crawl-delay → global bucket); add `crawl_delay: Option<CrawlDelayPolicy>` to
  `ScrapeContext` via a `build_scrape_crawl_delay` counterpart of `build_scrape_rate_limiter`
  (same None-when-off pattern). The declared value reaches scrape through the robots port
  (`RobotsPort::crawl_delay_secs`), but the robots cache is filled only by `is_allowed`
  inside `scrape_one_url` — after pacing — so the crawl-delay wait must sit after the robots
  check (the only zero-extra-fetch placement); the fetch-guard-chain "pacing before network"
  rule still holds because that robots probe is a fetch the phase already makes. HARD
  dependency on Fase 1: wiring before #3505 ships a stage that demonstrably does not space
  concurrent same-origin requests (scrape runs `buffer_unordered(N)`, concurrency is the
  default, not the edge).
- **S2** — residual bound visible (origin #3506). Verbatim requirement:
  "Documentar/acotar explícitamente la ráfaga si quedara residual: bound por ventana
  efectivo visible en docs y en el summary de la corrida (origen: #3506)".
  Criterios (verbatim): "ningún comportamiento de ráfaga queda silencioso — o el pacing de
  arriba lo elimina y el bound declarado queda pineado, o la doc/summary dice el máximo por
  ventana efectivo y qué knob lo controla, con la salvedad de la tabla #3506 de que honrar el
  `Crawl-delay` declarado exige serializar el pacing (`--concurrency 1`) además de ese máximo
  efectivo; snapshot del summary si se surfacea ahí".
  With WIRE chosen, S2 closes by pinning the declared bound (pacing eliminates the burst)
  plus the summary line; the `--concurrency 1` caveat applies only to anything residual.

## Tasks

- **T1** (S1) — route: inline. Per-origin pacing stage in `cli/scrape_flow.rs` (stage +
  builder) on top of Fase 1's `CrawlDelaySpacing` slot semantics; order per discovery
  (`application/crawler/crawl_task.rs`). Commit: `6d5d2c4c7`.
- **T2** (S1) — route: inline. Deterministic tests: unit via `MockClock` (patterns of
  `crawl_delay_tests.rs` / `spaced_crawl_delay`), integration via wiremock `Arrivals`
  recorder with burst-1 override and 0.75×-slack lower bounds; zero real network, zero long
  real sleeps. Commit: `6d5d2c4c7`.
- **T3** (S2) — route: inline. Summary line with the effective bound + the
  `docs/src/cli-reference.md` row (docs/ permission included in the user's "implement each
  phase" instruction). Commit: `6d5d2c4c7` (rows + wiring info!) + next commit (verifier's probes).

## Log

- **L1** (user, verbatim): "vamos a analizar en profundidad y planificar de manera inteligente la implementacion de la issue #3569 crear el odd para implementar cada fese"
- **L2** (evidence, worker analysis of #3506 on main): burst bug confirmed in
  `CrawlDelaySpacing::wait` (release instant copied before the sleep; `record_release` only
  after the granted wake); scrape wires only the global bucket (`build_scrape_rate_limiter`);
  `--honor-crawl-delay` already flows through `CrawlOptions` for the whole run; deterministic
  harness patterns exist (`MockClock`, wiremock `Arrivals`).
- **L3** (decision, user): "WIRE en Fase 2" — cable the per-origin stage in Fase 2 after
  Fase 1 merges, including the bound/summary line; no docs-only slice.
- **L4** (evidence, implementation): worker path blocked twice by provider quota (429), so
  the parent implemented inline. Wiring: `ScrapeContext` gains `origin_floor`
  (`PerOriginFloor::new(opts.network.delay_ms)`) and `crawl_delay`
  (`CrawlDelayPolicy::new(opts.crawl.honor_crawl_delay, SystemClock, RobotsCrawlDelay{robots})`);
  the declared value's source is the SAME robots port that vets links, so the crawl-delay
  wait sits AFTER the robots check inside `scrape_one_url` — the only zero-extra-fetch
  placement. ORDER DEVIATION from discovery (floor → crawl-delay → bucket), registered here:
  the global bucket stays first (pre-existing #P4-4 behavior), the floor rides right after
  it (needs no robots data), and the crawl-delay goes after the robots probe.
  `scrape_flow.rs` grew past the 500-line ratchet, so the split landed in the same change:
  `scrape_politeness.rs` (bucket builder, politeness builders, both waits) and
  `scrape_stream.rs` (concurrency bound + the `buffer_unordered` pipeline); the run-summary
  `info!` line names the effective per-origin bound and its knobs (S2);
  `docs/src/cli-reference.md` rows updated for `--delay-ms`/`--honor-crawl-delay`.
  Tests: 3 new deterministic integration pins (declared-delay honored, opt-in OFF is
  structural, per-origin floor vs a generous global burst) with RED evidence for the two
  wiring pins (arrivals 144 µs apart / <300 ms vs the declared window) and 5-scrape-run
  determinism; outcome enum gained `Skipped` so a cancelled pacing wait counts as a skip,
  never as a robots block or a failure.
- **L5** (delivery shape): the landed commit is 903 authored changed lines (751+ / 152-;
  the 152 deletions are the mechanical split moves, not semantic churn) — past the ~400
  work-unit guidance. Delivery shape chosen at publish: ONE PR over ONE commit (the
  high-risk unit native review takes alone), with the PR body declaring the two hats
  separately (moved-unchanged: `scrape_stream.rs`/the bucket builder; changed-semantic:
  politeness wiring, outcome enum, tests, summary line, docs rows). Sequential delivery
  rules out a stacked pair, and the pure-refactor intermediate tree has no independent
  green evidence, so cutting it as its own PR would ship an unverified commit.
- **L6** (evidence, independent verifier): S1 MET, S2 MET. The floor rides after the global bucket and before any socket; the declared Crawl-delay is waited after the robots check and before the page fetch, from the SAME robots port (no second fetch); cancelled waits are skips, never blocks or failures; OFF states structural. RED honesty confirmed by reading `git show origin/main:crates/webfang_core/src/cli/scrape_flow.rs` (no floor/crawl_delay there). Advisory (non-blocking): the bound line is `info` level, visible with `-v`/`--trace-file`, no snapshot pins it. The verifier's own clippy probe died on the /tmp tmpfs quota (environment, not code); the parent reran it clean in the worktree. Two durable probes were added from its findings: a cancelled-run-is-skip pin plus `scrape_politeness::wait_tests` (mid-window cancel → `RateLimitCancelled`; declared spacing paid from the first release, lower-bounded not wall-clock-equal). Note: a fresh origin grants immediately (no previous release) — only queued same-origin requests park.
