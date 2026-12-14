#!/usr/bin/env bash
# test_check_shellcheck_baseline.sh — behaviour harness for
# scripts/check_shellcheck_baseline.sh (#3205 hand-off, audit S8).
#
# A baseline gate that cannot fail is indistinguishable from no gate at all,
# and this one has four ways to be wrong instead of one: it can pass a NEW
# finding, pass a STALE entry, pass a baseline line with no reason, or pass a
# tool that never ran. Every case below drives the real gate over a throwaway
# fixture tree and asserts the exit code AND the message, so "red" is always a
# named red rather than a number.
#
# Fixtures are built with `mktemp -d` (the system temp dir, never a path inside
# the worktree) and deleted by the EXIT trap. The linters are the real binaries
# from PATH: a stub would prove the matcher works against the stub's output, not
# against the linter's.
#
# Hermetic: no cargo, no network, no repository writes — every path the gate
# reads is either a fixture or the two baselines this harness hands it.
#
# NEGATION: a NEW finding must fail (exit 1); a STALE entry must fail (exit 1);
# an entry without a reason or a symbol, unreadable baseline, bogus linter
# binary and unparseable linter output must fail closed (exit 2); the clean
# tree and the same findings baselined must pass (exit 0).
# Usage: bash scripts/tests/test_check_shellcheck_baseline.sh
# Skips (loudly, exit 0) when shellcheck or actionlint is not installed.

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
GATE="$REPO_ROOT/scripts/check_shellcheck_baseline.sh"

PASS=0
FAIL=0

ok() {
  PASS=$((PASS + 1))
  echo "OK: $1"
}
bad() {
  FAIL=$((FAIL + 1))
  echo "FAIL: $1"
}

# Resolve the linters the same way the gate does: $SHELLCHECK_BIN /
# $ACTIONLINT_BIN first (the repo-guards download step exports the pinned
# paths to $GITHUB_ENV; they are not on PATH), then PATH. An explicitly set
# variable is honored as-is, bogus or not — the gate then fails closed naming
# it, instead of this harness silently falling back to a different binary.
resolve_linter() { # <env-value> <path-name>
  if [[ -n "$1" ]]; then
    printf '%s' "$1"
  else
    command -v "$2" 2>/dev/null || true
  fi
}
SHELLCHECK_RESOLVED="$(resolve_linter "${SHELLCHECK_BIN:-}" shellcheck)"
ACTIONLINT_RESOLVED="$(resolve_linter "${ACTIONLINT_BIN:-}" actionlint)"
if [[ -z "$SHELLCHECK_RESOLVED" || -z "$ACTIONLINT_RESOLVED" ]]; then
  # Outside CI a missing linter is a loud skip. In CI it is a failure: the
  # download step exports both paths before this harness runs, so reaching
  # here means the wiring broke, and a SKIP exit 0 would be a green lie.
  if [[ -n "${GITHUB_ACTIONS:-}" || -n "${CI:-}" ]]; then
    bad "shellcheck/actionlint not resolvable in CI (SHELLCHECK_BIN='${SHELLCHECK_BIN:-}', ACTIONLINT_BIN='${ACTIONLINT_BIN:-}') — this harness must not skip here"
    exit 1
  fi
  echo "SKIP: shellcheck/actionlint is not installed (mise install) — the gate cannot be exercised"
  exit 0
fi
export SHELLCHECK_BIN="$SHELLCHECK_RESOLVED" ACTIONLINT_BIN="$ACTIONLINT_RESOLVED"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# --- the fixture tree ---------------------------------------------------------
#
# A tree shaped like the repository's lint corpus, small enough to read: one
# script, one workflow, and the two baseline files the gate consumes.
ROOT="$WORK/tree"
mkdir -p "$ROOT/scripts/tests" "$ROOT/scripts/githooks" "$ROOT/.github/workflows"

write_clean_script() {
  cat > "$ROOT/scripts/clean.sh" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
greeting="hello"
printf '%s\n' "$greeting"
SH
}

