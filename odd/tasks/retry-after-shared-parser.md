# Retry-After shared parser (#3311)

Branch: `fix/retry-after-shared-parser` · Delivery: one PR, left OPEN unmerged
(owner order 2026-12-08: merge all PRs together at the end) · Test runner:
`cargo test -p webfang_core --lib` / `cargo nextest run`.

## Specs

S1 — "Delta-seconds, HTTP-date (past and future), `0`, empty, garbage and a
duplicated header each have a declared outcome, pinned by a table test — the
expectation written per row, not inferred from one implementation."

S2 — "A future HTTP-date waits at least as long as delta-seconds of the same
instant would, or the deviation is stated and justified in the code."

S3 — "Garbage and empty fall back to exponential deliberately, and the clamp
event names which case occurred, so the three current look-alikes become
distinguishable."

S4 — "Reuse the existing correct parsing rather than writing a third
implementation: `remote_embedding::retry_after_delay` or a shared helper,
chosen in the PR with the reason." Owner decision 2: "Extract a shared helper,
do not copy `remote_embedding::retry_after_delay`. A third parser is what this
issue exists to remove. The shared function lands wherever both stacks can see
it."

S5 — Owner decision 1: "**`0` must not mean "retry now" blindly.** Honouring
`0` literally is a hammering primitive. Give it a **floor with jitter** —
distinct from garbage, and never shorter than what a polite client would do."

S6 — "The overflow case is distinguished from garbage and from a date in the
emitted event" and "Whatever the overflow policy is (clamp to the ceiling is
the obvious one), it must be a **decision with a test**, not the inherited
`unwrap_or(1)`."

S7 — "No behaviour change to robots or embeddings, proven by their suites
staying green."

## Tasks

- T1 RED — declared-outcome tests failing at HEAD `055edb971` for the right
  reason (future date and overflow read as 1 s; garbage not exponential;
  zero/past without floor+jitter).
- T2 GREEN — shared `infrastructure::retry_after` parser (date machinery moved
  from `remote_embedding`), page-path mapping (ceiling, case-named events,
  floor+jitter for zero/past), embeddings rewritten on the shared parser with
  identical outcomes; robots untouched; all suites green.
- T3 Close — verification battery + local gate, PR opened and left unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Triage at HEAD `055edb971`: defect alive in
`wreq_downloader/cookies.rs::parse_retry_after_ms` —
`.unwrap_or(1).saturating_mul(1000)` collapses HTTP-date (past AND future),
garbage, empty, negative and u64-overflow to 1 s, silently. Embeddings stack
(`remote_embedding::retry_after_delay`) already honours dates with a
chrono-compatible zone gate + wide-epoch fallback; robots clamps at 10 s and
never below its base. #3293 (ordering dependency in the issue) already landed:
ceiling composition and events live in `RetryBudget`/`retry.rs`.

L3 — Design: one shared pure parser `infrastructure::retry_after::parse_retry_after(raw, now)`
returning a closed enum (Absent / Empty / DeltaSecs / Overflow / PastDate /
FutureDate(Duration) / Unparsable); the `http_date` machinery moves there
verbatim (`git mv`), embeddings maps the enum back to its current
`Option<Duration>` outcomes with its clamp untouched (Overflow → None, its
current fall-through verdict). Page path: absent/garbage/empty → `None`
(exponential, garbage/empty warn with the case named); delta and future date
clamp at the ladder ceiling (warn names `delta_seconds` / `http_date`);
overflow → ceiling (warn names `overflow`); explicit `0` and past dates →
`backoff(attempt) + jitter(host, path, attempt)`, itself cut at
`RetryBudget::worst_case_wait_ms(attempt)` so the #3293 bound arithmetic is
preserved exactly. Jitter is a pure hash function (no RNG state), in
`[0, backoff_base_ms)`, pinned by exact-value tests. Duplicated header:
`HeaderMap::get` first value wins — declared and pinned with a raw fixture.

L4 — RED observed (commit 1 `a56905d1`): future HTTP-date and `u64` overflow
read as 1 s; garbage honoured 500 ms where the exponential step is 100 ms;
explicit `0` delayed exactly like garbage (1000 ms vs 1000 ms); duplicated
header first-wins pin green. GREEN: shared classifier
`infrastructure::retry_after::parse_retry_after` (`http_date` moved verbatim
via `git mv`, zone/epoch machinery unchanged); page mapping per claim —
future date and overflow clamp at the ladder ceiling, garbage/empty →
`None` (exponential), `0`/past date → floor + deterministic jitter pinned
literally at 433 ms for the fixture (attempt 0, span 1 s), itself cut at
`RetryBudget::worst_case_wait_ms` so the #3293 bound sums are unchanged.
Every anomaly names its `retry_after_case` in the WARN (overflow /
unparsable / empty / http_date / delta_seconds), pinned by capture test.
Embeddings remapped onto the classifier with identical outcomes — frozen
`retry_tests.rs` untouched, suite 46/46; robots untouched, 33/33; wiremock
retry/fetch 27/27; retry_after filter 36/36. `wreq_downloader.rs` held at
629 lines via the one-line `retry_after_for` helper (file-size ratchet);
golden regenerated by script (2 new use sites). Local gate GREEN
(PASS=51 FAIL=0 SKIP=2, exit 0; coverage table parsed, lane code). Risk:
item 3 — the page ladder's honoured-wait semantics change
for the date/garbage/zero/overflow forms (the issue's declared outcomes);
embeddings outcomes preserved by construction and suite. Native assess
over the committed range: medium / `under_budget`, `review_due=false` —
no review lifecycle for this candidate. PR opened and left unmerged per
the owner's 2026-12-08 order (batch merge at the end).

L-post — CI RED after opening (#3380): `Clippy (strict)` failed with
`cognitive complexity (39/30)` on `retry_after_ms`
(`wreq_downloader/retry.rs`) — every other check green, metadata
green. Reproduced locally with the exact CI clippy command (exit
101). Fix: extracted `clamped_retry_after_ms` (clamp + clamp-WARN)
shared by the `DeltaSecs` and `FutureDate` arms; behaviour and WARN
fields unchanged. After: clippy exit 0, fmt 0, lib `retry_after`
tests 36/36, `retry_after_ceiling_test` 24/24 (one intermediate run
lost a known fail-if-flaky spawn-latency test under load; passes on
re-run and in isolation — no retry-until-green claimed for the
record, just the observed flake pattern documented since #3313).
Risk: unchanged (item 3, already declared for this PR).
