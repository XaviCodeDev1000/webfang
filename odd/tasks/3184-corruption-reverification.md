# T9 — re-verification of the corruption policies and the batch decision (#3184)

**Verification state observed:** `HEAD` = `7e8d2474` (`origin/main`, 2026-11-30), worktree
`feat-t9-corruption-policies`. **T1B had NOT merged at this HEAD:** no `crash-injection` cargo
feature exists in any `Cargo.toml` of the workspace, so the crash points below are the
**unconditional** mechanism, not the feature-gated one. Per #3184, whichever of T1B/T9 merges
second owns adapting the crash matrix to the gate; this record was written first, so it observes
the unconditional form.

**Scope.** A re-verification, not a rewrite: every policy below is checked against this `HEAD` for
its symbol, its path, the behaviour that survives on that failure, and the test that pins it. A
policy that is missing or unpinned is recorded as a finding.

## Specs

- **S1** — Per policy: symbol, path, surviving behaviour, and the test that pins it.
- **S2** — The crash matrix keeps every row the plan expects, using the current crash-point
  mechanism.
- **S3** — An explicit go/no-go on batch commits versus append-only, measured against T8.
- **S4** — Code only where a gap is proven, with its RED. No tests over already-green behaviour.

## Tasks

- **T1** (S1) — Re-verify the four corruption policies, the checkpoint CRC, and the durability
  primitives against `HEAD`.
- **T2** (S2) — Confirm the crash matrix rows and the mechanism they use.
- **T3** (S3) — Record the batch-versus-append-only decision with its inputs.
- **T4** (S4) — Fix only a proven gap, with its RED.

## Log

- **L1** (user, verbatim): "Tu proximo slice: T9, issue #3184 (ya status:approved). Leelo entero:
  es una RE-VERIFICACION, no un rewrite. Verificá contra HEAD las cuatro politicas de corrupcion
  mas el CRC del checkpoint y las primitivas de durabilidad, confirmá que la crash matrix conserva
  sus filas, y registra el go/no-go de batch-vs-append-only que nadie escribio tras el merge de
  T8. El entregable es un registro en odd/tasks/. Cambio de codigo SOLO donde la verificacion
  encuentre un hueco, con su RED. Si no encuentra ninguno, entregas el registro y ningun cambio de
  fuente: un PR de tests sobre comportamiento verde seria la decoracion que este plan existe para
  eliminar. NO encoles."
- **L2** — Worktree `feat-t9-corruption-policies` reused (it existed, clean, with its identity
  manifest and its own target dir), fast-forwarded from an old main to `7e8d2474`. Branch name and
  directory still agree under the `/-` → `-` convention.

## Decision: batch commits versus append-only

**Go/no-go: KEEP BATCHING. Not append-only.** The decision the plan asked for and nobody recorded
after T8.

**Inputs, all from this `HEAD`:**

1. **T8 (`95916678`) already removed the duplicate read.** `StoreFile.created_at` lives only in the
   envelope; `save_locked` used to pay a second `fs::read` plus a `serde_json` parse just to copy
   that single `i64`. `load_under_lock` now returns a private `LoadedStore { records, created_at }`
   so the value travels with the bytes it was parsed from. Measured in release, both store sizes,
   two runs: reads per update went from 2.000 to 1.000. The v1 migration path loses its re-read the
   same way, through `created_at_of`.
2. **T8 left a permanent benchmark, not a one-off measurement.**
   `crates/webfang_benchmark/src/record_store_update.rs` behind
   `crates/webfang_benchmark/src/bin/bench_record_store_update.rs` and pinned by
   `crates/webfang_benchmark/tests/record_store_update_bench_test.rs`. The read-per-update invariant
   therefore regresses loudly instead of silently.
3. **`CommitSession` already amortises writes.** `crates/webfang_core/src/application/export_factory/commit_session.rs`
   batches across `merge_persist`, `save_notifying`/`save_and_notify`, `final_persist` and
   `claim_append`: the per-item path decides (`decide`, `claim_append`, `commit_item`) and the
   persist calls flush the accumulated state, so the write count is already a function of flushes,
   not of items.
4. **The corruption policy set is defined over the single-file format.** The version, envelope and
   records policies, the `.v1.bak` migration sibling, the checkpoint CRC and the torn-tail recovery
   in `tail_window` all describe one records file plus one checkpoint. Append-only changes what
   "corrupt" means at the root: recovery becomes log replay plus compaction, the CRC stops covering
   a single envelope, and the four policies would have to be redefined rather than re-verified.

**Why "keep batching" and not "append-only".** Append-only would attack a cost T8 already halved
by deleting the work instead of making it cheaper, and the remaining per-flush write is amortised
over a whole page rather than paid per item. Trading a proven, pinned and measured read path for a
full redesign of the corruption surface buys nothing the current numbers justify.

