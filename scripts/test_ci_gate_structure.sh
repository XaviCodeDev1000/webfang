#!/usr/bin/env bash
set -euo pipefail
# test_ci_gate_structure.sh — structural CI Gate harness (#2286).
#
# Parses .github/workflows/ci.yml as text (the same shape actionlint already
# validates) and pins the structural contract of the CI Gate:
#
#   1. gate.needs is exactly {change-scope} ∪ FULL_PRODUCERS, where
#      FULL_PRODUCERS/NARROW_PRODUCERS are read from the planner source
#      (crates/webfang_benchmark/src/bin/ci_plan.rs) — the planner is the
#      single source of truth, so a producer renamed or added there without
#      gate wiring fails here.
#   2. NARROW ⊆ FULL and every producer entry is a declared job id.
#   3. Every declared job is either in gate.needs or on an explicit advisory
#      allowlist — a new non-advisory job without gate wiring fails.
#   4. No gate producer carries `continue-on-error`.
#   5. The gate's verify step consumes the same partition it gates: its
#      narrow-scope success list ∪ skip list ∪ {change-scope} equals
#      gate.needs, and it fails when change-scope itself failed (a failed or
#      empty plan can never green the gate).
#   6. The fast gate's coverage table (scripts/ci_fast_gate_coverage.tsv)
#      describes EXACTLY gate.needs: no producer missing, no stale row, and no
#      lane token outside the set the gate's dispatcher actually assigns
#      (#2559). The local gate reports its own gaps from that table, so a table
#      that under-describes gate.needs would make the report lie in the same
#      silence it exists to break.
#   6b. Every row is CLASSIFIED (#3109): full (named in note-full), partial
#      (named in note-partial), or an explicit NEVER-TOUCHED exception with
#      its reason in note-partial. A row with "-" in both lane columns and
#      no NEVER-TOUCHED marker fails — a job the report prints as not
#      covered with no reason is the silence the report exists to break.
#
#      The lane vocabulary is DERIVED from the dispatcher, never restated: a
#      hand-maintained copy of "the lanes" is the same drift class as a
#      hand-maintained producer list, one level down.
#   7. Guard parity (#3323): every `scripts/*.sh` a TSV-scoped (mirrored) CI
#      job invokes is also invoked by the local gate, or carries a named
#      exception with its reason in scripts/check_guard_parity.py. A guard
#      added to CI without a local mirror — or a stale exception — fails.
#
# What this harness does NOT prove: that a row's lane column names the lane that
# really runs that job's step. Step names are free text, so there is no static
# mapping to check — this harness pins the job set, the lane vocabulary, and
# (item 7) the guard inventory per mirrored job: which scripts, not which
# lane really runs them. The report's LOGIC is pinned behaviourally in
# scripts/test_ci_fast_gate.sh, but against its OWN fixture table (one assertion
# per claim: a spaced lane list, `security` partial, `test-core` partial in the
# code lane and covered in the full lane, notes on every line). A wrong lane
# column in the REAL table would therefore pass both harnesses. That residual
# gap is accepted knowingly: the table is 14 hand-written rows that every
# developer reads on every run, so a wrong column is visible, not buried.
#
#   8. `mutants-pr-prepare` carries a job-level `if:` AND that `if:` is exactly
#      `github.event_name == 'pull_request'` (#3198). The condition is the ONLY
#      thing that keeps a 60-minute shard out of the merge queue and off the
#      nightly schedule, so it is load-bearing in a way no runtime signal can
#      show: a missing `if:` breaks nothing visibly today, it just spends the
#      shard inside the queue. TWO shapes must fail, checked in this order:
#      the condition is ABSENT (a prepare with no `if:` runs in the merge queue
#      and on `schedule`, which is the bug #3198 fixed), or it is PRESENT with
#      any other value. Presence is asserted first on purpose — a matcher that
#      only compared a present value would call a missing `if:` "unchanged"
#      and pass.
#
# Hermetic: no cargo, no network, no fixture repos — it reads the four files
# (ci.yml, the planner, the coverage table, mutants.yml) and nothing else.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CI_YML="${CI_GATE_STRUCTURE_YML:-$SCRIPT_DIR/../.github/workflows/ci.yml}"

# The guard must read the literals from the planner CI ACTUALLY executes, not
# from a potentially stale copy: derive it from ci.yml's `run:` step. T3 flips
# that step to the Rust binary and this picks it up without a second edit.
LIVE_PLANNER="$(sed -n 's|^[[:space:]]*run:[[:space:]]*bash[[:space:]]\+\(scripts/ci_plan[^[:space:]]*\).*$|\1|p' "$CI_YML" | head -1)"
case "$LIVE_PLANNER" in
  *.sh) PLAN_DEFAULT="$SCRIPT_DIR/$(basename "$LIVE_PLANNER")" ;;
  *)    PLAN_DEFAULT="$SCRIPT_DIR/../crates/webfang_benchmark/src/bin/ci_plan.rs" ;;
esac
PLAN="${CI_PLAN:-$PLAN_DEFAULT}"

# S3/B1: the guard must validate the planner CI actually executes. A drift
# between ci.yml's `run:` step and the file we read would certify a planner
# nobody runs.
CI_PLAN_RUN="$(grep -nE '^[[:space:]]*run:[[:space:]]*bash[[:space:]]+scripts/ci_plan\.sh' "$CI_YML" | head -1 || true)"
if [[ -n "$CI_PLAN_RUN" && "$PLAN" != *"/ci_plan.sh" && -z "${CI_PLAN:-}" ]]; then
  echo "FAIL: ci.yml still runs scripts/ci_plan.sh but the guard reads $PLAN"
  exit 1
fi

COVERAGE="${CI_FAST_GATE_COVERAGE:-$SCRIPT_DIR/ci_fast_gate_coverage.tsv}"
FAST_GATE="${CI_FAST_GATE:-$SCRIPT_DIR/ci_fast_gate.sh}"

fail=0
PASSED=0
ok() {
  PASSED=$((PASSED + 1))
  echo "OK: $1"
}
bad() {
  echo "FAIL: $1"
  fail=1
}

[ -f "$CI_YML" ] || { echo "FAIL: ci.yml not found at $CI_YML"; exit 1; }
[ -f "$PLAN" ] || { echo "FAIL: plan script not found at $PLAN"; exit 1; }
[ -f "$COVERAGE" ] || { echo "FAIL: fast-gate coverage table not found at $COVERAGE"; exit 1; }
[ -f "$FAST_GATE" ] || { echo "FAIL: fast gate not found at $FAST_GATE"; exit 1; }

# --- Planner constants (single source of truth) ------------------------------
FULL_PRODUCERS="$(sed -n 's/^FULL_PRODUCERS="\(.*\)"$/\1/p' "$PLAN")"
NARROW_PRODUCERS="$(sed -n 's/^NARROW_PRODUCERS="\(.*\)"$/\1/p' "$PLAN")"

if [[ -n "$FULL_PRODUCERS" ]]; then
  ok "FULL_PRODUCERS is non-empty ($FULL_PRODUCERS)"
else
  bad "FULL_PRODUCERS is empty or missing in the planner source"
fi
if [[ -n "$NARROW_PRODUCERS" ]]; then
  ok "NARROW_PRODUCERS is non-empty ($NARROW_PRODUCERS)"
else
  bad "NARROW_PRODUCERS is empty or missing in the planner source"
fi

to_set() { tr ',' '\n' <<<"$1" | tr ' ' '\n' | sed 's/^ *//;s/ *$//' | grep -v '^$' | sort | uniq; }
FULL_SET="$(to_set "$FULL_PRODUCERS")"
NARROW_SET="$(to_set "$NARROW_PRODUCERS")"

# --- Parse ci.yml: declared jobs, gate block, gate verify lists --------------
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT

# Declared top-level job ids: two-space indented `id:` lines AFTER the
# `jobs:` key (the `on:` trigger block also has two-space `key:` lines, so
# scanning must start at jobs:).
awk '
  /^jobs:/ { in_jobs = 1; next }
  in_jobs && /^[a-zA-Z_]/ { in_jobs = 0 }
  in_jobs && /^  [A-Za-z0-9_-]+:$/ {
    id = $0; gsub(/^ +|:$/, "", id); print id
  }
' "$CI_YML" > "$T/jobs.txt"

# Gate block: from `  gate:` up to the next top-level job (or EOF).
awk '
  /^  [A-Za-z0-9_-]+:$/ {
    in_gate = ($0 == "  gate:")
  }
  in_gate { print }
' "$CI_YML" > "$T/gate_block.txt"

# needs: [...] inside the gate block (the required-producers list).
GATE_NEEDS_RAW="$(sed -n 's/^    needs: \[\(.*\)\]$/\1/p' "$T/gate_block.txt" | head -1)"
if [[ -n "$GATE_NEEDS_RAW" ]]; then
  ok "gate.needs parsed ($GATE_NEEDS_RAW)"
else
  bad "could not parse gate.needs from ci.yml"
fi
GATE_SET="$(to_set "$GATE_NEEDS_RAW")"

