#!/usr/bin/env bash
# merge-when-green.sh — wait for required CI checks to pass, then merge.
#
# Usage:
#   scripts/merge-when-green.sh <PR-NUMBER>
#   scripts/merge-when-green.sh <PR-NUMBER> --dry-run
#   scripts/merge-when-green.sh <PR-NUMBER> --merge     # merge commit (batch PRs)
#   scripts/merge-when-green.sh <PR-NUMBER> --squash    # explicit default
#   scripts/merge-when-green.sh <PR-NUMBER> --queue     # enqueue via the merge queue
#   scripts/merge-when-green.sh <PR-NUMBER> --queue --queue-timeout=7200
#   scripts/merge-when-green.sh <PR-NUMBER> --timeout=1800   # large PRs w/ slow jobs (#1206)
#   MERGE_WHEN_GREEN_TIMEOUT=1800 scripts/merge-when-green.sh <PR-NUMBER>  # same via env
#
# Behavior:
#   0. If the PR is ALREADY MERGED (state == MERGED), reports "already merged"
#      and exits 0: the merge already happened, so there is nothing to wait for
#      and nothing to merge. GitHub answers mergeStateStatus=UNKNOWN for a
#      closed PR FOREVER (the mergeability of a closed PR is never computed),
#      so the UNKNOWN retry loop used to burn its 90s window and then FAIL on a
#      PR whose merge was already done (#1970). `state` is the field that tells
#      the two apart, and it is read in the SAME call as mergeStateStatus.
#   1. Refuses a merge whose strategy would LOSE a breaking declaration. A
#      breaking marker is canonical only as `type!:` or `type(scope)!:` in a
#      subject, and it must survive in the surface the strategy keeps:
#        --squash, 1 commit   -> the commit subject (the PR title is dropped)
#        --squash, 2+ commits -> the PR title       (commit subjects collapse)
#        --merge              -> every branch commit (the PR title is dropped)
#      #2321 measured the 1-commit squash case: the subject comes from the
#      commit, not the title. The guard runs BEFORE the wait AND again at the
#      merge boundary, so a title edit or a new push during the wait cannot
#      slip a marker off the kept surface (#2081, #2320). A `BREAKING CHANGE:`
#      footer alone does not satisfy the gate.
#      DEFENSE IN DEPTH (#2328): the same invariant is also the required CI
#      check `breaking-surface` (pr-validation.yml), evaluated on the PR head
#      and on the merge_group entry — it closes the TOCTOU window between the
#      merge-boundary re-validation and the actual enqueue/merge, and covers
#      merges that never run this script (UI, plain `gh pr merge`). The matrix
#      both consumers apply lives in scripts/breaking_surface_lib.sh.
#   2. Reads the required status-check contexts from branch protection, then polls
#      `gh pr checks --json name,bucket` until EVERY one of them has REPORTED with
#      a terminal bucket, and all report `pass`. Waiting on
#      `gh pr checks --watch --required` alone is not enough: it evaluates against
#      the checks reported so far, so right after a push it can declare GREEN from a
#      subset while a slow aggregator context has not been queued yet (#1011). If
#      the required-context list cannot be read, it falls back to that older watch
#      behaviour and says so on stderr. That fallback is bounded by the SAME
#      effective deadline as the polling branch (B46): a deadline that applies to
#      one branch only is not a deadline.
#   3. Verifies mergeStateStatus is CLEAN or UNSTABLE (not BEHIND, BLOCKED, or
#      CONFLICT). UNSTABLE with required checks green is this repo's normal
#      green state: several jobs are skipped by design on PRs (Deploy Docs,
#      Miri shards), and each SKIPPED pushes the state to UNSTABLE (#823).
#   4. Merges with `gh pr merge --squash` (default) or `gh pr merge --merge` when
#      `--merge` is passed, then deletes the remote head
#      branch for same-owner PRs. Local branch/worktree cleanup is left to the
#      post-merge runbook (see 'Post-merge runbook' below). A remote-cleanup
#      failure never changes the exit code; it is reported on stdout as
#      `cleanup: failed branch=<name> reason=<reason>` (#1072).
#      With --queue, `gh pr merge` ENQUEUES the PR instead (no strategy flag:
#      the queue owns the merge method), waits for the queue to merge it, and
#      only then runs the same remote cleanup. BEHIND is not fatal in queue
#      mode: the queue builds the entry against the current base.
#      The DEFAULT path confirms the terminal MERGED state before any cleanup
#      too (#3402): on a queue-protected base `gh pr merge --<strategy>` only
#      enqueues (exit 0, PR stays OPEN), so deleting the head branch there
#      ejects the queue entry and closes the PR unmerged. The script polls the
#      PR state — bounded by the same merge-wait timeout as --queue — and only
#      deletes the branch once GitHub reports MERGED. A PR that closes without
#      merging exits 3 with the branch kept; a merge still not landed at the
#      deadline exits 4 with the branch kept. An entry the queue EJECTS stays
#      OPEN, so the default path cannot tell it from a slow queue and waits for
#      the deadline: re-run with --queue to get the ejection verdict (exit 2).
#
# Exit codes:
#   0  PR merged, OR the PR was already merged (nothing to do — step 0). A
#      remote-branch cleanup failure after a successful merge also
#      exits 0 — by design: a non-zero exit post-merge teaches callers the
#      merge failed and re-arms the #819 retry trap (double merge), which is
#      worse than a stale branch. Parse the `cleanup: failed` stdout line
#      instead (#1072).
#   1  Invalid arguments (including --squash together with --merge) or missing gh.
#   2  Required check FAILED, was CANCELLED, or SKIPPED.
#   3  All checks green but merge state is not mergeable (e.g. BEHIND outside
#      queue mode; in --queue mode the queue handles BEHIND). A PR that closes
#      without merging after the merge request also exits 3, with the remote
#      head branch KEPT (#3402).
#   4  gh command failure (network, auth, etc.), a required context that never
#      reported before the deadline, or a merge that had not landed by the
#      merge-wait deadline (the remote head branch is KEPT, #3402).
#   5  Refused: the PR declares a breaking change in a surface the chosen
#      strategy would DROP, the marker is malformed (`type!(scope):`), or it is
#      only a `BREAKING CHANGE:` footer. Nothing was merged. Put a canonical
#      `!` on the kept surface, or choose the other strategy. See #2081, #2320.
#
# Notes:
#   - Respects branch protection: uses `gh pr merge --squash` (or `--merge`), NOT
#     --admin, NOT the synchronous PUT bypass. Required checks must be green before
#     merge.
#   - An already merged PR is NOT a failure. The desired state is reached, so the
#     script says "already merged" and exits 0 — no wait, no second merge (#1970).
#     Re-running the script on a merged PR is normal (the runbook asks for
#     `gh pr view` afterwards) and must not burn the 90s UNKNOWN window nor
#     report a failure. No new exit code: a caller would have to learn a second
#     table for a state the repo already calls "merged".
#   - `--merge` exists for batch PRs (see AGENTS.md "Batch merge of multiple green
#     PRs"): squashing N independent fixes into one commit destroys per-fix revert
#     granularity, so a batch needs a merge commit. It is the same merge with a
#     different strategy flag — every guard above still applies. `--squash` stays
#     the default so no existing invocation changes behaviour.
#   - The breaking-marker guard (step 1) has NO override flag on purpose. A
#     bypass would re-arm exactly the silent failure it exists to stop: the
#     release would ship as a patch and nobody would notice until the tag was
#     public. The marker is a property of the branch, so the remedy is always
#     available — move the canonical `!` to the surface the chosen strategy
#     keeps. `--merge` is one way (it also preserves commit markers), never a
#     mandatory recipe.
#   - Never passes `--delete-branch`: in the worktree flow the head branch is
#     checked out in a sibling worktree, and Git refuses to delete a branch that
#     is any worktree's HEAD (linked-worktree invariant). `gh` would return
#     rc=1 after a successful merge trying to delete the local branch. Remote
#     cleanup here + local cleanup in the runbook keep exit codes truthful.
#   - Does NOT auto-rebase if BEHIND. The maintainer should rebase and re-push,
#     then re-run the script. Single maintainer, ~30s, no automation needed.
#   - Requires `gh` authenticated with repo scope.
#   - After an actual merge, prints one machine-parseable RESULT line last on
#     stdout: `RESULT: merged remote_branch=<deleted|absent|stale>` — deleted:
#     remote head branch deleted; absent: head ref already gone (or fork PR — no
#     head ref on origin to delete); stale: head ref could not be deleted, or its
#     absence could not be verified. Cleanup-failure lines (`cleanup: failed
#     branch=<name> reason=<reason>`, contract defined in #1161), if any,
#     precede the RESULT line, so the machine stream may hold two lines. Every
#     post-merge path still exits 0 (#819); automation must parse these markers,
#     not prose, to learn the cleanup outcome. The head branch is deleted only
#     AFTER GitHub reports the PR MERGED (#3402); a PR closed without merging
#     (exit 3) and an unlanded merge at the deadline (exit 4) keep the branch
#     and print no RESULT line.
#
# Post-merge runbook — run from the main checkout (branch `main`) after this
# script succeeds:
#   1. Verify the merge landed:
#      gh pr view <N> --json state,mergeCommit          # state: MERGED
#   2. Sync main (ff-only):
#      git fetch origin && git merge --ff-only origin/main
#   3. Remove the worktree, then the local branch (order matters):
#      git worktree remove ~/Projects/webfang-worktrees/<dir>
#      git branch -D <branch>
#      git worktree prune
#   4. Verify the handoff:
#      git worktree list          # only ~/Projects/webfang
#      git status --short         # empty
#   Verification checklist:
#     - gh pr view <N>                 -> state: MERGED
#     - git ls-remote origin <branch>  -> empty (script already deleted the remote)
#     - git worktree list              -> only ~/Projects/webfang
#     - git status --short             -> empty
#     - Linked issue closes itself     -> Closes #N in the PR body
#
# See: docs of Fase 0 measurement (AGENTS.md, project memory) — CI is ~8.5 min,
# this script saves the human loop of checking back every few minutes.
set -euo pipefail

