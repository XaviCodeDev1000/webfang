# T12 — per-origin politeness floor with opt-in crawl-delay spacing (#3138)

Lane B slice of the remediation plan. Branch `feat/t12-host-rate-limit`, issue #3138 (`status:approved`).
Owner-recorded design (2026-11-28) quoted verbatim below; it closes the dependency question and forbids
two tempting shortcuts.

## Specs

S1. The dependency question is closed: `governor 0.6.3` and `dashmap` are already workspace
dependencies and the keyed feature is already active. `Cargo.lock` resolves governor **with
dashmap 5.5.3**, making `DefaultKeyedStateStore = DashMapStateStore`. No manifest change.

S2. The existing token bucket does not serve per-host keys as-is:
`CrawlRateLimiter = GovernorLimiter<NotKeyed, InMemoryState, …>` — `NotKeyed` is the structural proof
of a single bucket, and the module has no key map or key type.

S3. Global limiter untouched. `SharedRateLimiter` keeps jitter, cancellation
(`until_ready_or_cancel_observed`) and its spans — they are paid for. It bounds the machine's whole
network budget. Not replaced.

S4. Keyed-by-origin governor floor for the uniform per-origin floor, with two non-optional caveats:

- governor applies **one homogeneous quota to all keys**; `Crawl-delay` is heterogeneous per host.
  Keyed alone does not express it — this slice must not sell it as if it did.
- `retain_recent(Nanos)` bounds **inactivity, not cardinality**, and `shrink_to_fit` does not evict:
  a crawl discovering 100k origins in a minute inflates the map regardless. The keyed store needs its
  own size bound — or a verified pages/domains cap of the crawl to lean on (verify before assuming).

S5. Per-origin spacing for `Crawl-delay`: `DashMap<Origin, Instant>` over the `Clock` port,
`MockClock`-deterministic, no lock held across an `.await`.

S6. `parse_crawl_delay` **is** wired in production (`fetch_or_allow_all` stores the value into
`RobotsRules::crawl_delay_secs`) but the value is never consumed: `get_crawl_delay` has **no production
caller** (tests only). The politeness feature is half-built at the wiring, not the parsing.

S7. `parse_crawl_delay` is first-match and **not group-aware**: a `Crawl-delay` under
`User-agent: Bingbot` would be applied to webfang. Google does not support `crawl-delay` at all.
⇒ crawl-delay honoring goes behind an **explicit opt-in**, never a silent default.

S8. Tests that define the contract:

- two origins do not share quota; one origin's spend does not affect another's;
- the keyed map does not grow unbounded under massive discovery (the size bound is pinned by test);
- a foreign group's `Crawl-delay` is not applied;
- cancelling during the wait consumes no token — the fetch-guard-chain invariant: pacing happens
  **before** the network is touched, and a cancelled wait counts as skipped, never as a blocked
  fetch. A per-host limiter that violates that order is a bug even if its tests pass.

S9. Not doing: no new rate-limiting crate; no rewrite of the global limiter; no heterogeneous
crawl-delay promise via keyed alone.

S10. Risk: item 6 per the owner's classification (timing — pacing across await points), with the
memory bound pinned by test; the keyed store touches no public contract.

## Tasks

| ID | What | Specs |
|---|---|---|
| T1 | Per-origin keyed floor: origin key type, bounded keyed store, pacing wired before the dial for every crawl fetch path | S2 S3 S4 S8a S8b S10 |
| T2 | Opt-in crawl-delay spacing over the `Clock` port, never default-on, foreign-group `Crawl-delay` never applied | S5 S6 S7 S8c S8d |
| T3 | Gate, memory bound evidence, native review | S9 S10 |

## Log

L1 (owner, verbatim): «Siguiente en tu cola: T12, issue #3138 (per-origin politeness floor con
crawl-delay opt-in). Dato que ya esta verificado y ahorra un tramo entero: NO hace falta dependencia
nueva, governor 0.6.3 ya esta en el workspace con dashmap y expone RateLimiter::keyed. Ojo con el
diseño: keyed comparte UN solo Quota entre claves, asi que crawl-delay necesita un HashMap por host
con su propio limiter, no un keyed global. Y el hallazgo que define el slice: get_crawl_delay existe
y tiene cuatro call sites, todos en tests - se parsea, se cachea y NUNCA se aplica.»

L2: issue body read verbatim; S1–S10 quote it, not a summary of it.
