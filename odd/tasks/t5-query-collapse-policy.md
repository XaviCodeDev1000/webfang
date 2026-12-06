# T5 — report query collapse and make the dedup query policy real (#3185)

Issue #3185 (`status:approved`, `type:feature`). Branch `feat/3185-query-collapse-policy` from `main@ca46d96a`.

## Specs

**S1** (issue, verbatim): "A crawl whose frontier holds `/list?page=1` and `/list?page=2` reports the collapse as a structured field, not a `debug!` line. State the count and the URL that survived, so an operator can tell 'one page fetched' from 'one page fetched and one dropped'."

**S2** (issue, verbatim): "One policy value, read once, honoured by all three callers. Not a per-caller copy: a caller that keeps its own `All` is the defect this slice removes."

**S3** (issue, verbatim): "With no option set, `canonical_key` produces the same bytes as today. Pinned by a test that would fail if the default shifted."

**S4** (issue, verbatim): "T4B's `committed` set is built from stored `canonical_key` values. If the operator switches the policy on, keys written by earlier runs stop matching and every resumed run re-drives pages it already has. The slice must carry a migration or revalidation story, chosen and justified: revalidate the stored keys under the new policy when the state is loaded, or version the identity so an old key is recognisably old, or refuse to resume across an identity change, with a clear message and exit code." Plus: "A silent re-drive is not an acceptable outcome."

**S5** (`!` rule, issue verbatim): "If S3 holds and the policy is opt-in, the CLI surface is additive and `!` is not earned; if the diff cannot keep the default bit-for-bit, it is. Resolve it from the diff, in the PR title."

## S4 decision — version the identity (already published on the issue)

https://github.com/XaviCodeDev1000/webfang/issues/3185#issuecomment-7288033308

Revalidation is impossible rather than merely awkward: the current policy discards the query BEFORE the key is written, so `/list?page=1` and `/list?page=2` both stored `https://host/list`, and recomputing a key from a stored key returns the stored key. Refusing to resume blocks the operator's own opt-in and has no exit code to land on (an unsupported store is exit 74 today). Versioning the identity is the one story the existing envelope already supports: `StoreFile { version, domain_key, created_at, updated_at, records }` with `CURRENT_VERSION = 2`, where `load_under_lock` already refuses unknown versions and upgrades v1 backup-first.

What the decision therefore requires:

1. The policy that produced the stored keys is recorded with them, so an old key is **recognisably old** instead of indistinguishable from a fresh one.
2. A resumed run whose stored policy differs from the active one reports it as a structured event naming both policies and the number of stored records that can no longer match, BEFORE it drives anything.
3. Nothing about the default path changes: with the policy unset the recorded value is the current one and file bytes and keys stay byte-identical (S3).
4. No new exit code.

## Measured baseline (verified, do not re-derive)

- `application::resume::canonical_key(url: &str) -> String` hardcodes `NormalizeConfig { strip_www: true, query_policy: RemoveQueryParameters::All }`; same literal in `infrastructure::crawler::url_queue::UrlQueue::push_prioritized` and `application::deduplicator::UrlDeduplicator::try_insert`.
- Neither `UrlQueue::new()` nor `UrlDeduplicator::new()` takes any argument, and no caller of either holds a `NormalizeConfig`. Production construction: `application/container.rs::build_url_queue`, `Container::new`, and `application/crawler/crawl_scheduler.rs::CrawlScheduler::new` (which builds its own).
- `Container::new(_crawler_config: CrawlerConfig, scraper_config: ScraperConfig)` already receives the crawler config and does not use it: that is the natural owner of the one policy value.
- The resumed committed set is `resume::filter_committed` → `is_committed_proven(url, &records)` → `records.get(&canonical_key(url))`; a miss is silently re-driven.
- The default is pinned today by `application/resume.rs::canonical_key_unifies_www_and_strips_queries` (exact equality) and `domain/url_validation.rs::normalize_url_strips_query_for_dedup`.

## Tasks

- T1 · S1,S3,S4 · RED: the collapse field on a two-URL frontier, the byte-identical default pin, and the S4 detection case · commit
- T2 · S1-S4 · GREEN: one policy value threaded from the container, all three callers on it, the structured event · commit
- T3 · S5 · inventory + golden + gates + PR (no enqueue) · commit

## Log

- L1 — Owner assignment (verbatim): "Siguiente: T5, issue #3185, el slice COMPLETO (visibilidad + politica), decision del dueño." And: "Container::new(_crawler_config) recibe el CrawlerConfig con guion bajo, ese es el dueño natural de la politica y hoy nadie lo usa."
- L2 — S4 decision published on the issue before any code, as the issue demands.