write_finding_script() {
  cat > "$ROOT/scripts/clean.sh" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
greeting="hello"
dead="never read"
printf '%s\n' "$greeting"
SH
}

write_clean_workflow() {
  cat > "$ROOT/.github/workflows/clean.yml" <<'YML'
name: clean
on: push
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - name: Say hello
        run: |
          echo "hello"
YML
}

write_clean_fuzz() {
  cat > "$ROOT/fuzz.sh" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "fuzz"
SH
}

write_finding_workflow() {
  cat > "$ROOT/.github/workflows/clean.yml" <<'YML'
name: clean
on: push
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - name: Say hello
        run: |
          echo "## Summary" >> $GITHUB_STEP_SUMMARY
YML
}

: > "$ROOT/scripts/shellcheck_baseline.txt"
: > "$ROOT/scripts/actionlint_baseline.txt"
# fuzz.sh is a literal corpus glob (no wildcard): the fixture tree must
# always carry one, or the gate passes a nonexistent filename to shellcheck.
write_clean_fuzz

# expect <name> <expected-rc> <tool> <needle-in-output>...
#
# The needles are the whole assertion for the red cases: a gate that fails with
# exit 1 for the wrong reason (a tool error, a broken fixture) would otherwise
# pass. Every one of them must be present in the output.
expect() {
  local name="$1" want_rc="$2" tool="$3"
  shift 3
  local out rc=0
  out="$(SC_BASELINE_ROOT="$ROOT" bash "$GATE" --tool "$tool" 2>&1)" || rc=$?
  if [[ "$rc" != "$want_rc" ]]; then
    bad "$name: exit $rc, expected $want_rc"
    printf '%s\n' "$out" | sed 's/^/    /'
    return 0
  fi
  local needle
  for needle in "$@"; do
    if ! grep -qF -- "$needle" <<< "$out"; then
      bad "$name: exit $rc as expected, but the output never says '$needle'"
      printf '%s\n' "$out" | sed 's/^/    /'
      return 0
    fi
  done
  ok "$name (exit $rc)"
}

# --- (a) a clean tree passes --------------------------------------------------
write_clean_script
write_clean_workflow
expect "clean tree, shell half" 0 shellcheck "all baselined"
expect "clean tree, actionlint half" 0 actionlint "all baselined"

# --- (b) a NEW finding fails and is named -------------------------------------
write_finding_script
expect "new shellcheck finding" 1 shellcheck \
  "NEW shellcheck finding" "scripts/clean.sh" "SC2034" "not in"
# The same tree with the entry present must pass: that is what proves the case
# above failed on the baseline subtraction and not because the fixture is broken.
printf 'scripts/clean.sh:SC2034:dead   # fixture: accepted for this case only\n' \
  > "$ROOT/scripts/shellcheck_baseline.txt"
expect "the same finding, baselined, passes" 0 shellcheck "all baselined"

# --- (c) a STALE baseline entry fails -----------------------------------------
# The entry is present, the finding is gone: the exemption now exempts nothing.
write_clean_script
expect "stale shellcheck baseline entry" 1 shellcheck \
  "STALE shellcheck baseline entry" "has no matching finding" "Remove that exact line"
: > "$ROOT/scripts/shellcheck_baseline.txt"

# --- (d) a REMOVED entry that is still needed fails ---------------------------
# The baseline may only shrink, which means deleting an entry the tree still
# needs has to be a red gate, not a silent widening of what passes.
write_finding_script
printf 'scripts/clean.sh:SC2034:dead   # fixture\n' > "$ROOT/scripts/shellcheck_baseline.txt"
: > "$ROOT/scripts/shellcheck_baseline.txt"
expect "entry removed while the finding remains" 1 shellcheck \
  "NEW shellcheck finding" "SC2034"
write_clean_script

