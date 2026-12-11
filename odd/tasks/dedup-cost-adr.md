# Dedup cost enumeration → ADR-0024 (#3393)

Branch: `docs/dedup-cost-adr` · Delivery: one PR, left OPEN unmerged
(owner order 2026-12-08: batch merge at the end). NOTE: this issue was
created by the agent under that order and carries no `status:approved`
label by design (never self-approve) — the PR metadata gate stays red
until the maintainer labels it. ·
Checks: `cargo doc` (`-D warnings`), `cargo check`, inventory/fmt,
full local gate.

## Specs

S1 — "The cost enumeration moves to a new ADR under `docs/adr/`
(content preserved, linked from the module doc); the module doc keeps
the contract reference. No behaviour change."

Verbatim issue summary: "`crates/webfang_core/src/domain/url_validation/dedup_policy.rs`
carries a cost enumeration in its module doc that belongs with the
living decisions in `docs/adr/`, leaving the module doc to state the
contract itself."

## Tasks

- T1 Measure — at HEAD `055edb971` the module doc of
  `domain/url_validation/dedup_policy.rs` carries `# The decision: the
  default stays drop (#3297, S1/S2)` (decision + reason) and
  `# What staying on drop costs` (the cost enumeration: one-document
  identity, paginated remainder never exported/counted,
  `query_duplicates_rejected` volume metric, operator remedy).
  `docs/adr/` holds only `README.md`; numbers `0001`–`0023` are spent
  ("never reused"), next ADR is `0024` per that README.
- T2 Move — new `docs/adr/0024-dedup-query-default-stays-drop.md`
  (Accepted, one page) carries the decision and the cost enumeration
  with content preserved; README enforcement table gains the ADR-0024
  row in the same commit; the module doc keeps the ONE-identity intro
  plus a short contract paragraph citing the ADR by path (house
  convention: cite by symbol/path, never line numbers). No code change.
- T3 Close — rustdoc `-D warnings` (the edited file is `src/`, so the
  gate's rustdoc leg now runs), `cargo check`, full local gate, PR
  opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Passive-documentation exception to test-first: no runnable RED
exists for prose placement. The checkable claims are structural and
are verified directly: the cost section is gone from the module doc
(grep), present verbatim in the ADR, the ADR README row lands in the
same commit (ADR README rule 4), and rustdoc still builds clean.

Risk: passive — documentation relocation only; no behaviour change.
The risk line still applies per the battery: item 3 is NOT claimed
because no contract surface changes (the enum, its default and its
doc comment are untouched; only the module-level prose moves).

L3 — Full local gate GREEN: PASS=50 FAIL=0 SKIP=3 (code lane).
Skipped, not run: pinned lint (changed scope); nextest integration
(comment-only `src/` change — classifier skipped the leg); windows
platform cross-target type-check. Rustdoc DID run (src changed) and
passed; also run directly before the gate with `-D warnings`.
Coverage/non-covered lines read from `/tmp/opencode/gate3393.log`.

L4 — Native assess over committed range (base `055edb971`,
committed-only): **medium** / `review_due=false` (`under_budget`,
executable_change signal on the module-doc-only edit). No review
lifecycle entered — none due. Risk: passive (item 3 not claimed; no
contract surface changes). PR opened unmerged.
