# 3568 infra-state-decisions — working log

Epic #3568 (replaces #3508, #3446). Spec: `odd/tasks/3568-infra-state-decisions.md`.
Branch `docs/sitemap-decompressed-decision`, based on `origin/main`.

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

- [ ] T1 (Fase 1) — register the Remove decision in #3508 with rationale.
- [ ] T2 (Fase 1) — correct the `sitemap_discovery_parser.rs` wired comment.
- [ ] T3 (Fase 2) — remove the variant + all traces; grep repo-wide zero outside `.git`; declare
  breaking-surface; check+clippy green.
- [ ] T4 (Fase 3) — register the measurement in #3446 and close it citing the measurement.