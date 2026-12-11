# PR-1b (#3313): log the Retry-After case on 503, without touching the delay

Branch: `feat/retry-after-503-logging` · Base: `main` @ `553cf5bc4` (PR-1a #3468) · Delivery: single sequential PR (no stacking) · Test runner: `cargo nextest` (AGENTS.md §Commands) · Worktree: `~/Projects/Rust/webfang-worktrees/feat-retry-after-503-logging`

## Specs

- S1: On a 503 `retry_after_pair` already reads the header to feed the per-host gate signal (`#3312`) but discards the verdict, so its `log_retry` WARN is identical with or without the header. PR-1b registers the case on 503 — owner decision: "503: log it, do not change it. Add a field stating whether the ladder used the header, so a 503 is never read as 'honoured'."
- S2 (A2): `retry_after_pair` returns a third value, the logging verdict. The delay verdict still comes from `retry_after_for` untouched (`None` outside 429); both values are reassigned together at the two assignment sites in `fetch_inner` (initial response and after the 403 UA rotation).
- S3 (B1): On 503, `log_retry` emits `retry_after_case` and `requested_ms` and omits `honored_ms`/`clamped`. The omission is structural: fields are omitted exactly when `verdict_logging.is_some() && verdict_delay.is_none()`. 429 and non-503 5xx keep emitting `clamped` exactly as today (`clamped` on 429 stays `requested > honored`).
- S4: New fields are appended last: `delay_uses_retry_after` (always emitted, derived from `verdict_delay.reading.is_some()`) and `ceiling_ms` (the same value the delay clamp uses: `WreqDownloader::retry_after_ceiling_ms` → `RetryBudget::retry_after_ceiling_ms` = `backoff_max_ms.min(RETRY_AFTER_CEILING_MS)`, a single calculation). In-code docs state the JSONL schema: on 503 `clamped` and `honored_ms` are absent, not `false`; in non-503 5xx an absent `retry_after_case` means "not read", while on 503 `absent` means "read and not present".
- S5: Mandatory behaviour proof: a 503 with `Retry-After: 3600` still sleeps the exact exponential step (`observed_waits_ms`), and the 6-row 503 characterization (hits, waits, final error, gate signal) is identical before and after.
- S6 (frozen): `status_retry_delay_ms`, `sleep_before_retry`, `wait_ms`, `RetryBudget`, `RETRY_AFTER_CEILING_MS`, the `status == 429` delay argument at the call site, `teach_rate_limit_gate`, `transient_attempts`, gate #3312, existing messages and field names, `clamped` semantics on 429. No new events on the happy path (zero extra WARNs). Known limitation: the final attempt carries no `log_retry`, so the exhausted outcome does not record the header case (4d expansion measured and explicitly not taken).

## Tasks

- T0 (inline): This mission record.
- T1 (inline): M2b — single aggregator module declaring the `wreq_downloader` test modules; tests only. Equivalence: `cargo nextest list` before/after differs only by the aggregator prefix, same count.
- T2 (inline): 503 characterization — parametrized 6-row test (hits, `observed_waits_ms`, final error variant, gate signal; range assert for the `0` zero-floor jitter) + mandatory exponential-sleep test, green on unmodified production, in its own commit, never merged with the event asserts.
- T3 (inline): M1 — mechanical extraction of the log-field derivation into `retry_after_reading.rs`, byte-identical events proven by a disposable probe (fmt + JSONL, timestamps normalized).
- T4 (inline): GREEN — A2 + B1 + `ceiling_ms` + `delay_uses_retry_after` with the small record struct in `retry_after_reading.rs` (`pub(super)`), `warn!` stays in `retry.rs` (same tracing target); event tests via `LogBuffer` in their own commit.
- T5 (inline): Full AGENTS.md verification per commit (duplication, file size, fmt, clippy repo flags, rustdoc, intra-crate lint test when `crates/webfang_core/src` changes), real measured sizes reported after each commit; push + PR with complete per-bucket CI listing; stop before merge.

## Log

- L1: Stage 1 (read-only) delivered against `9db75634f`: baseline green, 6-row 503 characterization measured (all rows identical WARNs, exponential waits, signal differing invisibly), pinned-tests inventory, design note (options a-f). Owner approved with changes: M2b aggregator instead of M2a success-block extraction; struct + derivation view together in `retry_after_reading.rs`; M1 byte-equivalence probe; structural omission criterion; single ceiling calculation verified; event asserts via `LogBuffer`, no `Recorded` extension.
- L2: Budgets at approval: `wreq_downloader.rs` 624 (baseline 630), `retry.rs` 491/500 hard, `retry_after_reading.rs` 131, duplication exactly 8212/8212 (margin 0).
- Next step: T1 (M2b).