# The breaking-marker matrix (regexes, subject classifier, commit counter and
# verdict function) lives in ONE place shared with the required CI check
# `breaking-surface` (scripts/check_breaking_surface.sh, #2328): two copies of
# a subtle matrix drift, and a drift re-opens exactly the #2078 hole. This
# script keeps the messaging and the exit codes; the DECISION is the library's.
# The queue-method mirror reader (#2412) lives in the same library and is
# needed EARLY: the queue-mode cross-check reads the tracked mirror as soon as
# the live method is validated, before the breaking-guard section below.
# shellcheck source=scripts/breaking_surface_lib.sh
. "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/breaking_surface_lib.sh"

pr_number=""
dry_run=0
# Watcher deadline in seconds: flag --timeout wins over env
# MERGE_WHEN_GREEN_TIMEOUT, which wins over the 600s default (#1206).
# Flag value is captured raw here and validated after arg parsing so both
# sources share one numeric check.
timeout_secs=""
# Set to 1 when --timeout is passed, so an explicit empty value fails
# validation instead of silently falling back to the default.
timeout_given=0
# Merge strategy passed to `gh pr merge`: "squash" (default) or "merge".
# `strategy_explicit` records that the user named one, so passing both flags can
# be rejected instead of silently letting the last one win.
merge_strategy="squash"
strategy_explicit=""
# --queue: enqueue through GitHub's merge queue instead of merging directly.
# The queue owns the merge method (read from its configuration) and the
# base-relative build, so BEHIND is not fatal and no strategy flag is passed.
queue_mode=0
queue_timeout_secs=""
queue_timeout_given=0

