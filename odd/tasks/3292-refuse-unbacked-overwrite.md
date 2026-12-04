# 3292 — refuse to overwrite a store whose abandoned bytes were never backed up

Issue #3292 (recorded as **G1** by T9's re-verification, `odd/tasks/3184-corruption-reverification.md`).
Branch `fix/3292-refuse-unbacked-overwrite`, based on `origin/main` `6ce02d30`.
One reviewable slice; one PR. `Risk: item 1` (data that cannot be rebuilt is destroyed).

## Specs

- **S1** — `preserve_abandoned_bytes` logs a `warn!` and returns; the next `save` renames over the bytes that were never backed up.
- **S2** — "A store whose abandoned bytes were not preserved refuses the next write with a typed error naming the path, instead of overwriting."
- **S3** — "The conversion is fail-closed at the four call sites; a seam lets a test inject a failing backup write."
- **S4** — "The existing corruption-policy tests stay green, and the crash matrix is unaffected."
- **S5** — Call sites on `main` (`codedb word preserve_abandoned_bytes`): `application/crawler/checkpoint.rs`, `application/crawler/checkpoint/tests.rs`, `application/resume.rs`, `infrastructure/export/tail_window.rs`, `infrastructure/export/record_store.rs`. Decide which of them write and which only read; the spec's "four" must be confirmed against the tree, not assumed.
- **S6** — Repository rules: English only; no `.unwrap()` in production; a poisoned `std::sync::Mutex` is recovered with `PoisonError::into_inner()` and never `.lock().expect(..)`; 500-line hard limit.

## Tasks

| # | Spec | What |
|---|---|---|
| T1 | S5 | Count and classify the call sites: which one overwrites, which one merely reads. Report the count in the PR body; do not inherit "four" from the issue |
| T2 | S1, S2 | RED: a test where the backup write fails and the next `save` must refuse — it must observe the *current* overwrite first |
| T3 | S2 | GREEN: a typed error naming the path |
| T4 | S3 | The seam that injects a failing backup write, and the fail-closed conversion at every writing call site |
| T5 | S4 | The existing corruption-policy tests and the crash matrix stay green, unchanged — if one must change, STOP and report |
| T6 | — | `cargo check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo fmt --all -- --check`, file-size guard, focused tests then the affected suite |

## Log

- **L1** (owner request): "Delegate the implementation, then verify each delivery yourself, and enqueue nothing without my permission." Rendered in English per this repository's English-only rule for repository-facing artifacts; the owner wrote it in Spanish and the original lives in the session transcript.
- **L2** (2026-12-04, coordinator) — Slice opened from `origin/main` `6ce02d30`. PR #3192's own body proposed this as a follow-up and the issue was never opened; it stayed a `warn!` for the whole plan.
- **L3** (coordinator) — The failure mode is silent by construction: a warning on a stream nobody is reading, followed by a destructive rename. A refusal is worth more than a better log line, and S5 exists because the issue's "four call sites" is a number from a conversation, not a measurement.
- **L4** (coordinator, round 1 review) — Verified independently: GREEN 4/4 reproduced, `git diff` touched **no existing test file** (S4 honest), no forbidden surface, and the measured call-site count reconciled — 7 production sites (5 read-only, 2 destructive) plus 2 tests, against the issue's unevidenced "four". **Destruction observed before the fix** on this tree: a probe test asserted the then-current behaviour and passed — the record store replaced `{{{{not json` with an empty envelope, the checkpoint replaced `not a checkpoint at all`, and the torn-tail truncation dropped row 2 while `backup_exists=false` in all three.
- **L5** (coordinator, round 2) — Two defects rejected on review, both now fixed: `resume.rs` had landed at **exactly 500 lines** (the guard passes, but a file pinned at the cap has no room and merge unions overflow it), so the slice's own 138 added lines moved to `application/abandoned_bytes.rs` — pre-existing code unmoved, 500 → 370; and the refusal rendered the path twice through `RecordStoreError::Io`, so `UnbackedAbandonedBytes::cause()` now renders path-free for callers whose own error names it, pinned by `count() == 1`.
- **L6** (coordinator, round 3) — The behavioural tests were `#![cfg(unix)]`, so the guard was unproven on Windows. Measured why no portable filesystem injection exists (root bypasses permissions, `PATH_MAX` eats the long-name trick, symlinks need elevation, ENOTDIR is impossible, a pre-existing `.bak` short-circuits) and reused the repository's existing test-only seam: `crash-injection`. Two-way proof required and observed — with the feature the four tests run and pass; without it the binary builds and starts with zero tests (nextest's `no tests to run`, not a build break). The library's unit layer keeps running with no feature, so a default build loses nothing of the guard itself, only the public-API behavioural layer.
