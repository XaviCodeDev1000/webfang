# T5 policy half — the decision and the binary-level proof

Branch `feat/t5-policy-half` · worktree `~/Projects/Rust/webfang-worktrees/feat-t5-policy-half`
· base **`fd9d4933`**, the head of PR **#3250** (T5 slice 1). Issue #3297, parent #3185.

**Do not publish this branch until #3250 is in `main`.** This repo admits no stacked pull requests
(`scripts/check-topology.sh` accepts only its own head→base pairs), so the PR opens after the merge,
against `main`, with `main` merged forward.

## What is already written on this base (measured, do not re-implement)

`git grep -n 'fn align_records' feat/3185-query-collapse-policy -- crates/` →
`infrastructure/export/record_store_alignment.rs:48`, called from `record_store.rs:353` inside
`load_under_lock`, with `PolicyAlignment { rekeyed, merged }` and `report_alignment_once`. The
identity condition of S3 is **already implemented**: older records are re-keyed in memory and
colliding variants merged (newer `updated_at` wins). `domain/url_validation/dedup_policy.rs` holds
`DedupQueryPolicy` and `dedup_key`.

A previous attempt wrote a parallel `application/record_identity.rs` doing the same thing on another
layer. That was discarded for the reason it deserved: a second implementation of an existing function.
Do not bring it back.

## Specs

S1 — Verbatim from #3297: "The default must stay `drop`, bit-for-bit."

S2 — Verbatim: "a **reasoned decision** on the query-collapse policy: either the default changes with
a migration/revalidation story for stored `canonical_key` values, or it stays and the cost of staying
is written down".

S3 — Verbatim: "the T4B identity condition: T5 changes URL identity, so stored `canonical_key` values
from older runs must be revalidated or migrated, or `T4B`'s `committed` set stops matching and pages
are re-driven silently on resume".

S4 — Verbatim: "the `!` only if the diff cannot avoid it — the owner said the marker is earned, not
assumed."

S5 — The owner's 2026-11-30 decision: "SLICE — full: visibility *and* policy".

## Tasks

- T1 · S1,S2 · writer · write the **reason the default stays** and the **enumerated cost of staying**
  into the module doc that owns the policy (`domain/url_validation/dedup_policy.rs`), naming the real
  surfaces: `--dedup-query-policy` and the collapse counter #3250 added. This text does not exist in
  #3250 and is the missing half of S2.
- T2 · S3 · writer · prove the existing `align_records` path is enough: no new mechanism
- T3 · S1,S3 · writer · binary-level tests over a real `--state-dir` checkpoint (a shape #3250 does
  not have: its `query_collapse_test.rs` is entirely in-process). Three rows: the default resume set is
  byte-identical; a stored key of foreign identity is resolved instead of re-driving pages; a policy
  mismatch cannot silently re-drive pages.
- T4 · S4 · writer · gates, and a verdict on whether the `!` is earned

## Constraints

- Reuse `align_records`. Never re-implement it, never call it twice per load.
- `docs/test-inventory.json` is a gate-read artefact (`scripts/check_test_inventory.sh`, run by both
  `ci.yml` and `scripts/ci_fast_gate.sh`); a new test target drifts it. You are explicitly authorised
  to regenerate **that one file** by running the script — nothing else under `docs/`.
- Never edit `scripts/quality-baselines.json`. Never trim a comment to land on a line count.
- Do not touch `.github/` or `CHANGELOG.md`. No production `.unwrap()`. Never rebase, never commit.

## Log

**L1** — Owner instruction, 2026-12-04, translated to English: "Let's finish everything that is
pending; remember to delegate ODD, reviews and official documentation." Original in the transcript.

**L2** — Owner correction, 2026-12-04, verbatim: "t5 slice 1 esta en la pr #3250". Measured
consequence: `#3250` is 62 files, +3030/−1476, 11 commits, and it rewrites three of the four files a
first attempt was editing. That attempt was stopped; its patch is at `/tmp/t5-policy-wip.patch` and its
untracked files remain in `feat-t5-query-policy` (base `99471ded`). Salvageable: the T1 decision text
(≈28 lines, must be re-authored to name the new surfaces) and the binary-test shape (≈60%). Discarded:
the parallel identity mechanism.

**L3** — `fd9d4933` is 8 commits behind `origin/main` at the time of writing. Merge `main` forward
before opening the PR, never rebase.

**L4** — Writer pass on `feat/t5-policy-half`, measured with the built binary over a real
`--state-dir` (see `tests/resume_identity_binary_test.rs`). Three facts the mission text assumed
wrongly or did not name:

1. The collapse counter #3250 added is `UrlQueue::query_duplicates_rejected()`, emitted as the
   `query_duplicates_rejected` field of the `crawl completed` summary. The T1 text names it.
2. "The paginated remainder is never fetched" holds on the **crawl frontier** path only
   (`UrlQueue::push_prioritized` rejects the variant before the request). A run handed a **list of
   seeds** (`--use-sitemap`) still requests every variant — measured: 2 requests for
   `/list?page=1` + `/list?page=2` — and the collapse then happens silently at the record key, with
   no counter at all. The T1 cost text says exactly this.
3. The S3 identity condition is met by `align_records`, and it is **conditional on the envelope
telling the truth about its own keys**: a checkpoint whose `dedup_query_policy` contradicts its keys
is the one case no read repairs (it re-drives and leaves the stale alias behind). Pinned as the
control row of the new test file; the writer never produces such a file, and a pre-slice file (no
field) is sound because `drop` is the only rule that ever wrote one.