usage() {
  cat <<'EOF'
Usage: scripts/merge-when-green.sh <PR-NUMBER> [--dry-run] [--queue] [--squash | --merge] [--timeout=<sec>] [--queue-timeout=<sec>]

Waits for all required CI checks on the PR to pass, then merges (or enqueues).

Flags:
  --dry-run   Poll and report status, but do not merge or enqueue.
  --queue     Enqueue through the repository's merge queue instead of merging
              directly. The queue owns the merge method and the base-relative
              build, so BEHIND is not fatal and no --squash/--merge is passed.
              Requires a merge queue configured on the PR's base branch.
  --squash    Squash-merge into one commit. This is the default.
  --merge     Merge commit instead of squash. Use for batch PRs, where squashing
              N independent fixes would destroy per-fix revert granularity.
              Mutually exclusive with --squash. A merge commit keeps every
              branch commit, so a canonical `!` in a commit subject survives;
              it DISCARDS the PR title, so a title-only marker does not.
  --timeout=<sec>  Watcher deadline in seconds (default 600). Accepts
              '--timeout 300' or '--timeout=300'. Overrides the
              MERGE_WHEN_GREEN_TIMEOUT env var. Useful for large PRs with
              slow jobs (e.g. cargo-mutants) that need more than 10 min (#1206).
  --queue-timeout=<sec>  How long to wait for the merge to land (default
              7200). In --queue mode it bounds the queue wait. The default
              (non-queue) path uses the same bound after `gh pr merge` to
              wait for MERGED before deleting the head branch (#3402), but
              only MERGE_WHEN_GREEN_QUEUE_TIMEOUT can set it there: the flag
              requires --queue.
  -h, --help  Show this help.

Environment:
  MERGE_WHEN_GREEN_TIMEOUT  Same as --timeout but with lower precedence:
              flag wins over env, env wins over the 600s default.
  MERGE_WHEN_GREEN_QUEUE_TIMEOUT  Same as --queue-timeout but with lower
              precedence: flag wins over env, env wins over the 7200s default.
              It also bounds the default path's wait for the merge to land
              (#3402).

Exit codes:
  0  Merged, or the PR was already merged (nothing to do). A --dry-run that
     reports green exits 0 too.
  1  Bad args (including --squash together with --merge, a queue strategy
     that conflicts with the repository's queue configuration, or a
     non-positive merge-wait timeout).
  2  A required check failed/cancelled, or the queue ejected the PR without
     merging (a merge-group check failed).
  3  Checks green but PR is BEHIND or BLOCKED — rebase first (outside --queue;
     the queue handles BEHIND). A PR that closes without merging after the
     merge request also exits 3, with the remote head branch KEPT (#3402).
  4  gh network/auth failure, or the merge did not land within the merge-wait
     timeout (the queue did not merge it, or its state could not be
     confirmed). The remote head branch is KEPT (#3402).
  5  Refused before merging: the PR declares a breaking change on a surface the
     chosen strategy would drop, the marker is malformed (`type!(scope):`), or
     it is only a `BREAKING CHANGE:` footer. Nothing was merged. Put a canonical
     `!` on the kept surface, or choose the other strategy.

Result marker:
  After an actual merge (not --dry-run) the script prints this machine line last:
    RESULT: merged remote_branch=<deleted|absent|stale>
  deleted = remote head branch deleted; absent = head ref already gone (or fork
  PR: no head ref on origin); stale = head ref could not be deleted or its
  absence could not be verified. Cleanup-failure lines (`cleanup: failed
  branch=<name> reason=<reason>` — full contract in #1161), if any, precede the
  RESULT line. Cleanup never changes the exit code (#819).
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --dry-run) dry_run=1; shift ;;
    --queue) queue_mode=1; shift ;;
    --queue-timeout=*)
      queue_timeout_secs="${1#--queue-timeout=}"
      queue_timeout_given=1
      if [[ -z "$queue_timeout_secs" ]]; then
        echo "error: --queue-timeout requires a value in seconds" >&2
        usage >&2
        exit 1
      fi
      shift
      ;;
    --queue-timeout)
      if [[ $# -lt 2 ]]; then
        echo "error: --queue-timeout requires a value in seconds" >&2
        usage >&2
        exit 1
      fi
      queue_timeout_secs="$2"
      queue_timeout_given=1
      shift 2
      ;;
    --timeout=*)
      timeout_secs="${1#--timeout=}"
      timeout_given=1
      if [[ -z "$timeout_secs" ]]; then
        echo "error: --timeout requires a value in seconds" >&2
        usage >&2
        exit 1
      fi
      shift
      ;;
    --timeout)
      if [[ $# -lt 2 ]]; then
        echo "error: --timeout requires a value in seconds" >&2
        usage >&2
        exit 1
      fi
      timeout_secs="$2"
      timeout_given=1
      shift 2
      ;;
    --squash|--merge)
      requested="${1#--}"
      if [[ -n "$strategy_explicit" && "$strategy_explicit" != "$requested" ]]; then
        echo "error: --$strategy_explicit and --$requested are mutually exclusive" >&2
        usage >&2
        exit 1
      fi
      strategy_explicit="$requested"
      merge_strategy="$requested"
      shift
    ;;
    *)
      if [[ -z "$pr_number" ]]; then
        pr_number="$1"
      else
        echo "error: unexpected argument '$1'" >&2
        usage >&2
        exit 1
      fi
      shift
      ;;
  esac
done

if [[ -z "$pr_number" ]]; then
  echo "error: PR number is required" >&2
  usage >&2
  exit 1
fi

if [[ $queue_timeout_given -eq 1 && $queue_mode -eq 0 ]]; then
  echo "error: --queue-timeout requires --queue" >&2
  usage >&2
  exit 1
fi

# Resolve the watcher deadline: --timeout flag wins over
# MERGE_WHEN_GREEN_TIMEOUT, which wins over the 600s default (#1206).
# Validated before the gh check so bad values fail as bad args (rc=1)
# even when gh is missing.
timeout_effective=600
if [[ -n "${MERGE_WHEN_GREEN_TIMEOUT:-}" ]]; then
  timeout_effective="${MERGE_WHEN_GREEN_TIMEOUT}"
fi
if [[ -n "$timeout_secs" || $timeout_given -eq 1 ]]; then
  timeout_effective="$timeout_secs"
fi
if ! [[ "$timeout_effective" =~ ^[0-9]+$ ]] || [[ "$timeout_effective" -le 0 ]]; then
  echo "error: timeout must be a positive integer number of seconds (got '${timeout_effective}')" >&2
  usage >&2
  exit 1
fi

# Resolve the merge-wait deadline (#3402): --queue-timeout (queue mode only)
# wins over MERGE_WHEN_GREEN_QUEUE_TIMEOUT, which wins over the 7200s default.
# ONE value serves BOTH merge paths — the --queue wait for the queue and the
# default path's wait for the merge to land — so a change to the bound can
# never make them disagree. Resolved (and validated) here, before `gh` is
# touched: an invalid value must fail as a bad arg, never after a merge
# request has already been issued.
merge_wait_timeout=7200
if [[ -n "${MERGE_WHEN_GREEN_QUEUE_TIMEOUT:-}" ]]; then
  merge_wait_timeout="${MERGE_WHEN_GREEN_QUEUE_TIMEOUT}"
fi
if [[ $queue_timeout_given -eq 1 ]]; then
  merge_wait_timeout="$queue_timeout_secs"
fi
if ! [[ "$merge_wait_timeout" =~ ^[0-9]+$ ]] || [[ "$merge_wait_timeout" -le 0 ]]; then
  echo "error: merge-wait timeout must be a positive integer number of seconds (got '${merge_wait_timeout}')" >&2
  usage >&2
  exit 1
fi

if ! command -v gh >/dev/null 2>&1; then
  echo "error: gh CLI is not installed or not on PATH" >&2
  exit 1
fi

# --- Read the PR state in ONE call ------------------------------------------
# `state` (MERGED / OPEN / CLOSED) and `mergeStateStatus` (the mergeability
# verdict) are read TOGETHER, so the two can never come from two different
# points in time and so a single call can tell "this PR is already merged"
# from "GitHub is still computing mergeability" (#1970).
#
# ONE reader, no fallback: a second projection of the same fact is the shape
# this repo's own triage calls out ("one fact, two readers — the second one
# wins"). `gh pr view` serves both fields in one call since the API version
# that introduced `mergeStateStatus` (the field this script already reads),
# so a single-field fallback would only exist to serve a stub — and it would
# silently DISABLE the already-merged detection, which is the defect this
# change fixes.
pr_state=""
merge_status=""
read_pr_merge_state() {
  local raw
  raw="$(gh pr view "$pr_number" --json state,mergeStateStatus)"
  pr_state="$(printf '%s' "$raw" | jq -r '.state // ""')"
  merge_status="$(printf '%s' "$raw" | jq -r '.mergeStateStatus // ""')"
}

# The single message for the already-merged case. Exit 0 by design: the state
# the caller wanted ("the PR is merged") is ALREADY reached, and a new exit
# code would only teach the caller a second table.
exit_already_merged() {
  echo "PR #${pr_number} is already merged — nothing to merge (state=MERGED)."
  exit 0
}

# --- 0. Already merged? (#1970) ---------------------------------------------
# A merged PR is a terminal fact: the merge already happened and this script has
# nothing left to do. GitHub answers mergeStateStatus=UNKNOWN for a closed PR
# FOREVER (the mergeability of a closed PR is never computed), so the UNKNOWN
# retry loop below used to burn its 90s window and then exit 4 on a PR whose
# merge was already done. `state` is the field that tells the two apart.
#
# The check runs BEFORE the wait: a merged PR must not sit in the check wait
# either, and it must not reach the breaking-marker guard, whose refusal
# ("nothing was merged") would be a lie about a PR that IS merged.
if read_pr_merge_state && [[ "$pr_state" == "MERGED" ]]; then
  exit_already_merged
fi

# --- 0b. Queue mode: read the queue's merge method ---------------------------
# The queue owns the merge method. Reading it (instead of trusting a flag)
# makes the breaking-marker guard below apply the right rule: a SQUASH queue
# drops a title-only '!'; a MERGE/REBASE queue drops the PR title too (its
# merge commit subject is not the PR title). The script's flags cannot
# override the queue.
if [[ $queue_mode -eq 1 ]]; then
  repo_full="$(gh repo view --json nameWithOwner --jq '.nameWithOwner')" \
    || { echo "error: could not read the repository name." >&2; exit 4; }
  repo="${repo_full}"
  repo_owner="${repo_full%%/*}"
  repo_name="${repo_full#*/}"
  base_branch="$(gh pr view "$pr_number" --json baseRefName --jq '.baseRefName')" \
    || { echo "error: could not read the PR base branch." >&2; exit 4; }
  # shellcheck disable=SC2016  # $owner/$repo/$branch are GraphQL variables
  queue_query='query($owner:String!,$repo:String!,$branch:String!){repository(owner:$owner,name:$repo){mergeQueue(branch:$branch){configuration{mergeMethod}}}}'
  if ! queue_method="$(gh api graphql \
    -f query="$queue_query" \
    -F owner="$repo_owner" -F repo="$repo_name" -F branch="$base_branch" \
    --jq '.data.repository.mergeQueue.configuration.mergeMethod // empty' 2>/dev/null)"; then
    echo "error: could not read the merge queue configuration for '${base_branch}' (gh/API failure)." >&2
    exit 4
  fi
  if [[ -z "$queue_method" ]]; then
    echo "error: --queue was passed but '${base_branch}' has no merge queue configured." >&2
    exit 1
  fi
  case "$queue_method" in
    SQUASH) queue_strategy="squash" ;;
    MERGE|REBASE) queue_strategy="merge" ;;
    *)
      echo "error: unsupported merge queue method '${queue_method}'." >&2
      exit 1
      ;;
  esac
  # Mirror cross-check (#2412): the CI check judges the surface from the
  # tracked mirror (.github/merge-queue.json) because GITHUB_TOKEN cannot read
  # this configuration (GraphQL FORBIDDEN for integrations). A mirror that
  # drifted from the live method would misjudge in CI, so the merge boundary
  # reads BOTH and refuses on divergence — the human reconciles the mirror.
  mirror_file="${BREAKING_SURFACE_QUEUE_FILE:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/../.github/merge-queue.json}"
  mirror_method="$(breaking_queue_method_from_mirror "$mirror_file" "$base_branch")"
  if [[ "$mirror_method" != "$queue_method" ]]; then
    echo "error: the merge-queue method diverged: live='${queue_method}' mirror='${mirror_method:-<absent>}' (${mirror_file})." >&2
    echo "       The CI check judges the surface from the mirror; reconcile .github/merge-queue.json with the live ruleset before merging." >&2
    exit 1
  fi
  if [[ -n "$strategy_explicit" && "$strategy_explicit" != "$queue_strategy" ]]; then
    echo "error: --queue uses the repository's merge method (${queue_method}); do not pass --${strategy_explicit}." >&2
    exit 1
  fi
  merge_strategy="$queue_strategy"
fi

# --- 1. Breaking-marker guard (before the wait, not after) -------------------
# The marker must live in the subject the merge strategy KEEPS. GitHub's
# squash subject depends on the commit count:
#   1 commit   -> the commit subject
#   2+ commits -> the PR title
# A merge commit keeps every branch commit and DISCARDS the PR title.
# The pre-#2321 guard assumed squash always used the title; #2321 measured the
# 1-commit case and refuted it (the squash subject was the commit's). A marker
# outside the kept surface is lost silently, so the guard refuses it instead of
# warning (#2081, #2320).
#
# The breaking-marker matrix (regexes, subject classifier, commit counter and
# verdict function) lives in ONE place shared with the required CI check
# `breaking-surface` (scripts/check_breaking_surface.sh, #2328): two copies of
# a subtle matrix drift, and a drift re-opens exactly the #2078 hole. This
# script keeps the messaging and the exit codes; the DECISION is the library's.
# (The library is sourced at the top of the script: the queue-mode mirror
# cross-check needs it before this section.)

read_breaking_meta() {
  local raw
  raw="$(gh pr view "$pr_number" --json title,commits,headRefOid 2>/dev/null)" || return 0
  # Shape validation: a non-empty but INCOMPLETE payload is not evidence that
  # the marker is absent. `commits` must be a non-empty array of objects with
  # the fields the guard reads, and the title/headRefOid must be there; any
  # parse or shape failure returns empty, and breaking_guard turns that into
  # exit 4. A zero-commit payload has no effective subject to judge, so it is
  # a fail-closed case too, never a silent "2+ commits" default.
  if ! printf '%s' "$raw" | jq -e '
      (.title | type == "string")
      and (.headRefOid | type == "string")
      and (.commits | type == "array" and length >= 1)
      and all(.commits[]; ((.oid // null) | type == "string") and ((.messageHeadline // null) | type == "string"))
    ' >/dev/null 2>&1; then
    return 0
  fi
  printf '%s' "$raw"
}

# refuse <headline> <line>... — the loud, early refusal shared by every branch.
refuse() {
  local headline="$1"
  shift
  echo "error: ${headline}" >&2
  local line
  for line in "$@"; do
    printf '%s\n' "$line" >&2
  done
  echo "       Nothing was merged." >&2
  exit 5
}

# breaking_guard <pr-meta-json>
# Exits 5 when the declaration would not survive the chosen strategy, 4 when
# the metadata cannot be read (fail closed).
breaking_guard() {
  local meta="$1"
  local pr_title title_kind commits_json commit_rows
  local n_commits n_canonical n_malformed n_footer

  if [[ -z "$meta" ]]; then
    # Fail closed. An unreadable PR is not evidence that the marker is absent,
    # and acting on an incomplete answer is the #1011 failure shape.
    echo "error: could not read the title/commits/headRefOid of PR #${pr_number} from gh." >&2
    echo "       Refusing to merge blind: the breaking-marker guard cannot run (#2081)." >&2
    exit 4
  fi

  pr_title="$(printf '%s' "$meta" | jq -r '.title // ""')"
  title_kind="$(subject_kind "$pr_title")"
  commits_json="$(printf '%s' "$meta" | jq -c '.commits // []')"

  read -r n_commits n_canonical n_malformed n_footer < <(breaking_count_commits "$commits_json")
  # shellcheck disable=SC2016  # $canon/$footer are jq variables passed with --arg
  commit_rows="$(printf '%s' "$commits_json" | jq -r \
    --arg canon "$canonical_subject_re" --arg footer "$footer_re" '
      def header: (. // "") | split(" ")[0];
      def canonical: header | test($canon);
      def malformed: (header | test($canon) | not) and (header | contains("!"));
      def footer: (. // "") | test($footer);
      .[]?
      | select(
          ((.messageHeadline // "") | canonical)
          or ((.messageHeadline // "") | malformed)
          or ((.messageBody // "") | footer)
        )
      | "         \(.oid[0:8])  \(.messageHeadline)\(if ((.messageBody // "") | footer) then " [footer]" else "" end)"
    ')"

  local verdict
  verdict="$(breaking_verdict "$merge_strategy" "$n_commits" "$title_kind" \
    "$n_canonical" "$n_malformed" "$n_footer")"

  # The verdict order in the library is the priority; every token is mapped —
  # an unmapped token is a defect here, not a pass. The refusal texts are the
  # same the #2320/#2327 harnesses pin.
  case "$verdict" in
    ok)
      return 0
      ;;
    commit-malformed)
      if [[ "$merge_strategy" == "squash" ]]; then
        refuse "the only commit's subject has a malformed breaking marker." \
          "       commits:" "${commit_rows}" \
          "       Use 'type!:' or 'type(scope)!:' (the '!' goes immediately before the colon)." \
          "       'type!(scope):' is not parsed by release-plz."
      fi
      refuse "the commit subjects declare a breaking change, but the marker is malformed." \
        "       commits:" "${commit_rows}" \
        "       Use 'type!:' or 'type(scope)!:' in a commit subject." \
        "       A merge commit preserves the commits, but not a malformed marker."
      ;;
    commit-footer)
      if [[ "$merge_strategy" == "squash" ]]; then
        refuse "the only commit declares the break only with a 'BREAKING CHANGE:' footer." \
          "       commits:" "${commit_rows}" \
          "       The gate requires the '!' in the effective subject: 'type!:' or 'type(scope)!:'." \
          "       A footer alone is not accepted."
      fi
      refuse "the commits declare the break only with a 'BREAKING CHANGE:' footer." \
        "       commits:" "${commit_rows}" \
        "       The gate requires the '!' in a commit subject: 'type!:' or 'type(scope)!:'." \
        "       A footer alone is not accepted."
      ;;
    title-malformed-n1)
      refuse "this PR's title has a malformed breaking marker, and a 1-commit squash keeps the COMMIT subject anyway." \
        "       PR title: ${pr_title}" \
        "       Use 'type!:' or 'type(scope)!:' in the commit subject." \
        "       'type!(scope):' is not parsed by release-plz."
      ;;
    title-only-n1)
      refuse "this PR declares a BREAKING change only in its title, but a 1-commit squash keeps the COMMIT subject, not the title." \
        "       PR title: ${pr_title}" \
        "       GitHub builds the squash subject from the single commit when the PR has one commit; the title is dropped." \
        "       Put the '!' in the commit subject (amend the commit), or drop it from the title if the change is not breaking."
      ;;
    title-malformed-n2)
      refuse "this PR has ${n_commits} commits, so the squash keeps the PR title, and the title's breaking marker is malformed." \
        "       PR title: ${pr_title}" \
        "       Use 'type!:' or 'type(scope)!:' in the PR title." \
        "       'type!(scope):' is not parsed by release-plz."
      ;;
    commit-only-squash)
      if [[ $queue_mode -eq 1 ]]; then
        refuse "this PR has ${n_commits} commits, so the squash keeps the PR TITLE, but the breaking marker lives only in the commits." \
          "       commits:" "${commit_rows}" \
          "       Put the '!' in the PR title; the queue's method is fixed."
      else
        refuse "this PR has ${n_commits} commits, so the squash keeps the PR TITLE, but the breaking marker lives only in the commits." \
          "       commits:" "${commit_rows}" \
          "       Put the '!' in the PR title, or re-run with --merge to preserve the commits."
      fi
      ;;
    title-only-merge)
      refuse "this PR's only breaking marker is in its title, but a merge commit DISCARDS the PR title." \
        "       PR title: ${pr_title}" \
        "       Put the '!' in a commit subject; that is the only surface a merge commit keeps."
      ;;
    *)
      # Fail closed: the matrix returned something this consumer does not know.
      echo "error: unknown breaking-surface verdict '${verdict}' (library/consumer drift)." >&2
      exit 4
      ;;
  esac
}

guard_meta="$(read_breaking_meta)"
guard_head_oid="$(printf '%s' "$guard_meta" | jq -r '.headRefOid // ""' 2>/dev/null || true)"
breaking_guard "$guard_meta"

# --- 2. Wait for required checks to finish -----------------------------------
# Do NOT trust `gh pr checks --watch --required` as the "all done" signal.
# `--required` evaluates against the checks GitHub has REPORTED SO FAR, not
# against the required-context list from branch protection. Immediately after a
# push only the fast jobs have reported; a slow aggregator like `CI Gate` is not
# yet QUEUED, so it is absent rather than pending and "all required checks are
# green" is trivially satisfied by a subset. That reported GREEN while
# mergeStateStatus was still BLOCKED (#1011).
#
# Instead: read the required contexts from branch protection, then poll until
# every one of them has REPORTED with a terminal bucket.
echo "==> Waiting for required checks on PR #${pr_number}..."

repo="${repo:-$(gh repo view --json nameWithOwner --jq .nameWithOwner)}"
protection_branch="${base_branch:-main}"

# Newer protection configs use checks[].context; older ones use contexts[].
# gh writes the API error envelope (e.g. the 404 "Branch not protected" body)
# to STDOUT while exiting nonzero, and a `||` INSIDE the command substitution
# would capture that envelope as if it were a context list; every read below
# uses `|| required=""` OUTSIDE it, so a nonzero rc yields no contexts (#2284).
required="$(gh api "repos/${repo}/branches/${protection_branch}/protection" \
  --jq '.required_status_checks.checks[]?.context // empty' 2>/dev/null)" || required=""
if [[ -z "$required" ]]; then
  required="$(gh api "repos/${repo}/branches/${protection_branch}/protection" \
    --jq '.required_status_checks.contexts[]? // empty' 2>/dev/null)" || required=""
fi

# Classic branch protection may be migrated to repository rulesets (the merge
# queue configuration is ruleset-only). The classic endpoint then answers 404
# while the same required contexts are exposed by the active rules, one item
# per context: GET /repos/{owner}/{repo}/rules/branches/{branch} only returns
# rules from active rulesets (#2284). An rc != 0 response (gh also writes the
# error envelope to stdout) yields no contexts: the read must not mistake the
# envelope for ruleset data.
if [[ -z "$required" ]]; then
  required="$(gh api "repos/${repo}/rules/branches/${protection_branch}" \
    --jq '.[] | select(.type == "required_status_checks") | .parameters.required_status_checks[]?.context // empty' 2>/dev/null)" || required=""
fi

if [[ -z "$required" ]]; then
  echo "warning: could not read required contexts from branch protection." >&2
  echo "         Falling back to 'gh pr checks --watch --required', which is the" >&2
  echo "         behaviour that reported a false GREEN in #1011." >&2
  # The effective deadline bounds THIS branch too (B46). The watch used to run
  # unbounded here, so `--timeout` was silently ignored and the script blocked
  # forever whenever branch protection was unreadable. A deadline that applies
  # to one branch only is not a deadline.
  echo "    watcher timeout: ${timeout_effective}s (the fallback watch is bounded too)" >&2
  watch_cmd=()
  if command -v timeout >/dev/null 2>&1; then
    watch_cmd=(timeout -k 5 "$timeout_effective" gh pr checks "$pr_number" --watch --required --fail-fast)
  elif command -v gtimeout >/dev/null 2>&1; then
    # macOS ships the GNU coreutils timeout as `gtimeout`.
    watch_cmd=(gtimeout -k 5 "$timeout_effective" gh pr checks "$pr_number" --watch --required --fail-fast)
  else
    # Fail closed: without a wrapper the watch cannot be bounded, and an
    # unbounded wait is exactly the defect this branch exists to remove.
    echo "error: neither 'timeout' nor 'gtimeout' is on PATH, so the watch cannot be bounded." >&2
    echo "       Refusing to run an unbounded 'gh pr checks --watch' (--timeout would be ignored)." >&2
    exit 4
  fi
  # NOTE: capture the exit status with `cmd || rc=$?`, NOT `if ! cmd; then rc=$?`.
  # Inside the `then` block of a negated command, `$?` is the status of the
  # negated pipeline (always 0 when the body runs), so the real gh status would
  # be lost (#938).
  rc=0
  "${watch_cmd[@]}" >/dev/null || rc=$?
  if [[ $rc -ne 0 ]]; then
    if [[ $rc -eq 124 ]]; then
      # `timeout` reports 124 when it had to kill the watch: the deadline hit
      # with the checks still unsettled. That is the same class as the
      # polling branch's deadline, so it is exit 4 (not a verdict).
      echo "error: the required checks did not settle within ${timeout_effective}s (watch fallback timed out)." >&2
      exit 4
    fi
    if [[ $rc -eq 8 ]]; then
      echo "error: checks still pending after watch exit" >&2
      exit 4
    fi
    echo "error: one or more required checks FAILED or were CANCELLED (rc=${rc})" >&2
    exit 2
  fi
  echo "    all required checks are GREEN."
else
  required_count=$(printf '%s\n' "$required" | sed '/^[[:space:]]*$/d' | wc -l)
  echo "    required contexts from branch protection: $(printf '%s\n' "$required" | tr '\n' ',' | sed 's/,$//')"
  echo "    watcher timeout: ${timeout_effective}s (flag --timeout wins over MERGE_WHEN_GREEN_TIMEOUT, default 600s)"

  # CI is ~8.5 min on this repo, so the 600s default bounds the loop without
  # pre-empting a normal run. Large PRs with slow jobs (e.g. cargo-mutants)
  # can raise it via --timeout=<sec> or MERGE_WHEN_GREEN_TIMEOUT (#1206).
  deadline=$((SECONDS + timeout_effective))
  while :; do
    checks_json="$(gh pr checks "$pr_number" --json name,bucket 2>/dev/null || echo '[]')"
    buckets="$(printf '%s' "$checks_json" \
      | jq -r '.[] | "\(.bucket)\t\(.name)"' 2>/dev/null || true)"

    missing=0
    notgreen=""
    while IFS= read -r name; do
      [[ -z "$name" ]] && continue
      bucket="$(printf '%s\n' "$buckets" | awk -F'\t' -v n="$name" '$2 == n { print $1; exit }')"
      case "$bucket" in
        pass) ;;
        fail) notgreen+=" ${name}=failed" ;;
        # The API spells the terminal bucket `cancel`; `cancelled` is accepted
        # too because a cancelled required check must be terminal in EITHER
        # spelling (B47). Before, only `cancelled` matched, so the real
        # `cancel` bucket fell through to the "not reported yet" arm and the
        # wait ran to the deadline.
        cancel|cancelled) notgreen+=" ${name}=cancelled" ;;
        # A REQUIRED check that skipped is not a pass. Fail closed rather than
        # merge on a check that never ran.
        skipping) notgreen+=" ${name}=skipped" ;;
        *) missing=1 ;;
      esac
    done <<< "$required"

    if [[ -n "$notgreen" ]]; then
      echo "error: required checks not green:${notgreen}" >&2
      exit 2
    fi

    if [[ $missing -eq 0 ]]; then
      echo "    all ${required_count} required checks reported and GREEN."
      break
    fi

    if [[ $SECONDS -ge $deadline ]]; then
      echo "error: timed out waiting for every required context to REPORT (not merely to pass)." >&2
      echo "       A required context that never appears in the rollup is the #1011 failure mode." >&2
      exit 4
    fi
    sleep 15
  done
