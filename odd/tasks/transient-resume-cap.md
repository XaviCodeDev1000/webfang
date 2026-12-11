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

L4 — RED observed (commit 1): fourth resume dialled the seed a 16th time
(sitemap shape first; corrected to the scrape shape after measuring that
`--use-sitemap` resolves to Resume-only persistence at HEAD — the engine
checkpoint never engages there, a pre-existing gap outside this slice).
GREEN (scrape shape, through the binary): cumulative seed dials
8/16/24/28 — the engine ladder stops at the bound; the remaining 4 per run
are the CLI's pre-crawl scrape, outside checkpoint governance. Checkpoint
after run 3 carries `{url: 3}` and the URL in `settled`;
`completed_fully` now also requires an empty transient map, so a run with
transient history keeps its checkpoint (Write) instead of deleting it —
clean and terminal-only runs still delete exactly as today. Suites:
binary cap test 1/1, checkpoint lib 59/59, crawl_task 43/43, engine
148/148, checkpoint+identity integration 67/67. Golden regenerated.
Local gate: PASS=50 FAIL=1 SKIP=2 — the sole failing step is
nextest-integration, and only on fail-if-flaky spawn-latency timeouts
(180s TRY1 under machine load 7–19 from concurrent user workloads; every
affected test passes on retry inside the same run and solo in ≤1.5s; the
first gate run of this slice passed that step outright). Recorded as-is;
CI judges finally. Risk: item 1 — persisted format gains
a field (serde-default, version stays 2; older payloads load empty and
re-drive more, never less) and resume semantics change for transient
failures (the issue's declared outcome). Native assess over the committed
range: **high** / `review_due=true` (`high_risk`, process_boundary on
`crawl_scheduler.rs`) — lifecycle not entered and no consent requested,
per the owner's batch order (deferred to the merge moment, as #3312).
PR opened unmerged.

L5 — Reliability-lens review of this slice (first lifecycle attempt,
lineage since abandoned: resilience dispatch stuck
`lens_already_in_progress` after the aborted capture) raised one
verified CRITICAL: `transient_attempts` entries were never cleared on
success, on settle, or at cap-restore, so `has_transient_attempts`
stayed true forever and `completed_fully` could never hold after any
transient failure — the checkpoint would survive a completed crawl.
Fixed in this slice: `record_settled` clears the count,
`clear_transient_attempt` runs on the success arm of
`record_completion` and for attempt-capped URLs at restore. RED first
(`transient_then_settled_clears_the_count` failed), then GREEN (both
new scheduler tests pass; `transient_resume_cap_test` 24/24; inventory
drift clean). The same lens's BLOCKER claim (bincode positional
format) was checked and is wrong: the payload is `[CRC32][JSON]`
(Debug `serde_json::to_string`), and the new field is
`serde(default)`, so version 2 payloads from older runs load with an
empty map. Recorded here so the re-review does not re-litigate it.

