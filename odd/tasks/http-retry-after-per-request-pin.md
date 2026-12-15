# http-retry-after-per-request-pin — Fase 2 de la épica #3576 (#3510, rama rechazo)

Épica: #3576 (http-retry-decisions). Fase 2 = #3510. Decisión (a) ya registrada (D3, 2026-12-15, en #3567). Decisión (b) del owner registrada en #3576 (comment 7728109968): **RECHAZAR** la cuarta política (pausa per-host) — la corrida contada p4-run1 (2026-12-15, api.github.com + export.arxiv.org, pacing cortés) fue INCONCLUSIVE con cero respuestas 429/503 con header Retry-After. Cierre contra la política per-request vigente, sin código de pausa.

## Specs

- S1: «registrar el rechazo con los datos y pinnear/documentar que la política per-request vigente se mantiene (sin pausa por host), cerrando #3510 contra esa decisión» — la decisión (b) queda registrada en #3576 (ya hecho, comment 7728109968, cita p4-run1: 0 Retry-After observados; el piloto de #3313 también 0).
- S2: Pin test que fije el comportamiento vigente: ante un 429 con `Retry-After` en un path, el reintento de ESA request honra el header (comportamiento ya cubierto por las suites `retry_after_*`), y una request posterior al MISMO host por otro path NO queda pausada (no existe pausa per-host ni global más allá del pacing): se sirve de inmediato. Cero código de pausa agregado.
- S3: Restricciones: `retry.rs` está a 499/500 líneas (ratchet `scripts/check_file_size.sh`) — no admite ni un comentario; el pin vive solo en tests. No tocar `AGENTS.md` (la fila 4 ya documenta la política per-request). Inglés en todo artefacto. Sin red real (wiremock), determinista.

## Tasks

- T1 (S1) — parent: decisión ya registrada en #3576 — sin diff
- T2 (S2) — worker o inline: nuevo test pin (archivo hermano nuevo bajo `wreq_downloader/`, p.ej. `retry_after_per_host_pin_tests.rs`, registrado en `test_modules.rs`; NO agregar a archivos al tope del ratchet) — un work-unit commit
- T3 (S2-S3) — verificación: cargo check; clippy -D warnings + cognitive_complexity + too_many_lines; fmt --check; nextest focalizado + suites retry_after existentes; check_file_size.sh
- T4 — parent: revisar diff, commit, RDD (assess → review → acknowledge), push, PR, pasar a Fase 3

## Log

- L1: «vamos a analizar en profundidad y planificar la implementacion las fases de la issue #3576 y ejecutar el rdd de cada fase , puedes lanzar 2 workers como maximo para ejecutar la mision debes revisar el trabajo de los workers , una vez hecho el trabajo de cada fase pusheas y abres la pr y pasas a la siguiente fase»
- L2: Decisión (b) Fase 2 = RECHAZAR (ver #3576 comment 7728109968): p4-run1 inconclusive (0 Retry-After en api.github.com + export.arxiv.org); cierre contra el vigente con pin test, sin código de pausa per-host.
- L3: Verificación previa (inline, main): `retry_after_pair`/`retry_after_ms`/`log_retry` en `wreq_downloader/retry.rs` son señal per-request; `application/rate_limiter.rs` tiene un único bucket global (governor, `allow_burst(concurrency)`), sin estado per-host; por tanto no existe pausa per-host hoy.
