# Pre-migration backup failure refusal (#3334)

Branch: `fix/premigration-backup-refusal` · Delivery: one PR, left OPEN
unmerged (owner order 2026-12-08: batch merge at the end). NOTE: this
issue carries no `status:approved`/`type:*` labels at HEAD — the PR's
metadata gate stays red until the maintainer labels it at merge time.
· Test runner: `cargo test -p webfang_core --lib`.

## Specs

S1 — "A failed pre-migration backup leads to a refusal of the subsequent
overwrite, naming the path, on the checkpoint path."

S2 — "The stale-version checkpoint is still removed at the end of a
fully-completed crawl — the resurrection above must not be reintroduced."

S3 — "The `StateStore` path is either wired to the ledger or explicitly
documented as uncovered, not left silently inert."

S4 — "Behavioural test that fails if the guard is removed."

## Tasks

- T1 RED — behavioural tests failing at HEAD `055edb971` (failed backup
  still followed by a successful overwrite).
- T2 GREEN — backup-failed ledger state; overwrite refusals on checkpoint
  + record-store saves; stale checkpoint still deletable at close.
- T3 Close — verification battery + local gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Triage at HEAD `055edb971`: `preserve_pre_migration_backup`
(`application/resume.rs`) warn-and-returns on copy failure and never feeds
the #3292 ledger; the next checkpoint save renames over the only copy.
Arming the existing unbacked marker is the wrong shape (measured in the
issue): it would spare the stale checkpoint from close-time deletion
forever and misreport readable bytes as abandoned. The two callers are
`accept_version` (checkpoint) and `StateStore::load_or_default`; the
second has no write path of its own — `RecordStore::save` writes the
per-domain state file and already consults the ledger there.

L3 — Design: a second ledger state beside unbacked-abandoned —
`backup_failed_bytes(path)` — recording "the copy failed", a different
fact from "the bytes are abandoned". Overwrite writers consult both
(checkpoint `save`, record-store `save`); `delete_checkpoint_file`
consults only the unbacked marker (S2) and clears the backup-failed
marker when it removes the file, so no stale refusal outlives its
artifact. `preserve_pre_migration_backup` routes through the existing
`write_backup` seam (test-injectable) and arms/clears the new marker;
an existing `.bak` spends any earlier marker. StateStore is covered
through RecordStore::save and documented at its load call site.

L4 — RED observed (commit 1): save succeeded after the failed backup
(`expect_err` panic), success-path pin green. GREEN: second ledger state
`BackupFailedBytes` beside unbacked; checkpoint + record-store saves
refuse under either marker (one combined consult on the record-store
path); close-time delete spares only unbacked and clears the
backup-failed marker on removal, so the stale checkpoint still dies at
close and no refusal outlives its artifact. Suites: backup_refusal 2/2,
checkpoint lib 61/61, record_store 38/38, resume_mode 12/12, state_store
14/14. Local gate: PASS=50 FAIL=1 SKIP=2 — sole failing step is
nextest-integration on four fail-if-flaky spawn-latency timeouts under
machine load (each passes on retry and solo in ≤1.5s; the compile-fail
budget test passes solo at 126s); no failure touches this change.
Recorded as-is; CI judges finally. Risk: item 1 — irreversible data,
inverted: a false refusal is loud and recoverable, a missed one is
silent destruction (the status quo ante). Native assess over the
committed range: medium / `under_budget`, `review_due=false` — no review
lifecycle for this candidate. PR opened unmerged per the batch order.

L5 — Pre-merge review of #3386 (comment 7558451508) addressed on the
branch: its one missed gap also fixed here — `preserve_pre_migration_backup`
treated an existing `.bak` as proof and spent the marker, contradicting
the #3292 discipline its sibling documents (a truncated or unreadable
`.bak` holds nothing). Now a readable `.bak` leaves the marker untouched
and an unreadable one arms it; two behavioural tests pin both branches
(RED observed at the `expect_err`s, then GREEN 4/4; refusal suite 16/16,
preserve 50/50, clippy/fmt clean). The review's medium finding — the
refusal ledger is in-memory only, so a restart forgets it and the next
run overwrites the only copy — is split to follow-up #3444 (on-disk
`.bak-failed` sentinel), per the review's own recommendation. Its low
finding was already closed pre-comment: `RecordStore::save` uses the
combined consult since `b4051c85d`; the checkpoint save must keep the
individual markers because its error names the path itself.