# continue-on-error inside each gate producer's block.
awk '
  /^  [A-Za-z0-9_-]+:$/ { job = $0; gsub(/^ +|:$/, "", job); in_job = 1 }
  in_job && /^[[:space:]]*continue-on-error:/ { print job ": " $0 }
' "$CI_YML" > "$T/coe.txt"

# Gate verify step lists: the two `for job in ...` loops of the narrow branch.
SUCCESS_LIST="$(sed -n 's/^            for job in \(.*\); do$/\1/p' "$T/gate_block.txt" | head -1)"
SKIP_LIST="$(sed -n 's/^            for job in \(.*\); do$/\1/p' "$T/gate_block.txt" | tail -1)"
if [[ -n "$SUCCESS_LIST" && -n "$SKIP_LIST" ]]; then
  ok "gate verify lists parsed"
else
  bad "could not parse the gate verify step's narrow-scope lists"
fi
VERIFY_SET="$(to_set "$SUCCESS_LIST $SKIP_LIST change-scope")"

# --- 1. gate.needs == {change-scope} ∪ FULL ---------------------------------
EXPECTED_GATE="$( { echo change-scope; to_set "$FULL_PRODUCERS"; } | sort -u )"
if [[ "$GATE_SET" == "$EXPECTED_GATE" ]]; then
  ok "gate.needs == {change-scope} ∪ FULL_PRODUCERS"
else
  bad "gate.needs drifted from the planner: extra=[$(comm -13 <(echo "$EXPECTED_GATE") <(echo "$GATE_SET") | tr '\n' ' ')] missing=[$(comm -23 <(echo "$EXPECTED_GATE") <(echo "$GATE_SET") | tr '\n' ' ')]"
fi

# --- 2. NARROW ⊆ FULL, every producer is a declared job ----------------------
NARROW_EXTRA="$(comm -23 <(echo "$NARROW_SET") <(echo "$FULL_SET"))"
if [[ -z "$NARROW_EXTRA" ]]; then
  ok "NARROW ⊆ FULL"
else
  bad "NARROW has entries outside FULL: $(echo "$NARROW_EXTRA" | tr '\n' ' ')"
fi

PRODUCER_UNKNOWN="$(comm -23 <(echo "$FULL_SET") <(sort -u "$T/jobs.txt"))"
if [[ -z "$PRODUCER_UNKNOWN" ]]; then
  ok "every FULL producer is a declared ci.yml job"
else
  bad "planner names jobs that do not exist in ci.yml: $(echo "$PRODUCER_UNKNOWN" | tr '\n' ' ')"
fi

# --- 3. every declared job is gated or explicitly advisory -------------------
# Advisory allowlist (path:line-free, by job id). A job lands here ONLY with
# a written reason; adding a new non-advisory job without gate wiring fails
# assertion 1 of this harness.
# Each entry is `job|condition|reason`. The CONDITION is not decoration: it is
# the syntactic fact that justifies the exemption, checked against the job's own
# block below. Two shapes:
#
#   conditional:<ERE>  the job block must match <ERE>. The exemption is valid
#                      only while that clause is present, so removing it (a
#                      planner gate, a continue-on-error, an event pin) turns
#                      the entry into a `stale-exemption` failure.
#   visible-red        no structural tolerance exists in the block. The job is
#                      not a gate producer and nothing absorbs its red: it is
#                      visible in the run and invisible to the gate. Verified by
#                      asserting the block carries no `continue-on-error`, and
#                      re-announced as a warning on every run so it cannot be
#                      forgotten the way a prose reason is.
#
# A reason is prose and rots. `coverage` proved it: this table said
# "report-only upload, never gates" while the job had become a gate producer
# (#3105). Five entries below used to say "advisory" while carrying no
# `continue-on-error` at all, which is not a tolerant guard but a red nobody's
# gate sees.
#
# DELETING a job deletes its entry here: an entry whose job no longer exists is
# caught by 3b as `job-not-found`, so this table cannot keep a tombstone.
# `release` left this way (#3154 S5). No assertion was dropped with it: a gate
# producer that disappears silently still reds this harness — removing it from
# `gate.needs` while the planner still requires it fails assertion 1, and
# deleting the job from ci.yml fails assertion 2 ("planner names jobs that do
# not exist"). Both are the exact detection this table never provided.
#
# LIMIT, declared rather than implied away: conditions are syntactic (a text
# pattern inside the job block). They can prove "carries continue-on-error" or
# "is planner-gated". They cannot prove a job is *truly* advisory.
ALLOWLIST="gate|conditional:!\s*cancelled\(\)|the aggregate gate itself: it consumes gate.needs and cannot be one of its own producers
test-crossplatform|conditional:needs_crossplatform == 'true'|planner-gated cross-platform lane (#1608); promoted to required is a follow-up
tokio-console-smoke|conditional:event_name == 'schedule'|main and nightly only; never a pull_request lane
notify|conditional:event_name == 'schedule'|scheduled-run reporting, not a producer
feature-matrix|visible-red|advisory compile matrix: no if:, no continue-on-error, not a producer — its red reaches the run, not the gate
mcp|conditional:needs_mcp == 'true'|planner-gated handshake
miri|conditional:continue-on-error: true|nightly FFI lane, job-level continue-on-error
miri-infra-fast|conditional:continue-on-error: true|nightly FFI lane, job-level continue-on-error
miri-infra-slow|conditional:continue-on-error: true|nightly FFI lane, job-level continue-on-error
flake-detection|conditional:continue-on-error: true|nightly retries-0 flake report, job-level continue-on-error (#2286)
cfg-windows-lint|conditional:needs_crossplatform == 'true'|planner-gated cfg(windows) cross-lint (#2658 class found by #2732/#2733). NON-REQUIRED, status as-is (#3135): the ci.yml 'promote after 20 consecutive green runs' text is NOT a live condition — nothing counts the streak, no measured-cost record exists in the repo, and the text does not define what a countable run is (skipped-by-the-planner runs included or not), so wiring a counter would invent promotion policy rather than implement the stated one. Promotion needs an owner decision with a recorded cost measurement; until then this entry states the job's actual status, not a promise"


while IFS= read -r job; do
  [[ -n "$job" ]] || continue
  if grep -qx "$job" <<<"$GATE_SET"; then
    :
  elif cut -d'|' -f1 <<<"$ALLOWLIST" | grep -qx "$job"; then
    :
  else
    bad "job '$job' is neither in gate.needs nor on the advisory allowlist"
  fi
done < "$T/jobs.txt"
ok "every declared job is gated or on the advisory allowlist"

# --- 3b. every advisory exemption carries a condition that holds TODAY -------
# A reason in prose is not evidence. `coverage` sat on this allowlist saying
# "report-only upload, never gates" while it had become a gate producer (#3105),
# and five jobs are described as advisory here while carrying no
# `continue-on-error` at all: their red is invisible to the gate, not absorbed
# by the workflow. So each entry must name a machine-checkable condition that
# must match its OWN job block, and an entry without one fails — the same
# contract as scripts/check_intra_crate_direction_allowlist.txt, where an
# exemption that absorbs zero sites is an error.
#
# What this can prove is SYNTACTIC (a text pattern inside the job block). It
# cannot prove a job is truly advisory; that residual stays declared here
# rather than implied away.
STALE_EXEMPTIONS=""
while IFS= read -r entry; do
  [[ -n "$entry" ]] || continue
  job="$(printf '%s\n' "$entry" | cut -d'|' -f1)"
  cond="$(printf '%s\n' "$entry" | cut -d'|' -f2)"
  reason="$(printf '%s\n' "$entry" | cut -d'|' -f3)"
  if [[ -z "$cond" || -z "$reason" || "$cond" == "$reason" ]]; then
    STALE_EXEMPTIONS="$STALE_EXEMPTIONS $job(no-condition)"
    continue
  fi
  # Comment-stripped, so a condition can never be satisfied by prose: the same
  # rule the wiring checks below already apply to a harness named in a comment.
  # Extracted here rather than reusing CI_YML_LIVE, which is built later.
  block="$(awk -v j="  $job:" '
    $0 == j { inside = 1; next }
    inside && /^  [a-z][a-z0-9_-]*:/ { exit }
    inside { print }
  ' "$CI_YML" | sed 's/[[:space:]]*#.*$//')"
  kind="${cond%%:*}"
  pattern="${cond#*:}"
  if [[ -z "$block" ]]; then
    STALE_EXEMPTIONS="$STALE_EXEMPTIONS $job(job-not-found)"
    continue
  fi
  case "$kind" in
    conditional)
      if ! grep -qE -- "$pattern" <<< "$block"; then
        STALE_EXEMPTIONS="$STALE_EXEMPTIONS $job(condition-false:$pattern)"
      fi
      ;;
    visible-red)
      # The entry claims nothing in the block is tolerant. If the job gains a
      # continue-on-error it is no longer a visible red — the entry has to be
      # re-decided, not silently kept.
      if grep -qE 'continue-on-error' <<< "$block"; then
        STALE_EXEMPTIONS="$STALE_EXEMPTIONS $job(visible-red-now-tolerated)"
      fi
      ;;
    *)
      STALE_EXEMPTIONS="$STALE_EXEMPTIONS $job(unknown-condition-kind:$kind)"
      ;;
  esac
