# http-mid-body-no-retry — Fase 1 de la épica #3576 (#2948, rama NO)

Épica: #3576 (http-retry-decisions). Fase 1 = #2948. Decisión del owner registrada en #3576 (comment 7728109968): **rama NO** — fijar la política actual sin retry mid-body. La rama SÍ queda descartada por el owner.

## Specs

- S1: «corregir el comentario engañoso que afirma transitorios mid-body reintentables (#649)» — el comentario en el bloque de clasificación de errores de `fetch_inner` (`crates/webfang_core/src/infrastructure/downloader/wreq_downloader.rs`) debe dejar de afirmar que los transitorios mid-body reintentan; debe decir que la clasificación gobierna errores de fase send y que los errores de lectura de cuerpo salen por `build_page` sin reintentar (decisión rama NO, #3576/#2948). Sin citas de números de línea.
- S2: «alinear la fila de retry classification de `AGENTS.md` con el código» — la fila del stage 4 («Retry classification») no debe afirmar que los transitorios mid-body reintentan; debe describir que los errores de lectura de cuerpo son terminales para el fetch. El resto de la fila (429 → max(Retry-After, backoff exponencial), 5xx → exponencial, 403 → rotación solo si el UA no está pineado, timeouts reintentan, último status observado al agotar, WARN solo si hubo retry) queda intacto.
- S3: «fijar con test que el error de cuerpo NO reintenta hoy» — pin test con fault-injection mid-stream (headers 2xx + cierre prematuro del socket): exactamente 1 request outbound observado por el server, el error aflora con `classify() == ErrorClass::TransientRetriable`, y no hay reintento. Sin red real (listener 127.0.0.1 según el patrón ya existente en el crate), determinista, seis nodos del diagnóstico.
- S4: Solo se ejecuta la rama NO. Cero cambio de comportamiento: ningún error de cuerpo reentra al loop de reintentos; `BodyTooLarge` sigue terminal (ya pinneado por F-12). No tocar `retry.rs` (499/500, ratchet de 500). Inglés en todo artefacto del repo.

## Tasks

- T1 (S1) — worker: comentario corregido en `wreq_downloader.rs` — un work-unit commit
- T2 (S2) — worker: fila del stage 4 de `AGENTS.md` alineada — mismo commit
- T3 (S3) — worker: `body_retry_policy_tests.rs` nuevo + registro del módulo — mismo commit
- T4 (S1–S3) — worker: verificación (check/clippy/fmt/nextest focalizado + check_file_size.sh)
- T5 — parent: revisar el diff del worker, commit, RDD (assess → review → acknowledge), push, PR, pasar a la Fase 2

## Log

- L1: «vamos a analizar en profundidad y planificar la implementacion las fases de la issue #3576 y ejecutar el rdd de cada fase , puedes lanzar 2 workers como maximo para ejecutar la mision debes revisar el trabajo de los workers , una vez hecho el trabajo de cada fase pusheas y abres la pr y pasas a la siguiente fase»
- L2: Decisión del owner, Fase 1 = rama NO (ver #3576 comment 7728109968): fijar la política sin retry mid-body — comentario #649 corregido, pin test del no-retry vigente, AGENTS.md alineado.
- L3: Puerta de orden global satisfecha: la Fase 2 de la épica hermana #3567 (rotación 403, #3490) está mergeada (PR #3630).
- L4: Verificación previa (inline, main): el loop de `fetch_inner` envuelve solo `send_request_on_dns_budget`; la rama 2xx retorna `build_page` directo; `ConnectionReset`/`UnexpectedEof` clasifican `TransientRetriable` pero no alcanzan ninguna rama de reintento en fase body; desde #2859 ambas pilas (wreq y HttpClient) ya clasifican igual, así que no hay realineación de ErrorClass/exit codes pendiente.