**The limit of this decision, stated rather than papered over.** No measurement in this repository
compares bytes written per update for the two designs at equal store sizes; T8 measured **reads**,
not write amplification. So this is a decision on the evidence that exists (one read per update,
pinned; writes amortised per flush; a corruption surface that append-only would redesign), and it
is **not** a measurement of append-only's cost. If someone wants to reopen it, the honest input is
a bytes-per-update benchmark across both designs at two store sizes, not a re-reading of T8.

## Per-policy verification

<!-- Filled from the evidence pack; each entry: symbol, path, surviving behaviour, pinning test. -->

Ten policies, each checked at `7e8d2474` against its symbol, path, surviving behaviour and pin.
Path:symbol only, deliberately no line numbers.

### P1 — Version refusal (the downgrade rewrite)

- **Symbol:** `RecordStore::load_under_lock`. **Path:** `crates/webfang_core/src/infrastructure/export/record_store.rs`.
- **Surviving behaviour:** `version` neither `2` nor `1` → `preserve_abandoned_bytes(.., "record_store_unsupported_version")` writes `<state>.json.bak` BEFORE the error, then `Err(UnsupportedVersion { found })`. `load_or_init` re-raises it and never substitutes fresh state; the live file stays for forensics.
- **Pins:** `unsupported_version_is_a_typed_error_via_load_or_init`, `unsupported_version_preserves_a_bak_before_the_downgrade_rewrite` (`record_store_recovery_tests.rs`).

### P2 — v1 → v2 migration (backup-first upgrade)

- **Symbol:** `RecordStore::migrate_v1`. **Path:** `crates/webfang_core/src/infrastructure/export/record_store_file.rs`.
- **Surviving behaviour:** v1 `processed_urls` become `COMMITTED` `RawRecord`s with `MIGRATED_V1_RUN_ID`, `created_at` from the bytes, `updated_at` from the file mtime; empty/whitespace URLs are dropped with a `warn!`; `fs::copy` to `<name>.v1.bak.<millis>.<unique>` happens BEFORE anything touches the live file (step 1), the envelope write after it. A copy failure is `RecordStoreError::Backup`.
- **Pins:** `v1_state_file_migrates_to_committed_v2_records_with_backup`, `second_load_after_migration_reads_v2_without_remigrating` (`record_store_tests.rs`), `repeated_migrations_keep_distinct_backup_names` (`record_store_file.rs`).

### P3 — Corrupt envelope (unparseable JSON)

- **Symbol:** `RecordStore::load_under_lock`. **Path:** `record_store.rs`.
- **Surviving behaviour:** `serde_json::from_slice` failure → `preserve_abandoned_bytes(.., "record_store_corrupt_envelope")` + `Err(Corrupt)`. The first abandoned bytes win: an existing `.bak` is never overwritten.
- **Pins:** `corrupt_envelope_preserves_a_bak_before_the_rewrite`, `corrupt_file_is_a_typed_error_via_load_or_init` (`record_store_recovery_tests.rs`); integration `update_over_corrupt_store_errors_and_preserves_the_bytes` (`tests/record_store_transaction_test.rs`).

### P4 — Corrupt records (typed `records` payload)

- **Symbol:** `RecordStore::load_under_lock` (`CURRENT_VERSION` arm). **Path:** `record_store.rs`.
- **Surviving behaviour:** the envelope parses as JSON but `StoreFile` does not (an element of `records` cannot deserialize) → `preserve_abandoned_bytes(.., "record_store_corrupt_records")` + `Err(Corrupt)`.
- **Pin:** **NONE at this HEAD.** This was the first of the three unpinned items.
- **Finding (probe, PASSED — no gap):** temporary probe in `record_store_recovery_tests.rs` wrote a v2 envelope whose `records` element was a `RawRecord` missing every required field, then loaded it. The behaviour exists; it is merely unpinned. Probe output:
  `PROBE-A error = Corrupt { path: "<tmp>/probe.records.json" }` /
  `PROBE-A bak exists = true` / probe test PASS.
  Asserted: `.bak` present at `backup_sibling(&state_path)`, its bytes equal to the exact original bytes, error variant `Corrupt`. Probe deleted after the run per #3184 (S4: no committed test over already-green behaviour).

### P5 — Torn tail (JSONL line torn by a crash)