done <<< "$ALLOWLIST"
if [[ -z "$STALE_EXEMPTIONS" ]]; then
  ok "every advisory exemption carries a condition that holds in its job block"
else
  bad "advisory exemptions with no condition or a false one:$STALE_EXEMPTIONS"
fi

# --- 4. no continue-on-error on gate producers -------------------------------
COE_IN_GATE="$(while IFS= read -r line; do
  j="${line%%: *}"
  if grep -qx "$j" <<<"$GATE_SET"; then
    echo "$line"
  fi
done < "$T/coe.txt")"
if [[ -z "$COE_IN_GATE" ]]; then
  ok "no gate producer carries continue-on-error"
else
  bad "continue-on-error inside a gate producer: $(echo "$COE_IN_GATE" | tr '\n' ';')"
fi

# --- 5. the gate verify step consumes the same partition --------------------
if [[ "$VERIFY_SET" == "$GATE_SET" ]]; then
  ok "gate verify narrow lists + change-scope == gate.needs"
else
  bad "gate verify step drifted from gate.needs: extra=[$(comm -13 <(echo "$GATE_SET") <(echo "$VERIFY_SET") | tr '\n' ' ')] missing=[$(comm -23 <(echo "$GATE_SET") <(echo "$VERIFY_SET") | tr '\n' ' ')]"
fi

if grep -q '"change-scope".result' "$T/gate_block.txt"; then
  ok "gate verify fails when change-scope (the plan) failed"
else
  bad "gate verify does not check change-scope's result — a failed/empty plan could green the gate"
fi

# --- 6. the fast gate's coverage table describes EXACTLY gate.needs ----------
# `scripts/ci_fast_gate.sh` prints, at the end of every run, the `gate.needs`
# jobs its lane did not verify (#2559). That report is only worth reading if
# it is complete: a producer added to `gate.needs` and never declared here
# would be missing from the report — the very silence the report exists to
# break. So the two sets must match in BOTH directions, and every lane token
# must name a lane the gate actually dispatches.
COVERAGE_JOBS="$(awk -F'\t' '$1 !~ /^#/ && $1 != "" { print $1 }' "$COVERAGE" | sort -u)"
COVERAGE_LANES="$(awk -F'\t' '$1 !~ /^#/ && $1 != "" { print $2; print $3 }' "$COVERAGE" \
  | tr ',' '\n' | sed 's/^ *//;s/ *$//' | grep -v '^$' | grep -vx -- '-' | sort -u)"

# The lane vocabulary, read from the dispatcher's own assignments. The gate sets
# FAST_GATE_LANES in exactly the branches that reach the coverage report, so the
# set of values assigned there IS the set of lanes a row may name. Restating it
# by hand here would recreate, one level down, the drift this harness exists to
# catch.
GATE_LANES="$(sed -n 's/^ *FAST_GATE_LANES="\(.*\)"$/\1/p' "$FAST_GATE" \
  | tr ' ' '\n' | sed 's/^ *//;s/ *$//' | grep -v '^$' | sort -u)"

if [[ -n "$GATE_LANES" ]]; then
  ok "the fast gate's lanes were derived from its dispatcher ($(echo "$GATE_LANES" | tr '\n' ' '))"
else
  bad "could not derive any lane from $FAST_GATE (no FAST_GATE_LANES assignment found)"
fi

if [[ -n "$COVERAGE_JOBS" ]]; then
  ok "fast-gate coverage table parsed ($(wc -l <<<"$COVERAGE_JOBS" | tr -d ' ') jobs)"
else
  bad "could not parse any job from $COVERAGE"
fi

COVERAGE_MISSING="$(comm -23 <(echo "$GATE_SET") <(echo "$COVERAGE_JOBS"))"
if [[ -z "$COVERAGE_MISSING" ]]; then
  ok "every gate.needs job is declared in the fast-gate coverage table"
else
  bad "gate.needs jobs absent from the fast-gate coverage table: $(echo "$COVERAGE_MISSING" | tr '\n' ' ')"
fi

COVERAGE_EXTRA="$(comm -13 <(echo "$GATE_SET") <(echo "$COVERAGE_JOBS"))"
if [[ -z "$COVERAGE_EXTRA" ]]; then
  ok "the fast-gate coverage table declares no job outside gate.needs"
else
  bad "the fast-gate coverage table names jobs that are not gate.needs: $(echo "$COVERAGE_EXTRA" | tr '\n' ' ')"
fi

COVERAGE_BAD_LANE="$(comm -23 <(echo "$COVERAGE_LANES") <(echo "$GATE_LANES"))"
if [[ -z "$COVERAGE_BAD_LANE" ]]; then
  ok "every lane named in the coverage table is a lane the dispatcher assigns ($(echo "$GATE_LANES" | tr '\n' ' '))"
else
  bad "lane(s) in the coverage table that the dispatcher never assigns: $(echo "$COVERAGE_BAD_LANE" | tr '\n' ' ')"
fi

# --- 6b. every row is classified: full, partial (named), or NEVER-TOUCHED -----
# Presence in the table (check 6) proves a job is DECLARED; it does not prove
# the declaration says anything. A row with "-" in both lane columns and a
# bare description in note-partial (the pre-#3109 `artifact-guards` shape:
# "the five test_artifact_*.sh producers" — a noun phrase, no reason, no
# manual command) passed every check while telling the reader nothing about
# why no lane runs it or what to run by hand. The marker contract is the
# machine-checkable part: a never-touched row's note-partial must START with
# `NEVER-TOUCHED`. A partial row must name what is missing (note-partial not
# "-"), a full row what runs (note-full not "-") — "-" is the column's own
# no-note marker, never a name.
CLASSIFICATION_GAPS=""
while IFS=$'\t' read -r c_job c_full c_partial c_note_full c_note_partial; do
  case "$c_job" in '' | '#'*) continue ;; esac
  if [[ "$c_full" == "-" && "$c_partial" == "-" ]]; then
    case "$c_note_partial" in
      NEVER-TOUCHED*) ;;
      *) CLASSIFICATION_GAPS="$CLASSIFICATION_GAPS $c_job(no-lane-no-exception)" ;;
    esac
  elif [[ "$c_partial" != "-" && ( -z "${c_note_partial:-}" || "$c_note_partial" == "-" ) ]]; then
    CLASSIFICATION_GAPS="$CLASSIFICATION_GAPS $c_job(partial-unnamed)"
  fi
  if [[ "$c_full" != "-" && ( -z "${c_note_full:-}" || "$c_note_full" == "-" ) ]]; then
    CLASSIFICATION_GAPS="$CLASSIFICATION_GAPS $c_job(full-unnamed)"
  fi
done < "$COVERAGE"
if [[ -z "$CLASSIFICATION_GAPS" ]]; then
  ok "every gate.needs job is classified full, partial (named), or NEVER-TOUCHED with a reason (#3109)"
else
  bad "coverage rows with neither a lane nor a named exception (or an unnamed full/partial claim):$CLASSIFICATION_GAPS"
fi

# --- 7. Every scripts/*.sh named in a coverage note must be wired in ci.yml ---
# The notes are DECLARATIONS of what covers each job. The M4 mutation (F1a
# review, PR #2926) proved that deleting a harness's invocation from the
# workflows left nothing red — the declaration rotted into stale prose. A
# script named in a data-row note and absent from LIVE ci.yml lines fails
# here, so the declaration stays live. Commented-out wiring counts as removed
# (the M2c lesson: text-level matching misses the commented form). Header
# rows are exempt (they cite, not declare).
NOTE_SCRIPTS="$(awk -F'\t' '$1 !~ /^#/ && $1 != "" {print $4"\n"$5}' "$COVERAGE" \
  | grep -oE 'scripts/[A-Za-z0-9_-]+\.sh' | sort -u)"
CI_YML_LIVE="$(sed 's/[[:space:]]*#.*$//' "$CI_YML")"
if [[ -z "$NOTE_SCRIPTS" ]]; then
  ok "no scripts named in coverage notes (nothing to wire-check)"
else
  MISSING_WIRING=""
  while IFS= read -r named; do
    # full-consumption grep, NOT -q: under set -o pipefail an early-exit -q
    # SIGPIPEs the producing printf and fails even on a match — the same trap
    # expect_match already hit with the 161 KB ci.yml.
    printf '%s\n' "$CI_YML_LIVE" | grep -E -- "$named" > /dev/null || MISSING_WIRING="$MISSING_WIRING $named"
  done <<< "$NOTE_SCRIPTS"
  if [[ -z "$MISSING_WIRING" ]]; then
    ok "every script named in a coverage note is wired in ci.yml ($(printf '%s\n' "$NOTE_SCRIPTS" | wc -l) scripts)"
  else
    bad "scripts named in coverage notes but not wired in live ci.yml lines:$MISSING_WIRING"
  fi
