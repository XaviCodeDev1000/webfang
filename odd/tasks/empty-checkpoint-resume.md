# Dedicated empty-checkpoint resume test (#3392)

Branch: `test/empty-checkpoint-resume` · Delivery: one PR, left OPEN
unmerged (owner order 2026-12-08: batch merge at the end). NOTE: this
issue was created by the agent under that order and carries no
`status:approved` label by design (never self-approve) — the PR metadata
gate stays red until the maintainer labels it. Native review
completed: approved (reliability lens), acknowledgement burned
2026-12-08; findings R3-001..004 informational/non-blocking. ·
Test runner: `cargo nextest run -p webfang_core --test empty_checkpoint_resume_binary_test`.

## Specs

S1 — Verbatim issue summary: "Measured during triage: concurrent-access
and corrupt-JSON resume coverage already exists
(`record_store_transaction_test.rs`, `resume_mode_tests.rs`) — do not
duplicate. The one missing shape is an EMPTY checkpoint (present file,
no records/visited) resumed by the binary: it must behave as a fresh
crawl, not as a resume of nothing."

S2 — Acceptance, verbatim: "A dedicated test drives the binary against
an empty checkpoint file and asserts fresh-crawl behaviour (seed fetched,
no skip, no error). No duplication of the existing corrupt/concurrent
shapes."

No production change. Checkpoint shape tested: `CrawlCheckpoint::new()`
saved through `BincodeCheckpoint` to `CheckpointPath::file_for_seed`, i.e.
a PRESENT, VALID, EMPTY checkpoint file with no `visited`, `settled`,
`queued`, `pages_crawled`; `RecordStore` state file absent. Binary path:
real `webfang_path`; `BehavioralTest::state_dir_cmd`; `--resume`;
temporary `--state-dir`; plain scrape (NOT `--use-sitemap`; NOT
`--no-checkpoint`); `wiremock` seed `/`; temp output; `--delay-ms 0`;
`--quiet`. No `status:approved`, `CHANGELOG`, docs outside `odd/`, or
production edits.

## Tasks

- T1 Measure — `session_tests::begin_resumes_matching_checkpoint` already
  saves `CrawlCheckpoint::new()` and checks session `resumed`, but does
  not drive real binary, fetch seed, check no skip/no error, or produce
  output. `session_tests::corrupt_checkpoint_file_starts_fresh_and_
  resscrapes` covers corrupt, not valid empty. `record_store_transaction_
  test` + `resume_mode_tests` cover concurrent/corrupt RecordStore, not
  this. `query_collapse` etc are unrelated. `session_tests` uses
  `PersistenceMode::Checkpoint`, not CLI `Full`; `resume_mode` uses v1
  StateStore. We use `CrawlCheckpoint`, NOT `RecordStore`, because
  `--resume` + checkpoint uses `PersistenceMode::Full` reading both;
  `--use-sitemap` would hit measured Resume-only gap.
- T2 Coverage — `empty_checkpoint_resume_binary_test`: assert checkpoint
  file exists; `BincodeCheckpoint::load == Some(CrawlCheckpoint::new())`;
  real binary succeeds; seed `/` request count >0; output `.md` exists.
  Do not assert checkpoint remains readable after run.
- T3 Close — generated inventory; fmt; focused test; clippy; full local
  gate; PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Measured at HEAD `055edb971`, alive. Code evidence:
`application/crawler/checkpoint.rs::CrawlCheckpoint` fields `visited`,
`settled`, `queued`, `pages_crawled`, `banned_domains`, `version`;
`CrawlCheckpoint::new`; `BincodeCheckpoint` `[CRC32][JSON]`;
`CheckpointPath::file_for_seed`; `session::begin` resume matching;
`PersistenceMode::Full`; `close::delete_checkpoint_file`. Corrupt =
separate `Corrupt`, discard-fresh behavior exists in `session_tests`
(for `CrawlCheckpoint`) and corrupt RecordStore coverage exists, not
duplicated. Concurrent access covered in `record_store_transaction_test`,
not `CrawlCheckpoint`, but not this slice.