# --- (e) an entry whose symbol is not on the finding's line is stale ----------
# The substance check: same path, same code, a different variable. Accepting it
# would mean the entry had silently re-bound itself to another finding.
write_finding_script
printf 'scripts/clean.sh:SC2034:not_on_that_line   # fixture\n' \
  > "$ROOT/scripts/shellcheck_baseline.txt"
expect "entry whose symbol is absent from the line" 1 shellcheck \
  "NEW shellcheck finding" "STALE shellcheck baseline entry"
: > "$ROOT/scripts/shellcheck_baseline.txt"
write_clean_script

# --- (f) an entry with no reason is a malformed baseline ----------------------
write_finding_script
printf 'scripts/clean.sh:SC2034:dead\n' > "$ROOT/scripts/shellcheck_baseline.txt"
expect "baseline entry without a reason" 2 shellcheck "has no \`# reason\`"
: > "$ROOT/scripts/shellcheck_baseline.txt"
write_clean_script

# --- (g) an unreadable baseline fails closed ----------------------------------
# A path the gate cannot read must be a red gate, never "no entries, so nothing
# is absorbed, so everything passes": the second half of that sentence is what
# a missing baseline does when the corpus is empty.
write_finding_script
out="$(SC_BASELINE_ROOT="$ROOT" SC_BASELINE_SHELLCHECK="$WORK/absent-baseline.txt" \
  bash "$GATE" --tool shellcheck 2>&1)"
rc=$?
if [[ "$rc" == "2" ]] && grep -qF "cannot read the baseline" <<< "$out"; then
  ok "unreadable baseline fails closed (exit 2, cause named)"
else
  bad "unreadable baseline: exit $rc, expected 2 with a named cause"
  printf '%s\n' "$out" | sed 's/^/    /'
fi
write_clean_script

# --- (h) the actionlint half: new finding, then baselined, then stale ---------
write_finding_workflow
expect "new actionlint finding" 1 actionlint \
  "NEW actionlint finding" ".github/workflows/clean.yml" "SC2086"
printf '.github/workflows/clean.yml:SC2086:Double quote to prevent globbing   # fixture: accepted for this case only\n' \
  > "$ROOT/scripts/actionlint_baseline.txt"
expect "the same actionlint finding, baselined, passes" 0 actionlint "all baselined"
write_clean_workflow
expect "stale actionlint baseline entry" 1 actionlint \
  "STALE actionlint baseline entry" "has no matching finding"
: > "$ROOT/scripts/actionlint_baseline.txt"

# --- (i) a missing linter is a red gate, never a green one --------------------
# The failure mode being closed: "the tool never ran" must not read as "no
# findings". A path that does not exist cannot be silently dropped.
out="$(SC_BASELINE_ROOT="$ROOT" SHELLCHECK_BIN="$WORK/does-not-exist" \
  bash "$GATE" --tool shellcheck 2>&1)"
rc=$?
if [[ "$rc" == "2" ]] && grep -qF "not an executable file" <<< "$out"; then
  ok "a bogus SHELLCHECK_BIN fails closed (exit 2, cause named)"
else
  bad "a bogus SHELLCHECK_BIN: exit $rc, expected 2 with a named cause"
  printf '%s\n' "$out" | sed 's/^/    /'
fi

# --- (k) unparseable shellcheck output fails closed ---------------------------
# A linter that exits 1 but whose output the parser cannot read never ran as
# far as the gate is concerned: with an empty baseline that must be exit 2,
# not "0 findings". The actionlint half already dies closed on this shape.
cat > "$WORK/garbage-shellcheck.sh" <<'SH'
#!/usr/bin/env bash
echo "garbage that is not gcc format"
exit 1
SH
chmod +x "$WORK/garbage-shellcheck.sh"
: > "$ROOT/scripts/shellcheck_baseline.txt"
write_clean_script
out="$(SC_BASELINE_ROOT="$ROOT" SHELLCHECK_BIN="$WORK/garbage-shellcheck.sh" \
  bash "$GATE" --tool shellcheck 2>&1)"
