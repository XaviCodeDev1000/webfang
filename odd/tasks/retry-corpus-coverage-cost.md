# Retry corpus coverage and cost (#3313 step 2, F2 gaps)

Branch: feat/retry-corpus-coverage-cost (from origin/main 27b5a1a2d). PR strategy: single PR, Closes part of #3313.
Runner: python3 -m unittest discover -s scripts/tests -p test_analyze_retry_corpus.py

## Specs

Owner order (2026-12-12, H1): additive `coverage_and_cost` JSON section in
scripts/analyze_retry_corpus.py — URLs with outcome, URLs ending 2xx, coverage,
sum of delay_ms, per-span duration, retry dials without eventual success, and
the "mark rate-limited without retrying" counterfactual (lost URLs = clamped
successes; time saved = sum of those retries' delay_ms). Extract delay_ms and
timestamp in load_records. Declare that redirects are not in the trace, so
_dial_ is not _attempt_. Exclude cancelled outcomes while #3467 is open.
Guarantees: no threshold/seed/B/statistics/verdict-label changes; existing JSON
sections byte-identical on the 5 validation corpora and the truncated variant;
synthetic tests with exact triple count; separate module if the file-size gate
covers Python, without widening baselines; do not touch coverage_sim.py.

## Tasks

- T1 Verify in code and conserved traces whether first-attempt 2xx URLs leave a
  classified outcome record; declare the independent coverage source if not.
- T2 Implement scripts/retry_corpus_coverage.py + analyzer wiring + unit tests.
- T3 Byte-identity check of existing sections before/after; open PR; full CI.

## Log

- T1 verified on conserved traces: first-attempt successes leave exactly one
  `attempt outcome=success` record (325 spans in N, 13 in X; all success
  outcomes carry status 200), so coverage is computable from the trace
  alone. Pilot manifest still records the crawl stdout summary per host as
  an independent cross-check.
- T2 implemented: scripts/retry_corpus_coverage.py + 25-line analyzer wiring
  + 2 unit tests (14/14 OK). check_file_size.sh covers crates/*.rs only, so
  Python is not gated; separate module used anyway for a minimal diff.
  coverage_sim.py untouched (blob b2bdf75c...).
- T3 byte-identity: existing JSON sections byte-identical before/after on
  N/P/ME/MS/X + truncated variant (new key stripped, re-dumped equal).
- I0 correction (owner review, new commit): counterfactual aligned to the
  policy "do not retry after a clamped 429" — first clamped 429 triggers;
  lost = triggered spans that would still end in success; attempts/time
  saved = every retry record/delay from the trigger onward in triggered
  spans. Hand cases (a) clamped->success, (b) clamped->retry->success,
  (c) clamped->failure exposed the earlier sequential-join definition
  undercounting (b) and (c); fixed with dedicated unit test (15/15) and
  byte-identity re-proven. Scope declared in PR body: only 429 with
  requested over ceiling; under-ceiling/non-429 unchanged.

L1: Owner message "Revisión del informe y siguiente orden" (2026-12-12): H1 GO
concedido for the F2 gaps PR; preparation requires sibling worktree from
origin/main, feat/* branch, odd/tasks note, feat(infra) commit, Closes part of
#3313. This document is that note. H2/H3/H4 in the same order are report-only
(host verification, JSON-API feasibility study, pilot conditions at 04:30 UTC).
