#!/usr/bin/env bash
#
# check_local_action_order.sh — no repository-local action may run BEFORE
# `actions/checkout` in the same job.
#
# WHY THIS EXISTS (webfang#3187, a real 4-second red)
#   A composite action under `.github/actions/` is resolved by the runner BEFORE
#   any step of the calling job runs, so the workspace is still empty when the
#   runner looks for the action's own `action.yml`. A job whose first step is
#   `uses: ./.github/actions/setup-rust-env` therefore dies with
#     Can't find 'action.yml' ... Did you forget to run actions/checkout before
#     running your local action?
#   CI caught it only because three jobs adopted the composite in the same push;
#   the same edit in ONE job is a red nobody connects to its cause. Hence a
#   static guard.
#
# SCOPE (declared, not implied)
#   Scanned: `.github/workflows/*.yml` and `*.yaml` — the workflow files whose
#   jobs list steps.
#   NOT scanned: composite action files under `.github/actions/`. A composite is
#   not a workflow: its own `steps:` are entries inside someone else's job, and
#   its file is resolved before that job's first step. Scanning it as if it were
#   a workflow would report a false pass (and, when someone reads the rule
#   literally, a false failure) — the CALLING job is what this guard checks.
#
# PARSING RULE, and why no YAML parser is involved
#   This guard has to run on a fresh checkout with the tools already present
#   (`bash`, `awk`); adding a YAML library to a pre-commit guard would deny
#   every commit on a machine that does not have it. GitHub's workflow schema
#   fixes the columns, so the scanner is EXACT about them and refuses anything
#   else (never guesses):
#     `jobs:`                       column 0
#     `<job-id>:`                   2 spaces
#     any other job-level key       4 spaces (`steps:`, `runs-on:`, …)
#     `steps:`                      4 spaces, block form only
#     one step item per `- `        6 spaces (`- uses: …` inline, or `- name: …`)
#     step continuations            8 spaces (`uses:`, `with:`, `run:`, `if:`, …)
#     nested values                 >= 10 spaces
#   A step's `uses:` is read from either the item line (`- uses: X`) or its own
#   8-space line; trailing comments and double quotes are stripped.
#
# FAIL CLOSED — a silent pass on something it did not understand is the defect
# this guard exists to prevent, so all of these exit non-zero:
#   * `.github/workflows` absent, or zero `*.yml`/`*.yaml` files found;
#   * an unreadable workflow file;
#   * no `jobs:` block at column 0;
#   * a job whose `steps:` carries an inline value (flow style) instead of a
#     block sequence;
#   * a line inside `steps:` that is neither a `- ` item at 6 spaces nor a
#     continuation at 8+ / a `key:` at 8.
#   Every message names the offending file.
#
# Deterministic, offline, no new dependency: `find`/glob + `awk` only.
#
# Usage: bash scripts/check_local_action_order.sh
#        CHECK_LOCAL_ACTION_ORDER_ROOT=<dir> bash scripts/check_local_action_order.sh
#          (the harness drives it against throwaway fixture trees)
# Exit:  0 = every local action runs after actions/checkout; 1 = violation or
#        cannot-scan.
set -uo pipefail

ROOT="${CHECK_LOCAL_ACTION_ORDER_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
WORKFLOWS_DIR="$ROOT/.github/workflows"

FAILURES=0

fail() {
  printf '::error::check_local_action_order: %s\n' "$1" >&2
  FAILURES=$((FAILURES + 1))
}

if [[ ! -d "$WORKFLOWS_DIR" ]]; then
  fail "$WORKFLOWS_DIR does not exist — cannot tell whether a job runs a local action before actions/checkout. Refusing to report this as clean."
  exit 1
fi