fi

# --- 8. A narrow-scope skip is the job's OWN decision -------------------------
# The gate's narrow branch requires every code producer to be EXACTLY `skipped`
# on a docs-only diff. A producer that carries its own `if:` can only reach that
# `skipped` if the condition reads the PLAN's `run_code_jobs`: an event-shaped
# condition (or a condition that ignores the plan) runs the job regardless of
# the diff, and a producer with no `if:` at all inherits the skip from another
# `needs:` entry — the serialization #3206 removed (`coverage` sat behind
# `needs: [test-full]` and consumed nothing, so its docs-only `skipped` was
# inherited; once that `needs:` became `[change-scope]`, the inherited skip was
# gone and every docs-only PR would have gone red on a REQUIRED check).
#
# `code-quality` is the accepted remaining inheritance shape: no `if:`, skipped
# with its own `needs: [clippy]`. What this assertion forbids is the trap shape:
# a narrow-scope producer that has an `if:` and never reads `run_code_jobs`.
NARROW_SKIP_UNSCOPED=""
for job in $(to_set "$SKIP_LIST"); do
  block="$(awk -v j="  $job:" '
    $0 == j { inside = 1; next }
    inside && /^  [a-z][a-z0-9_-]*:/ { exit }
    inside { print }
  ' "$CI_YML" | sed 's/[[:space:]]*#.*$//')"
  if grep -qE '^[[:space:]]*if:' <<<"$block" && ! grep -q 'run_code_jobs' <<<"$block"; then
    NARROW_SKIP_UNSCOPED="$NARROW_SKIP_UNSCOPED $job"
  fi
done
if [[ -z "$NARROW_SKIP_UNSCOPED" ]]; then
  ok "every narrow-scope skipped producer with its own if: gates on run_code_jobs"
else
  bad "narrow-scope producer(s) with an if: that never reads the plan's run_code_jobs (they can never be 'skipped' on a docs-only diff, so the narrow branch reds):$NARROW_SKIP_UNSCOPED"
fi

# --- 9. `coverage` keeps running on a push -----------------------------------
# On `main` a docs-only push skipped `coverage`: its `skipped` was INHERITED from
# `needs: [test-full]`, which the plan skips. That leaves the next pull request
# without a base report (codecov's missing-base-report). `coverage.if:` therefore
# opens with an unconditional push arm, before the plan condition.
COVERAGE_IF="$(awk -v j="  coverage:" '
  $0 == j { inside = 1; next }
  inside && /^  [a-z][a-z0-9_-]*:/ { exit }
  inside && /^[[:space:]]*if:/ { print; exit }
' "$CI_YML")"
if grep -qF "github.event_name == 'push' ||" <<<"$COVERAGE_IF"; then
  ok "coverage runs on a push without consulting the plan (base report for the next PR)"
else
  bad "coverage.if: has no unconditional push arm, so a docs-only push skips it and the next PR has no base report: ${COVERAGE_IF:-<no if: found>}"
fi

# --- 10. The gate's narrow branch expects that exemption ---------------------
# `coverage` is a `gate.needs` producer and the gate's narrow branch requires
# every other code producer to be exactly `skipped`. Without the push exemption
# the gate would red a REQUIRED check on every docs-only push, which is the
# combination this branch had to teach the gate about.
GATE_BLOCK="$(awk '
  $0 == "  gate:" { inside = 1; next }
  inside && /^  [a-z][a-z0-9_-]*:/ { exit }
  inside { print }
' "$CI_YML")"
# The needle is assembled from a $ literal so no `$` sits inside single quotes
# (SC2016): the gate's text is data here, not something to expand.
DOLLAR='$'
GATE_EXEMPT="[ \"${DOLLAR}job\" = \"coverage\" ] && [ \"${DOLLAR}{EVENT_NAME:-}\" = \"push\" ]"
if grep -qF "$GATE_EXEMPT" <<<"$GATE_BLOCK"; then
  ok "the gate expects coverage to succeed on a push and to skip on every other event"
else
  bad "the gate's narrow branch does not exempt coverage on a push, so a docs-only push reds CI Gate on a REQUIRED check"
fi

# --- 11. The extractor's producer covers every step that needs it ------------
# `Restore/Build/Save intra-crate-lint` produce
# `tools/intra-crate-lint/target/debug/intra-crate-lint`. Three steps drive the
# gate that resolves that binary and fail CLOSED with `prerequisite-missing`
# when it is absent, and `Guard coverage meta-guard (full mutation run)` starts
# every wired harness on a push, so it needs the binary too.
#
# The scoping (#3207) put the producer and its three consumers behind
# `docs_only != 'true'` and left the mutation run behind the event condition
# alone. On a push the plan can resolve `docs_only=true`, so the producer
# skipped while the mutation run still ran: main went red on 07a917c0 with
# `prerequisite-missing: intra-crate lint extractor`.
#
# What this asserts is the exact contract the job needs, not a general
# set-inclusion proof: the producer's `if:` keeps the docs-only gate AND carries
# the mutation run's event window as a disjunct, so the window in which the
# consumer runs is inside the window in which the producer builds.
step_if() {
  awk -v s="      - name: $1" '
    $0 == s { inside = 1; next }
    inside && /^      - name: / { exit }
    inside && /^[[:space:]]*if:/ { sub(/^[[:space:]]*if:[[:space:]]*/, ""); print; exit }
  ' "$CI_YML"
}
# step_body <name> -> that step's own lines, from its `- name:` to the next one.
# Scoping matters: the Restore and the Save steps carry the same `path:` line, so
# a whole-file grep cannot tell a Restore-only move from an intact pair. Measured
# (round 6): a moved Restore path still matched the whole-file assertion, and the
# harness stayed green.
step_body() {
  awk -v s="      - name: $1" '
    $0 == s { inside = 1; print; next }
    inside && /^      - name: / { exit }
    inside { print }
  ' "$CI_YML"
}
MUTATION_WINDOW="github.event_name != 'pull_request' && github.event_name != 'merge_group'"
PRODUCER_IF="$(step_if 'Build the intra-crate lint tool')"
MUTATION_IF="$(step_if 'Guard coverage meta-guard (full mutation run)')"
if grep -qF "docs_only != 'true'" <<<"$PRODUCER_IF" \
  && grep -qF "|| ($MUTATION_WINDOW)" <<<"$PRODUCER_IF"; then
  ok "the extractor's producer runs whenever the mutation run executes"
else
  bad "the extractor's producer (if: $PRODUCER_IF) does not cover the mutation run's window ($MUTATION_WINDOW): a docs-only push skips the build and the mutation run fails with prerequisite-missing"
fi
if [[ "$MUTATION_IF" == "$MUTATION_WINDOW" ]]; then
  ok "the mutation run keeps its push-only window (not scoped onto docs_only)"
else
  bad "the mutation run's if: drifted ($MUTATION_IF): scoping it onto docs_only would stop proving the meta-guard on every docs-only push to main"
fi
EXTRACTOR_CONSUMERS_UNSCOPED=""
for s in 'Intra-crate direction gate (strict)' \
         'Intra-crate direction gate semantics harness' \
         'Intra-crate allowlist semantics harness'; do
  ci="$(step_if "$s")"
  grep -qF "docs_only != 'true'" <<<"$ci" || EXTRACTOR_CONSUMERS_UNSCOPED="$EXTRACTOR_CONSUMERS_UNSCOPED $s"
done
if [[ -z "$EXTRACTOR_CONSUMERS_UNSCOPED" ]]; then
  ok "every extractor consumer carries the docs-only condition of the build"
else
  bad "extractor consumer(s) that do not carry the docs-only condition (they run on a docs-only diff where the producer is allowed to skip):$EXTRACTOR_CONSUMERS_UNSCOPED"
fi

# --- S1 widened: the whole extractor family, not only its producer ----------
# Assertion 11 pinned the producer and three consumers. Measured gaps (#3274):
# `Intra-crate lint tool tests` and the cache Save step carry an `if:` nothing
# checks, and the Restore key is what decides whether a stale binary is fed to
# every consumer — flip either and the suite stays green while CI pays for a
# tree it cannot describe.
EXTRACTOR_TESTS_IF="$(step_if 'Intra-crate lint tool tests')"
case "$EXTRACTOR_TESTS_IF" in
  "needs.change-scope.outputs.docs_only != 'true'")
    ok "the extractor's own test step keeps its docs-only condition" ;;
  *)
    bad "the extractor's test step if: drifted (got '$EXTRACTOR_TESTS_IF'): it must be exactly the docs-only condition" ;;
esac
EXTRACTOR_SAVE_IF="$(step_if 'Save intra-crate-lint cache')"
if grep -qF "github.ref == 'refs/heads/main'" <<<"$EXTRACTOR_SAVE_IF" \
  && grep -qF "steps.lint-cache.outputs.cache-hit != 'true'" <<<"$EXTRACTOR_SAVE_IF"; then
  ok "the extractor cache Save step dedupes on cache-hit and stays main-only"
