# 3568 — infra-state-decisions: orphaned sitemap error variant + backup-slot operator surface

Epic #3568, which replaces #3508 and #3446. Three active phases, three PRs; Fase 4 does not open.
Delivered 2026-12-15: Fase 1 (PR #3649, `caefa45cf`) and Fase 2 (PR #3661, `dc473e5aa`) merged to
`main`; Fase 3 closed `#3446` with the measurement below (no code, no PR). Epic #3568 is CLOSED
(COMPLETED).
Both blocking questions were resolved by the owner before any code was touched: **Q1 = Remove**
`SitemapError::DecompressedTooLarge`; **Q2 = close #3446** (the current surface is sufficient).
`Risk: item 3` applies to Fase 2 (a public enum surface others consume); Fase 1 and 3 are no-behavior.

## Specs

- **S1** — Fase 1 / #3508: register the fate of `SitemapError::DecompressedTooLarge` with its
  rationale. The epic's default binds: keeping the variant requires naming a concrete consumer that
  needs the distinction (a metric, a distinct exit code, or a specific message); without a consumer
  the default is remove or dormant. Owner decision: **Remove** — no consumer names the distinction.
  The decision is dated in the issue/PR with its rationale.
- **S2** — Fase 1 / #3508: correct the comment in `sitemap_discovery_parser.rs` that presents
  `DecompressedTooLarge` as producible/wired next to `ResponseTooLarge`. It must no longer imply the
  variant has constructors while it has none; the comment anticipates the decided destination (the
  removal itself is Fase 2, not here). Branch trailer, explicit: `Closes part of #3508`.
- **S3** — Fase 2 / #3508: remove the variant and every trace of it. Acceptance, from the epic: a
  repo-wide grep of `DecompressedTooLarge` returns **zero hits in code, comments, docs and tests**;
  the only surviving references are the historical decision record — this document, its working
  mirror, and the closed issue/PR bodies. The breaking-surface assessment is declared in the PR;
  `cargo check` + clippy `-D warnings` green on touched targets. Trailer: `Closes part of #3568`
  (deviation recorded in L5: `Closes #3508` was impossible, #3508 being CLOSED without
  `status:approved`, which the PR metadata gate requires on every linked issue).
- **S4** — Fase 3 / #3446: close #3446 with the registered measurement and declare WARN + the named
  refusal as the sufficient operator surface. Registered measurement: exhausting the slots requires
  four DISTINCT abandonments of the same artifact; the existing refusal already names the probed
  slots and the remedy; the slots hold already-rejected (corrupt) bytes. Trailer: `Closes #3446`.
- **S5** — Repository rules: English only; no `.unwrap()` in production; a poisoned mutex is
  recovered with `PoisonError::into_inner()`, never fatal; 500-line hard limit; no `CHANGELOG.md`
  or `docs/` edits in work PRs.

## Tasks

| # | Spec | Phase | What | Route | Commit |
|---|---|---|---|---|---|
| T1 | S1 | 1 | Register the Remove decision for `DecompressedTooLarge` in #3508 with rationale (no consumer; the default is remove) | inline | `caefa45cf` (#3649) |
| T2 | S2 | 1 | Correct the `sitemap_discovery_parser.rs` comment so it no longer claims the variant is wired | inline | `caefa45cf` (#3649) |
| T3 | S3 | 2 | Remove the variant + all traces; grep repo-wide zero outside `.git`; declare breaking-surface; check+clippy green | inline | `dc473e5aa` (#3661) |
| T4 | S4 | 3 | Register the measurement in #3446 and close it citing the measurement | inline | no code — #3446 CLOSED (NOT_PLANNED) |

## Log

- **L1** (owner request): "vamos a planear el odd para implementacion de la issue #3568" — rendered
  in English per this repository's English-only rule; the owner wrote it in Spanish and the original
  lives in the session transcript. ("Let's plan the ODD for the implementation of issue #3568.")
- **L2** (owner decision, Q1): **Remove** — delete `SitemapError::DecompressedTooLarge` and all
  traces. No consumer names the size-limit-vs-corrupt distinction; the epic's default without a
  consumer is remove. Fase 2 opens to implement it.
- **L3** (owner decision, Q2): **Close #3446** — the current surface (the `warn!` plus the refusal
  that names the probed slots and the remedy) is sufficient. Fase 4 does not open.
- **L4** (measurement evidence): a temporary unit test forcing four distinct abandonments of one
  artifact confirmed the exhaustion path arms the refusal naming all three slots and the remedy
  ("…backup slots probed: … — free or remove one and retry"). The test was reverted after the
  decision because Fase 3 is no-code; the state is mechanically reachable but requires a pathological
  sequence, and the slots hold already-rejected bytes.
- **L5** (delivery, 2026-12-15): Fase 1 merged as `caefa45cf` (PR #3649), Fase 2 merged as
  `dc473e5aa` (PR #3661, `refactor(crawler)!:` — breaking surface: a `pub` enum variant reachable
  through `pub mod domain` → `pub mod crawler_port`). Verified on `main`: `cargo check` green and
  `.git`-excluded grep of `DecompressedTooLarge` in `crates/` returns zero hits. Fase 3 closed
  `#3446` (NOT_PLANNED) citing L4; Fase 4 never opened. Deviation from S3's trailer: the delivered
  PRs carry `Closes part of #3568` because `#3508` was already CLOSED (`superseded`) without the
  `status:approved` label that `Validate PR metadata` requires on every linked issue.