fi

# --- 3. Verify merge state is CLEAN ------------------------------------------
# UNKNOWN is not a verdict, it is GitHub still computing mergeability — which is
# the same class of bug as #1011 (acting on an incomplete answer). Reproduced on
# PR #1017 right after its required checks all went green. Retry within a bounded
# window before treating it as a failure.
read_pr_merge_state
if [[ "$pr_state" == "MERGED" ]]; then
  exit_already_merged
fi
state="$merge_status"
state_deadline=$((SECONDS + 90))
while [[ "$state" == "UNKNOWN" ]]; do
  if [[ $SECONDS -ge $state_deadline ]]; then
    echo "error: mergeStateStatus still UNKNOWN after 90s — GitHub has not finished" >&2
    echo "       computing mergeability. Re-run this script." >&2
    exit 4
  fi
  echo "    mergeStateStatus is UNKNOWN (still computing); retrying..."
  sleep 10
  # The PR can be merged by someone else while this script waits, so the
  # re-consult reads `state` again: a PR that became MERGED is done, not
  # "still computing" (#1970).
  read_pr_merge_state
  if [[ "$pr_state" == "MERGED" ]]; then
    exit_already_merged
  fi
  state="$merge_status"
done

case "$state" in
  CLEAN|UNSTABLE)
    : ;;  # good — UNSTABLE with required green is mergeable (skipped jobs, #823)
  BEHIND)
    if [[ $queue_mode -eq 1 ]]; then
      echo "    PR is BEHIND; the merge queue will build it against ${base_branch}."
    else
      echo "error: PR is BEHIND. Rebase onto main and re-push, then re-run this script." >&2
      exit 3
    fi
    ;;
  BLOCKED|CONFLICT|DIRTY|HAS_HOOKS)
    echo "error: mergeStateStatus is ${state} (not CLEAN). Resolve and re-run." >&2
    exit 3
    ;;
  *)
    echo "error: unexpected mergeStateStatus='${state}'" >&2
    exit 3
    ;;
