# 3568 infra-state-decisions — working log

Epic #3568 (replaces #3508, #3446). Spec: `odd/tasks/3568-infra-state-decisions.md`.
Delivered 2026-12-15: Fase 1 `caefa45cf` (PR #3649), Fase 2 `dc473e5aa` (PR #3661), Fase 3 closed
`#3446` (no code). Epic #3568 CLOSED (COMPLETED).

Decisions closed before any code:

- Q1 = **Remove** `SitemapError::DecompressedTooLarge` — no consumer names the size-limit-vs-corrupt
  distinction; the epic's default without a consumer is remove.
- Q2 = **close #3446** — WARN + the named refusal (which already names the probed slots and the
  remedy) is the sufficient operator surface. Fase 4 does not open.
- Q2 measurement: a temporary test forcing four distinct abandonments confirmed the exhaustion path
  arms the refusal naming all three slots and the remedy; reverted after the decision (Fase 3 is
  no-code). The state is mechanically reachable but requires a pathological sequence, and the slots
  hold already-rejected bytes.

Tasks:

- [x] T1 (Fase 1) — register the Remove decision in #3508 with rationale — `caefa45cf` (#3649).
- [x] T2 (Fase 1) — correct the `sitemap_discovery_parser.rs` wired comment — `caefa45cf` (#3649).
- [x] T3 (Fase 2) — remove the variant + all traces; grep repo-wide zero in code; declare
  breaking-surface; check+clippy green — `dc473e5aa` (#3661, `refactor(crawler)!:`).
- [x] T4 (Fase 3) — register the measurement in #3446 and close it citing the measurement — no
  code, `#3446` CLOSED (NOT_PLANNED).