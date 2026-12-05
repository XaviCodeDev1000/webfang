# #3163 — Crawler robustness: loud failures for panic, worker loss and checkpoint writes

Lane `T13` (backlog stub in `odd/tasks/remediation-plan.md`), branch `fix/t13-crawler-robustness`,
PR #3188. Five silent failure paths closed; the native review `review-f6803e8a8f18b4a6` escalated
seven findings, adjudicated in the Log. This record was reconstructed after the fact on 2026-12-04
(Log L8): the work predates it, so every entry names its evidence instead of a memory of events.

## Specs

All strings quoted verbatim from issue #3163 ("fix(crawler): crawler robustness — silent panic,
worker and checkpoint failure paths (T13)", label `status:approved`). The issue's own evidence
anchor: "Every claim below was measured on `b68e67f3` (`origin/main`). Each is marked observed;
nothing here is a hypothesis presented as a defect."

S1 — Finding 1 "A panicking collector worker discards every collected page (silent total
loss)". DoD item 1, first half: "A panicking collector worker must not report an empty
successful run".
S2 — Finding 2 "A panicking crawl worker drops its URL without naming it". DoD item 1, second
half: "a panicking crawl worker must surface its url". Issue constraint: the url "exists only on
the `Ok` arm, and no `record_settled` runs, so the operator cannot tell **which page vanished**
and a resume cannot target it."
S3 — Finding 3 "A checkpoint write failure mid-batch is swallowed". DoD item 2: "a mid-batch
checkpoint write failure is either propagated or explicitly declared non-fatal *and observable*,
and the `write_all`/`sync_all` failure path removes its orphan `.tmp`. Test both arms." Issue gap
quote: "a failure in `write_all`/`sync_all` returns early **without** removing the `.tmp`,
leaving an orphan; only the rename arm cleans up."
S4 — Finding 4 "Three lock-poisoning violations of the `AGENTS.md` rule". DoD item 3: "all three
sites recover with `PoisonError::into_inner()`; the `#[allow(clippy::expect_used)]` disappears.
Test each poisoned path."
S5 — Finding 5 "Residual: a visited-only frontier blames autoscale". DoD item 4: "a visited-only
frontier does not enter the pause/autoscale path. Test it." The banned message verbatim: "crawl
paused: autoscale held the crawl at Critical …".
S6 — DoD item 5: "**Core behaviour unchanged**: the "already correct" list keeps its tests green;
no existing behaviour the request did not name may regress." That list: stall detection,
pause/watchdog, bounded channels, no guard held across `.await`, no `span.enter()` across await,
typed `PartialRun`, end-of-run drain.
S7 — DoD item 6: "**Constraints held**: bounded channels; no `Mutex`/`RwLock` across an
`.await`; `.instrument(span)` on futures, never a `span.enter()` guard across an await;
`PoisonError::into_inner()` for poisoning."
S8 — Declared risks, verbatim: "`Risk: item 3 (contracts others consume)` — the run's
error/outcome reporting and the on-disk checkpoint discipline." / "`Risk: item 4 (concurrency)` —
panic and poison paths inside the worker pool."
S9 — Out of scope, verbatim: "`cli/`, `webfang_mcp/`, `application/http_client/`,
`domain/ssrf_guard/`, and `infrastructure/downloader/` in general (only `obscura*` belongs to
this lane). A mission needing one of those writes `BLOQUEO-B.md` in the plan worktree and stops."

## Tasks

Routes were not recorded when the work ran; the commit each task landed in is the evidence.

| ID | S# | Route | Commit |
| --- | --- | --- | --- |
| T1 | S1 | fix(crawler): `ResultsCollector::collect` returns `Result`, naming the worker and what it lost | `f7948eec`, refined `ad52b12e`, `9d599de7` |
| T2 | S2 | fix(crawler): dispatch ledger take-once, registration on both join arms | `f7948eec` |
| T3 | S3 | fix(crawler): `checkpoint/write.rs` owns the atomic write, `CheckpointAction::WriteFailed` observed and counted | `f7948eec` |
| T4 | S4 | fix(crawler): poison recovery at every crawler lock site | `f7948eec` |
| T5 | S5 | fix(crawler): drain the visited-only frontier instead of pausing | `f7948eec` |
| T6 | S6,S7 | chore(crawler): document the invariants the native review escalated | `5e4ffc21` |
| T7 | S6 | fix(crawler): align collector tally, close event and drain order with reality | `9d599de7` |
| T8 | S6 | docs: this mission record + the refreshed PR #3188 body | this branch, L8 |

## Log

L1 — Issue #3163 opened (lane T13): the five ranked findings and the six-item definition of done
quoted in Specs, measured on `b68e67f3`. The slice commits are dated 2026-11-29..30 per the
#3178 record.