esac

# --- 3b. Re-check the breaking surface at the merge boundary (#2320) --------
# The first guard runs before the wait. A title edit or a new push during the
# wait can move the marker out of the surface the strategy keeps, so the same
# projection is read again immediately before the merge/enqueue. The head SHA is
# captured so a change is visible in the log; the guard always re-runs because a
# title edit does not change the SHA.
merge_meta="$(read_breaking_meta)"
merge_head_oid="$(printf '%s' "$merge_meta" | jq -r '.headRefOid // ""' 2>/dev/null || true)"
if [[ -n "$merge_head_oid" && "$merge_head_oid" != "$guard_head_oid" ]]; then
  echo "==> PR head changed during the wait (${guard_head_oid:0:8} -> ${merge_head_oid:0:8}); re-checking the breaking marker."
fi
breaking_guard "$merge_meta"

# --- 4. Merge (or report dry-run) -------------------------------------------
# Resolve head branch + owner up front. The remote head branch is deleted only
# for same-owner PRs; fork PRs keep their branch on the fork's remote. The local
# branch is NEVER deleted here (see the worktree note in the header).
head_branch="$(gh pr view "$pr_number" --json headRefName --jq .headRefName)"
head_owner="$(gh pr view "$pr_number" --json headRepositoryOwner --jq .headRepositoryOwner.login)"
base_owner="$(gh repo view --json owner --jq .owner.login)"

