#!/usr/bin/env bash
#
# test_local_action_order.sh — semantics harness for
# scripts/check_local_action_order.sh (webfang#3187 / PR #3187's 4-second red).
#
# Hermetic: every case builds a throwaway fixture tree under `mktemp -d` and
# points the guard at it through CHECK_LOCAL_ACTION_ORDER_ROOT, so the real
# `.github/workflows` is never read or written. No cargo, no network, no YAML
# tool: the fixtures are literal workflow files.
#
# What it pins — the contract of the guard, case by case:
#   1  correct order (checkout, then the local action)        -> exit 0
#   2  local action BEFORE checkout                           -> exit 1, names the job
#   3  local action with NO checkout                          -> exit 1
#   4  no local action at all                                 -> exit 0
#   5  a `steps:` shape the scanner cannot read (flow style)  -> exit 1,
#                                                               fail closed, names the file
#   6  `.github/actions/*/action.yml` is NOT scanned           -> exit 0 even
#                                                               though that file
#                                                               would violate the rule
#   7  zero workflows found                                   -> exit 1 (fail closed)
#
# NEGATION: cases 2, 3, 5 and 7 go RED when the guard is replaced by `exit 0`
# — that is the point of this harness: the guard has to be able to fail.
#
# Deliberately NOT a case: an unreadable workflow file. Permissions are not
# portable across CI containers (root reads a 000-mode file), so a fixture
# cannot prove that branch on every runner; the check itself is a plain
# `[[ -r ]]` test and is reported on stdout, not inferred.
#
# Exit code: 0 when every case holds, 1 otherwise.
#
# Usage: bash scripts/tests/test_local_action_order.sh

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
GUARD="$ROOT/scripts/check_local_action_order.sh"

PASS=0
FAIL=0

ok() {
  PASS=$((PASS + 1))
  echo "  OK   $1"
}

bad() {
  FAIL=$((FAIL + 1))
  echo "  FAIL $1"
}

check_eq() { # label expected actual
  if [[ "$2" == "$3" ]]; then ok "$1"; else bad "$1 — expected [$2], got [$3]"; fi
}

check_contains() { # label needle haystack
  case "$3" in
    *"$2"*) ok "$1" ;;
    *) bad "$1 — '$2' not found in output: $(printf '%s' "$3" | head -3 | tr '\n' ' ')" ;;
  esac
}

