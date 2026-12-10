# Per-host rate-limit gate (#3312)

Branch: `feat/per-host-rate-gate` · Delivery: one PR, left OPEN unmerged
(owner order 2026-12-08: batch merge at the end) · Test runner:
`cargo test -p webfang_core --lib`.

## Specs

S1 — "A 429 (or a `Retry-After`) from host H is visible to every worker
targeting H: a per-host `not-before` instant, or a per-host bucket, enforced
where the request is issued rather than where each task happens to sleep."

S2 — "A test drives two workers against one mock host that answers 429 with
`Retry-After`, and asserts the second worker waits instead of firing: the
defect is concurrency-shaped, so the test must be too."

S3 — "The behaviour is either on by default or the default-off state is
justified in the PR body against this exact scenario."

S4 (owner decision) — "a **`not_before` instant per host**, fed **only** by
429/503 carrying a `Retry-After`; with jitter, and capped by the **same
ceiling** the page path honours, so it cannot outlive the bound; **delay
only after the server asked** — it never paces a healthy host, which is why
it can default to on with low risk; **pluggable**: the #3313 policy (clamp /
mark rate-limited / defer) must be swappable without rewriting the gate."

S5 (mutation requirement) — "`RetryBudget { per_host_wait }` exists at
`Duration::ZERO` so this gate must set it… **Required here**: a test that
measures the gate's actual wait and asserts it never exceeds the same
constant the bound charges. If the gate can sleep without reading
`SHARED_PER_HOST_WAIT`, the term is a comment with a type."

Pool-off investigation (issue): "**Measure it** (git history on
`session_pool`, the issues that introduced it) and put the answer in the
PR body."

## Tasks

- T1 RED — two-worker test failing at HEAD `055edb971` (second worker
  dials immediately; the 429 taught nothing).
- T2 GREEN — gate on the shared `PerOriginFloor` (teach on 429/503 final
  outcomes carrying an honored wait, cap = `SHARED_PER_HOST_WAIT` now
  nonzero and read by the bound); pool-history answer in the PR body.
- T3 Close — verification battery + local gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Triage at HEAD `055edb971`: `PerOriginFloor` (per-origin governor
buckets over a shared DashMap) is already consulted before every dial and
shared by all workers of a run — the natural home for `not_before`, in the
same Bucket. Nothing feeds it a server ask: the honored `Retry-After`
dies inside the downloader ladder, and `SHARED_PER_HOST_WAIT` is
`Duration::ZERO` while `lifecycle.rs` already charges it into the budget
(a mutation battery on #3293 proved the term invisible to tests).
`DomainSessionPool` exists with the right idea but is default-off
(`session_pool_enabled: false`, pinned by a batch-options test), mixes in
WAF 403 bans, and its `report_failure` has no crawl-task caller — crawl
reports successes only. History: wired into HttpClient in #261, consumed
via the container seam in #1077; no commit records a decision to switch
the crawl path off because it was never switched on there.

L3 — Design: extend the floor, do not add a second per-domain structure.
`Bucket` gains `not_before: Mutex<Instant>`; `teach_rate_limited(origin,
honored) -> Duration` computes `min(honored, cap) + jitter` cut again at
cap (`SHARED_PER_HOST_WAIT`, moved beside the gate as the single source;
`lifecycle.rs` reads the same const into the bound) and raises the
deadline — the seam where a future #3313 policy swaps in. The wait loop
honors `not_before` before the governor quota, cancel-aware, no token
consumed on cancel. Feeding: `DownloadError::Http` and `CrawlError::Http`
gain `retry_after_ms: Option<u64>` (the honored wait, `None` when no ask
was read); the downloader parses on 503 as well as 429 for the signal
(delay unchanged); `crawl_task::fetch_page` teaches on final 429/503
outcomes carrying `Some`. Gate tests move to sibling files (500-line
ratchet on both `origin_floor.rs` and `crawl_task_fetch_tests.rs`).

L4 — RED observed (commit 1): second worker dialled 905µs after the 429.
GREEN: gate on `PerOriginFloor` (`teach_rate_limited`, deterministic jitter
pinned at 584 ms for the fixture sequence, cap = `SHARED_PER_HOST_WAIT`
moved beside the gate and now charged by the bound — the S5 mutation now
fails two pins: the constant's value and the measured taught wait).
Plumbing discovery worth the detour: production fetch errors arrive as
`CrawlError::Download(Box<dyn Error>)`, never a bare `Http` — the first
teach implementation matched only the mock's shape and would never have
fired in production; the teach match now downcasts the boxed
`DownloadError` (and the acceptance mock uses the production shape). The
stall-bound engine test now charges the gate term (its bound grew by
exactly the taught cap — the tie-to-reality S5 demands). Suites: gate
1/1, floor 6/6, crawl_task 44/44, engine 148/148, retry_after 26/26,
wiremock 27/27. Golden regenerated; `crawl_error.rs` tests split out and
its baseline entry consolidated via the ratchet's own `--remove`. Local
gate GREEN (PASS=51 FAIL=0 SKIP=2, exit 0; first run lost only the
fail-if-flaky `batch_file_processes_urls` to a load timeout — TRY2 and a
solo rerun pass, unrelated to this change). Risk: item 3 — error enums gain a field
(additive, `#[non_exhaustive]` where it matters) and every crawl now
waits out taught not-befores after 429/503 (default on, per owner
decision; delay only after the server asked). Native assess over the
committed range: **high** / `review_due=true` (`high_risk`,
process_boundary on `origin_floor.rs`) — the first high of this batch.
Lifecycle NOT entered: per the owner's standing order (no questions until
everything is finished; all PRs merged together at the end, unmerged
until then) no candidate consent was requested and none is claimed; the
review decision belongs to that batch-merge moment, with this record as
evidence. PR opened and left unmerged.

L-post — RDD lifecycle completed 2026-12-08 (owner ordered it after
#3380's CI fix): lineage `review-cc5493dc9c699d0f`, consent granted
per candidate. Lenses risk/resilience/reliability. Refuter
corroborated two reliability BLOCKERs on the new tests (R3-001
lower-bound-only gate-wait assertion; R3-002 jitter value pinned to
DefaultHasher output). One bounded correction (commit `af4845ea`,
33 changed lines vs 40 forecast): upper bound on the second dial;
jitter asserted by range + determinism replay. Targeted validator
passed original criteria + no regression. Final state **approved**;
`gentle-ai.review-acknowledged/v1` burned the authority (consumed
revision `a7a0fe13…`). Advisory non-blocking follow-ups recorded by
the closure (503 teaching test, gate/governor interaction, cancel
during gate wait, eviction reset, concurrent teach, wiremock e2e,
direct Http/TransientHttp paths, named jitter constant, 503 ladder
consistency, gate-wait observability) are separate later work and do
not reopen this candidate. Review outcome is informational; merge
stays the owner's batch decision.
