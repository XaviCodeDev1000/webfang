# Inventory: T5, T9, T18, T19 — titles without specs

Read-only inventory (2026-11-30) to decide whether each of the four remaining
unwritten tasks is a real slice, folds into another slice, or leaves the plan.
Evidence came from code survey (codedb/codegraph) plus merged history; the
explorer could not read the originating audit document
(`/home/xavi/Projects/Rust/plan-de-remidiacion-de-webfang.md`) because it lies
outside its sandbox, so the substance behind T18/T19 is reconstructed from the
plan line and the code, which this record says explicitly.

## T5 — query policy → SLICE (visibility half only)

- The policy hook already exists: `domain::url_validation::NormalizeConfig`
  with `RemoveQueryParameters` re-exported from `url_normalize`.
- Every caller hardcodes `All`: `application::resume::canonical_key`,
  `infrastructure::crawler::url_queue::UrlQueue::push_prioritized`,
  `application::deduplicator::UrlDeduplicator::try_insert`.
- The collapse is invisible: the only signal is
  `debug!("Duplicate URL in queue: {url}")`, below default log level, and no
  counter exists anywhere. The crawl summary reports only
  `total_pages`/`errors`.
- Gap: `/list?page=1` and `/list?page=2` collapse into one crawl unit and the
  operator is never told.
- Smallest demonstrable behaviour: the same crawl reports the collapse
  (`query_collapsed` or equivalent) while `canonical_key` stays bit-for-bit.
- The "optional policy" half (preserving the query in the dedup key) trips
  T4B's recorded condition: stored `canonical_key` values would stop matching.
  It is a separate decision, never bundled.
- No issue exists, open or closed.

## T9 — corruption policies → FOLD into T1B

- All four policies are implemented and pinned: unsupported version, corrupt
  envelope, corrupt records, torn tail (`recover_torn_tail`), plus checkpoint
  CRC. Durability primitives (`StoreFs` flush/fsync/rename + parent sync,
  unique tmp names, `.v1.bak`, fail-closed `filter_committed`) all merged.
- `crash_matrix_test.rs` already holds 13 rows plus the cancel-drain rows.
- The only live obligation is the crash-point gating adaptation, and the plan
  itself assigns it to "whichever of T1B/T9 merges second" — T1B's open PR
  #3180 already declares it covers all 18 `hit()` call sites.
- What nobody wrote down: the batch-vs-append-only go/no-go S14 asked for,
  after T8's single-read win merged (`95916678`, #3113) and `CommitSession`
  already batches. That belongs in a record, not a PR.
- A T9 PR that only re-verifies pinned behaviour would be a test-only PR over
  green behaviour.

## T18 — writes / secrets / proxy → FOLD into T17, or declare OUT

- proxy: deliberately closed and documented (`docs/src/data-flow.md` proxy
  posture, pinned by `proxy_posture_e2e_test.rs`, #2547); AI egress has its own
  explicit path (ADR-0021 chain). Re-landing proxy on the scraping path would
  reverse the SSRF rationale and needs maintainer-level reversal, not a
  remediation slice.
- secrets: redaction pinned (#3006, #1244, #1778), plus `WEBFANG_COOKIE` so a
  secret need not live in argv.
- writes: path sanitisation (#910) and tenant-scoped bounded outputs
  (`42920fd6`, #3058).
- The only residue is configuration the system failed to apply — including the
  `[[proxies]]` catalog loaded through the degrading loader — and that is
  exactly T17's open slice (#3129 / PR #3168).
- No issue of its own; the plan records three nouns and no finding.

## T19 — charset detection → SLICE (cheapest, and a real defect)

- Two decode sites, both `encoding_rs`: `domain::body_cap::read_body_capped`
  and `WreqDownloader::read_body_bounded` (via `wreq_body.rs`). Same logic,
  duplicated.
- Both parse the label with `split(';')` then `strip_prefix("charset=")` —
  case-sensitive, no tolerance for whitespace around `=`.
- Consequence: `Content-Type: text/html; Charset=Windows-1252` and
  `text/html; charset = windows-1252` both miss the match and decode as UTF-8,
  silently, producing mojibake with no diagnostic.
- Layer 2 asserts UTF-8 unconditionally (`OBSCURA_CONTENT_TYPE`) and reads its
  output with `from_utf8_lossy`.
- Smallest demonstrable behaviour: a `windows-1252` body served with
  `Charset=Windows-1252` decodes to the correct character end to end; twin RED
  test for the spaced form.
- Fix shape: one private `decode_by_content_type(&HeaderMap, &[u8])` used by
  both call sites. No new dependency, cap untouched, no flag.
- Explicitly out: the `<meta charset>` prescan. It inserts a stage between body
  read and HTML parse and needs its own decided slice.
- No issue exists, open or closed.

## Owner decision required

Ranked by cost: T19 slice, T5 slice (visibility half), T9 fold into T1B, T18
fold into T17 or OUT. None of the four has a linked issue, so none can open a
PR until the owner decides and an issue carries `status:approved`.

## Owner decisions (2026-11-30)

| Task | Decision | Issue |
|---|---|---|
| T19 | SLICE — fix the charset label parse | #3183 |
| T5 | SLICE — **full**: visibility *and* policy | #3185 |
| T9 | SLICE — own re-verification, not a fold into T1B | #3184 |
| T18 | FOLD into T17 (#3129 / PR #3168) | — |

Two of these override the inventory's recommendation, and the record says so
because the consequence is not cosmetic:

- **T5 full** carries the identity change, so it inherits T4B's recorded
  condition. #3185 S4 forces the implementer to choose and justify a migration
  or revalidation story before coding; a silent re-drive of pages on resume is
  the failure this slice must not produce. The default stays `drop`,
  bit-for-bit, and the `!` is earned only if the diff cannot keep it.
- **T9 as its own slice** means the deliverable is a verification record plus
  the batch-vs-append-only go/no-go, with a code change only where the
  verification finds a gap. Recorded explicitly in #3184 that a PR of tests
  over already-green behaviour would be the decoration this plan exists to
  remove.