L3 — Test construction evidence from code: `Url::parse(seed).to_string()`
normalizes seed; checkpoint `seed_hash` uses normalized `seed`;
`state_dir_cmd` passes `t.server.uri()`; checkpoint path created under
temp `state_dir`. `CrawlCheckpoint::new()` is empty but valid, not an
EMPTY BYTE FILE (which would be corrupt). We test empty records/visited,
not zero-length bytes. We test persisted output + process success + request
log, not merely absence of skip text. We first added an extra checkpoint
readable-after-run assertion; it failed because `delete_checkpoint_file`
removes checkpoint after fully completed crawl. It was unrelated to the
issue and removed, not product-fixed. After correction test GREEN.

L4 — Mutation/condition checks: test would fail if `save` removed
(precondition `Some(CrawlCheckpoint::new())` not loaded); if checkpoint
were missing it would not satisfy `checkpoint_file.is_file`; if resume
skipped seed `seed_requests == 0`; if run errored `run` would fail; if
no output `find_files("md")` would fail. We observed actual RED only on
unrelated checkpoint-after-success assertion, then observed GREEN on
correct issue shape; no product RED/GREEN claimed.

L5 — Six-node diagnostic: (1) real binary request log + output +
persisted checkpoint precondition + exit status; (2) wiremock + temp;
(3) semantic fresh-crawl invariants; (4) no production change; (5) simple
fixture; (6) no real network, no sleeps, per-test temp, absolute
determinism. No snapshot output assertions because no output shape is
claimed. `cargo check`, fmt, inventory, focused test, clippy observed;
full gate GREEN (see L6).

Risk: item 6 — test-only change; no test would catch regression in what
changes (new test itself), no production behavior change.

L6 — Full local gate GREEN: `bash scripts/ci_fast_gate.sh`
PASS=50 FAIL=0 SKIP=3 (code lane). Skipped, not run: pinned lint
(changed scope); rustdoc; windows platform cross-target type-check.
Coverage report read from `/tmp/opencode/gate3392.log`; local gate is
not full CI. Re-run observed: `cargo fmt --all -- --check` exit 0,
`scripts/check_test_inventory.sh` exit 0. Focused test + clippy +
`cargo check` were green before the gate.

L7 — Native assess over committed range (base `055edb971`,
committed-only, commit `69632e02`): **high** / `review_due=true`
(`high_risk`, shell_process on
`crates/webfang_core/tests/empty_checkpoint_resume_binary_test.rs` —
test drives the real binary). Lifecycle not entered and no consent
requested, per the owner's batch order (deferred to the merge moment,
as with #3312/#3314/#3323/#3335/#3389/#3388/#3390/#3391).
Risk: item 6 — test-only. PR opened unmerged.

L8 — Native review lifecycle completed after transport recovery. First
attempt (model `thinkingmachines/inkling-2-small`): provider stream
ended without `finish_reason`; the aborted foreground Task left the
Go relay dispatch "in progress" (`lens_already_in_progress` persisted
across server restart and across declare/withdraw). Recovery used the
documented maintainer path: lineage `review-541e4cfa0ef092ab`
abandoned (`operator_disposition`, audit record committed, discarded
work empty) with explicit maintainer authorization, then a fresh
START on the same target with fresh consent. With the reviewer model
switched per owner config to `nvidia/nemotron-3-ultra-550b-a55b`, the
`review-reliability` capture completed on the first launch: state
**approved**, findings R3-001 (WARNING) and R3-002..004 (SUGGESTION)
all dispositioned informational/non-blocking by the final capture —
no correction opened. Exact acknowledgement burned the authority
(`gentle-ai.review-acknowledged/v1`, `authority: burned`, consumed
revision `51a6a371...`). Review is informational only; delivery stays
under ordinary repository policy.

L9 — Merge-queue trial-merge drift fix (2026-12-11): branch merged
`origin/main` (`eac6e7516`, #3387) with `--no-commit --no-ff` after a
local-only backup branch `backup/3399-premerge-2026-12-11` at
`2e9c7fbdf`; the merge was clean (no conflicts). Regenerated
`docs/test-inventory.json` with `python3 scripts/ci_test_inventory.py`
(230 files) — versus the auto-merged inventory exactly one entry
changed: `empty_checkpoint_resume_binary_test.rs` `snapshot_usage`
`true` → `false` (1 line); no entries added/removed versus the
auto-merged tree. `bash scripts/check_test_inventory.sh` passes.
Tree left uncommitted for the parent to commit/push.
