# http-retry-waf (epic #3567)

UA pool consolidation, 403 rotation fix, decompression-limit warn, Retry-After
corpus measurement. One phase = one PR; sequential worktrees from `main`.
Canonical source: issue #3567 (epic); sister epic #3576 (`http-retry-decisions`)
owns #2948/#3510/#2825 and is NOT implemented here. `epics/http-retry-decisions.md`
does not exist in the tree (verified 2026-); its content lives in the #3576 body.

## Specs

- S1: User request (verbatim): «vamos a analizar a fondo la issue #3567 y planificar
  toda la implementacion de todas las fases antes de tocar codigo y crear el odd» —
  plan all phases before any code; this document is that plan.
- S2 (F1, #3491): exactly ONE canonical UA fallback pool definition in domain,
  re-exported from infrastructure; searching UA literals in the workspace returns a
  single definition + re-exports; canonical content = the current 7-entry list used
  by `WreqDownloader` (no wire change). Verified baseline: the two 7-entry lists
  (`UserAgentCache::fallback_agents` inherent, `domain::user_agent::fallback_agents`
  free fn) are string-identical today; the divergence is the `UserAgentProvider`
  trait default (3 entries, no Firefox, missing `(KHTML, like Gecko)`). ALSO count
  the 4th divergence surface: `application/http_client/factory.rs` has its own local
  `get_random_user_agent_from_pool` (picker duplicate) — consolidation must leave a
  single reachable implementation for all three access paths (inherent method, trait
  method via `dyn`, free fn) and should remove or delegate the duplicated picker.
- S3 (F1, #3491): `UserAgentProvider::fallback_agents` DELEGATES to the canonical
  pool (trait method kept — no public-surface change this phase); the inherent
  `UserAgentCache::fallback_agents` re-exports the same pool; the 3-entry trait
  default body is gone. No production code uses the trait default today (verified:
  only `FakeProvider` tests) — the equality test pins this branch.
- S4 (F1): equality test asserting identical vectors from all three public access
  paths; existing uniqueness/Chrome-version tests stay green unchanged.
- S5 (F2, #3490): replace `agents.get(1)` in `WreqDownloader::fetch_inner` with
  order-independent selection choosing a UA DIFFERENT from the one effectively used
  in the attempt; pool shuffle must not change semantics; with pool ≥ 2, a 403 at
  attempt 0 retries exactly once with a different `User-Agent`.
- S6 (F2, #3490): guard — if the rotated UA is `None` or equal to the current one,
  NO retry request and NO rotation WARN; the attempt ends with the observed status;
  pool of 1 entry ⇒ zero duplicate requests. Verified baseline: the WARN
  («403 Forbidden — retrying with rotated User-Agent») fires unconditionally today.
- S7 (F2, #3490): profile↔UA consistency settled in ONE place — either a single
  `Profile` → UA-pool mapping or a single documented intentional-mismatch note,
  with an explicit rule for non-Chrome entries (Firefox/123 has no Chrome major to
  match `Profile::Chrome145`); rotation stays UA-only (TLS/HTTP2 fingerprint does
  not rotate). Traces already record the effective UA per attempt under span field
  `ua` (`request_build.rs`, `send_request`); the issue names it `effective_ua` —
  keep the existing `ua` field unless the owner asks to rename; the WARN must agree
  with the UA actually sent.
- S8 (F2 tests): rewrite `unpinned_user_agent_rotates_pool_agent_on_403` (today pins
  the magic index via `swap_remove(1)`); add: rotated UA differs from first; 1-entry
  pool produces no second request; shuffle invariance; profile/UA consistency. Keep
  green: `pinned_user_agent_disables_403_rotation` and
  `always_403_costs_exactly_two_requests_and_reports_403` (update its
  `swap_remove(1)` idiom if it pins internals). Same `swap_remove(1)` idiom lives in
  `retry_outcome_matrix_tests.rs` / `retry_outcome_matrix_tail_tests.rs` — update
  those pins too. Watch the jscpd baseline: shared wiremock fixtures belong in
  `test_support` (lesson from PR #3468, L11).
- S9 (F3, #3509): one structured `tracing::warn!` (English fields: limit, observed
  length) in the `len >= max_decompressed_size` branch of `CompressionHandler::read_bounded`;
  single place for all four formats (gzip/deflate/brotli/zstd all delegate there —
  verified). Zero behavior change beyond the log: same
  `Err(SizeLimitExceeded(max))`, same `take(max)` + `>=` contract, no new deps.
- S10 (F3): PR demonstrates the warn via test asserting presence on limit hit and
  absence on successful decode; `security_bombs_test` stays green; duplication
  baseline untouched (if the diff grazes it, measure before/after and change the
  baseline only in a separate, downward commit).
- S11 (F4, #3313 steps 2–4): BLOCKING PRE-TASKS (human decisions, no diff): (i)
  owner decision reverting the option-C closure of #3313, citing the reopen
  conditions of the final report (2026-12-14), recorded in the issue; (ii) corpus
  source + collection method named (hosts/targets, counting criterion, owner); (iii)
  amendment (a) of #3510: dated pre-registration amendment adding the fourth policy
  as a MEASURED candidate (not adopted), or a record that the run proceeds with the
  original three only. No counted run before all three exist.
- S12 (F4): counted run over the real corpus with the pre-registered parameters
  (and amendment (a) if it applies) using the existing analyzers
  (`scripts/analyze_retry_corpus.py`, `scripts/retry_corpus_coverage.py` — both
  present, verified); numbers linked in the issue/PR.
- S13 (F4): apply the pre-registered rule; deliver ONLY the decision record — a
  provisional policy note in `infrastructure/downloader/wreq_downloader/retry.rs`
  docs + linked evidence; NO behavior change. Inconclusive ⇒ say so, `clamp-and-retry`
  stays provisional. If data elect a different policy, implementing it is a LATER
  phase of its own (out of this file; `defer` needs durable state next to the
  checkpoint; gate #3312 stays policy-agnostic). Decision (b) of #3510 is recorded
  in #3510 with the data.
- S14 (F4): real-data report: coverage vs total time and wasted requests of the
  chosen policy, and what another choice would have done correctly (produced with
  the existing tooling, linked as evidence).
- S15 (global): phase order F1 → F2 → F3 → F4; F2 merges BEFORE any code change of
  sister-epic Fase 1 (#2948) — both touch the same `fetch_inner` branches, sequential
  never parallel; F3 is independent (may interleave); F4 gates only on S11.
- S16 (global, per issue DoD): every phase merges green with its own named
  test-evidence; no phase exceeds ~400 diff lines without splitting; estimates:
  F1 ~120–220, F2 ~180–320, F3 ~20–60, F4 docs-only ~0–80. This file closes
  #3491/#3490/#3509/#3313 only. English-only artifacts; no `CHANGELOG.md`, no
  `docs/`; work in per-phase worktrees under `~/Projects/Rust/webfang-worktrees/`
  (`feat/*` branches, this doc travels with the branch, obs #2307/#1972).

## Tasks

- F1 (#3491) — worktree `feat/ua-pool-consolidation`, PR 1, `refactor(http)`:
  - T1.1 (S2): keep domain free fn as canonical; make inherent
    `UserAgentCache::fallback_agents` and `impl UserAgentProvider` delegate to it;
    delete the 3-entry trait default body; consolidate or delegate the duplicated
    picker in `application/http_client/factory.rs` and the re-export duplication in
    `infrastructure/user_agent.rs`. Files: `domain/user_agent.rs`,
    `infrastructure/user_agent.rs`, `application/http_client/factory.rs`,
    `application/http_client/client.rs`. Route: delegate writer. Commit: `refactor(http): consolidate the user-agent fallback pools into one canonical list`.
  - T1.2 (S4): three-path equality test; existing uniqueness/Chrome tests green.
    Route: same writer as T1.1 (same unit). Commit: with T1.1.
- F2 (#3490) — worktree `feat/ua-rotation-403`, PR 2, `fix(http)`, depends F1:
  - T2.1 (S5): order-independent distinct-UA selection replacing `get(1)`.
    Route: delegate writer. Commit: `fix(http): pick a distinct user agent for the 403 rotation retry`.
  - T2.2 (S6): no-retry/no-WARN guard for None-or-equal rotated UA. Commit: with T2.1.
  - T2.3 (S7): single profile↔UA mapping/mismatch note incl. non-Chrome rule; WARN
    agrees with `ua` actually sent. Commit: `fix(http): document profile-UA pairing and align rotation warn with effective ua` (or same commit as T2.1 if inseparable).
  - T2.4 (S8): rewrite/add wiremock tests (see S8); jscpd guard via shared fixtures.
    Commit: with the code it pins.
- F3 (#3509) — worktree `feat/decompression-limit-warn`, PR 3, `chore(http)`,
  independent (may run between/after F2, never parallel with F2 on the same tree):
  - T3.1 (S9): structured warn in `read_bounded` limit branch.
    Route: inline (small, contained — S-size diff). Commit: `chore(http): warn when bounded decompression hits the size limit`.
  - T3.2 (S10): presence/absence trace test; bombs suite green. Commit: with T3.1.
- F4 (#3313 steps 2–4) — docs-only PR 4, `docs(http)` scope note: retry.rs doc note
  only; depends S11:
  - T4.1 (S11): owner reopen decision + corpus source naming + amendment (a) —
    HUMAN DECISIONS, ask the owner; no code until all three are recorded. Route:
    parent asks; blocked until answered.
  - T4.2 (S12): counted corpus run with analyzers; link numbers. Route: parent+
    owner (process, L-size effort, ~0 diff).
  - T4.3 (S13): decision record doc note in `retry.rs` + close (b) of #3510.
    Commit: `docs(infra): record the measured retry-after policy decision`.
  - T4.4 (S14): coverage/cost real-data report linked as evidence. Commit: with T4.3
    (evidence lives in the issue/PR, not the tree).

## Log

- L1: User request (verbatim): «vamos a analizar a fondo la issue #3567 y planificar
  toda la implementacion de todas las fases antes de tocar codigo y crear el odd» —
  analysis + full phase planning before code; this document is the ODD.
- L2 (verification evidence, read-only explorer on `main` @ b661afdbe): all issue
  claims CONFIRMED with three deltas — (1) the two 7-entry pool lists are
  string-identical; the real divergence is the `UserAgentProvider` trait default
  (3 entries, no Firefox, missing `(KHTML, like Gecko)`); 4th divergence surface
  found: local `get_random_user_agent_from_pool` duplicate in
  `application/http_client/factory.rs`; trait default is dead in production
  (only `FakeProvider` tests); (2) production rotation uses `agents.get(1)` inside
  `fetch_inner` (`403 && attempt == 0 && pinned_ua.is_none()`), WARN unconditional;
  effective UA IS traced per attempt under span field `ua` (`send_request`,
  `request_build.rs`), not `effective_ua`; (3) `epics/http-retry-decisions.md` does
  NOT exist in the tree — sister-epic content lives in the #3567/#3576 issue bodies.
  Also confirmed: `requested_ms`/`honored_ms` in `log_retry`; both analyzer scripts
  present; silent `SizeLimitExceeded` branch in `read_bounded` for all formats;
  the three named wiremock tests with `swap_remove(1)` pins (also in
  `retry_outcome_matrix_tests.rs`/`retry_outcome_matrix_tail_tests.rs`).
- L3 (planning decisions): F2 task granularity follows the issue checklist 1:1;
  S7 resolved the `effective_ua` naming tension by keeping the existing `ua` span
  field (renaming a trace field is a consumer-visible change nobody asked for);
  T1.1 folds the factory picker duplicate into the consolidation scope (S2) since
  leaving it would preserve a fourth divergent access path the issue's criterion
  ("una sola definición + re-exports") forbids; F4 pre-tasks (T4.1) are the only
  human blockers and gate the whole phase.
- L4 (T1.1/T1.2 implemented, feat-ua-pool-consolidation): the domain free fn
  `fallback_agents` is the single canonical 7-entry pool; the inherent
  `UserAgentCache::fallback_agents` delegates to it, the 3-entry
  `UserAgentProvider` trait default body is gone (default delegates to the
  canonical pool), and the duplicate pickers (domain `String`-returning fn,
  infrastructure fn, factory fn) collapsed into one canonical
  `domain::user_agent::get_random_user_agent_from_pool` (`Option`-returning,
  #1109 contract) re-exported from infrastructure and `http_client::factory`.
  Zero wire change: effective UA list remains the 7-entry list. S4 pinned by
  `three_public_access_paths_yield_identical_pools` (inherent == trait == free
  fn) plus trait-default tests; existing uniqueness/Chrome-version and
  `swap_remove(1)`-pinning downloader tests green unchanged. RED observed
  (3-entry trait default vs 7-entry canonical), GREEN observed. Checks: cargo
  check (workspace) 0, clippy -D warnings 0, fmt --check 0, check_file_size OK,
  179 UA/http_client/downloader-retry lib tests + 60 doctests pass.
- L7 (T4.1 resolved): owner accepted the parent's recommendations; D1-D3
  recorded verbatim in issue #3567 (comment 7722975625): reopen of #3313
  (option C reverted, frozen params untouched); corpus = api.github.com +
  export.arxiv.org primaries (RunPod/FamilySearch reserve, mock labeled
  non-primary), production pacing, off-peak, counting criterion frozen from
  the existing analyzers, sizing honesty declared (inconclusive => rule
  reports it, no mid-run changes), maintainer owns collection; amendment (a)
  dated 2026-12-15 adds the #3510 fourth policy as measured candidate only.
  Phase 4 unblocked: T4.2 (counted run) may proceed.

- Next: bootstrap F1 worktree → T1.1/T1.2.
- L5 (Phase 3 execution): T3.1-T3.2 implemented by delegated worker + parent
  snapshot acceptance. One structured warn in `read_bounded` limit branch
  (limit_bytes/observed_bytes, English, single site for all 4 formats; zero
  behavior change). Trace-capture tests (LogBuffer harness) prove warn present
  on limit hit for all 4 formats and absent on successful decode; RED observed
  on unmodified code. Bomb stderr snapshot accepted via cargo insta accept —
  the diff is exactly the intended S9 WARN line (+ insta assertion_line
  metadata); snapshot was stale by design. Verified: nextest
  test(compression)+test(bomb) 21/21 green, clippy/fmt/file-size exit 0,
  duplication 8086 < 8143 baseline (downward, untouched). Commit:
  chore(http) on feat/decompression-limit-warn.
- L6 (Phase 2 execution, T2.1–T2.4 / S5–S8): order-independent distinct-UA
  rotation replaces `agents.get(1)` — `distinct_rotated_ua` in
  `request_build.rs` picks the first pool entry differing from
  `effective_ua(None)`; no distinct entry ⇒ no retry request and no WARN
  (S6); the rotation WARN now carries `ua = <rotated UA>` (the actually-sent
  UA, span field stays `ua`) and fires only when the retry is dispatched
  (S7, whose intentional profile↔UA mismatch note lives once on
  `domain::fallback_agents`: Chrome 131/132 + Firefox 123 vs
  `Profile::Chrome145`, non-Chrome has no Chrome major, rotation is UA-only).
  Tests rewritten without `swap_remove(1)` pins via the shared
  `mount_first_attempt_then_distinct_ua` fixture in `test_support.rs`
  (S8): rotated ≠ first, 1-entry pool = exactly one request/no WARN/
  terminal 403, reversed-pool shuffle invariance, WARN-agrees-with-sent;
  `pinned_user_agent_disables_403_rotation` and
  `always_403_costs_exactly_two_requests_and_reports_403` stay green.
  A `#[cfg(test)] rotation_pool_override` seam makes the 1-entry/reversed
  pools drivable through the real fetch path; its field init in
  `dns_budget.rs::from_client_with_retry` (2 lines, mechanical) was
  approved by the parent as a surface widening. RED observed on
  unmodified production: `rotation_warn_agrees_with_the_ua_actually_sent`
  (old WARN carried no `ua`) and `single_entry_pool_...` (2 requests,
  unconditional WARN) genuinely failed; the prior draft's reversed-pool
  test was hollow (reversed only a local copy, never injected) and was
  fixed to install the reversed pool in the downloader under test.
  GREEN: focused battery `test(wiremock_retry)+test(retry_outcome)+
  test(user_agent)+test(rotation)+test(403)` 73/73; the 7-test RED set
  7/7. Golden refreshed (`real_tree_sites.txt`, same-commit contract).
  Hub file 629/630 (branch comments condensed, ratchet untouched);
  `wiremock_retry_tests.rs` redistribution kept every test file ≤500.


- L8 (Phase 4 executed, INCONCLUSIVE — closes the epic): counted run p4-run1
  (2026-12-15) over the two pre-registered primaries (api.github.com,
  export.arxiv.org) at polite pacing produced ZERO 429/503-with-Retry-After
  records (GitHub's unauth rate limit answers 403 with x-ratelimit-reset, not
  Retry-After; arXiv did not rate-limit at courtesy pacing). Owner chose to close
  as inconclusive — the honest pre-registered outcome. The in-code note planned
  for retry.rs was REVERTED: the file sits at 499/500 lines and the 500-line
  ratchet forbids the note (splitting it is out of scope for a closure; widening
  the baseline is banned). The decision record therefore lives here + in the
  #3567 Fase 4 comment + the private audit archive
  (3313-RETRY-CORPUS/criteria-results/p4-run1/). clamp-and-retry stays the
  provisional registered policy; no policy selected; no behaviour change.