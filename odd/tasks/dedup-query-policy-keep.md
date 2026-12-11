# Binary test for `--dedup-query-policy keep` (#3391)

Branch: `test/dedup-query-policy-keep` · Delivery: one PR, left OPEN
unmerged (owner order 2026-12-08: batch merge at the end). NOTE: this
issue was created by the agent under that order and carries no
`status:approved` label by design (never self-approve) — the PR metadata
gate stays red until the maintainer labels it. ·
Test runner: `cargo nextest run -p webfang_core --test dedup_query_policy_keep_binary_test`.

## Specs

S1 — "A binary test drives `--dedup-query-policy keep` over two runs and
asserts the kept-distinct behaviour from the mock server's request log."

Verbatim acceptance from #3391: "A binary test drives
`--dedup-query-policy keep` over two runs and asserts the kept-distinct
behaviour from the mock server's request log."

Flag value source: `DedupQueryPolicy::Keep.as_str()`; CLI flag spelling
`--dedup-query-policy`. Policy value `keep`. No production change.

## Tasks

- T1 Measure — in-process `query_collapse_test` proves
  `writer_and_reader_agree_under_keep` and
  `writer_collapses_the_variants_under_drop`, but no real-binary test
  passes `--dedup-query-policy keep`; help snapshot mentions are not
  behavioural coverage. `query_collapse` trio is in-process; existing
  resume-identity rows test other policy switches, not this flag.
- T2 Coverage — add `dedup_query_policy_keep_binary_test`: real
  `webfang_path` via `BehavioralTest::state_dir_cmd`; `wiremock`; temp
  state; `mount_sitemap`. Two runs. Run 1 exposes `/list?page=1`;
  run 2 exposes `/list?page=1` + `/list?page=2`. Assert `page=1` not
  re-driven; `page=2` fetched as a DISTINCT query variant; totals across
  two runs exactly one request per variant. No output snapshot because
  no output shape is claimed; observable assertions are request logs.
- T3 Close — fmt, generated inventory, focused test, clippy, full local
  gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Measured at HEAD `055edb971`, alive: no `crates/webfang_core/tests`
