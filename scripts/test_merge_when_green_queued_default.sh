#!/usr/bin/env bash
#
# Regression harness for the DEFAULT merge path on a merge-queue base (#3402).
#
# The defect is a property of the MERGE PATH, not of any line of text. On a
# base branch protected by a merge queue, `gh pr merge --<strategy>` does not
# merge: it ENQUEUES (exit 0, the PR stays OPEN, the queue owns the method).
# The script used to delete the remote head branch right after that exit 0,
# which ejected the queue entry and closed the PR WITHOUT merging — observed
# on #3398's first attempt and again on #3407, where it printed
# `RESULT: merged` while GitHub reported `merged=false`.
#
# Properties pinned here:
#   1. a queued PR (OPEN after the merge request, MERGED later) exits 0 with
#      `RESULT: merged`, and the head branch is deleted only AFTER the PR
#      reads MERGED — the event log proves the order;
#   2. a PR that closes without merging exits 3, keeps the branch and prints
#      no RESULT line;
#   3. a non-queue base (MERGED on the first poll) behaves as before: exit 0
#      and the branch is deleted;
#   4. a merge still not landed at the merge-wait deadline exits 4 and keeps
#      the branch;
#   5. an invalid MERGE_WHEN_GREEN_QUEUE_TIMEOUT fails as a bad arg (exit 1)
#      BEFORE any merge request — it is no longer read after the merge.
#
# Offline: fake `gh` records the merge request instead of touching GitHub, a
# fixture drives the PR state after that request, and fake `git` records the
# remote-branch deletion. No network, no real repository state, no cargo.
set -euo pipefail
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REAL_GIT="$(command -v git)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
BIN="$WORK/bin"; STATE="$WORK/state"
mkdir -p "$BIN" "$STATE"

cat > "$BIN/gh" <<'FAKE'
#!/usr/bin/env bash
set -uo pipefail
STATE="${FAKE_STATE:?}"; echo "$*" >> "$STATE/calls"
jqexpr=""; prev=""
for a in "$@"; do [[ "$prev" == "--jq" ]] && jqexpr="$a"; prev="$a"; done
emit() { if [[ -n "$jqexpr" ]]; then printf '%s' "$1" | jq -r "$jqexpr"; else printf '%s\n' "$1"; fi; }
case "${1:-}" in
  repo)
    shift; fields=""
    while [[ $# -gt 0 ]]; do case "$1" in --json) fields="$2"; shift 2;; --jq) shift 2;; *) shift;; esac; done
    case "$fields" in
      nameWithOwner) emit '{"nameWithOwner":"owner/repo"}' ;;
      owner) emit '{"owner":{"login":"owner"}}' ;;
      *) echo "fake: repo $fields" >&2; exit 99 ;;
    esac ;;
  pr)
    sub="${2:-}"; shift 2
    case "$sub" in
      view)
        fields=""
        while [[ $# -gt 0 ]]; do case "$1" in --json) fields="$2"; shift 2;; --jq) shift 2;; *) shift;; esac; done
        case "$fields" in
          state,mergeStateStatus)
            if [[ ! -f "$STATE/merge" ]]; then
              emit "$(cat "$STATE/pr-state.json")"
            else
              echo "poll" >> "$STATE/events"
              n=$(cat "$STATE/polls" 2>/dev/null || echo 0); n=$((n + 1)); echo "$n" > "$STATE/polls"
              total=$(jq 'length' "$STATE/postmerge.json"); idx=$((n - 1)); [[ $idx -ge $total ]] && idx=$((total - 1))
              emit "$(jq -c ".[$idx]" "$STATE/postmerge.json")"
            fi ;;
          title,commits,headRefOid) emit "$(cat "$STATE/pr-meta.json")" ;;
          headRefName) emit '{"headRefName":"fix/queued-default"}' ;;
          headRepositoryOwner) emit '{"headRepositoryOwner":{"login":"owner"}}' ;;
          *) echo "fake: pr view $fields" >&2; exit 99 ;;
        esac ;;
      checks) emit "$(cat "$STATE/checks.json")" ;;
      merge) echo "merge" >> "$STATE/events"; echo "$*" >> "$STATE/merge"; exit 0 ;;
      *) echo "fake: pr $sub" >&2; exit 99 ;;
    esac ;;
  api)
    args="$*"
    if [[ "$args" == *"/protection"* ]]; then emit "$(cat "$STATE/protection.json")"
    else echo "fake: api $args" >&2; exit 99; fi ;;
  *) echo "fake: $*" >&2; exit 99 ;;
esac
FAKE
chmod +x "$BIN/gh"

# The cleanup path shells out to git; the fake records the deletion attempt
# and answers `ls-remote` with a live ref, so "delete" in $STATE/events means
# the SCRIPT asked to delete. Anything else is delegated to the real git.
cat > "$BIN/git" <<'FAKE'
#!/usr/bin/env bash
set -uo pipefail
STATE="${FAKE_STATE:?}"
if [[ "${1:-}" == "ls-remote" ]]; then
  echo "ls-remote" >> "$STATE/events"
  printf 'abc1234500000000000000000000000000000000\trefs/heads/fix/queued-default\n'
  exit 0
fi
if [[ "${1:-}" == "push" && "$*" == *"--delete"* ]]; then
  echo "delete" >> "$STATE/events"
  exit 0
fi
exec "${FAKE_REAL_GIT:?}" "$@"
FAKE
chmod +x "$BIN/git"

