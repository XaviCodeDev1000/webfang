# http-mid-body-no-retry — Phase 1 of epic #3576 (#2948, branch NO)

Epic: #3576 (http-retry-decisions). Phase 1 = #2948. The owner's decision is recorded in #3576 (comment 7728109968): **branch NO** — pin the policy in force, no mid-body retry. The YES branch is discarded by the owner.

## Specs

The quoted fragments are the issue's verbatim task statements; the English text after each quote is the normative gloss for it.

- S1: «corregir el comentario engañoso que afirma transitorios mid-body reintentables (#649)» — the comment in the error-classification block of `fetch_inner` (`crates/webfang_core/src/infrastructure/downloader/wreq_downloader.rs`) must stop claiming that mid-body transients are retried; it must say that the classification governs send-phase errors and that body-read errors leave through `build_page` without a retry (branch NO decision, #3576/#2948). No line-number citations.
- S2: «alinear la fila de retry classification de `AGENTS.md` con el código» — the stage-4 row ("Retry classification") must not claim that mid-body transients are retried; it must describe body-read errors as terminal for the fetch. The rest of the row stays intact: 429 → max(Retry-After, exponential backoff), 5xx → exponential, 403 → rotation only when the UA is not pinned, timeouts do retry, the last observed status on exhaustion, WARN only when a retry happened.
- S3: «fijar con test que el error de cuerpo NO reintenta hoy» — a pin test with mid-stream fault injection (2xx headers + a premature socket close): exactly one outbound request observed by the server, the error surfaces with `classify() == ErrorClass::TransientRetriable`, and there is no retry. No real network (a 127.0.0.1 listener following the pattern already in the crate), deterministic, the six diagnostic nodes.
- S4: Only the NO branch runs. Zero behavior change: no body error re-enters the retry loop; `BodyTooLarge` stays terminal (already pinned by F-12). `retry.rs` is not touched (499/500, the 500-line ratchet). English in every repository artifact.

## Tasks

- T1 (S1) — worker: the corrected comment in `wreq_downloader.rs` — one work-unit commit
- T2 (S2) — worker: the stage-4 row of `AGENTS.md` aligned — same commit
- T3 (S3) — worker: the new `body_retry_policy_tests.rs` plus the module registration — same commit
- T4 (S1–S3) — worker: verification (check/clippy/fmt/focused nextest + check_file_size.sh)
- T5 — parent: review the worker's diff, commit, RDD (assess → review → acknowledge), push, PR, move to Phase 2

## Log

- L1: «vamos a analizar en profundidad y planificar la implementacion las fases de la issue #3576 y ejecutar el rdd de cada fase , puedes lanzar 2 workers como maximo para ejecutar la mision debes revisar el trabajo de los workers , una vez hecho el trabajo de cada fase pusheas y abres la pr y pasas a la siguiente fase»
- L2: Owner decision, Phase 1 = branch NO (see #3576 comment 7728109968): pin the policy without a mid-body retry — the #649 comment corrected, a pin test for the no-retry policy in force, `AGENTS.md` aligned.
- L3: The global ordering gate is satisfied: Phase 2 of the sister epic #3567 (403 rotation, #3490) is merged (PR #3630).
- L4: Prior verification (inline, main): the `fetch_inner` loop wraps only `send_request_on_dns_budget`; the 2xx branch returns `build_page` directly; `ConnectionReset`/`UnexpectedEof` classify as `TransientRetriable` but reach no retry branch in the body phase; since #2859 both stacks (wreq and HttpClient) classify alike, so no ErrorClass/exit-code realignment is pending.
- L5: Delivered as commit `4003ae8fa` and PR #3669 (merged, squash), RDD lineage `review-d1a684cd524172e1` approved and its authority burned. This document was translated to English (the repository requires English artifacts); the owner's verbatim statements stay in the original language.