test drives `--dedup-query-policy keep`; `query_collapse_test` has
in-process writer/reader + collapse proof under `DedupQueryPolicy::Keep`;
CLI unit tests prove flag accepts `keep`; help snapshots are not a binary
e2e. Product machinery already implements the policy (#3185); this slice
adds missing test coverage, no product change.

L3 — Test-shape measurement (recorded because my first attempts were
honestly weaker): a one-sitemap two-run `page=1`+`page=2` test passes
under BOTH policies, because `drop` can fetch both query variants before
collapsing output and a later resume need not re-drive. Correct shape
splits discovery across runs: run 1 `page=1`, run 2 `page=1`+`page=2`.
Under `drop`, run 2 cannot fetch `page=2` because `page=1` already
commits the query-stripped key; under `keep`, it must fetch `page=2`
without re-driving `page=1`.

L4 — Mutation check on the test itself: temporarily replace
`DedupQueryPolicy::Keep.as_str()` with `DedupQueryPolicy::Drop.as_str()`;
RED on `page=2 must be fetched as a DISTINCT query variant on resume`
(left=0 right=1); restored; GREEN under `keep`. Restore verified. No
RED/GREEN product implementation claimed because no production code
changed; an earlier apparent "no RED" observation was due to test shape,
not product, and was corrected.

L5 — Six-node diagnostic: (1) observable real-binary request log;
(2) wiremock + TempDir, no network; (3) semantic per-query invariants;
(4) no production design change; (5) bounded fixtures; (6) injected
wiremock server, per-test state, no sleeps; expectations derive from
request query pairs, no policy labels hardcoded except testing `page`
query field and policy VALUE `DedupQueryPolicy::Keep.as_str()`. Flag
NAME `--dedup-query-policy` is the contract under test.

Risk: item 6 — test-only change; no test previously proved this CLI
binary path; no behaviour change in production.

L6 — Full local gate GREEN: `bash scripts/ci_fast_gate.sh`
PASS=50 FAIL=0 SKIP=3, exit 0, `fast-gate: GREEN`. Skipped steps
(printed, not run): pinned lint (changed scope); rustdoc; windows
platform cross-target type-check. Full-gate coverage read; local gate is
not full CI. Unrelated areas named uncovered are not claimed. Covered
fmt, clippy `-D warnings`, nextest, inventory drift, repo guards where
applicable. Re-run `cargo check`, `cargo fmt --all -- --check`, inventory
drift, focused test; all green. Final source-mutating normalization done
before verification; tree clean before this doc append; no generated
inventory change pending.

L7 — Native assess over committed range (base `055edb971`, committed-only,
commit `a6dbb59a2`, before trailing doc append): **high** /
`review_due=true` (`high_risk`, shell_process on
`crates/webfang_core/tests/dedup_query_policy_keep_binary_test.rs` —
test drives real binary). Lifecycle not entered and no consent requested,
per owner batch order (deferred to merge moment, as with prior high
candidates). `Risk: item 6`; test-only. PR opened unmerged.
Native review later completed: approved (reliability), authority
burned; findings R3-001..006 informational/non-blocking.

L8 — Native review lifecycle completed on owner instruction after the
transport probe on #3392: fresh consent granted this candidate only;
`review-reliability` capture completed on the first launch (reviewer
model per owner config `nvidia/nemotron-3-ultra-550b-a55b`);
state **approved**, findings R3-001/R3-004 (WARNING) and R3-002,
R3-003, R3-005, R3-006 (SUGGESTION) all dispositioned
informational/non-blocking by the final capture — no correction
opened. Exact acknowledgement burned the authority
(`gentle-ai.review-acknowledged/v1`, `authority: burned`, lineage
`review-69f12a49fec63a71`, consumed revision `d69aff74...`).
Review is informational only; delivery stays under ordinary
repository policy. PR remains open unmerged for the batch merge.

L9 — Merge-queue duplication dedupe (2026-12-11): the trial merge measured
8222 duplicated lines vs baseline 8212 (main alone 8184, this PR +38 from
exact test-arrange clones against `resume_identity_binary_test.rs`). The
shared arrange — named-sitemap mount, state-dir sitemap command builder,
run-and-require-success helper, and the article page body — now lives once
in `tests/common/cli_harness.rs` (`mount_named_sitemap`,
`state_dir_sitemap_cmd`, `assert_command_succeeds`, `article_page_body`);
both binary tests delegate to it with per-case flags only (trace file /
`--dedup-query-policy keep`). No assertion, binary invocation, or snapshot
changed. Branch-tree duplication after the dedupe: 8100 (baseline 8212;
−84 vs main's 8184). Both test targets pass identically (24/24 and 27/27);
`cargo check -p webfang_core --tests` and clippy `--all-targets
--all-features -D warnings` green; test-inventory drift check up to date.
The real-tree golden refresh could not run in this worktree (broken
pre-existing `tools/intra-crate-lint/target` symlink; golden set untouched,
and `tests/` is outside the lint tree).

L10 — Orphan-site rename (2026-12-11): the two bare `run(` call sites in
`a_drop_checkpoint_resolved_under_keep_is_not_re_driven`
(`crates/webfang_core/tests/resume_identity_binary_test.rs`) were renamed
to `assert_command_succeeds(` with identical arguments, completing the
helper extraction to `common::cli_harness` (288230e81). No bare `run(`
sites remain in that file or `dedup_query_policy_keep_binary_test.rs`;
no assertion, snapshot, argument, or helper changed. Verified:
`cargo check -p webfang_core --tests`, clippy `--all-targets
--all-features -D warnings`, and both binary test targets (24/24 and
28/28) pass; duplication 8186 (baseline 8212). The real-tree golden
refresh still cannot build `intra-crate-lint` in this worktree
(pre-existing `tools/intra-crate-lint/target` not a directory; golden
set untouched, `tests/` outside the lint tree).

L11 — Test-inventory regeneration (2026-12-11): `origin/main` unchanged at
`eac6e7516` after fetch (no merge needed); regenerated
`docs/test-inventory.json` with `python3 scripts/ci_test_inventory.py`
(230 files). Diff shape: one entry changed —
`crates/webfang_core/tests/dedup_query_policy_keep_binary_test.rs`
`snapshot_usage` `true` → `false` (test_count and tier unchanged).
`bash scripts/check_test_inventory.sh` passes ("al día con el árbol").
