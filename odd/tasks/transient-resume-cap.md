# Transient resume cap (#3314)

Branch: `fix/transient-resume-cap` · Delivery: one PR, left OPEN unmerged
(owner order 2026-12-08: batch merge at the end) · Test runner:
`cargo test -p webfang_core --lib` + binary test via `cargo nextest run`.

## Specs

S1 — "A page that has failed transiently a bounded number of times stops
being re-driven on later resumes, with that bound stated and persisted —
reusing `RawRecord.attempts` or an explicit field, decided in the PR."

S2 — "The count survives the run boundary, so `--resume` cannot silently
reset it."

S3 — "A test drives two resumes over the same failing URL and asserts the
request count, through the binary, not through internal state."

S4 — "The terminal-failure path stays as it is: `settled` skips, and a
fully completed run still deletes its checkpoint — this issue is about
transient failures only."

## Tasks

- T1 RED — binary test failing at HEAD `055edb971` (fourth run re-drives:
  16 requests where the bound allows 12).
- T2 GREEN — persisted transient-attempt count in the checkpoint,
  enforced at restore, checkpoint survives while counts are owed.
- T3 Close — verification battery + local gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Triage at HEAD `055edb971`: `restore_checkpoint_state` skips only
`visited ∩ settled`; transient failures (not terminal-settled) re-drive on
every resume forever. `RawRecord.attempts` exists but is export-side state
the crawl path never reads. Critical interaction measured in the tree:
`completed_fully` today is `!shutdown && !has_pending && !collector_full`
— a run whose seed transiently failed still counts as fully completed and
`CrawlSession::finish` DELETES its checkpoint, so any count stored only
in the checkpoint would be silently reset (S2 forbids exactly that).

L3 — Design: explicit field over `RawRecord.attempts` reuse — the engine
checkpoint is the resume authority (restore reads only `CrawlCheckpoint`);
the record store belongs to the export lifecycle (different file,
run-scoped records) and coupling resume to it would move the failure
mode, not remove it. `CrawlCheckpoint.transient_attempts:
HashMap<String, u32>` (`#[serde(default)]`, version stays 2 per the
`settled` precedent), counted in `CrawlScheduler` beside `settled`
(incremented in `record_completion`'s transient branch; cancellation is a
control signal, never counted), enforced at restore: count ≥
`MAX_TRANSIENT_ATTEMPTS` (3) joins the done set and the scheduler's
settled set. `completed_fully` additionally requires an empty transient
map — a run with transient history keeps its checkpoint (Write verdict),
so `--resume` cannot silently reset the count; clean and terminal-only
runs delete exactly as today (S4 preserved). `resume_stats` applies the
same one rule so the resume notice and the event cannot disagree.