delete_remote=0
if [[ -n "$head_branch" && "$head_owner" == "$base_owner" ]]; then
  delete_remote=1
fi

if [[ $dry_run -eq 1 ]]; then
  if [[ $queue_mode -eq 1 ]]; then
    echo "==> [DRY RUN] queue method: ${queue_method}"
    echo "==> [DRY RUN] would run: gh pr merge ${pr_number}   # enqueue"
  else
    echo "==> [DRY RUN] strategy: ${merge_strategy}"
    echo "==> [DRY RUN] would run: gh pr merge ${pr_number} --${merge_strategy}"
  fi
  if [[ $delete_remote -eq 1 ]]; then
    echo "==> [DRY RUN] would delete remote branch: ${head_branch}"
  fi
  echo "==> [DRY RUN] local branch/worktree cleanup remains in post-merge runbook."
  exit 0
fi

if [[ $queue_mode -eq 1 ]]; then
  echo "==> Enqueuing PR #${pr_number} (queue method: ${queue_method})..."
  rc=0
  # No strategy flag: on a queue-enabled branch GitHub enqueues the PR when
  # its required checks are green (the queue owns the strategy). If a check
  # is still pending, gh enables auto-merge and the queue picks it up later.
  gh pr merge "$pr_number" || rc=$?
  if [[ $rc -ne 0 ]]; then
    echo "error: gh pr merge (enqueue) failed (rc=${rc})" >&2
    exit 4
  fi
  echo "    enqueued."

  echo "==> Waiting for the merge queue (timeout: ${merge_wait_timeout}s)..."
  queue_deadline=$((SECONDS + merge_wait_timeout))
  seen_in_queue=0
  left_queue=0
  last_entry=""
  # shellcheck disable=SC2016  # $owner/$repo/$number are GraphQL variables
  queue_status_query='query($owner:String!,$repo:String!,$number:Int!){repository(owner:$owner,name:$repo){pullRequest(number:$number){state isInMergeQueue mergeQueueEntry{state}}}}'
  while :; do
    if ! queue_json="$(gh api graphql \
      -f query="$queue_status_query" \
      -F owner="$repo_owner" -F repo="$repo_name" -F number="$pr_number" 2>/dev/null)"; then
      echo "error: could not read the merge queue state for PR #${pr_number}." >&2
      exit 4
    fi
    q_state="$(printf '%s' "$queue_json" | jq -r '.data.repository.pullRequest.state // ""')"
    q_in="$(printf '%s' "$queue_json" | jq -r '.data.repository.pullRequest.isInMergeQueue // false')"
    q_entry="$(printf '%s' "$queue_json" | jq -r '.data.repository.pullRequest.mergeQueueEntry.state // ""')"

    if [[ "$q_state" == "MERGED" ]]; then
      echo "    merged by the queue."
      break
    fi
    if [[ "$q_state" == "CLOSED" ]]; then
      echo "error: PR #${pr_number} was closed without merging." >&2
      exit 3
    fi
    if [[ "$q_entry" == "UNMERGEABLE" ]]; then
      echo "error: the queue entry for PR #${pr_number} is UNMERGEABLE." >&2
      exit 3
    fi
    if [[ "$q_in" == "true" ]]; then
      seen_in_queue=1
      left_queue=0
      if [[ "$q_entry" != "$last_entry" ]]; then
        echo "    queue entry: ${q_entry:-queued}"
        last_entry="$q_entry"
      fi
    elif [[ $seen_in_queue -eq 1 ]]; then
      # The queue removes an entry both on merge and on ejection. The state
      # above already ruled out MERGED; give it one more poll to settle before
      # declaring an ejection (a merge can flip the state a moment later).
      left_queue=$((left_queue + 1))
      if [[ $left_queue -ge 2 ]]; then
        echo "error: PR #${pr_number} left the merge queue without merging (likely a failed merge-group check)." >&2
        echo "       Inspect: gh pr checks ${pr_number}" >&2
        exit 2
      fi
    fi

    if [[ $SECONDS -ge $queue_deadline ]]; then
      echo "error: timed out after ${merge_wait_timeout}s waiting for the merge queue." >&2
      exit 4
    fi
    sleep 15
  done
