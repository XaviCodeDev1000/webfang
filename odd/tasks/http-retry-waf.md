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

>>>>>>> origin/main
