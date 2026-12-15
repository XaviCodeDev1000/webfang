#!/usr/bin/env bash
# test_check_gh_pr_list_limit.sh — semantics harness for
# scripts/check_gh_pr_list_limit.sh (A-4z Z9).
#
# The gate is a text scan, and the repo's standard for a scan gate is
# that it must be able to fail: this harness runs the gate against
# mktemp fixtures and proves, offline and with no repo state touched,
# that:
#
#   1. a flagged `gh pr list` PASSES (spaced and `=`-joined `--limit`);
#   2. an unflagged one FAILS — including the real pre-fix shape, where
#      the flag's absence is only visible after joining the continuation
#      line that carries `--jq`;
#   3. a `--limit` on the CONTINUATION line passes (joining is
#      load-bearing, in both directions);
#   4. mentions do not fire: a full-line comment, an `err "..."` message
#      and an echoed string all carry the words without invoking;
#   5. the segment rule fails closed: a `--limit` belonging to another
#      command on the same line, a `--limit` mentioned only in a trailing
#      comment, and a `--limitations` lookalike never excuse the call;
#   6. workflow YAML is scanned too (a `run: |` block fires);
#   7. a tree missing a scan dir FAILS (fail closed, never a skip);
#   8. the REAL tree passes — the baseline is a case here, not a manual
#      run, so it re-verifies on every CI run.
#
# Case 4 is the one that matters most for false positives: the two real
# call sites sit next to `err "gh pr list failed: ..."` messages and
# comments that spell the command out, and a gate that fired on those
# would block the tree on day one.
#
# NEGATION: replace scripts/check_gh_pr_list_limit.sh with `exit 0` and
# every FAILS case below turns green — the harness goes red, which is
# the property scripts/test_guard_coverage.sh mutations rely on.

set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
GATE="$REPO_ROOT/scripts/check_gh_pr_list_limit.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

passed=0
failed=0

make_tree() {
  local root="$1"
  mkdir -p "$root/scripts" "$root/.github/workflows"
}

# assert_case <name> <expect PASS|FAILS> <repo-relative-path> <<'EOF' ... EOF
assert_case() {
  local name="$1" expect="$2" relpath="$3" root
  root="$WORK/$name"
  rm -rf "$root"
  make_tree "$root"
  mkdir -p "$root/$(dirname "$relpath")"
  cat > "$root/$relpath"
  local out rc
  out="$(CHECK_GH_PR_LIST_LIMIT_ROOT="$root" bash "$GATE" 2>&1)"
  rc=$?

  if [ "$expect" = "PASS" ]; then
    if [ "$rc" -eq 0 ]; then
      printf '  ok   %-46s PASS (gate accepted)\n' "$name"
      passed=$((passed + 1))
    else
      printf '  FAIL %-46s expected PASS, got rc=%s\n%s\n' "$name" "$rc" "$out"
      failed=$((failed + 1))
    fi
    return
  fi

  if [ "$rc" -ne 0 ]; then
    printf '  ok   %-46s FAILS (gate fired)\n' "$name"
    passed=$((passed + 1))
  else
    printf '  FAIL %-46s expected FAILS, got rc=%s\n%s\n' "$name" "$rc" "$out"
    failed=$((failed + 1))
  fi
}

echo "check_gh_pr_list_limit semantics harness"

# --- 1. flagged shapes PASS -------------------------------------------------
assert_case flagged_passes PASS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
rows="$(gh pr list --state open --limit 100 --json number)"
EOF

assert_case equals_limit_passes PASS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
rows="$(gh pr list --state open --limit=50 --json number)"
EOF

# --- 2/3. continuations, both directions ------------------------------------
assert_case continuation_flag_passes PASS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
rows="$(gh pr list --state open \
  --limit 100 --json number,headRefName \
  --jq '.[] | @tsv')"
EOF

assert_case continuation_unflagged_fails FAILS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
rows="$(gh pr list --state open --json number,headRefName \
  --jq '.[] | @tsv')"
EOF

assert_case unflagged_fails FAILS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
gh pr list --state open --json number
EOF