- **Symbol:** `recover_torn_tail`, `read_tail_window`. **Path:** `crates/webfang_core/src/infrastructure/export/tail_window.rs`.
- **Surviving behaviour:** newline found in the tail window → tail copied to `<file>.jsonl.bak` via `preserve_abandoned_bytes(.., "jsonl_torn_tail_truncated")` then `set_len(boundary)`, the prefix stays byte-intact. No newline at all → the whole window is backed up (`"jsonl_unterminated_file_wiped"`) then wiped. `read_tail_window` starts at 64 KiB, doubles up to `MAX_TAIL_WINDOW_BYTES` (8 MiB), and beyond the cap errors instead of truncating blind.
- **Pins:** integration `short_torn_tail_is_cut_back_to_the_last_newline`, `torn_tail_longer_than_the_initial_window_grows_the_window`, `file_without_any_newline_is_wiped_and_preserved`, `tail_beyond_the_window_cap_fails_with_an_honest_error` (`tests/export_torn_tail_recovery_test.rs`); unit `torn_tail_is_truncated_to_last_valid_newline_before_appends`, `torn_tail_recovery_backs_up_the_abandoned_bytes`, `clean_file_is_not_modified_by_open_scan`, `unterminated_file_without_any_newline_is_wiped_and_backed_up`, `torn_tail_beyond_the_window_cap_fails_without_destroying_anything` (`tail_window.rs`).

### P6 — Checkpoint CRC

- **Symbol:** `verify_and_parse_checkpoint`. **Path:** `crates/webfang_core/src/application/crawler/checkpoint.rs`.
- **Surviving behaviour:** CRC32 covers the JSON payload only (`data[4..]`), the header is `to_ne_bytes` (native-endian, not portable across endianness). On mismatch it first tries `migrate_legacy_checkpoint`, then `preserve_abandoned_bytes(.., "checkpoint_crc_mismatch")` and yields `None`.
- **Pins:** `crc32_mismatch_preserves_bak_before_the_rewrite`, `corruption_detection_tamper_checksum`, `corruption_detection_tamper_payload`, `checksum_is_first_four_bytes`, `prop_corruption_tamper_crc32`, `test_stale_version_preserves_bak` (`src/application/crawler/checkpoint/tests.rs`).

### P7 — Durability primitives

- **Symbols:** `StoreFs` / `RealFs::write` / `RealFs::rename` / `sync_parent_dir`, `RecordStore::unique_suffix`, `RecordStore::tmp_path`, `RecordStore::gc_tmp_files`. **Path:** `record_store_file.rs` and `record_store.rs`.
- **Surviving behaviour:** write = create + `write_all` + `flush` + `sync_all` on `<name>.tmp-<pid>-<nonce>`; rename = `std::fs::rename` + `sync_parent_dir` (unix `fsync(2)` of the parent; non-unix keeps rename atomicity and skips the dir sync). A rename failure leaves the previous state intact. `gc_tmp_files` deletes `<name>.tmp-*` at load and never reads one as state.
- **Pins:** `save_is_atomic_no_tmp_left_behind`, `stale_tmp_files_are_garbage_collected_on_load_and_never_read`, `rename_failure_is_typed_and_leaves_previous_state_intact` (`record_store_tests.rs`); `crash_between_saves_leaves_exported_state_reloadable_and_completable`, `crash_after_committed_rename_sees_committed_on_reload` (`record_store_recovery_tests.rs`).

### P8 — Crash matrix (S2)

- **Symbol:** `crate::cli::crash_points` (`ENV_VAR = WEBFANG_CRASH_AT`) — unconditional at this HEAD, **not** a cargo feature (no `crash-injection` feature exists in any workspace `Cargo.toml`). **Path:** `crates/webfang_core/src/cli/crash_points.rs`, `crates/webfang_core/tests/crash_matrix_test.rs`.
- **Surviving behaviour:** every expected row is present and drives the same mechanism: `crash_pre_first_persist_recovers_with_zero_loss`, `crash_mid_fetch_recovers_with_zero_loss`, `crash_post_fetch_pre_extract_recovers_with_zero_loss`, `crash_mid_extraction_recovers_with_zero_loss`, `crash_post_extraction_pre_pipeline_recovers_with_zero_loss`, `crash_mid_jsonl_line_torn_tail_is_repaired`, `crash_post_flush_pre_commit_never_duplicates_lines`, `crash_while_holding_lock_releases_and_recovers`, `crash_tmp_written_pre_rename_discards_tmp_and_recovers`, `crash_mid_state_file_write_truncated_tmp_is_gced`; plus the self-skipping/non-`crash_row` rows `crash_point_never_hangs_when_sigkill_is_discarded` (linux), `crash_during_cancel_drain_sigint_drain_kills_then_recovers` and `crash_during_cancel_drain_clean_ai_sigint_kills_then_recovers` (unix), and `sitemap_partition_stalls_discovery_then_recovery_resumes_with_zero_loss`.
- **`AFTER_PERIODIC_CHECKPOINT` is not a matrix row:** it is pinned by `tests/checkpoint_resume_crash_test.rs` and `tests/resume_message_test.rs`. Whoever lands T1B second re-homes these rows onto the feature gate.