else
  bad "the extractor cache Save step if: drifted (got '$EXTRACTOR_SAVE_IF'): an unconditional save uploads the pre-build tree and a save off main poisons the shared key"
fi
# The Restore half: same condition as the Build, and the cache PATH is what the
# consumers read (`tools/intra-crate-lint/target`). An unconditional restore on a
# docs-only diff would hydrate a tree that the build is allowed to skip.
RESTORE_IF="$(step_if 'Restore intra-crate-lint cache')"
if [[ "$RESTORE_IF" == "$PRODUCER_IF" ]]; then
  ok "the extractor cache Restore carries the producer's condition"
else
  bad "the extractor cache Restore if: drifted (got '$RESTORE_IF', producer is '$PRODUCER_IF'): a Restore that runs where the Build may skip hydrates a cache for a tree that was never built"
fi
RESTORE_BODY="$(step_body 'Restore intra-crate-lint cache')"
if printf '%s\n' "$RESTORE_BODY" | grep -qE '^[[:space:]]*path: tools/intra-crate-lint/target$'; then
  ok "the extractor cache Restore still publishes tools/intra-crate-lint/target"
else
  bad "the extractor cache Restore path drifted away from tools/intra-crate-lint/target: the consumers read that directory, so a move silently forces a cold build on every run"
fi

# --- S1b: the cross-platform matrix is push-only, by design (#2342) ----------
# Measured (round 4): `merge_group` does NOT run `Tests (windows-latest)` or
# `Tests (macos-latest)` even when the plan says needs_crossplatform=true, so a
# Windows-only regression cannot be seen before the commit lands. That is a
# deliberate decision (#2342: off the PR path), and it is exactly the reason the
# merge-queue verdict is NOT a substitute for the push verdict for those jobs.
XPLAT_IF="$(awk '/^  test-crossplatform:$/{f=1;next} f&&/^  [A-Za-z0-9_-]+:$/{exit} f&&/^    if:/{sub(/^    if: */,"");print;exit}' "$CI_YML")"
XPLAT_EXPECTED="\${{ (github.event_name == 'push' || github.event_name == 'schedule' || github.event_name == 'workflow_dispatch') && needs.change-scope.outputs.run_code_jobs == 'true' && needs.change-scope.outputs.needs_crossplatform == 'true' }}"
if [[ "$XPLAT_IF" == "$XPLAT_EXPECTED" ]]; then
  ok "the cross-platform matrix stays push-only: merge_group cannot see a Windows-only regression (#2342)"
else
  bad "test-crossplatform if: drifted (got '$XPLAT_IF'): widening it to merge_group changes what the merge queue verifies, and dropping push stops main from ever running the Windows lane"
fi

CACHE_KEYS_PINNED="$(grep -cF "key: intra-crate-lint-\${{ runner.os }}-\${{ hashFiles('tools/intra-crate-lint/Cargo.lock') }}-\${{ hashFiles('rust-toolchain.toml') }}" "$CI_YML" || true)"
if [[ "$CACHE_KEYS_PINNED" == "2" ]]; then
  ok "both extractor cache keys hash the tool lockfile and the toolchain"
else
  bad "the extractor cache key literal appears $CACHE_KEYS_PINNED time(s), expected 2 (Restore + Save): a key without the lockfile hash feeds every consumer a binary built from another dependency set"
fi

# --- S7 widened: `continue-on-error` needs an allowlist in EVERY workflow ----
# Measured (#3274 hole 2, round 3): adding `continue-on-error: true` to a job
# outside `gate.needs` left every harness green, because assertion 4 constrains
# gate producers only. `test-crossplatform` is NOT in gate.needs (verified in
# ci.yml), so its failures never reach CI Gate — which is why a silent advisory
# flip there is invisible until main is red.
#
# Round 4 widened it: the pin used to read `ci.yml` only, so the SAME class was
# open in the three workflows that decide a release — `release-plz.yml` (the job
# whose green/red decides whether the mission is done), `pr-validation.yml` (the
# gate that admits a PR) and the advisory lanes of `mutants.yml` and
# `sanitizers.yml`. Every entry is keyed by file + job (+ step when the flag sits
# on a step) and carries the reason it is safe; a NEW one reds this harness.
# The workflow set is overridable so a self-test can mutate a workflow that is
# NOT ci.yml and prove this pin still fails closed there.
WF_ROOT="${CI_GATE_STRUCTURE_WORKFLOWS_DIR:-$SCRIPT_DIR/../.github/workflows}"
COE_OBSERVED="$(for wf in "$WF_ROOT"/*.yml; do
  # Honour the CI_GATE_STRUCTURE_YML override: the self-tests mutate ci.yml in a
  # throwaway copy, and a pin that ignored the copy would stay green on a broken
  # input (measured: this exact case).
  path="$wf"
  [[ "$(basename "$wf")" == "ci.yml" && "$WF_ROOT" == "$SCRIPT_DIR/../.github/workflows" ]] && path="$CI_YML"
  awk -v f="$(basename "$wf")" '
    /^  [A-Za-z0-9_.-]+:$/ { job = $0; sub(/^  /, "", job); sub(/:$/, "", job); step = "-" }
    /^ +- name: / { s = $0; sub(/^ +- name: /, "", s); step = s }
    /^[[:space:]]*continue-on-error: true/ { printf "%s|%s|%s\n", f, job, step }
  ' "$path"
done | sort)"
COE_ALLOWED="$(sed 's/[[:space:]]*#.*$//' <<'COE_EOF' | grep -v '^$' | sort
ci.yml|flake-detection|-                     # #2286 report-only lane; red job, green workflow, nothing consumes it
ci.yml|miri|-                               # #2489 Miri is advisory by design; no gate producer depends on it
ci.yml|miri-infra-fast|-                    # #2489 same, infra subset
ci.yml|miri-infra-slow|-                    # #2489 same, slow infra subset
mutants.yml|mutants-pr-shards|Run mutation testing (shard)   # advisory per shard; the required context is the separate PR-diff job
mutants.yml|mutants-weekly|Run mutation testing (shard)      # weekly sweep reports only; nothing gates on it
pr-validation.yml|auto-label-type|-         # the labeler never blocks validation: a skipped label is re-applied by the next event
release-plz.yml|release-plz-release|Run release-plz   # duplicate-tag 422 after a verified tag; re-decided by scripts/verify-release-tag.sh on the next step
sanitizers.yml|lsan|LeakSanitizer           # advisory sanitizer lane, off the required path
sanitizers.yml|miri|Miri on concurrency code   # advisory sanitizer lane, off the required path
sanitizers.yml|tsan|-                       # advisory sanitizer lane, off the required path
COE_EOF
)"
if [[ "$COE_OBSERVED" == "$COE_ALLOWED" ]]; then
  ok "every continue-on-error in .github/workflows/ is allowlisted with its reason ($(printf '%s\n' "$COE_ALLOWED" | wc -l) entries across $(printf '%s\n' "$COE_ALLOWED" | cut -d'|' -f1 | sort -u | wc -l) workflows)"
else
  bad "continue-on-error drifted from the reasoned allowlist. New without a reason: [$(comm -23 <(printf '%s\n' "$COE_OBSERVED") <(printf '%s\n' "$COE_ALLOWED") | tr '\n' ' ')] Allowlisted but gone: [$(comm -13 <(printf '%s\n' "$COE_OBSERVED") <(printf '%s\n' "$COE_ALLOWED") | tr '\n' ' ')]. Nothing else reds when an advisory silently stops gating"
fi
COE_IN_GATE=""
for j in $(printf '%s\n' "$COE_OBSERVED" | awk -F'|' '$1=="ci.yml"{print $2}'); do
  case " $GATE_SET " in *" $j "*) COE_IN_GATE="$COE_IN_GATE $j" ;; esac
done
if [[ -z "$COE_IN_GATE" ]]; then
  ok "no advisory job sits inside gate.needs"
else
  bad "advisory (continue-on-error) job(s) inside gate.needs:$COE_IN_GATE — the gate would report success while the job it gates is red"
fi

# --- S7: the release-plz tolerance must not become a green lie ---------------
# `release-plz.yml` sets continue-on-error on the release command and re-decides
# on the next step. Measured in a /tmp fixture (round 4): before this pin, ANY
# non-zero exit with a trusted tag at HEAD printed "known duplicate-tag 422" and
# exited 0 — a real failure (token revoked after the tag, a retried job, a wrong
# expected version) went green. The script now requires the tag it verified to
# be the `v<workspace version>` this tree expects.
VERIFY_TAG_SH="${CI_GATE_STRUCTURE_VERIFY_TAG:-$SCRIPT_DIR/../scripts/verify-release-tag.sh}"
# shellcheck disable=SC2016  # the patterns are literal source text, not shell expansions
if grep -qF 'EXPECTED_TAGS' "$VERIFY_TAG_SH" \
  && grep -qF 'sort -u)" != "$EXPECTED_TAGS"' "$VERIFY_TAG_SH"; then
  ok "the release-plz tolerance compares the whole expected tag SET, not any single trusted tag"