else
  echo "==> Merging PR #${pr_number} (${merge_strategy})..."
  rc=0
  gh pr merge "$pr_number" "--${merge_strategy}" || rc=$?
  if [[ $rc -ne 0 ]]; then
    echo "error: gh pr merge failed (rc=${rc})" >&2
    exit 4
  fi
  # Confirm the TERMINAL state before any cleanup (#3402). On a base branch
  # protected by a merge queue, `gh pr merge --<strategy>` does not merge: it
  # enqueues (exit 0, PR stays OPEN, the queue owns the method). Deleting the
  # head branch at that point ejects the queue entry and closes the PR
  # WITHOUT merging — observed on #3398's first attempt and on #3407, where
  # this script printed "merged." and deleted the branch while the entry was
  # still pending. So the default path waits for MERGED (cleanup may
  # proceed), CLOSED (exit 3, branch kept) or the deadline below (exit 4,
  # branch kept). On a non-queue base the first poll already reads MERGED, so
  # behaviour there is unchanged.
  merge_deadline=$((SECONDS + merge_wait_timeout))
  while :; do
    read_pr_merge_state || true
    if [[ "$pr_state" == "MERGED" ]]; then
      break
    fi
    if [[ "$pr_state" == "CLOSED" ]]; then
      echo "error: PR #${pr_number} closed without merging after 'gh pr merge'." >&2
      echo "       The remote head branch was NOT deleted; inspect and re-run if appropriate." >&2
      exit 3
    fi
    if [[ $SECONDS -ge $merge_deadline ]]; then
      echo "error: PR #${pr_number} is still ${pr_state:-UNKNOWN} after ${merge_wait_timeout}s." >&2
      echo "       On a merge-queue base 'gh pr merge' only enqueues; the merge has not landed." >&2
      echo "       The remote head branch was NOT deleted. Verify with:" >&2
      echo "       gh pr view ${pr_number} --json state,mergedAt" >&2
      exit 4
    fi
    if [[ -z "$pr_state" ]]; then
      echo "    could not read the PR state after the merge request; retrying..." >&2
    else
      echo "    PR still ${pr_state} after the merge request (queued?); waiting..."
    fi
    sleep 5
  done
  echo "    merged."
