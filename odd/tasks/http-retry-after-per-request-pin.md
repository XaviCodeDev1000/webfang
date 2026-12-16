# http-retry-after-per-request-pin — Phase 2 of epic #3576 (#3510, branch reject)

Epic: #3576 (http-retry-decisions). Phase 2 = #3510. Decision (a) is already recorded (D3, 2026-12-15, in #3567). The owner's decision (b) is recorded in #3576 (comment 7728109968): **REJECT** the fourth policy (per-host pause) — the counted run p4-run1 (2026-12-15, api.github.com + export.arxiv.org, courteous pacing) was INCONCLUSIVE with zero 429/503 responses carrying a Retry-After header. Closure against the per-request policy in force, no pause code.

## Specs

The quoted fragments are the issue's verbatim task statements; the English text after each quote is the normative gloss for it.

- S1: «registrar el rechazo con los datos y pinnear/documentar que la política per-request vigente se mantiene (sin pausa por host), cerrando #3510 contra esa decisión» — decision (b) is recorded in #3576 (already done, comment 7728109968, citing p4-run1: 0 Retry-After observed; the #3313 pilot also saw 0).
- S2: A pin test that fixes the behavior in force: on a 429 with `Retry-After` in one path, THAT request's retry honors the header (behavior already covered by the `retry_after_*` suites), and a later request to the SAME host through another path is NOT paused (there is no per-host pause, nor a global one beyond the pacing): it is served immediately. No pause code is added.
- S3: Constraints: `retry.rs` sits at 499/500 lines (the `scripts/check_file_size.sh` ratchet) — it admits not even a comment; the pin lives in tests only. `AGENTS.md` is not touched (row 4 already documents the per-request policy). English in every artifact. No real network (wiremock), deterministic.

## Tasks

- T1 (S1) — parent: the decision is already recorded in #3576 — no diff
- T2 (S2) — worker or inline: the new pin test (a new sibling file under `wreq_downloader/`, e.g. `retry_after_per_host_pin_tests.rs`, registered in `test_modules.rs`; NOT added to files at the ratchet ceiling) — one work-unit commit
- T3 (S2-S3) — verification: cargo check; clippy -D warnings + cognitive_complexity + too_many_lines; fmt --check; focused nextest + the existing retry_after suites; check_file_size.sh
- T4 — parent: review the diff, commit, RDD (assess → review → acknowledge), push, PR, move to Phase 3

## Log

- L1: «vamos a analizar en profundidad y planificar la implementacion las fases de la issue #3576 y ejecutar el rdd de cada fase , puedes lanzar 2 workers como maximo para ejecutar la mision debes revisar el trabajo de los workers , una vez hecho el trabajo de cada fase pusheas y abres la pr y pasas a la siguiente fase»
- L2: Decision (b), Phase 2 = REJECT (see #3576 comment 7728109968): p4-run1 inconclusive (0 Retry-After on api.github.com + export.arxiv.org); closure against the policy in force with a pin test, no per-host pause code.
- L3: Prior verification (inline, main): `retry_after_pair`/`retry_after_ms`/`log_retry` in `wreq_downloader/retry.rs` are a per-request signal; `application/rate_limiter.rs` has a single global bucket (governor, `allow_burst(concurrency)`), with no per-host state; therefore there is no per-host pause today.
- L4: Delivered as commit `a1d745752` and PR #3670 (merged, squash), RDD lineage `review-f2a2f00aa0f950d3` approved and its authority burned. This document was translated to English (the repository requires English artifacts); the owner's verbatim statements stay in the original language.