L2 — `f7948eec` "fix(crawler): fail loudly on lost pages, poisoned locks and checkpoint write
failures (#3163)": findings 1–5 implemented. `ResultsCollector::collect` returns `Result`; the
scheduler keeps a dispatch ledger keyed by tokio task id, taken on both join arms; the atomic
writer moves to `checkpoint/write.rs` and removes its orphan `.tmp` on every post-create arm;
`CheckpointAction::WriteFailed` is surfaced in the close verdict and counted in
`checkpoint_save_failures`; poisoned locks recover with `PoisonError::into_inner()`; the
visited-only frontier is drained. The intra-crate golden set is regenerated in the same commit.

L3 — The native review `review-f6803e8a8f18b4a6` ran on this candidate and escalated **seven**
findings (count per the PR #3188 body; the artifact itself was never re-read — see L8).
`5e4ffc21` documented the escalated invariants in code: the dispatch ledger with removal on both
join arms and panic-arm registration (`crawl_scheduler.rs`), the `counter` (hand-off) vs
`collected` (worker tally) distinction (`collector.rs`), the checkpoint save failure as
deliberately non-fatal but counted, with `Relaxed` as "a statistics counter, not a synchronization
point" (`engine/checkpoint.rs`), and the drain-before-decide order in the idle arm of
`wait_or_stop` (`engine/crawl_loop.rs`).

L4 — `ad52b12e` "fix(crawler): count the pages the collector worker lost, not the URLs handed
over (#3163)": the worker gained its own `collected` tally, so the panic message separates pages
actually lost from URLs accepted but never collected. Pinned by
`issue_3163_panicking_collector_quantifies_the_urls_it_lost` and
`issue_3163_collector_reports_worker_losses_not_hand_off`.

L5 — The review's checkable finding "collector-loss-counter-never-incremented" was routed to
mission `odd/tasks/3178-collector-loss-counter-disproof.md`; verdict **false in whole** — the
counter it names is base code seven months older than the slice, it is incremented, and the panic
path reports a non-zero two-dimensional count pinned by two tests. That record landed on `main`
via #3251. Its stated residuals: the pre-fix wording over-counted, and the tip form has a
one-page window by code order (unmeasured).

L6 — PR #3188 opened against `main` with the per-finding causality adjudication: two
introduced-and-fixed (the collector's misleading loss count; the drain paths bypassing ledger
registration), one dismissed (the `checkpoint_failures` ordering claim presumes concurrent saves
— `save_checkpoint` has exactly two call sites, both awaited on the engine task, so `Relaxed`
cannot under-report), one false as worded (wrapping does not lose the quantification;
`ScraperError` is a funnel), one by design (`WriteFailed` leaves the run `Ok` and visible in the
close verdict).

L7 — `9d599de7` "fix(crawler): align the collector tally, close event and drain order with
reality (#3163)", after the review round: a refused send no longer counts a URL the hand-off did
not accept; the session close event counts the close-time write failure; the `has_pending_work`
contract is documented and the idle arm of `wait_or_stop` `debug_assert`s the drain-before-decide
order; the `/dev/full` write-failure test (Linux-only) was replaced by a portable ENOTDIR
create-failure test; the file-size baseline and the intra-crate lint golden were refreshed.

L8 — 2026-12-04. Review of PR #3188 found four process gaps: the PR body was stale against the
branch head; this lane had no mission record; two of the seven review findings were unlabelled in
every in-tree record; and the facade showed no active lineage for `review-f6803e8a8f18b4a6` in
this workspace. The user's instruction, verbatim: "continua tu el trabajo pendiente corrige los
errors detectados y carga las skills apropiadas y si todo sale bien push". T8 is this record plus
the refreshed PR body. The unlabelled findings stay a declared gap: nothing in the tree names
them, and no labels are invented here.

L9 — 2026-12-04. The local gate's regression-naming advisory flagged two added
functions in `crawl_task_fetch_tests.rs`. `waf_context` was a helper carrying the
`waf_*` prefix the convention reserves for behavior tests; it is renamed
`ctx_with_waf_challenge`, out of the test namespace. `test_fetch_waf_error_bans_domain`
stays: it is a pre-existing name (its lineage reaches the #2856 file split) whose
moved lines resurfaced it as "added", and giving it an issue number would fabricate
traceability — the new #3163 regression already carries its own properly named test.
A fresh native review of the current tip runs before the next push (L10).

L10 — 2026-12-04. Fresh native review of the current tip, lineage
`review-3c3361637c35b4e1`, candidate = the committed slice against the merge-base
with `main` (`8582338b`, 27 files, +1289/−234). Verdict: **approved and
acknowledged** (authority burned, `gentle-ai.review-acknowledged/v1`); no finding
opened a correction. Lenses: risk, resilience, reliability (three reviewer runs).
The first attempt started against `origin/main`'s tip and was refused with
`lens_context_budget_exceeded` — that base pulls main's post-merge commits
(skills, MCP, runbooks) into the candidate; the merge-base is the PR's real diff.
Four advisory, non-blocking findings were returned and are relayed, not worked:
`R3-collector-worker-loss-count-window` (a statistics-count window, not a
regression), `R3-sink-inline-panic-seam` (the test's coupling to inline capture
deserves a comment), `R4-dispatch-ledger-leak-on-aborted-idle-arm` (a bounded
ledger entry on the early-return idle arm), and
`R4-poison-recovery-hides-state-loss` (recovery overwrites a mid-write poisoned
list, already the baseline's behaviour; the provider truncated this claim at 1024
UTF-8 bytes). None reopens this review; any of them is separate later work.