[[ -f "$GUARD" ]] || { echo "guard not found: $GUARD" >&2; exit 1; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# new_fixture <name> -> prints the fixture root and creates .github/workflows.
new_fixture() {
  local dir="$WORK/$1"
  mkdir -p "$dir/.github/workflows"
  printf '%s\n' "$dir"
}

# run_guard <fixture-root> -> prints "<exit code>\n<combined output>"
run_guard() {
  local dir="$1" out rc
  out="$(CHECK_LOCAL_ACTION_ORDER_ROOT="$dir" bash "$GUARD" 2>&1)"
  rc=$?
  printf '%s\n%d\n' "$out" "$rc"
}

split_result() { # combined "<output>\n<rc>"
  OUT="$(head -n -1 <<<"$1")"
  RC="$(tail -1 <<<"$1")"
}

echo "test_local_action_order: semantics matrix for $GUARD"

# ─── case 1: local action AFTER actions/checkout ────────────────────────────
F="$(new_fixture ok)"
cat > "$F/.github/workflows/ci.yml" <<'YAML'
name: CI
on: [push]
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
      - uses: ./.github/actions/setup-rust-env
        with:
          toolchain: stable
      - name: Run tests
        # A comment inside a step body must not be mistaken for a step item.
        run: cargo nextest run
YAML
split_result "$(run_guard "$F")"
check_eq "correct order (checkout then local action) -> exit 0" "0" "$RC"
check_contains "correct order -> reports the scan" "OK: check_local_action_order" "$OUT"

# ─── case 2: local action BEFORE actions/checkout ───────────────────────────
F="$(new_fixture local-before-checkout)"
cat > "$F/.github/workflows/ci.yml" <<'YAML'
name: CI
on: [push]
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: ./.github/actions/setup-rust-env
        with:
          toolchain: stable
      - uses: actions/checkout@v4
YAML
split_result "$(run_guard "$F")"
check_eq "local action before checkout -> exit 1" "1" "$RC"
check_contains "local action before checkout -> names the job" "job 'build'" "$OUT"
check_contains "local action before checkout -> names the action" "./.github/actions/setup-rust-env" "$OUT"
check_contains "local action before checkout -> says it is BEFORE checkout" "BEFORE its first actions/checkout" "$OUT"

# ─── case 3: local action in a job with NO checkout ─────────────────────────
F="$(new_fixture no-checkout)"
cat > "$F/.github/workflows/lint.yml" <<'YAML'
name: Lint
on: [push]
jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - name: Prepare toolchain
        uses: ./.github/actions/setup-rust-env
      - run: echo ok
YAML
split_result "$(run_guard "$F")"
check_eq "local action with no checkout -> exit 1" "1" "$RC"
check_contains "local action with no checkout -> names the job" "job 'lint'" "$OUT"
check_contains "local action with no checkout -> says no checkout step" "declares no actions/checkout step" "$OUT"

# ─── case 4: no local action at all ─────────────────────────────────────────
F="$(new_fixture no-local-action)"
cat > "$F/.github/workflows/docs.yml" <<'YAML'
name: Docs
on: [push]
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/upload-artifact@v4
        with:
          name: book
          path: book/
YAML
split_result "$(run_guard "$F")"
check_eq "no local action -> exit 0" "0" "$RC"

# ─── case 5: a shape the scanner cannot read fails CLOSED ───────────────────
# `steps: [...]` is valid YAML and a valid workflow shape, but it is not the
# block sequence this scanner reads. Guessing about step order here is exactly
# what the guard must never do, so the unknown shape is a failure that names
# the file — a silent pass on an unparsed file is the defect this guard exists
# to prevent.
F="$(new_fixture unreadable-shape)"
cat > "$F/.github/workflows/weird.yml" <<'YAML'
name: Weird
on: [push]
jobs:
  build:
    runs-on: ubuntu-latest
    steps: [{uses: actions/checkout@v4}]
YAML
split_result "$(run_guard "$F")"
check_eq "unreadable steps shape -> exit 1 (fail closed)" "1" "$RC"
check_contains "unreadable steps shape -> names the file" ".github/workflows/weird.yml" "$OUT"
check_contains "unreadable steps shape -> says it cannot be scanned" "cannot be scanned" "$OUT"

# ─── case 6: `.github/actions/*/action.yml` is not a workflow ───────────────
# The composite's own steps are entries in someone else's job, and its file is
# resolved before that job's first step. This file would violate the rule if it
# were scanned as a workflow; the job that calls it is clean, so the guard must
# stay green — and it must say what it scanned.
F="$(new_fixture composite-not-workflow)"
mkdir -p "$F/.github/actions/setup-rust-env"
cat > "$F/.github/actions/setup-rust-env/action.yml" <<'YAML'
name: setup-rust-env
runs:
  using: composite
  steps:
    - uses: ./.github/actions/another-local
    - uses: actions/checkout@v4
YAML
cat > "$F/.github/workflows/ci.yml" <<'YAML'
name: CI
on: [push]
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: ./.github/actions/setup-rust-env
YAML
split_result "$(run_guard "$F")"
check_eq "composite action file is not scanned as a workflow -> exit 0" "0" "$RC"
check_contains "composite action file is not scanned -> only the workflow counted" "1 workflow(s) scanned" "$OUT"

# ─── case 7: zero workflows is a failure, never a clean pass ────────────────
F="$(new_fixture no-workflows)"
split_result "$(run_guard "$F")"
check_eq "zero workflows -> exit 1 (fail closed)" "1" "$RC"
check_contains "zero workflows -> says none were found" "no workflow found" "$OUT"

echo "test_local_action_order: PASS=$PASS FAIL=$FAIL"
if (( FAIL > 0 )); then
  exit 1
fi