fi

# Classify the remote head branch outcome for the RESULT marker: deleted
# (we deleted it), absent (already gone before/after the delete attempt, or
# fork PR — no head ref on origin), stale (still there, or unverifiable).
remote_branch_state="absent"
if [[ $delete_remote -eq 1 ]]; then
  echo "==> Deleting remote branch '${head_branch}' (local cleanup: runbook)."
  # Check BEFORE pushing: after the merge the ref may already be gone (e.g.
  # deleted by another process), and `git push --delete` on an absent ref
  # prints a noisy "[remote rejected]" error even though nothing is wrong.
  if ! refs="$(git ls-remote origin "refs/heads/${head_branch}")"; then
    # Machine-readable signal (#1072): cleanup outcome is reported on stdout,
    # never via the exit code. A non-zero exit AFTER a successful merge would
    # teach callers the merge failed and re-arm the #819 retry trap (double
    # merge) — strictly worse than a stale branch. Consumers that need to
    # detect pending cleanup grep for '^cleanup: failed'.
    echo "cleanup: failed branch=${head_branch} reason=ls-remote-failed"
    echo "warning: merge succeeded, but remote branch cleanup could not be verified." >&2
    remote_branch_state="stale"
  elif [[ -z "$refs" ]]; then
    echo "    remote branch already absent."
    remote_branch_state="absent"
  elif git push origin --delete "refs/heads/${head_branch}"; then
    echo "    remote branch deleted."
    remote_branch_state="deleted"
  else
    # Residual check-then-delete race: re-verify quietly before warning.
    if refs="$(git ls-remote origin "refs/heads/${head_branch}")" && [[ -z "$refs" ]]; then
      echo "    remote branch already absent."
      remote_branch_state="absent"
    else
      # See #1072 note above: signal on stdout, keep exit 0 (the merge is OK).
      echo "cleanup: failed branch=${head_branch} reason=push-delete-failed"
      echo "warning: merge succeeded but remote branch '${head_branch}' could not be deleted." >&2
      remote_branch_state="stale"
    fi
  fi
fi

# Final machine-parseable handoff line; any `cleanup: failed` lines (#1161)
# precede it. Every post-merge path exits 0 (#819).
echo "RESULT: merged remote_branch=${remote_branch_state}"
exit 0