### P9 — Resume gate fails closed

- **Symbol:** `resume::filter_committed`. **Path:** `crates/webfang_core/src/application/resume.rs`.
- **Surviving behaviour:** returns `Result` and propagates `load_or_init`'s error, so unreadable committed state is never silently re-driven. `load_or_init` itself never fabricates a store.
- **Pin:** **NONE at this HEAD** for the error branch (the gate's happy path is heavily pinned: `skip_set_equals_committed_subset_across_random_mixes` and the `resume_gate_test.rs` suite).
- **Finding (probe, PASSED — no gap):** temporary integration probe in `tests/resume_gate_test.rs` called `filter_committed` with a store whose envelope was `{{{{not json`. Output:
  `PROBE-B outcome is_err = true` / `PROBE-B error = Corrupt { path: "<tmp>/probe.resume.json" }` / probe PASS.
  The gate returned the typed error instead of an `Ok` with the URL pending for re-drive. Probe deleted after the run.

### P10 — Resume compatibility degradation

- **Symbol:** `resume::load_preserving`. **Path:** `crates/webfang_core/src/application/resume.rs`.
- **Surviving behaviour:** the only deliberately degrading path — `unwrap_or_else` to an empty `DomainRecords` with an `error!`, used by `CommitSession::open` (`crates/webfang_core/src/application/export_factory/commit_session.rs`, `map_or_else(.., load_preserving)`), which cannot propagate. The original bytes stay on disk.
- **Pin:** **NONE at this HEAD.** `pub(crate)`, so no integration test can reach it.
- **Finding (probe, PASSED — no gap):** temporary unit probe inside `resume.rs`'s `mod tests` (not an integration test, by necessity). Output:
  `PROBE-C records = 0 ; original still on disk = true` / probe PASS.
  The degraded view is empty, the `Corrupt` cause is logged at `error!`, and the unreadable file is not touched. Probe deleted after the run.

## Verification limit

What no test reaches even after the three probes. Stated rather than papered over:

1. **The non-unix arm of `sync_parent_dir`** (`record_store_file.rs`, `#[cfg(not(unix))]`): never executed by any test — CI is Linux. `scripts/check_windows_platform.sh` only *type-checks* it. So "rename + dir sync is durable" is proven for unix; on Windows only "rename is atomic" is, by the `#[cfg(not(unix))]` arm.
2. **Every best-effort backup failure branch:** the `warn!` arms of `preserve_abandoned_bytes` and `preserve_pre_migration_backup` (`resume.rs`), and `migrate_v1`'s `fs::copy` → `RecordStoreError::Backup` (`record_store_file.rs`). No test forces the `.bak` write/copy itself to fail, and no test asserts the `Backup` variant at all — `RecordStoreError::Backup` is produced by exactly one `fs::copy` and matched only in `cli::scrape_resume.rs`. The loss mode "backup failed, bytes lost on the next save" is therefore logged, never tested.
3. **`gc_tmp_files`'s ignored I/O errors:** `read_dir` failure and `remove_file` failure are dropped (`let _ =`). Untested by construction; the only assertion around it is that live tmp files are removed, not that a failed removal is harmless.
4. **`migrate_legacy_checkpoint`** (`application/crawler/checkpoint.rs`): the fallback tried before `checkpoint_crc_mismatch` fires is never exercised — no test feeds a legacy pure-JSON checkpoint file. The CRC-mismatch pins above all assert the abandon-and-`None` outcome, so this pre-step is reachable in principle and unverified in fact.
5. **The degraded path is a white box.** P10 was provable only from inside the crate (`pub(crate)`); its caller `CommitSession` is exercised through export tests that never make the store unreadable, so no integration-level pin can exist without a new seam.

None of the five is a proven gap under #3184 — a gap needs behaviour that is missing, and every one of these is a branch that exists and is reachable. They are the residue the record declares instead of decorating.

## Log

- **L3** — Per-policy verification filled at `7e8d2474` (S1: P1–P10, each with symbol, path, surviving behaviour and pin; no line numbers). The three items the evidence pack left unpinned were probed empirically with temporary tests, and **all three PASSED**: P4 `record_store_corrupt_records` (`.bak` holds the exact original bytes, error `Corrupt`), P9 `filter_committed` (typed error instead of a silent re-drive), P10 `load_preserving` (empty view, `error!`, bytes intact). Under S4/#3184 that is "already green behaviour": the probes were deleted, nothing was committed for them, and **this slice carries no source change**. Added the `## Verification limit` section instead of a test: five branches no test reaches, the strongest being the unpinned `RecordStoreError::Backup` failure path and the unexercised `migrate_legacy_checkpoint` fallback. All probe test files were restored byte-identical to `HEAD` (`git status` clean apart from this record).
