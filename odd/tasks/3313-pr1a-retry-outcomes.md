# PR-1a (#3313): complete page-ladder attempt outcomes, no behaviour change

Branch: `feat/3313-retry-outcomes` · Base: `main` @ `9db75634f` · Delivery: single PR (sequential, no stacking) · Test runner: `cargo nextest` (AGENTS.md §Commands) · Worktree: `~/Projects/Rust/webfang-worktrees/feat-3313-retry-outcomes`

## Specs

- S1: Every logical request of `WreqDownloader::fetch_inner` emits exactly one retry-class event (retry will run) XOR exactly one `log_attempt_outcome` (no next request). Entry already cancelled: zero requests, zero events (owner adjustment, stage 2: "No emitir outcome para entrada ya cancelada (cero requests, cero eventos)").
- S2: New outcome values only where today there is no outcome or a wrong label: `cancelled` (label only; return values UNCHANGED via `exhausted_error`), `transport_error` (rotated-dial error + transport-exhausted), `permanent_error`, `resolution_error`, `waf_blocked`. Existing `success`/`terminal`/`retries_exhausted` (status exhaustion only) and all existing messages/field names unchanged; additions are append-only.
- S3: `status` in `log_attempt_outcome` becomes `Option<u16>`: absent when the (final) request got no response. No consumer of `status=0` exists (verified stage 1).
- S4: Rotation discriminator: additive `ua_rotated`, emitted only when true; marks only the rotated request of attempt 0 (rotated UA does not persist to later attempts — confounder, documented).
- S5: Transport retry WARN keeps message/fields/order and appends `delay_ms` (the value actually slept). The timeout snapshot is updated only via reviewed `insta` diff (3 lines).
- S6: `log_retry` and the transport WARN are emitted AFTER the sleep: they record a retry that runs, not one that was scheduled. A cancellation in backoff therefore leaves no event carrying the Retry-After that provoked it (documented in doc comments).
- S7 (frozen): sleeps, attempt counts, `RETRY_AFTER_CEILING_MS`, `status_retry_delay_ms`, `sleep_before_retry`, `wait_ms`, `RetryBudget`, parser, `RetryAfterCase`, `clamped` semantics (`requested > honored`), the delay argument `status == 429`, all return values, `teach_rate_limit_gate`, gate #3312, `transient_attempts`. Out of scope: 503 header logging (PR-1b), cancellation/`transient_attempts` bug (own issue), policy choice, `CHANGELOG.md`, `docs/`.
- S8: Happy path (200 direct) emits exactly one event, byte-identical to today (+0 events, +0 flushes under `--trace-file`).

## Tasks

- T1 (S1-S8, inline): D1 extraction commit — move `retry.rs` inline `#[cfg(test)]` tests to sibling `retry_tests.rs`; no visibility beyond `pub(super)`; behaviour untouched. Commit: this change (`test(infra): extract retry wait tests into sibling module`).
- T2 (S1-S3, inline): Characterization tests — hits/`observed_waits_ms`/error variants per matrix row against CURRENT code; must pass before production changes. Commit: pending.
- T3 (S1-S6, inline): RED outcome-matrix tests (typed capture, no substring): correct-failing event assertions on current code, including mixed 429→transport and transport→429 cases. Commit: pending.
- T4 (S1-S8, inline): GREEN — `log_attempt_outcome` `Option<u16>` + `ua_rotated`, `log_transport_retry` helper, `exhausted_outcome` label/status helper, call sites in existing arms only; update 3 direct `log_retry` test calls; timeout snapshot via reviewed insta diff. Commit: pending.
- T5 (inline): Full AGENTS.md verification (fmt check, clippy, rustdoc, file-size ratchet, area suites) + re-run characterization (numbers identical to baseline). Commit: pending.
- T6 (inline): Push + PR (`Closes part of #3313`, `type:feature`); RDD assess routed per `review_due`. Commit: pending.

## Log

- L1: User task "PR-1a (issue #3313): completar los outcomes del ladder de páginas, sin cambio de comportamiento" — full text in conversation and issue #3313 comments; hard restrictions and stage gates as in S7. Stage 1 (read-only) delivered: baseline (nextest lib retry|dial 93/93; ceiling E2E ambiguous first run), 15-row characterization, pinned tests list, design note with points a-e.
- L2 (stage 1 evidence): `retry.rs` 492/500 lines (8 margin) forces D1 extraction before helpers land; `wreq_downloader.rs` 591 vs baseline 630 (39 margin); `status=0` has no consumer; direct `log_retry` calls in tests: `retry_after_tests.rs:415,441`, `retry_after_3311_tests.rs:460`.
- L3 (stage 2 approval, user verbatim adjustments): points 1,2,3,4,5 (D1),7 approved as-is; point 6 CHANGED — "No emitir outcome para entrada ya cancelada (cero requests, cero eventos). Colisiona con la cancelación en backoff de transporte en attempt 0 (mismo `cancelled`, `attempt=0`, `status` ausente)"; invariant exception becomes "cero requests, cero eventos". Pre-production: repeat ceiling E2E ×5 (all green, 24/24; first-run exit 100 NOT reproduced — do not declare known flaky); exhaustivity list of every return/break in `fetch_inner` (one unrowed exit: `?` at `read_body_snippet` WAF phase 2, `wreq_downloader.rs:467` — flagged, intentionally untouched); characterization tests first and GREEN on unmodified code (incl. transport `observed_waits_ms` rows 3/14, hits rows 1/5a/8/10, cancellation error variants); D1 extraction as its own commit before any behaviour change, no visibility beyond `pub(super)`. Extra RED cases: 429@0→transport exhausted ⇒ `transport_error` status absent; transport@0→429 exhausted ⇒ `retries_exhausted` status=429 (both pin `last_error` reset per response). Docs: `ua_rotated` meaning + non-persistence confounder; retry events emitted after sleep = "retry that runs".
- L4 (baseline re-verified in worktree): nextest lib filter + ceiling E2E ×5 in main tree all green on compiled tree; worktree bootstrapped (direnv target isolated, identity gate exit 0, codegraph/codedb per-tree at HEAD `9db75634f`).
- L5 (T1): extraction done — `retry.rs` inline tests moved verbatim to `retry_tests.rs` (declared in `wreq_downloader.rs` test mods); `cargo fmt --all` touched only the three extraction files; `retry.rs` −62 lines. No visibility widened: `from_client` stays `pub(super)` (test_support), `BackoffWait`/`sleep_before_retry` keep their `retry`-module visibilities, all visible to the new sibling as descendants of `wreq_downloader`.
- Next step: T2 characterization (GREEN on current code), then T3 RED, then T4 GREEN.
