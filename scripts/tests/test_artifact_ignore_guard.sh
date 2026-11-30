#!/usr/bin/env bash
# test_artifact_ignore_guard.sh — semantics harness for
# scripts/githooks/artifact-ignore-guard.sh (issue #3133, spec S3).
#
# A guard that cannot go red is the defect this slice exists to close, so the
# harness proves BOTH directions against the REAL guard, each case in its own
# throwaway git repository under mktemp — the live tree is never mutated and
# never read.
#
# What is proven:
#   1. a clean tree with a legitimately untracked NEW SOURCE file passes: the
#      guard's bound is narrow, so work in progress is never denied;
#   2. an untracked `*.profraw` (ignored by .gitignore, the shipped shape)
#      FAILS the guard, which names the file and the class;
#   3. an untracked `lcov.info` in a tree with NO ignore rule also fails: the
#      guard does not depend on .gitignore being correct (S2's independence);
#   4. BOTH artefacts present fail with the COUNT, not just the first match;
#   5. outside a git worktree the guard fails closed instead of passing.
#
# Hermetic: bash + git only. No cargo, no network, no repository state.
#
# NEGATION: an untracked *.profraw must fail; a clean fixture tree must pass.
#
# Usage: bash scripts/tests/test_artifact_ignore_guard.sh
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
GUARD="$ROOT/scripts/githooks/artifact-ignore-guard.sh"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT

PASS=0
FAIL=0

pass() { PASS=$((PASS + 1)); echo "ok   $1"; }
fail() { FAIL=$((FAIL + 1)); echo "FAIL $1"; }

[[ -f $GUARD ]] || { echo "FAIL missing $GUARD"; exit 1; }

# Builds a fixture repository with one tracked file committed, so
# `git ls-files --others` has a real index to work against. Optional $2 is the
# .gitignore content (absent = no ignore rule at all).
new_fixture() { # name [gitignore-content]
  local dir="$SCRATCH/$1"
  mkdir -p "$dir/crates/webfang_core"
  git -C "$dir" init -q .
  printf 'tracked\n' > "$dir/crates/webfang_core/lib.rs"
  if [[ -n ${2-} ]]; then
    printf '%s\n' "$2" > "$dir/.gitignore"
  fi
  git -C "$dir" add -A
  git -C "$dir" -c user.email=harness@example.invalid -c user.name=harness \
    commit -qm 'fixture'
  printf '%s\n' "$dir"
}

run_guard() { # fixture-dir
  ( cd "$1" && bash "$GUARD" )
}

# --- 1. clean tree, with a legitimately untracked source file ---------------
fx="$(new_fixture clean '*.profraw
lcov.info')"
printf 'pub fn new_thing() {}\n' > "$fx/crates/webfang_core/new_module.rs"
if out="$(run_guard "$fx" 2>&1)"; then
  if printf '%s\n' "$out" | grep -q '^OK: artifact-ignore-guard:'; then
    pass "clean tree with an untracked new source file passes"
  else
    fail "clean tree passed without the OK line: $out"
  fi
else
  fail "the guard denied a tree whose only untracked file is new source: $out"
fi

# --- 2. untracked *.profraw, ignored by .gitignore (the shipped shape) ------
: > "$fx/crates/webfang_core/default_4242_0.profraw"
if out="$(run_guard "$fx" 2>&1)"; then
  fail "an untracked *.profraw passed the guard (the ignore rule hid it)"
else
  rc=$?
  [[ $rc -eq 1 ]] || fail "expected exit 1 on an untracked *.profraw, got $rc"
  printf '%s\n' "$out" | grep -q '1 untracked derived artefact' \
    || fail "the guard did not report the artefact count: $out"
  printf '%s\n' "$out" | grep -q 'crates/webfang_core/default_4242_0.profraw' \
    || fail "the guard did not name the offending file: $out"
  pass "an untracked *.profraw fails the guard and is named"
fi

# --- 3. untracked lcov.info in a tree with NO ignore rule -------------------
fx2="$(new_fixture no-ignore)"
: > "$fx2/lcov.info"
if out="$(run_guard "$fx2" 2>&1)"; then
  fail "an untracked lcov.info passed a tree with no .gitignore"
else
  printf '%s\n' "$out" | grep -q 'lcov.info' \
    || fail "the guard did not name lcov.info: $out"
  pass "an untracked lcov.info fails even without an ignore rule"
fi

# --- 4. both classes present: the count, not only the first match -----------
fx3="$(new_fixture both '*.profraw
lcov.info')"
: > "$fx3/crates/webfang_core/default_7_0.profraw"
: > "$fx3/lcov.info"
if out="$(run_guard "$fx3" 2>&1)"; then
  fail "two untracked artefacts passed the guard"
else
  printf '%s\n' "$out" | grep -q '2 untracked derived artefact' \
    || fail "the guard reported the wrong count for two artefacts: $out"
  printf '%s\n' "$out" | grep -q 'lcov.info' \
    || fail "the guard dropped lcov.info from a two-artefact report: $out"
  pass "both artefact classes are reported with their count"
fi

# --- 5. outside a git worktree: fail closed --------------------------------
norepo="$SCRATCH/not-a-repo"
mkdir -p "$norepo"
if out="$(run_guard "$norepo" 2>&1)"; then
  fail "the guard passed outside a git worktree"
else
  printf '%s\n' "$out" | grep -q 'not inside a git worktree' \
    || fail "the guard failed outside a worktree without saying why: $out"
  pass "outside a git worktree the guard fails closed"
fi

echo ""
if (( FAIL > 0 )); then
  echo "FAIL: test_artifact_ignore_guard: $FAIL case(s) failed, $PASS passed"
  exit 1
fi
echo "OK: test_artifact_ignore_guard: $PASS cases verified (clean pass, *.profraw and lcov.info red, bound narrow, non-repo fail-closed)"