shopt -s nullglob
WORKFLOW_FILES=("$WORKFLOWS_DIR"/*.yml "$WORKFLOWS_DIR"/*.yaml)
shopt -u nullglob

if [[ ${#WORKFLOW_FILES[@]} -eq 0 ]]; then
  fail "no workflow found under ${WORKFLOWS_DIR#"$ROOT"/} (*.yml, *.yaml) — refusing to report a clean scan"
  exit 1
fi

# The scanner. Output records, one per line:
#   BADJOB|<job>|<local action>|<local step>|<first checkout step, -1 if none>
#   SUSPECT|<why>                       (then exit 3)
# A `SUSPECT` record means the shape was not understood; the caller must treat
# the whole file as unscannable rather than assume it is clean.
read -r -d '' SCANNER <<'AWK'
function strip_value(raw) {
  sub(/[[:space:]]+#.*$/, "", raw)
  gsub(/^[[:space:]]+/, "", raw)
  gsub(/[[:space:]]+$/, "", raw)
  gsub(/^"/, "", raw)
  gsub(/"$/, "", raw)
  return raw
}

function suspect(why) {
  print "SUSPECT|" why
  fatal = 1
  exit 3
}

function flush_step_uses() {
  if (step_uses != "" && current_step > 0) {
    if (checkout_at == -1 && step_uses ~ /^actions\/checkout(@|$)/) checkout_at = current_step
    if (local_at == -1 && step_uses ~ /^\.\/\.github\/actions(\/|$)/) {
      local_at = current_step
      local_action = step_uses
    }
  }
  step_uses = ""
}

function begin_step() {
  flush_step_uses()
  current_step++
}

function end_job() {
  flush_step_uses()
  if (job != "" && local_at != -1 && (checkout_at == -1 || local_at < checkout_at)) {
    printf "BADJOB|%s|%s|%d|%d\n", job, local_action, local_at, checkout_at
  }
  job = ""
  in_steps = 0
  current_step = 0
  checkout_at = -1
  local_at = -1
  local_action = ""
}

BEGIN {
  fatal = 0
  in_jobs = 0
  saw_jobs = 0
  job = ""
  in_steps = 0
  current_step = 0
  step_uses = ""
  checkout_at = -1
  local_at = -1
  local_action = ""
}

/^[[:space:]]*$/ { next }
/^[[:space:]]*#/ { next }

# A top-level key leaves the jobs block.
/^[A-Za-z0-9_-]+:/ {
  if (in_jobs) end_job()
  in_jobs = ($0 ~ /^jobs:[[:space:]]*$/)
  if (in_jobs) saw_jobs = 1
  next
}

!in_jobs { next }

# A job id, exactly two spaces.
/^  [A-Za-z0-9_-]+:/ {
  end_job()
  job = $0
  sub(/^  /, "", job)
  sub(/:.*$/, "", job)
  next
}

# `steps:` must be a block key; an inline value is a shape this scanner cannot
# read, and guessing about step order is exactly what it must never do.
/^    steps:[[:space:]]*$/ { in_steps = 1; next }
/^    steps:/ { suspect("`steps:` carries an inline value, so its step list is not a block sequence") }

# Any other job-level key closes the step list.
/^    [A-Za-z0-9_-]+:/ { in_steps = 0; flush_step_uses(); next }

!in_steps { next }

/^      - uses:/ { begin_step(); step_uses = strip_value(substr($0, index($0, "uses:") + 5)); next }
/^      - [^ ]/ { begin_step(); next }
/^      -[[:space:]]*$/ { begin_step(); next }
/^        uses:/ { step_uses = strip_value(substr($0, index($0, "uses:") + 5)); next }
/^        [A-Za-z0-9_-]+:/ { next }
/^        - [^ ]/ { next }
/^          / { next }
/^      [^#]/ { suspect("a line inside `steps:` is neither a `- ` step item at 6 spaces nor a continuation of one") }
{ suspect("a line inside `steps:` is indented in a way this scanner does not understand") }

END {
  if (fatal) exit 3
  if (!saw_jobs) {
    print "SUSPECT|no `jobs:` block at column 0"
    exit 3
  }
  end_job()
}
AWK

for workflow in "${WORKFLOW_FILES[@]}"; do
  rel="${workflow#"$ROOT"/}"
  if [[ ! -r "$workflow" ]]; then
    fail "$rel is unreadable — refusing to report it as clean"
    continue
  fi
  records="$(awk "$SCANNER" "$workflow")"
  awk_rc=$?
  if (( awk_rc != 0 )) && [[ "$records" != *"SUSPECT|"* ]]; then
    fail "$rel could not be scanned (awk exit $awk_rc) — refusing to report it as clean"
    continue
  fi
  while IFS='|' read -r kind field1 field2 field3 field4; do
    case "$kind" in
      BADJOB)
        if [[ "$field4" == "-1" ]]; then
          fail "$rel: job '$field1' uses the local action '$field2' (step $field3) and declares no actions/checkout step — the runner resolves a local action's files before any step runs, so the workspace is still empty"
        else
          fail "$rel: job '$field1' uses the local action '$field2' (step $field3) BEFORE its first actions/checkout (step $field4) — the runner resolves a local action's files before any step runs, so the workspace is still empty"
        fi
        ;;
      SUSPECT)
        fail "$rel cannot be scanned: $field1 — refusing to report it as clean"
        ;;
      '')
        ;;
      *)
        fail "$rel produced an unreadable scanner record '$kind' — refusing to report it as clean"
        ;;
    esac
  done <<<"$records"
done

if (( FAILURES > 0 )); then
  printf '::error::check_local_action_order: %d problem(s); every repository-local action must run AFTER actions/checkout in the same job\n' "$FAILURES" >&2
  exit 1
fi

printf 'OK: check_local_action_order: %d workflow(s) scanned; no local action runs before actions/checkout\n' "${#WORKFLOW_FILES[@]}"
