# 3132 — the session jar store cannot bound parent-domain cookies

branch `fix/3132-session-jar-bounds` · issue #3132 (`status:approved`, `type:bug`) · lane D
Four findings from the native review of #3127 (`review-62fe42db28aa6918`, risk + resilience
+ reliability). That candidate was approved and merged; these were classified as separate
later work, not corrections to it.

The one thing to keep in view the whole way: **the jar's bound is a claim, not a guarantee.**

## Specs

Verbatim from #3132, section "What this issue asks" (1-4) and "Verification for every item" (5).

**S1.** "Decide the parent-domain rule explicitly: either trim by effective domain (RFC 6265
domain-match, not string equality) or state in the store's contract that a parent-domain cookie
survives until the session ends, and test whichever is chosen."

**S2.** "Bound the host index per session, or fold it into the existing LRU/size accounting so
one cap governs both."

**S3.** "Measure the mutex before changing it; if it is hot, shard the store by session key."

**S4.** "Cache the "this scope keeps no jars" decision once, so a non-`session` scope does no
repeated async work per request."

**S5.** "An on-the-wire test or a store-level test that **fails before the change**. Parent-domain
trimming and the host-index bound are both observable through the store's public surface without
touching internals."

## Tasks

Order is fixed by the issue and by `odd/tasks/lane-D.md` D2: findings 1, 2, 4 are corrections;
finding 3 is a measurement with a conditional change.

- **T1** (S1, S5) — Decide and implement the parent-domain rule in `SessionJarStore::trim`.
  Preferred: trim by RFC 6265 domain-match (a cookie for `.example.com` must be evictable when the
  session visited `api.example.com`), because the alternative — documenting that the bound can be
  exceeded — leaves the defect S1 exists to close. A store-level test fails before the change.
- **T2** (S2, S5) — Bound the per-session host index, or fold it into the existing accounting so
  one cap governs jar and index. A store-level test fails before the change.
- **T3** (S3) — MEASURE the mutex first: report the concrete evidence (contention/lock count per
  request, and a timing comparison inside one test binary). Shard only if the measurement says it
  is hot. "The shape is known" is not a measurement. Record the numbers in the report either way;
  a decision not to change needs the numbers that justify it.
- **T4** (S4) — Cache the "this scope keeps no jars" decision so a non-`session` scope does no
  repeated async initialisation per request. A test proves the attempt happens once.
- **T5** (S5) — Every task above ships with its test, and each test is shown RED against the
  pre-change tree. Tests observe the public surface, not internals.

- **T6** (L4, owner-directed) — `rebuild_within_bounds` must not clear the live jar. Build the
  replacement `Jar`, re-add the survivors at their exact scope, then swap the `Arc` held by the
  session entry, all with the store mutex held, so no reader ever observes a jar emptied in place.
  Rewrite the three trim tests to read the jar the store now holds instead of the captured
  pre-trim `Arc`, and keep every existing assertion true.
Commit per task (work-unit commits), tests alongside the behaviour. English only in every
artifact. No `.unwrap()` in production. Files stay under the 500-line ratchet: split, never widen.

## Log

- **L1** (user, verbatim): "Después: D2 (#3132, jar store: dominio padre, hosts sin cota, mutex
  único, bind repetido), en ese orden y midiendo antes de tocar el mutex."
- **L2** — Mission worktree created from `origin/main` at `b68e67f3`; bootstrapped with
  `scripts/lib/worktree_bootstrap.sh` from the D4 branch (the mechanism under construction in
  #3125), so this tree declares its own target and carries its identity manifest.
- **L3** — T3 measured before any change to the mutex: 2 lock acquisitions per request
  (`jar_for` + `trim`, counted over 1 000 cycles with temporary instrumentation, since
  reverted). Under the same 8-thread contention an empty critical section costs 111-118 ns,
  while the whole store cycle costs 13.2-14.3 us and a loopback round trip 52-75 us: two locks
  are 1.6-1.8 % of the store's own per-request cost. 8 concurrent requests on ONE session cost
  21.2-22.5 us against 20.1-20.5 us for eight sessions — and same-session requests must
  serialize on the jar itself whatever the shard key is. Verdict: the mutex is NOT hot; the
  store was not sharded (numbers: `the_store_mutex_is_measured_against_the_work_it_guards`).
- **L4** (owner decision, closes the `R3-1` escalation) — the concurrency window is FIXED, not
  accepted. Verified: it was introduced by this slice (`1c76fc69`), not by #3127, and does not
  exist on `main`. `jar.clear()` and `jar.add()` take separate locks, so between them the shared
  `Arc<Jar>` is read **empty** and a concurrent request of the same session goes out with no
  session cookies. The close is to rebuild into a NEW `Jar` and swap the `Arc` in the entry under
  the store mutex, with no `clear()` in place. Known cost, already measured: the three trim tests
  in `session_jars_tests.rs:193-243` hold the pre-trim `Arc` and must be rewritten to observe what
  the store now holds. `docs/` stays untouched in this slice: the jar scopes belong to lane-c and
  `docs/` stays untouched in this slice: the jar scopes belong to lane-c and
  #3169 is covered there.
- **L5** (T6 implemented, closes L4) — `rebuild_within_bounds` now builds the replacement `Jar`
  (returning it with the survivors' `unaddressed` count) instead of clearing the live one, and
  `SessionJarStore::trim` installs it (`entry.jar = rebuilt`) while it holds the store mutex, so
  no reader can observe an emptied jar. The one-by-one removals stay in place: they only narrow
  the live jar, and a rebuild is reachable only when a cookie cannot be named — at which point the
  live jar is never emptied, because a jar that reached zero cookies is no longer over its bounds.
  The three trim tests in `session_jars_tests.rs` and the three store-level ones now read the jar
  the store hands out AFTER the trim, and
  `a_rebuilt_jar_is_published_already_populated_and_never_emptied_in_place` pins the swap (RED on
  the pre-change tree: `the rebuild must publish a new jar, not refill the live one in place`).
  The mid-trim emptiness itself is a lock-gap defect no single-threaded test can observe
  deterministically; the swap is the property that closes it.