else
  bad "scripts/verify-release-tag.sh no longer compares the verified tags against the workspace version's expected set: a non-zero release-plz exit would be reported as the duplicate-tag 422 for ANY trusted tag at HEAD (measured green lie, round 4)"
fi

# --- S8: the nextest flaky policy is a decision, so it is pinned -------------
# Measured (#3274 hole 1): flipping `.config/nextest.toml` to
# `flaky-result = "pass"` left all three guards green, and that is the exact
# mechanism behind main's recent reds: `fail` turns every tolerated retry into
# a failed run, `pass` turns a real regression that retries into a green one.
NEXTEST_TOML="${NEXTEST_TOML:-$SCRIPT_DIR/../.config/nextest.toml}"
NEXTEST_DEFAULT="$(awk '
  /^\[profile\.default\]/ { inside = 1; next }
  inside && /^\[/ { exit }
  inside { print }
' "$NEXTEST_TOML")"
if grep -qE '^flaky-result[[:space:]]*=[[:space:]]*"fail"' <<<"$NEXTEST_DEFAULT"; then
  ok "nextest treats a test that only passes on retry as a failure (flaky-result = \"fail\")"
else
  bad "[profile.default] lost flaky-result = \"fail\": every tolerated retry becomes an invisible pass and the nightly lane is the only place a regression shows"
fi
if grep -qE '^retries[[:space:]]*=.*count[[:space:]]*=[[:space:]]*2' <<<"$NEXTEST_DEFAULT"; then
  ok "nextest keeps the two-attempt retry budget the enforcement assumes"
else
  bad "[profile.default] retries drifted from count = 2: with 1 attempt flaky-result = \"fail\" reds every transient, with 3+ it hides a second failure behind another retry"
fi
FLAKY_OVERRIDES="$(awk '
  /^\[\[profile\.[A-Za-z0-9_.-]+\.overrides\]\]/ { ov = 1; next }
  /^\[/ { ov = 0 }
  ov && /^[[:space:]]*flaky-result[[:space:]]*=/ { print NR ": " $0 }
' "$NEXTEST_TOML")"
if [[ -z "$FLAKY_OVERRIDES" ]]; then
  ok "no per-test flaky-result override exists (the exception list is empty)"
else
  bad "per-test flaky-result override(s) found: $FLAKY_OVERRIDES — a per-test exception is an owner decision and must be written here with its issue, never added silently"
fi
FLAKY_PROFILES="$(awk '
  /^\[/ { sec = $0 }
  /^[[:space:]]*flaky-result[[:space:]]*=/ { print sec " -> " $0 }
' "$NEXTEST_TOML")"
FLAKY_PROFILES_EXPECTED='[profile.default] -> flaky-result = "fail"
[profile.coverage] -> flaky-result = "pass"'
if [[ "$FLAKY_PROFILES" == "$FLAKY_PROFILES_EXPECTED" ]]; then
  ok "flaky-result is configured in exactly two profiles, both allowlisted (default fails, coverage passes)"
else
  bad "profile-level flaky-result drifted: got [$FLAKY_PROFILES], expected [$FLAKY_PROFILES_EXPECTED]. Coverage is deliberately neutral because it measures lines, not retries; any other profile needs its reason here"
fi

# --- S9: the relaxed tag-ancestry wiring is a decision, so it is pinned -------
# The coherence step may relax only the ancestry half, and only for a pull
# request whose base is a release or support line. An always-true switch
# would silently disable the ancestry guard on every PR to main, and a
# non-empty test in the shell would let the string "false" enable the
# relaxation: both shapes must red here, never pass as wiring drift.
RELAX_LINE="$(grep -F 'COHERENCE_RELAX_TAG_ANCESTRY:' "$CI_YML" | head -1 || true)"
if printf '%s' "$RELAX_LINE" | grep -qF "github.event_name == 'pull_request'" \
  && printf '%s' "$RELAX_LINE" | grep -qF "startsWith(github.event.pull_request.base.ref, 'release/')" \
  && printf '%s' "$RELAX_LINE" | grep -qF "startsWith(github.event.pull_request.base.ref, 'support/')"; then
  ok "tag ancestry is relaxed only for pull requests targeting release or support lines"
else
  bad "the tag-ancestry relaxation no longer depends on the event and the PR base ref with release/ and support/ prefixes (got: $RELAX_LINE): an always-true or base-blind switch would silently disable the ancestry guard on main"
fi
RELEASE_PLZ_YML="$WF_ROOT/release-plz.yml"
# shellcheck disable=SC2016  # the pattern is literal ci.yml source text, not a shell expansion
if grep -qF '[ "$COHERENCE_RELAX_TAG_ANCESTRY" = "true" ]' "$CI_YML" \
  && { [[ ! -f "$RELEASE_PLZ_YML" ]] || ! grep -qF -- '--allow-non-ancestor-tag' "$RELEASE_PLZ_YML"; }; then
  ok "the coherence step passes the relaxation only on an exact true and release-plz.yml stays strict"
else
  bad "the coherence step must compare the switch against \"true\" (a non-empty test would let 'false' enable the relaxation) and release-plz.yml must never pass --allow-non-ancestor-tag"
fi

# --- 8. the mutants PR planner gate is presence-checked THEN value-checked ---
# #3198: `mutants-pr-prepare` steps aside in the merge queue and never runs on
# `schedule`; the trigger stays declared so the required context still reports.
# The job-level `if:` IS that mechanism, and it is invisible to every runtime
# signal, so it is pinned here — presence first, then the exact value.
MUTANTS_YML="${CI_GATE_STRUCTURE_MUTANTS_YML:-$SCRIPT_DIR/../.github/workflows/mutants.yml}"
if [[ ! -f "$MUTANTS_YML" ]]; then
  bad "mutants workflow not found at $MUTANTS_YML"
else
  MUTANTS_PREPARE_BLOCK="$(awk '
    $0 == "  mutants-pr-prepare:" { inside = 1; next }
    inside && /^  [a-z][a-z0-9_-]*:/ { exit }
    inside { print }
  ' "$MUTANTS_YML" | sed 's/[[:space:]]*#.*$//')"
  if [[ -z "$MUTANTS_PREPARE_BLOCK" ]]; then
    bad "no 'mutants-pr-prepare:' job block in $MUTANTS_YML — the #3198 planner gate has nowhere to live"
  else
    # Job-level scalars are 4-space indented; a step's own `if:` is 8-space, so
    # this can only match the job's own condition line.
    PREPARE_IF="$(grep -m1 -E '^    if:' <<< "$MUTANTS_PREPARE_BLOCK" || true)"
    PREPARE_IF_VALUE="$(printf '%s' "${PREPARE_IF#    if:}" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
    if [[ -z "$PREPARE_IF_VALUE" ]]; then
      bad "mutants-pr-prepare has no job-level 'if:' — nothing stops it running in the merge queue and on schedule (#3198)"
    elif [[ "$PREPARE_IF_VALUE" != "github.event_name == 'pull_request'" ]]; then
      bad "mutants-pr-prepare 'if:' is '$PREPARE_IF_VALUE', expected github.event_name == 'pull_request' (#3198)"
    else
      ok "mutants-pr-prepare is pinned to pull_request by a present job-level if: (#3198)"
    fi
  fi
fi

echo
if [[ "$fail" -ne 0 ]]; then
  echo "ci_gate_structure: $PASSED passed, at least one assertion FAILED."
  exit 1
fi

# --- S9: guard parity — mirrored CI guards run locally (#3323) ----------------
# Item 7 of the contract above. The checker recomputes the per-job script
# inventory from ci.yml + the coverage TSV and compares it with what the fast
# gate invokes; a CI guard with no local mirror (and no named exception)
# fails here instead of surfacing as a CI round after push.
if python3 "$SCRIPT_DIR/check_guard_parity.py"; then
  ok "guard parity: every mirrored CI guard runs locally or is excepted by name"
else
  bad "guard parity failed (see checker output above)"
fi

# --- Self-test: every guard must be able to FAIL -----------------------------
# A structural guard that cannot red is indistinguishable from no guard at
# all. Each case mutates a THROWAWAY copy (never the repository) and asserts
# the harness exits non-zero.
#
# Depth guard: the self-tests re-invoke this harness. A nested run on a
# BROKEN input exits at the summary before reaching this section, but an
# INTACT nested run (case 8) would recurse into its own self-tests forever.
# One level of self-tests is the contract; deeper levels skip them.
expect_fail() {
  local case_name="$1"
  # One level of self-tests is the contract for EVERY case, not only the intact
  # one. Without this, a mutation whose anchor has rotted yields a GREEN nested
  # run that reaches its own self-tests and recurses: measured on a branch that
  # had rewritten `coverage.if`, the suite stalled 44 minutes spawning one
  # process every ~3.7 s. `timeout` turns any future hang into a FAIL in
  # seconds instead of a stalled CI job.
  if timeout 120 env CI_GATE_STRUCTURE_SELFTEST_DEPTH=1 bash "$0" > /dev/null 2>&1; then
    bad "self-test '$case_name': the harness stayed GREEN on a broken input"
  else
    ok "self-test '$case_name': the harness fails closed"
  fi
}

# The nested intact run (case 8) must not recurse into its own self-tests.
if [[ "${CI_GATE_STRUCTURE_SELFTEST_DEPTH:-0}" -ge 1 ]]; then
  echo "All ci_gate_structure checks passed ($PASSED assertions; self-tests skipped at depth >= 1)."
  exit "$fail"
fi

SELF="$T/self"
mkdir -p "$SELF"

# Case 1: a producer removed from gate.needs.
sed 's/, test-release-provenance//' "$CI_YML" > "$SELF/ci.yml"
export CI_GATE_STRUCTURE_YML="$SELF/ci.yml" CI_PLAN="$PLAN"
expect_fail "producer removed from gate.needs"

# Case 2: a new non-advisory job with no gate wiring.
{ cat "$CI_YML"; printf '\n  new-ungated-job:\n    name: New ungated job\n    runs-on: ubuntu-latest\n'; } > "$SELF/ci.yml"
expect_fail "ungated new job"

# Case 3: continue-on-error inside a gate producer.
awk '
  /^  fmt:/ { in_fmt = 1 }
  in_fmt && /^    runs-on:/ { print; print "    continue-on-error: true"; in_fmt = 0; next }
  { print }
' "$CI_YML" > "$SELF/ci.yml"
expect_fail "continue-on-error on a gate producer"

# Case 4: the planner emits an empty producer list.
sed 's/^FULL_PRODUCERS=.*/FULL_PRODUCERS=""/' "$PLAN" > "$SELF/ci_plan.sh"
export CI_GATE_STRUCTURE_YML="$CI_YML" CI_PLAN="$SELF/ci_plan.sh"
expect_fail "empty FULL_PRODUCERS in the planner"

# Case 5: a producer missing from the fast gate's coverage table — the exact
# silence the report exists to break.
export CI_PLAN="$PLAN"
awk -F'\t' '$1 != "fmt"' "$COVERAGE" > "$SELF/coverage-missing.tsv"
export CI_FAST_GATE_COVERAGE="$SELF/coverage-missing.tsv"
expect_fail "gate.needs job missing from the coverage table"

# Case 6: the coverage table names a job that is not gate.needs — a stale row
# from a retired producer.
{ cat "$COVERAGE"; printf 'retired-job\tcode\t-\tno longer a producer\t-\n'; } > "$SELF/coverage-extra.tsv"
export CI_FAST_GATE_COVERAGE="$SELF/coverage-extra.tsv"
expect_fail "coverage table row outside gate.needs"

# Case 7: the table names a lane the dispatcher no longer assigns. The lane
# vocabulary is derived, so retiring a lane must red this harness rather than
# leaving a row that certifies coverage nobody provides.
export CI_FAST_GATE_COVERAGE="$COVERAGE"
sed 's/^  FAST_GATE_LANES="code"$/  FAST_GATE_LANES=""/' "$FAST_GATE" > "$SELF/ci_fast_gate.sh"
export CI_FAST_GATE="$SELF/ci_fast_gate.sh"
expect_fail "coverage table lane the dispatcher no longer assigns"

# Case 8 (check 7 positive): a coverage note naming a script that IS wired in
# ci.yml must keep the harness green. The real table is exactly that shape.
# The depth guard stops the nested INTACT run from recursing into its own
# self-tests.
export CI_FAST_GATE_COVERAGE="$COVERAGE" CI_FAST_GATE="$FAST_GATE"
if CI_GATE_STRUCTURE_SELFTEST_DEPTH=1 bash "$0" > /dev/null 2>&1; then
  ok "self-test 'note-named script wired': the harness stays green"
else
  bad "self-test 'note-named script wired': the harness went red on an intact tree"
fi

# Case 9 (check 7 negative): a coverage note naming a script that NO ci.yml
# line wires must go red — a stale declaration is exactly what the note is
# supposed to make impossible.
{ cat "$COVERAGE"; printf 'retired-job\tcode\t-\ta note naming scripts/never_wired_anywhere.sh\t-\n'; } > "$SELF/coverage-unwired.tsv"
export CI_FAST_GATE_COVERAGE="$SELF/coverage-unwired.tsv"
expect_fail "note names a script that is not wired"

# Case 10 (check 7, M4c shape): the wiring line COMMENTED OUT in ci.yml must
# also go red — commented wiring is removed wiring (the M2c lesson).
sed 's|^\( *run: bash scripts/test_file_size_preflight.sh\)$|#MUT \1|' "$CI_YML" > "$SELF/ci.yml"
export CI_GATE_STRUCTURE_YML="$SELF/ci.yml" CI_FAST_GATE_COVERAGE="$COVERAGE"
expect_fail "note-named script only wired on a commented-out line"

# Case 11: a narrow-scope producer whose own `if:` stops reading the plan —
# the exact shape #3206 was written about. `coverage` keeps its event-shaped
# condition and loses the scope half, so on a docs-only diff it RUNS while the
# gate's narrow branch requires it to be skipped.
# Anchor on COVERAGE's own `if:` (its first clause is `push ||`). The bare
# ` && needs...run_code_jobs == 'true'` fragment does not occur in that line;
# it only matches `test-crossplatform`, `cfg-windows-lint` and `mcp`, so using
# it would mutate those jobs and leave `coverage` untouched.
sed "/^    if: github.event_name == 'push' || (needs.change-scope.outputs.run_code_jobs == 'true'/ s/needs.change-scope.outputs.run_code_jobs == 'true'/true/" "$CI_YML" > "$SELF/ci.yml"
if cmp -s "$SELF/ci.yml" "$CI_YML"; then
  bad "self-test 'narrow-scope skip that never reads the plan': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_YML="$SELF/ci.yml" CI_PLAN="$PLAN" \
  CI_FAST_GATE_COVERAGE="$COVERAGE" CI_FAST_GATE="$FAST_GATE"
expect_fail "narrow-scope skip that never reads the plan"

unset CI_GATE_STRUCTURE_YML CI_PLAN CI_FAST_GATE_COVERAGE CI_FAST_GATE

# Case 12: a job OUTSIDE gate.needs made advisory. This is #3274 hole 2: the
# old harness constrained gate producers only, so `test-crossplatform` could
# turn advisory without one red assertion.
awk '
  /^  test-crossplatform:$/ { in_job = 1 }
  in_job && /^    runs-on:/ { print; print "    continue-on-error: true"; in_job = 0; next }
  { print }
' "$CI_YML" > "$SELF/ci.yml"
if cmp -s "$SELF/ci.yml" "$CI_YML"; then
  bad "self-test 'continue-on-error outside gate.needs': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_YML="$SELF/ci.yml" CI_PLAN="$PLAN"
NEXTEST_SELF="$SELF/nextest.toml"
cp "$NEXTEST_TOML" "$NEXTEST_SELF"
export NEXTEST_TOML="$NEXTEST_SELF"
expect_fail "continue-on-error outside gate.needs"

# Case 13: the flaky enforcement flipped to pass (#3274 hole 1).
sed '22s/flaky-result = "fail"/flaky-result = "pass"/' "$NEXTEST_SELF" > "$SELF/nextest-pass.toml"
if cmp -s "$SELF/nextest-pass.toml" "$NEXTEST_SELF"; then
  bad "self-test 'flaky enforcement flipped to pass': the mutation did not apply"
  exit 1
fi
export NEXTEST_TOML="$SELF/nextest-pass.toml"
expect_fail "flaky enforcement flipped to pass"

# Case 14: a silent per-test exception list appears.
{ cat "$NEXTEST_SELF"; printf '\n[[profile.default.overrides]]\nfilter = '\''test(known_flaky)'\''\nflaky-result = "pass"\n'; } > "$SELF/nextest-override.toml"
export NEXTEST_TOML="$SELF/nextest-override.toml"
expect_fail "per-test flaky-result override"

# Case 15: the extractor cache Save loses its dedupe (uploads the pre-build tree).
export NEXTEST_TOML="$NEXTEST_SELF"
sed '/^      - name: Save intra-crate-lint cache$/,/^        if: / s|^        if: .*$|        if: always()|' "$CI_YML" > "$SELF/ci.yml"
if cmp -s "$SELF/ci.yml" "$CI_YML"; then
  bad "self-test 'extractor cache Save loses its dedupe': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_YML="$SELF/ci.yml"
expect_fail "extractor cache Save loses its dedupe"

# Case 16: the extractor's own test step made unconditional on a docs-only diff
export CI_GATE_STRUCTURE_YML="$CI_YML"
sed '/^      - name: Intra-crate lint tool tests$/,/^        run: / s|^        if: .*$||' "$CI_YML" | sed '/^$/{N;/^\n        run:/s/^\n//}' > "$SELF/ci.yml"
if cmp -s "$SELF/ci.yml" "$CI_YML"; then
  bad "self-test 'extractor test step loses its docs-only condition': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_YML="$SELF/ci.yml"
expect_fail "extractor test step loses its docs-only condition"

# Case 18: a NEW advisory flag in a workflow that is not ci.yml. release-plz.yml
# decides the mission's own green/red, so a silent advisory there is the worst
# case this pin exists for.
mkdir -p "$SELF/wf"
cp "$SCRIPT_DIR"/../.github/workflows/*.yml "$SELF/wf/"
awk '
  /^  release-plz-pr:$/ { in_job = 1 }
  in_job && /^    runs-on:/ { print; print "    continue-on-error: true"; in_job = 0; next }
  { print }
' "$SCRIPT_DIR/../.github/workflows/release-plz.yml" > "$SELF/wf/release-plz.yml"
if cmp -s "$SELF/wf/release-plz.yml" "$SCRIPT_DIR/../.github/workflows/release-plz.yml"; then
  bad "self-test 'new advisory in a non-ci workflow': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_YML="$CI_YML" CI_GATE_STRUCTURE_WORKFLOWS_DIR="$SELF/wf"
expect_fail "new advisory in a non-ci workflow"
unset CI_GATE_STRUCTURE_WORKFLOWS_DIR
unset CI_GATE_STRUCTURE_YML CI_PLAN CI_FAST_GATE_COVERAGE CI_FAST_GATE NEXTEST_TOML

# `bad()` sets `fail=1`. This tail used to print "All ... passed" and `exit 0`
# regardless, so a red assertion or a red self-test was MASKED: every consumer
# (repo-guards, the local fast gate, pre-commit) read it as green. Demonstrated
# on `origin/main` by forcing one `bad()`: 27 assertions, "All ... passed", rc 0.
# The check MUST stay after the last self-test: it used to sit before cases
# 19-24, so those six could print `FAIL:` and the harness still exited 0
# (measured round 6: `FAIL: self-test 'cache path moves away from the
# consumers'` followed by "All ... passed (59 assertions, 23 self-tests)", rc 0).
# Case 19: the extractor cache Restore loses the build's condition.
sed '/^      - name: Restore intra-crate-lint cache$/,/^        uses: / s|^        if: .*$||' "$CI_YML" > "$SELF/ci.yml"
if cmp -s "$SELF/ci.yml" "$CI_YML"; then
  bad "self-test 'Restore loses the build condition': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_YML="$SELF/ci.yml"
expect_fail "Restore loses the build condition"

# Case 20: the cross-platform matrix is widened onto merge_group.
sed "s|^    if: .*github.event_name == 'push' \|\| github.event_name == 'schedule'|    if: \${{ (github.event_name == 'push' \|\| github.event_name == 'merge_group' \|\| github.event_name == 'schedule'|" "$CI_YML" > "$SELF/ci.yml"
if cmp -s "$SELF/ci.yml" "$CI_YML"; then
  bad "self-test 'cross-platform matrix widened onto merge_group': the mutation did not apply"
  exit 1
fi
expect_fail "cross-platform matrix widened onto merge_group"

# Case 21: the retry budget shrinks to one attempt.
NEXTEST_TOML="${NEXTEST_TOML:-$SCRIPT_DIR/../.config/nextest.toml}"
sed 's/^retries = { backoff = "exponential", count = 2, delay = "1s" }$/retries = { backoff = "exponential", count = 1, delay = "1s" }/' "$NEXTEST_TOML" > "$SELF/nextest-retries2.toml"
if cmp -s "$SELF/nextest-retries2.toml" "$NEXTEST_TOML"; then
  bad "self-test 'retry budget shrinks to one attempt': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_YML="$CI_YML" NEXTEST_TOML="$SELF/nextest-retries2.toml"
expect_fail "retry budget shrinks to one attempt"

# Case 22: a THIRD profile is granted a different flaky policy.
{ cat "$NEXTEST_TOML"; printf '\n[profile.sneaky]\nflaky-result = "pass"\n'; } > "$SELF/nextest-third.toml"
export NEXTEST_TOML="$SELF/nextest-third.toml"
expect_fail "third profile with its own flaky-result"
export NEXTEST_TOML="$SCRIPT_DIR/../.config/nextest.toml"

# Case 23: verify-release-tag stops comparing against the workspace version.
# shellcheck disable=SC2016  # the sed script matches source text containing ${...}
sed 's/sort -u)" != "\$EXPECTED_TAGS"/sort -u)" != ""/' "$SCRIPT_DIR/../scripts/verify-release-tag.sh" > "$SELF/verify-tag.sh"
if cmp -s "$SELF/verify-tag.sh" "$SCRIPT_DIR/../scripts/verify-release-tag.sh"; then
  bad "self-test 'release-plz tolerance loses the expected-tag check': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_VERIFY_TAG="$SELF/verify-tag.sh"
expect_fail "release-plz tolerance loses the expected-tag check"
unset CI_GATE_STRUCTURE_VERIFY_TAG

# Case 24: the extractor cache path moves away from the directory consumers read.
sed 's|^          path: tools/intra-crate-lint/target$|          path: tools/intra-crate-lint/elsewhere|' "$CI_YML" > "$SELF/ci.yml"
if cmp -s "$SELF/ci.yml" "$CI_YML"; then
  bad "self-test 'cache path moves away from the consumers': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_YML="$SELF/ci.yml"
expect_fail "cache path moves away from the consumers"
unset CI_GATE_STRUCTURE_YML

# Case 25: guard parity loses a wired guard (S9 must go red when the fast
# gate stops invoking a guard CI runs).
sed '/check_file_size\.sh/d' "$FAST_GATE" > "$SELF/fast-gate.sh"
if cmp -s "$SELF/fast-gate.sh" "$FAST_GATE"; then
  bad "self-test 'guard parity loses a wired guard': the mutation did not apply"
  exit 1
fi
export GUARD_PARITY_GATE="$SELF/fast-gate.sh"
expect_fail "guard parity loses a wired guard"
unset GUARD_PARITY_GATE

# Case 26: the relaxed tag-ancestry switch becomes always true.
sed 's|^          COHERENCE_RELAX_TAG_ANCESTRY:.*$|          COHERENCE_RELAX_TAG_ANCESTRY: true|' "$CI_YML" > "$SELF/ci.yml"
if cmp -s "$SELF/ci.yml" "$CI_YML"; then
  bad "self-test 'relaxed tag ancestry becomes always true': the mutation did not apply"
  exit 1
fi
export CI_GATE_STRUCTURE_YML="$SELF/ci.yml"
expect_fail "relaxed tag ancestry becomes always true"
unset CI_GATE_STRUCTURE_YML

# Case 27: a declared job with neither a lane nor a NEVER-TOUCHED exception
# (#3109). Presence in the table is not a classification: stripping fmt to
# "-" in both lane columns with "-" notes must red check 6b even though
# every set-equality check in section 6 still passes.
unset CI_GATE_STRUCTURE_YML CI_PLAN CI_FAST_GATE CI_GATE_STRUCTURE_WORKFLOWS_DIR
awk -F'\t' 'BEGIN { OFS = "\t" } $1 == "fmt" { $2 = "-"; $3 = "-"; $4 = "-"; $5 = "-" } { print }' "$COVERAGE" > "$SELF/coverage-unclassified.tsv"
if cmp -s "$SELF/coverage-unclassified.tsv" "$COVERAGE"; then
  bad "self-test 'coverage row with no lane and no exception': the mutation did not apply"
  exit 1
fi
export CI_FAST_GATE_COVERAGE="$SELF/coverage-unclassified.tsv"
expect_fail "coverage row with no lane and no NEVER-TOUCHED exception"
unset CI_FAST_GATE_COVERAGE


# Case 28 (check 8, wrong value): the planner condition PRESENT but not pinned
# to `pull_request`. The job would then run inside the merge queue — the 60-min
# shard the #3198 change exists to keep out.
sed "s|^    if: github.event_name == 'pull_request'$|    if: github.event_name == 'push'|" "$MUTANTS_YML" > "$SELF/mutants.yml"
export CI_GATE_STRUCTURE_MUTANTS_YML="$SELF/mutants.yml"
expect_fail "mutants-pr-prepare if: names another event"

# Case 29 (check 8, ABSENT): the condition deleted entirely. This is the shape a
# value-only matcher calls "unchanged": the key is gone, so nothing fails and
# the job runs in the queue and on schedule (#3198).
awk '
  /^  mutants-pr-prepare:$/ { in_job = 1; print; next }
  in_job && /^    if:/ { in_job = 0; next }
  { print }
' "$MUTANTS_YML" > "$SELF/mutants.yml"
export CI_GATE_STRUCTURE_MUTANTS_YML="$SELF/mutants.yml"
expect_fail "mutants-pr-prepare carries no if: at all"

unset CI_GATE_STRUCTURE_MUTANTS_YML


if [ "$fail" -ne 0 ]; then
  echo "FAILED: at least one check or self-test went red; see the FAIL lines above." >&2
  exit 1
fi
echo "All ci_gate_structure checks passed ($PASSED assertions, 28 self-tests)."
exit 0