L6 — Native review lifecycle (two attempts, both blocked by relay
dispatch stalls, recovered by maintainer-authorized abandons):
attempt 1 (risk+resilience+reliability) captured risk+reliability,
resilience dispatch stuck `lens_already_in_progress` permanently;
its verified CRITICAL (transient counts never cleared) was fixed in
commit `e6e69ec3`. Attempt 2 (reliability, successor lineage)
corroborated two CRITICALs via refuter — exact dial-count coupling in
the e2e and the hardcoded bound — corrected in commit `45e40985`
(relative-increment e2e assertions; `max_transient_attempts` exposed
on `CrawlerConfig` with builder, default 3; 135 changed lines within
the 199 correction budget; file-size ratchet held by splitting
`matches_include`/`matches_exclude` into `crawler_config/matching.rs`).
Attempt 3 (reliability, fresh lineage after abandoning the successor
whose first capture was inadmissible and whose dispatch then stuck):
capture completed and closed **escalated** (`unknown_causality` on
R3-001: the `MAX_TRANSIENT_ATTEMPTS` constant and the config default
are now two stated sources for the same bound, enforcement uses the
config). Escalation is terminal and informational — no receipt, no
correction opened. Recorded as maintainer-actionable follow-up
(single-source the default), not as a blocker for batch merge.
Closed post-escalation in L7 (maintainer decision): grep showed the
constant had zero runtime/test uses — a leftover of the config fix
itself — so it was deleted and the default single-sourced.
Delivery stays under ordinary repository policy; PR remains open
unmerged. Reviewer model note: `inkling-2-small` streams died without
`finish_reason` (attempt 1 of #3392); captures here ran on
`nvidia/nemotron-3-ultra-550b-a55b` per owner config.

L7 — Escalation follow-up closed by grep + single-sourcing (owner
review 2026-12-09): `MAX_TRANSIENT_ATTEMPTS` had no runtime or test
use left (definition + two doc references only; enforcement reads
`CrawlerConfig::max_transient_attempts`). It was a leftover of the
R3-002 correction, not a live second source. Deleted from
`application/crawler/checkpoint.rs`; the one definition now lives in
the domain as `DEFAULT_MAX_TRANSIENT_ATTEMPTS` and both
`CrawlerConfig::new` and the builder derive their default from it, so
drift between a stated bound and the enforced bound is
unrepresentable. Verified: `cargo check`, clippy `-D warnings`,
rustdoc `-D warnings`, file-size ratchet (805 <= 808 baseline),
crawler_config + checkpoint + scheduler tests (86) and the binary
e2e (24) all green.

L8 — Fresh native review on the corrected tree (v4, lineage
`review-c12a6e11a903d022`, reliability lens): capture completed,
refuter **refuted** the sole CRITICAL (R3-008, relative increments —
intentional anti-coupling design from the earlier corroborated fix),
all other findings informational; final state **approved**, exact
acknowledgement burned the authority (consumed revision
`74d90caa...`). This supersedes the L6 escalation, whose sole
escalated finding (dual-source bound) L7 removed. CI note: the
Repo-guards job flagged the intra-crate lint golden set
(`real_tree_sites.txt`) stale after the matching.rs split and the
constant move; refreshed with
`scripts/refresh_real_tree_golden.sh` and committed with this entry
(real_tree test 2/2 green).

L9 — CI unblock (owner-reported red on #3384/#3385): upstream yanked
serde 1.0.229, so `check_advisory_policy.sh` failed `-D warnings` on
both locks (workspace + fuzz) — time-based advisory drift, identical
on main's base. Bumped serde/serde_core/serde_derive to 1.0.230 in
both lockfiles (commit `06eb373cb`, cherry-picked from the #3385
branch where it was verified: advisory policy green).

L10 — Owner-authorized review of the pre-merge note + six fixes in this
PR (2026-12-10): the note's verdict (merge, medium) could not stand —
native assess said high and a note never lowers the tier — and it missed
six gaps, all closed here: (1) orphan transient counts for URLs absent
from `visited` (or already settled) could never resolve, pinning
`has_transient_attempts` forever, so the checkpoint survived a completed
crawl — prune at restore, reported as `pruned` on the resume-decision
event; RED observed, then GREEN. (2) `ResumeStats` gained a `capped`
count: a capped URL was skipped but appeared in no figure, so the CLI
line described a different decision than the scheduler took; the notice
now reads settled/capped/re-driving/queued and the crash-resume parser
reads four numbers (snapshot regenerated after diff inspection). (3)
`DEFAULT_MAX_TRANSIENT_ATTEMPTS` landed between `default_concurrency`'s
doc and the fn, so the pub const documented itself as concurrency —
reordered, net zero (file on its 808 baseline). (4)
`max_transient_attempts(1)` pin test: a single failure settles at restore
at bound 1; the default-literal mutation fails it. (5) The binary cap
test no longer requires equal dial increments between driving runs; the
post-bound run must dial fewer than every driving run (unreachable-bound
mutation verified red). (6) PR body rewritten: the deleted
`MAX_TRANSIENT_ATTEMPTS` name and the 12 omitted files (config surface,
both lockfiles, inventory, this record) now appear. Verification on the
final tree: fmt clean, clippy `-D warnings` clean, rustdoc `-D warnings`
clean, lib 3378/3378, resume_message 26/26 (+ crash fixture green under
`crash-injection`), transient cap target 24/24, intra-crate lint green,
file-size ratchet holds, local gate `code` lane PASS=51 FAIL=0 SKIP=2.
Risk: item 1 stands. The L8 approval does not cover these commits; the
new range needs a fresh assess before merge.

L11 — Fresh RDD assess over the L10 range (owner-authorized 2026-12-10,
lineage `review-410a36e8e8b0e8d1`, base `c51d85674`, 10 paths / 267
lines): risk **high** / `review_due=true` (`process_boundary` on
`resume_message_test.rs`); owner granted consent for this candidate.
Lenses risk, readability, reliability launched in one concurrent group.
risk captured (no findings); reliability captured (1 WARNING — the
e2e relaxation no longer pins equal dial increments between driving
runs — plus 2 SUGGESTIONs: `pruned` event field unasserted, and no
integration coverage of a `capped > 0` notice line). readability's
first capture returned inadmissible prose and its redispatch stuck at
`lens_already_in_progress`: two relaunches refused by the host relay,
a `--withdraw=true` no-op (nothing declared), then an explicit
unachievable declaration (`relay_transport_bound_exceeded`) so the
transaction could terminate honestly. Final STATUS: `stop` /
`unachievable_lens_slot` — terminal, no receipt, no approval, no
correction. Same dispatch-stall shape as L6. The code verdicts that
did land (risk clean; reliability's WARNING is the deliberate
anti-coupling trade recorded in L10) are not blockers: merge proceeds
under ordinary repository policy unless the owner orders a fresh
lineage.

L12 — Owner-ordered close-out (2026-12-10): merge `origin/main`
(v12.0.0 line, 12 commits past the base), fix every review finding,
then a fresh lineage at reduced scope. Merge: exactly one content
conflict, the generated `real_tree_sites.txt` golden (regenerated by
script); both lockfiles auto-merged (serde 1.0.230 on both sides). The
auto-merge grew `crawler_config.rs` 808→809 past its ratchet baseline
(main's #3427 comment rewrite), so the inline `mod tests` moved to
`crawler_config/tests.rs` — the file drops to 432 lines and leaves the
baseline entirely (gate-consolidated). Findings fixed: reliability
R3-002 (the prune test now asserts `pruned=1` on the resume-decision
event via `LogBuffer`), R3-003 (the binary cap test's first post-bound
run now runs unquiet and asserts its notice line names `1 capped`;
measured en route: a later resume carries no checkpoint line because
the clean close deleted it — S4 working as designed), R3-001 (doc now
cites `wiremock_retry_tests.rs` as the owner of per-run ladder
consistency; the trade stands). Readability's SUGGESTION applied
(`counts` → `resolvable_counts`). Readability's two BLOCKERs and its
truncation WARNING are false — `capped` is defined in both restore
paths, `capped_count` at restore, and the const doc is complete
(verified by line); no code changed for them. Post-merge: check +
focal suites + binary targets green; unreachable-bound mutation still
red on the merged tree. Fresh lineage next, scope reduced to the
post-merge delta.

L13 — Fresh lineage at reduced scope (owner-ordered, 2026-12-10,
`review-23074266de98d661`, base = merge commit, 5 paths / 86 lines —
the findings-fixes delta only): risk and reliability captured clean
(no findings). readability: first capture inadmissible prose (this
time with no findings in it — the reviewer read the delta correctly
and still did not emit the schema), redispatch stuck at
`lens_already_in_progress`; declared unachievable
(`relay_transport_bound_exceeded`), STATUS `stop` /
`unachievable_lens_slot`. Second lineage, second scope, same host
defect: the readability reviewer agent on this host cannot produce an
admissible artifact. No receipt for this delta either; merge remains
under ordinary repository policy (gate GREEN on the final tree).

L14 — Second main integration (2026-12-11): merge `origin/main`
(`2fa455980`, 8 commits: #3400, #3381, #3385, #3394, #3386, #3388,
#3395, #3452) onto `3de69c595`. Exactly one content conflict, the
generated `real_tree_sites.txt` golden (line shifts plus main's new
`backup_failed_bytes` / `clear_backup_failed` sites); regenerated by
`scripts/refresh_real_tree_golden.sh` in this commit. `checkpoint.rs`
and `domain/site/mod.rs` auto-merged and were verified diff-by-diff
against both parents: main's pre-migration backup refusal (#3386), the
dial-count doc/test (#3381) and the `transient_attempts` map, the
exported `DEFAULT_MAX_TRANSIENT_ATTEMPTS`, and the single-source bound
all survive. Test-name diff vs `origin/main`: 0 lost; 29 new (this
PR's 6 tests plus the 23 shared-harness tests namespaced under the new
binary target). Local verification: `cargo check`, clippy
`-D warnings`, `cargo fmt --check`, the seam test, the transient unit
tests, and the real_tree golden test all pass; PR CI still needs a
fresh read after push.

L15 — CI Repo guards unblock (2026-12-11): regenerated
`docs/test-inventory.json` with `python3 scripts/ci_test_inventory.py`;
exactly one entry changed (`transient_resume_cap_test.rs`:
`snapshot_usage` true → false). Drift gate
(`bash scripts/check_test_inventory.sh`) passes.

L16 — Merge of `origin/main` (`eac6e7516`, #3387) into this branch:
conflict in `checkpoint.rs` (read-path extraction vs main's inline
functions, now calling `backup_policy::`) resolved keeping the
`read_path` module with call sites updated to `backup_policy::`;
golden and test inventory regenerated; duplication 8187 ≤ 8212.

L17 — CI formatting fix (2026-12-11): `cargo fmt --all` wrapped the `backup_policy::preserve_abandoned_bytes` call in `checkpoint/read_path.rs` multi-line (the `resume::` → `backup_policy::` rename pushed it past width); no other file changed. Verified: `cargo fmt --all -- --check` passes, `cargo check -p webfang_core --tests` passes, duplication 8187 ≤ 8212.

L18 — CI Repo guards unblock (2026-12-11): regenerated
`tools/intra-crate-lint/tests/fixtures/real_tree_sites.txt` with
`scripts/refresh_real_tree_golden.sh` after the fmt shift moved two
`checkpoint/read_path.rs` sites (86→90, 112→116); `real_tree` test
passes 2/2 and `cargo check -p webfang_core --tests` passes.
