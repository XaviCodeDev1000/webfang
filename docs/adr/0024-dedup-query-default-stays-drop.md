# ADR-0024 — The dedup query default stays `drop`

Status: **Accepted**

Decision source: issue `#3297` (S1/S2), recorded in the module doc of
`crates/webfang_core/src/domain/url_validation/dedup_policy.rs` until
2026-12-08; moved here (#3393) so the module doc states the contract
and the living decisions hold the reasoning. Enforced by
`DedupQueryPolicy` (`domain/url_validation/dedup_policy.rs`):
[`DedupQueryPolicy::Drop`](../../crates/webfang_core/src/domain/url_validation/dedup_policy.rs)
is the `#[default]` variant.

## Decision

`DedupQueryPolicy::Drop` is frozen as the default bit-for-bit, and that is a
decision with a reason, not an omission. The dedup key is the PRIMARY KEY of
every record in the `RecordStore` envelope, so it is also the definition of
what `--resume` means by "already done". Redefining it does not re-label an
existing checkpoint; it silently redefines the question the resume gate
asks. The stored keys were produced by the old rule, the gate computes the
new one, the lookups miss, and pages that were already committed are
fetched, exported and counted again — with a successful exit code and no
signal. A checkpoint proves which rule wrote it only through the
`dedup_query_policy` field of the v2 envelope, and older files carry no such
proof at all, so the honest position is: never move the rule underneath
bytes that already exist. `DedupQueryPolicy::Keep` stays the opt-in, and a
store records the policy that produced its keys so a run under the other
one is re-keyed on load instead of re-driving.

Rejected alternative: changing the shipped default to `keep`. That would
make the resume gate silently re-drive every page committed under `drop`,
with a successful exit code — the failure this decision exists to prevent.

## What staying on `drop` costs

S2 asks for the cost as well as the reason, because the operator pays it:

- `/list?page=1`, `/list?page=2`, … are ONE document. The path is the
  identity; the query only selects a slice of it.
- The paginated remainder is never exported and never counted as a page.
  Whichever variant is written first owns the key; every later variant is
  the same document, so it produces no second record, no second output
  file and no second line in the export.
- The loss is visible but not recoverable. On the crawl path the frontier
  rejects a query-bearing duplicate before the request, and each rejection
  increments `UrlQueue::query_duplicates_rejected` — emitted as
  `query_duplicates_rejected` by the `crawl completed` summary — and logs
  the dropped URL next to the key that survived. It is a VOLUME metric
  (the same variant seen twice counts twice), so it reports how much
  collapse happened, never how many pages were lost, and nothing
  re-enqueues the dropped variant. A path handed a list of seeds can
  still request each variant — the source decides what it offers — and
  the collapse then happens at the record key instead: one document,
  silently, with no counter at all.
- Reaching those pages is the operator's job: pass the paginated URLs as
  explicit seeds, or run with `--dedup-query-policy keep`.