reset_state() {
  rm -f "$STATE/polls" "$STATE/merge" "$STATE/calls" "$STATE/events"
  printf '%s' '{"state":"OPEN","mergeStateStatus":"CLEAN"}' > "$STATE/pr-state.json"
  printf '%s' '{"title":"fix(scripts): queued default probe","commits":[{"oid":"abc12345","messageHeadline":"fix(scripts): queued default probe","messageBody":""}],"headRefOid":"abc1234500000000000000000000000000000000"}' > "$STATE/pr-meta.json"
  printf '%s' '{"required_status_checks":{"checks":[{"context":"Validate PR metadata"},{"context":"CI Gate"}]}}' > "$STATE/protection.json"
  printf '%s' '[{"name":"Validate PR metadata","bucket":"pass"},{"name":"CI Gate","bucket":"pass"}]' > "$STATE/checks.json"
}

run_script() {
  env HOME="$WORK/home" TMPDIR="$WORK/tmp" PATH="$BIN:$PATH" FAKE_STATE="$STATE" FAKE_REAL_GIT="$REAL_GIT" \
    bash "$REPO_ROOT/scripts/merge-when-green.sh" "$@" >"$STATE/out" 2>"$STATE/err"
  echo $?
}

run_script_queue_timeout() {
  env HOME="$WORK/home" TMPDIR="$WORK/tmp" PATH="$BIN:$PATH" FAKE_STATE="$STATE" FAKE_REAL_GIT="$REAL_GIT" \
    MERGE_WHEN_GREEN_QUEUE_TIMEOUT=1 \
    bash "$REPO_ROOT/scripts/merge-when-green.sh" "$@" >"$STATE/out" 2>"$STATE/err"
  echo $?
}

run_script_bad_timeout() {
  env HOME="$WORK/home" TMPDIR="$WORK/tmp" PATH="$BIN:$PATH" FAKE_STATE="$STATE" FAKE_REAL_GIT="$REAL_GIT" \
    MERGE_WHEN_GREEN_QUEUE_TIMEOUT=not-a-number \
    bash "$REPO_ROOT/scripts/merge-when-green.sh" "$@" >"$STATE/out" 2>"$STATE/err"
  echo $?
}

fails=0
check() { local desc="$1"; shift; if "$@"; then echo "  OK   $desc"; else echo "  FAIL $desc"; fails=$((fails + 1)); fi; }
event_seq() { tr '\n' ' ' < "$STATE/events" 2>/dev/null; }
no_delete() { ! grep -qx "delete" "$STATE/events"; }
no_result_line() { ! grep -q "RESULT:" "$STATE/out"; }

echo "test_merge_when_green_queued_default: default path on a queued base (offline, #3402)"
mkdir -p "$WORK/home" "$WORK/tmp"

# A: gh pr merge only enqueues; the PR reads OPEN once, then MERGED. The head
# branch must be deleted only after MERGED, and the run must exit 0.
reset_state
printf '%s' '[{"state":"OPEN","mergeStateStatus":"CLEAN"},{"state":"MERGED","mergeStateStatus":"CLEAN"}]' > "$STATE/postmerge.json"
rc="$(run_script 999 --timeout=5)"
check "queued-then-merged -> exit 0" test "$rc" = 0
check "RESULT merged printed" grep -q "RESULT: merged remote_branch=deleted" "$STATE/out"
check "event order merge,poll,poll,ls-remote,delete" test "$(event_seq)" = "merge poll poll ls-remote delete "

# B: PR closes without merging -> exit 3, branch kept, no RESULT line.
reset_state
printf '%s' '[{"state":"OPEN","mergeStateStatus":"CLEAN"},{"state":"CLOSED","mergeStateStatus":"UNKNOWN"}]' > "$STATE/postmerge.json"
rc="$(run_script 999 --timeout=5)"
check "closed-without-merge -> exit 3" test "$rc" = 3
check "error names closed-without-merging" grep -q "closed without merging" "$STATE/err"
check "no RESULT line" no_result_line
check "remote branch never deleted" no_delete

# C: non-queue base regression: MERGED on the first poll, delete right after.
reset_state
printf '%s' '[{"state":"MERGED","mergeStateStatus":"CLEAN"}]' > "$STATE/postmerge.json"
rc="$(run_script 999 --timeout=5)"
check "immediate MERGED -> exit 0" test "$rc" = 0
check "event order merge,poll,ls-remote,delete" test "$(event_seq)" = "merge poll ls-remote delete "

# D: still queued at the deadline -> exit 4, branch kept.
reset_state
printf '%s' '[{"state":"OPEN","mergeStateStatus":"CLEAN"}]' > "$STATE/postmerge.json"
rc="$(run_script_queue_timeout 999 --timeout=5)"
check "queued past deadline -> exit 4" test "$rc" = 4
check "timeout names the kept branch" grep -q "NOT deleted" "$STATE/err"
check "remote branch never deleted on timeout" no_delete
check "no RESULT line on timeout" no_result_line

# E: an invalid merge-wait timeout fails BEFORE any merge request. The old
# script only read this value after `gh pr merge`, so a bad value surfaced
# after the merge had already been enqueued.
reset_state
printf '%s' '[{"state":"MERGED","mergeStateStatus":"CLEAN"}]' > "$STATE/postmerge.json"
rc="$(run_script_bad_timeout 999 --timeout=5)"
check "invalid merge-wait timeout -> exit 1" test "$rc" = 1
check "invalid timeout names the value" grep -q "merge-wait timeout must be a positive integer" "$STATE/err"
check "nothing merged with an invalid timeout" test ! -f "$STATE/merge"

echo "test_merge_when_green_queued_default: FAIL=$fails"
[[ $fails -eq 0 ]]
