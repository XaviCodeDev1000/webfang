#!/usr/bin/env bash
# test_mutant_timeout.sh — a TIMEOUT mutant must red the PR-diff aggregator (#3423).
#
# cargo-mutants reports four relevant outcomes in the shard text: caught,
# MISSED (survived), TIMEOUT (the mutated test ran to the --timeout ceiling
# and was killed), and unviable. A timeout is NOT caught with evidence: the
# test never reached a verdict. Issue #3423 measured a TIMEOUT mutant in
# origin_floor.rs (run 48417143518: 18 caught, 0 missed, 1 timeout) leaving
# the required `cargo-mutants (PR diff)` job green, because the aggregator
# in .github/workflows/mutants.yml counts only the MISSED token.
#
# This harness drives the REAL aggregator: it extracts the `Summarize
# survivors` run block of the `mutants-pr` job from mutants.yml (never a
# copy maintained here), substitutes the GitHub expressions with fixture
# values, and runs it against synthetic shard-result files. Cases:
#   TIMEOUT-only shard  -> aggregator must exit non-zero (reds the job)
#   MISSED shard        -> aggregator must exit non-zero (pre-existing)
#   clean shard         -> aggregator must exit zero (control)
# If extraction degrades (no counting logic found, GitHub expressions left),
# the harness fails loud instead of passing vacuously.
#
# The fix this pins lives in mutants.yml: its PR aggregator counts the TIMEOUT
# token alongside MISSED. The cases below pin that counting against the real
# extracted block: TIMEOUT-only and MISSED-only shards exit non-zero, a clean
# shard exits zero.
#
# Usage: bash scripts/test_mutant_timeout.sh
# Env:   MUTANTS_YML  path to mutants.yml (default: repo-relative)

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MUTANTS_YML="${MUTANTS_YML:-$SCRIPT_DIR/../.github/workflows/mutants.yml}"

PASS=0
FAIL=0
ok() { PASS=$((PASS + 1)); printf '  ok   %s\n' "$1"; }
bad() { FAIL=$((FAIL + 1)); printf '  FAIL %s\n' "$1"; }

if [[ ! -f "$MUTANTS_YML" ]]; then
  echo "harness: mutants.yml not found at $MUTANTS_YML" >&2
  exit 2
fi

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT

# --- extract the real PR aggregator run block ----------------------------------
# awk state machine: enter at the `mutants-pr:` job, find its first
# `- name: Summarize survivors`, then its `run: |`, then collect the block
# (lines indented past the run key) dedented by 10 spaces. Stops at the next
# job-level or step-level key dedented to <=8 spaces.
awk '
  /^  mutants-pr:$/ { in_job = 1; next }
  in_job && /^  [a-z][a-z0-9_-]*:$/ { in_job = 0 }
  in_job && /^      - name: Summarize survivors$/ { in_step = 1; next }
  in_step && /^        run: \|$/ { in_block = 1; next }
  in_block && /^          / { print substr($0, 11); next }
  in_block { exit }
' "$MUTANTS_YML" >"$T/aggregator.raw.sh"

if [[ ! -s "$T/aggregator.raw.sh" ]]; then
  echo "harness: extraction produced nothing — the mutants-pr Summarize step moved?" >&2
  exit 2
fi

# Substitute the GitHub expressions the block reads with fixture values:
# prepare succeeded with exactly one shard, shards succeeded, PR event.
sed \
  -e 's/\${{ needs\.mutants-pr-prepare\.result }}/success/g' \
  -e 's/\${{ needs\.mutants-pr-prepare\.outputs\.shard_count }}/1/g' \
  -e 's/\${{ github\.event_name }}/pull_request/g' \
  -e 's/\${{ needs\.mutants-pr-shards\.result }}/success/g' \
  "$T/aggregator.raw.sh" >"$T/aggregator.sh"

# The needle is assembled from a $ literal so no $ sits inside single quotes
# (SC2016): the GitHub expression opener is data here, not an expansion.
DOLLAR='$'
GH_OPEN="${DOLLAR}{{"
if grep -qF "$GH_OPEN" "$T/aggregator.sh"; then
  bad "extraction: unsubstituted GitHub expressions remain (harness would measure the wrong thing)"
else
  ok "extraction: all GitHub expressions substituted"
fi
if grep -q 'TOTAL' "$T/aggregator.sh" && grep -q 'grep -c' "$T/aggregator.sh"; then
  ok "extraction: the aggregator counting logic is present"
else
  bad "extraction: counting logic not found in the extracted block"
fi

# --- fixture runner --------------------------------------------------------------
run_case() {
  local name="$1" shard_body="$2" want_rc="$3"
  local dir="$T/$name"
  mkdir -p "$dir/mutants-results"
  printf '%s\n' "$shard_body" >"$dir/mutants-results/mutants-pr-0.txt"
  local rc=0
  (
    cd "$dir" || exit 127
    GITHUB_STEP_SUMMARY="$dir/summary.md" bash "$T/aggregator.sh"
  ) >"$dir/out.log" 2>&1 || rc=$?
  if [[ "$rc" -eq "$want_rc" ]]; then
    ok "$name: aggregator exited $rc as required"
  else
    bad "$name: aggregator exited $rc, expected $want_rc (see below)"
    sed 's/^/    | /' "$dir/out.log"
  fi
}

# TIMEOUT-only: the #3423 shape. One TIMEOUT line, zero MISSED lines; the
# summary line cargo-mutants prints uses lowercase "timeouts" and must not
# be what saves or dooms the case.
run_case timeout-only 'TIMEOUT crates/webfang_core/src/application/crawler/origin_floor.rs:240:24:
replace >= with < in PerOriginFloor::until_ready_or_cancel_observed
in 90s build + 300s test
1 mutants tested in 5m: 0 caught, 0 missed, 1 timeouts' 1

# MISSED: the pre-existing survivor token must keep redding (preserve).
run_case missed-only 'MISSED crates/webfang_core/src/application/crawler/origin_floor.rs:240:24:
replace >= with < in PerOriginFloor::until_ready_or_cancel_observed
1 mutants tested in 5m: 0 caught, 1 missed, 0 timeouts' 1

# Clean control: caught only, no survivor token of either kind.
run_case clean 'CAUGHT crates/webfang_core/src/application/crawler/origin_floor.rs:240:24:
replace >= with < in PerOriginFloor::until_ready_or_cancel_observed
1 mutants tested in 5m: 1 caught, 0 missed, 0 timeouts' 0

printf '\nharness: %d ok, %d fail\n' "$PASS" "$FAIL"
[[ "$FAIL" -eq 0 ]] || exit 1
echo "a TIMEOUT mutant reds the PR-diff aggregator: a timeout is not caught (#3423)"