rc=$?
if [[ "$rc" == "2" ]] && grep -qF "no parseable findings" <<< "$out"; then
  ok "unparseable shellcheck output fails closed (exit 2, cause named)"
else
  bad "unparseable shellcheck output: exit $rc, expected 2 with a named cause"
  printf '%s\n' "$out" | sed 's/^/    /'
fi

# --- (l) an entry with an empty or whitespace-only reason is malformed --------
# Case (f) covers a reason that is absent outright. A trailing " #" with
# nothing after it, and trailing spaces with no separator at all, used to
# slip past the same check (the trimmed body no longer equalled the line).
write_finding_script
printf 'scripts/clean.sh:SC2034:dead #\n' > "$ROOT/scripts/shellcheck_baseline.txt"
expect "baseline entry with an empty reason" 2 shellcheck "has no \`# reason\`"
printf 'scripts/clean.sh:SC2034:dead   \n' > "$ROOT/scripts/shellcheck_baseline.txt"
expect "baseline entry with trailing spaces and no reason" 2 shellcheck "has no \`# reason\`"

# --- (m) a shell entry without a symbol is malformed --------------------------
# The shell half anchors each entry to a symbol on the finding's line; an
# entry with no symbol matches any finding of that path+code, which is the
# wildcard the format forbids here. (The actionlint half keeps its optional
# detail: its needle is a substring of the message, not a line anchor.)
printf 'scripts/clean.sh:SC2034 # fixture reason without symbol\n' > "$ROOT/scripts/shellcheck_baseline.txt"
expect "shell baseline entry without a symbol" 2 shellcheck "has no symbol"
: > "$ROOT/scripts/shellcheck_baseline.txt"
write_clean_script

# --- (n) the widened corpus: fuzz.sh and scripts/lib are linted ---------------
# fuzz.sh (repo root) and scripts/lib/*.sh joined the corpus because the lib
# files are production shell — one of them is only executed, never sourced,
# so `-x` following alone would never reach it. A new finding in either
# place must red the gate, and both sides of that are pinned here.
mkdir -p "$ROOT/scripts/lib"
cat > "$ROOT/fuzz.sh" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
flags="$(printf -- '-max_len=1')"
cargo fuzz run "$1" -- $flags
SH
cat > "$ROOT/scripts/lib/lib.sh" <<'SH'
#!/usr/bin/env bash
dead="never read"
printf '%s\n' "x"
SH
expect "new findings in fuzz.sh and scripts/lib" 1 shellcheck \
  "fuzz.sh" "SC2086" "scripts/lib/lib.sh" "SC2034"
printf 'fuzz.sh:SC2086:flags # fixture\nscripts/lib/lib.sh:SC2034:dead # fixture\n' \
  > "$ROOT/scripts/shellcheck_baseline.txt"
expect "widened-corpus findings, baselined, pass" 0 shellcheck "all baselined"
rm -f "$ROOT/scripts/lib/lib.sh"
write_clean_fuzz
: > "$ROOT/scripts/shellcheck_baseline.txt"
write_clean_script

# --- (j) the real tree: the baselines this repository ships hold --------------
# The fixture cases prove the gate can fail; this one proves it is green on the
# tree it is wired into, so a red CI is a real finding and not the gate itself.
out="$(bash "$GATE" 2>&1)"
rc=$?
if [[ "$rc" == "0" ]] && grep -qF "shellcheck gate holds" <<< "$out" \
  && grep -qF "actionlint gate holds" <<< "$out"; then
  ok "the repository's own baselines hold"
else
  bad "the repository's own baselines do not hold (exit $rc)"
  printf '%s\n' "$out" | sed 's/^/    /'
fi

echo
if [[ "$FAIL" -ne 0 ]]; then
  echo "check_shellcheck_baseline: $PASS passed, $FAIL FAILED."
  exit 1
fi
echo "check_shellcheck_baseline: all $PASS checks passed."