# --- 4. mentions do not fire -------------------------------------------------
assert_case comment_mention_passes PASS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
# gh pr list without --limit reads only the first window of 30.
rows="$(gh pr list --state open --limit 100 --json number)"
EOF

assert_case message_strings_pass PASS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
err "gh pr list failed: the Release PR cannot be discovered."
echo 'gh pr list --state open would go here'
rows="$(gh pr list --state open --limit 100 --json number)"
EOF

assert_case inline_comment_after_flagged_passes PASS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
rows="$(gh pr list --state open --limit 100 --json number)" # gh pr list window
EOF

# --- 5. fail-closed segment/token rules --------------------------------------
assert_case limit_in_other_segment_fails FAILS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
gh pr list --state open --json number; echo --limit 5
EOF

assert_case limit_only_in_trailing_comment_fails FAILS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
gh pr list --state open --json number # add --limit here later
EOF

assert_case limitations_lookalike_fails FAILS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
gh pr list --state open --limitations yes --json number
EOF

# --- 6. workflows are scanned too --------------------------------------------
assert_case workflow_unflagged_fails FAILS ".github/workflows/probe.yml" <<'EOF'
name: Probe
on: [pull_request]
jobs:
  probe:
    runs-on: ubuntu-latest
    steps:
      - run: |
          gh pr list --state open --json number
EOF

assert_case workflow_flagged_passes PASS ".github/workflows/probe.yml" <<'EOF'
name: Probe
on: [pull_request]
jobs:
  probe:
    runs-on: ubuntu-latest
    steps:
      - run: |
          gh pr list --state open --limit 100 --json number
EOF

assert_case workflow_step_name_passes PASS ".github/workflows/probe.yml" <<'EOF'
name: Probe
on: [pull_request]
jobs:
  probe:
    runs-on: ubuntu-latest
    steps:
      - name: gh pr list limit gate
        run: |
          gh pr list --state open --limit 100 --json number
EOF

assert_case workflow_named_step_unflagged_run_fails FAILS ".github/workflows/probe.yml" <<'EOF'
name: Probe
on: [pull_request]
jobs:
  probe:
    runs-on: ubuntu-latest
    steps:
      - name: gh pr list limit gate
        run: |
          gh pr list --state open --json number
EOF

assert_case pr_view_not_list_passes PASS "scripts/lookup.sh" <<'EOF'
#!/usr/bin/env bash
meta="$(gh pr view 42 --json title)"
EOF

# --- 7. missing scan dir fails closed -----------------------------------------
root="$WORK/missing_workflows_dir"
rm -rf "$root"
mkdir -p "$root/scripts"
printf '#!/usr/bin/env bash\ngh pr list --state open --limit 100\n' >"$root/scripts/lookup.sh"
out="$(CHECK_GH_PR_LIST_LIMIT_ROOT="$root" bash "$GATE" 2>&1)"
rc=$?
if [ "$rc" -ne 0 ]; then
  printf '  ok   %-46s FAILS (gate fired)\n' "missing_workflows_dir_fails"
  passed=$((passed + 1))
else
  printf '  FAIL %-46s expected FAILS, got rc=%s\n%s\n' "missing_workflows_dir_fails" "$rc" "$out"
  failed=$((failed + 1))
fi

# --- 8. the real tree is the baseline -----------------------------------------
out="$(bash "$GATE" 2>&1)"
rc=$?
if [ "$rc" -eq 0 ]; then
  printf '  ok   %-46s PASS (gate accepted)\n' "real_tree_passes"
  passed=$((passed + 1))
else
  printf '  FAIL %-46s expected PASS, got rc=%s\n%s\n' "real_tree_passes" "$rc" "$out"
  failed=$((failed + 1))
fi

echo
if [ "$failed" -eq 0 ]; then
  echo "test_check_gh_pr_list_limit: PASS ($passed cases)"
  exit 0
fi
echo "test_check_gh_pr_list_limit: FAIL ($failed of $((passed + failed)) cases)"
exit 1
