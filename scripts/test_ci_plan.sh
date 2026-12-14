#!/usr/bin/env bash
set -euo pipefail
# test_ci_plan.sh — semantics harness for the Rust `ci_plan` binary (#2282).
#
# Pins the event -> comparison-SHA contract and the crossplatform table:
# pull_request / merge_group / push are path-aware, schedule/dispatch/unknown
# and every missing-or-zero SHA fall back to FULL scope. All fixtures are
# throwaway `git init` trees under mktemp; this harness never reads or writes
# the repository and never invokes cargo.
#
# `GITHUB_STEP_SUMMARY` is deliberately removed from every plan invocation (see
# `run_plan`): the CI step that runs this harness exports it, and the 27 plan
# invocations below would otherwise append 27 step-summary blocks (#3213).

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PLAN="${CI_PLAN:-${CARGO_TARGET_DIR:-$SCRIPT_DIR/target}/debug/ci_plan}"
# ALWAYS rebuild unless the caller pinned CI_PLAN explicitly (#3274 pin gap 0).
# The previous `if [[ ! -x "$PLAN" ]]` reused ANY executable at that path, and
# `CARGO_TARGET_DIR` is inherited: a harness run against another tree's target
# verified that tree's binary. Measured: a pre-#3269 `ci_plan` at PLAN left 5
# assertions failing while the source under test was current. `ci_plan.rs` is
# std-only, so rustc builds it in <1s with no cargo graph — a rebuild per run is
# cheaper than a green verdict about a binary nobody built from this source.
if [[ -z "${CI_PLAN:-}" ]]; then
  mkdir -p "$(dirname "$PLAN")" || exit 2
  rustc --edition 2021 -O "$SCRIPT_DIR/crates/webfang_benchmark/src/bin/ci_plan.rs" -o "$PLAN" || exit 2
fi
CLASSIFIER="${CI_PLAN_CLASSIFIER:-$SCRIPT_DIR/scripts/ci_path_classifier.sh}"
CROSSPLATFORM="${CI_PLAN_CROSSPLATFORM:-$SCRIPT_DIR/scripts/ci_crossplatform_scope.sh}"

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

[ -f "$PLAN" ] || {
  echo "FAIL: plan script not found at $PLAN"
  exit 1
}
[ -f "$CLASSIFIER" ] || {
  echo "FAIL: classifier not found at $CLASSIFIER"
  exit 1
}

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT

R="$T/repo"
mkdir -p "$R"
git -C "$R" init -q
git -C "$R" config user.email ci-plan-test@example.invalid
git -C "$R" config user.name "CI Plan Test"
git -C "$R" config commit.gpgsign false
mkdir -p "$R/crates/webfang_core/src"
printf '[workspace]\nmembers = ["crates/webfang_core"]\n' > "$R/Cargo.toml"
printf '[package]\nname = "webfang_core"\nversion = "0.0.0"\n' > "$R/crates/webfang_core/Cargo.toml"
printf 'pub fn plain() {}\n' > "$R/crates/webfang_core/src/lib.rs"
printf '# web fang\n' > "$R/README.md"
git -C "$R" add -A
git -C "$R" commit -q -m "base"
BASE="$(git -C "$R" rev-parse HEAD)"

OUT="$T/out"
ERR_FILE="$T/plan.err"
CLASSIFIER_OVERRIDE=""

run_plan() {
  local event="$1"
  shift
  : > "$OUT"
  (
    cd "$R"
    # `-u GITHUB_STEP_SUMMARY`: the plan appends a step-summary block when that
    # variable is set and non-empty, so a harness run under CI would write one
    # block per invocation into the job summary. Unsetting it here is also what
    # the "does not leak" assertion at the end pins.
    env -u GITHUB_STEP_SUMMARY \
      GITHUB_OUTPUT="$OUT" \
      EVENT_NAME="$event" \
      PR_BASE_SHA="${1:-}" \
      PR_HEAD_SHA="${2:-}" \
      MERGE_GROUP_BASE_SHA="${3:-}" \
      MERGE_GROUP_HEAD_SHA="${4:-}" \
      PUSH_BEFORE_SHA="${5:-}" \
      PUSH_AFTER_SHA="${6:-}" \
      CI_PLAN_CLASSIFIER="${CLASSIFIER_OVERRIDE:-$CLASSIFIER}" \
      CI_PLAN_CROSSPLATFORM="$CROSSPLATFORM" \
      "$PLAN" 2>"$ERR_FILE"
  )
}

kv() {
  grep -E "^$1=" "$OUT" | tail -1 | cut -d= -f2- || true
}

expect_kv() {
  local got
  got="$(kv "$1")"
  if [[ "$got" == "$2" ]]; then
    ok "$3 ($1=$got)"
  else
    bad "$3: expected $1=$2, got '$got'"
    sed 's/^/      /' "$OUT"
    sed 's/^/      /' "$ERR_FILE"
  fi
}

expect_contains() {
  local got
  got="$(kv "$1")"
  if [[ "$got" == *"$2"* ]]; then
    ok "$3 ($1 contains $2)"
  else
    bad "$3: expected $1 to contain '$2', got '$got'"
  fi
}

expect_not_contains() {
  local got
  got="$(kv "$1")"
  if [[ "$got" != *"$2"* ]]; then
    ok "$3 ($1 does not contain $2)"
  else
    bad "$3: expected $1 NOT to contain '$2', got '$got'"
  fi
}

# The machine-readable verdict line on stderr carries the same four fields as
# the step summary (#3213 S1), so a log reader never has to open the summary to
# learn why the plan resolved the way it did. Scoped to the ONE
# `ci-plan: event=` line on purpose: a stray `docs_only=` elsewhere on stderr
# must not satisfy an assertion.
verdict_line() {
  grep -E '^ci-plan: event=' "$ERR_FILE" | tail -n 1 || true
}

expect_verdict_contains() {
  local needle="$1" label="$2" line
  line="$(verdict_line)"
  if [[ -z "$line" ]]; then
    bad "$label: no 'ci-plan: event=' line on stderr"
    sed 's/^/      /' "$ERR_FILE"
  elif [[ "$line" == *"$needle"* ]]; then
    ok "$label (verdict line contains $needle)"
  else
    bad "$label: expected the verdict line to contain '$needle'"
    printf '      %s\n' "$line"
  fi
}

commit_case() {
  local branch="$1" file="$2" content="$3" message="$4"
  git -C "$R" switch -q -c "$branch" "$BASE"
  mkdir -p "$R/$(dirname "$file")"
  printf '%s\n' "$content" > "$R/$file"
  git -C "$R" add -A
  git -C "$R" commit -q -m "$message"
  git -C "$R" rev-parse HEAD
}

DOCS_HEAD="$(commit_case docs-case README.md "# docs only" "docs")"

run_plan pull_request "$BASE" "$DOCS_HEAD"
expect_kv run_code_jobs false "PR docs-only skips code jobs"
expect_kv needs_crossplatform false "PR docs-only skips crossplatform"
expect_kv required_producers "repo-guards,artifact-guards,merge-metrics-guards,security,doc-quality" "PR docs-only emits narrow producers"
expect_contains scope_reason "mode=path-aware" "PR docs-only is path-aware"
expect_kv base_sha "$BASE" "PR docs-only reports base sha"
expect_kv head_sha "$DOCS_HEAD" "PR docs-only reports head sha"
# `docs_only` is the ONLY output that distinguishes a docs-only diff from a
# CI-only one: both set run_code_jobs=false. It is what `doc-quality` gates on
# (#3154 S2), so a planner that stopped publishing it would silently re-enable
# a rustdoc build nothing can read.
expect_kv docs_only true "PR docs-only reports docs_only=true"

merge_group_docs() {
  run_plan merge_group "" "" "$BASE" "$DOCS_HEAD" "" ""
}
merge_group_docs
expect_kv run_code_jobs false "merge_group docs-only skips code jobs"
expect_kv needs_crossplatform false "merge_group docs-only skips crossplatform"
# The real answer for a docs-only merge_group range, written down (#3213 S2):
# narrow scope, exactly like the docs-only pull_request above. It is deliberate
# — the same classifier answers `docs_only=true` — so a planner that drifted to
# full scope for a docs-only merge_group would be caught here.
expect_kv docs_only true "merge_group docs-only reports docs_only=true"

# Empty merge_group range (base == head, both real 40-hex SHAs). Contract
# (#3213 S3): full CODE scope with NO platform lane — the crossplatform detector
# answers `false` for an empty diff, and the plan must not invent platform
# surface it cannot see.
run_plan merge_group "" "" "$BASE" "$BASE" "" ""
expect_kv docs_only false "merge_group empty range reports docs_only=false"
expect_kv run_code_jobs true "merge_group empty range runs code jobs"
expect_kv needs_crossplatform false "merge_group empty range skips crossplatform"
expect_contains scope_reason "mode=path-aware" "merge_group empty range is path-aware"
expect_verdict_contains "docs_only=false" "merge_group empty range verdict names docs_only=false"
expect_verdict_contains "run_code_jobs=true" "merge_group empty range verdict names run_code_jobs=true"
expect_verdict_contains "needs_crossplatform=false" "merge_group empty range verdict names needs_crossplatform=false"
expect_verdict_contains "early_scope_reason=path-aware:empty-diff" "merge_group empty range verdict names early_scope_reason=path-aware:empty-diff"

RUST_HEAD="$(commit_case rust-case crates/webfang_core/src/plain.rs 'pub fn plain_two() {}' "plain rust")"
run_plan pull_request "$BASE" "$RUST_HEAD"
expect_kv run_code_jobs true "Rust-only PR runs code jobs"
expect_kv docs_only false "Rust-only PR reports docs_only=false"
expect_kv needs_crossplatform false "Rust-only PR without markers skips crossplatform"
expect_contains required_producers "test-core" "Rust-only PR emits full producers"

run_plan merge_group "" "" "$BASE" "$RUST_HEAD" "" ""
expect_kv run_code_jobs true "merge_group code PR runs code jobs"
expect_kv needs_crossplatform false "merge_group Rust-only without markers skips crossplatform"

push_docs() {
  run_plan push "" "" "" "" "$BASE" "$DOCS_HEAD"
}
push_docs
expect_kv run_code_jobs false "push docs-only skips code jobs"
expect_kv needs_crossplatform false "push docs-only skips crossplatform"

# A CODE push is path-aware too, and its verdict line must name all four fields
# with the values a log reader needs (#3213 S1/S3). `docs_only` is the field no
# other stderr line publishes.
run_plan push "" "" "" "" "$BASE" "$RUST_HEAD"
expect_kv run_code_jobs true "push Rust change runs code jobs"
expect_verdict_contains "docs_only=false" "push verdict names docs_only=false"
expect_verdict_contains "run_code_jobs=true" "push verdict names run_code_jobs=true"
expect_verdict_contains "needs_crossplatform=false" "push verdict names needs_crossplatform=false"
expect_verdict_contains "early_scope_reason=path-aware:" "push verdict names its path-aware reason"

run_plan push "" "" "" "" "0000000000000000000000000000000000000000" "$RUST_HEAD"
expect_kv run_code_jobs true "push with zero before is full scope"
expect_kv needs_crossplatform true "push with zero before needs crossplatform"
expect_contains scope_reason "reason=push-before-zero-or-missing" "push zero before is explained"

run_plan schedule
expect_kv run_code_jobs true "schedule is full scope"
expect_kv docs_only false "schedule reports docs_only=false"
expect_kv needs_crossplatform true "schedule needs crossplatform"
expect_kv base_sha "" "schedule has no base sha"
expect_contains required_producers "test-full" "schedule emits full producers"
# The FULL-scope verdict line names the same four fields as the path-aware one
# (#3213 S1), with the values full scope sets.
expect_verdict_contains "docs_only=false" "schedule verdict names docs_only=false"
expect_verdict_contains "run_code_jobs=true" "schedule verdict names run_code_jobs=true"
expect_verdict_contains "needs_crossplatform=true" "schedule verdict names needs_crossplatform=true"
expect_verdict_contains "early_scope_reason=non-diff-event" "schedule verdict names early_scope_reason=non-diff-event"

run_plan workflow_dispatch
expect_kv run_code_jobs true "workflow_dispatch is full scope"
expect_kv docs_only false "workflow_dispatch reports docs_only=false"

run_plan unknown_event
expect_kv run_code_jobs true "unknown event is full scope"
expect_contains scope_reason "reason=unknown-event" "unknown event is explained"

run_plan pull_request "" "$DOCS_HEAD"
expect_kv run_code_jobs true "missing PR base is full scope"
expect_contains scope_reason "reason=pull_request-missing-sha" "missing PR base is explained"

# Filename surface: Cargo.toml, Cargo.lock, build.rs, .cargo/**, rust-toolchain.toml.
path_cases=(
  "Cargo.toml|[workspace]\nmembers = [\"crates/webfang_core\"]\n# platform"
  "Cargo.lock|version = 3"
  "crates/webfang_core/build.rs|fn main() {}"
  ".cargo/config.toml|[build]\nrustflags = []"
  "rust-toolchain.toml|[toolchain]\nchannel = \"1.88\""
)
i=0
for entry in "${path_cases[@]}"; do
  file="${entry%%|*}"
  content="${entry#*|}"
  i=$((i + 1))
  HEAD="$(commit_case "path-case-$i" "$file" "$content" "path $file")"
  run_plan pull_request "$BASE" "$HEAD"
  expect_kv needs_crossplatform true "crossplatform path: $file"
done

# Rust content table. Each marker gets its own branch and assertion.
marker_labels=(
  "cfg"
  "cfg_attr"
  "cfg_bang"
  "target_family"
  "target_pointer_width"
  "target_arch"
  "std_os_windows"
  "windows_hyphen"
  "windows_underscore"
  "winapi"
)
marker_bodies=(
  '#[cfg(target_os = "windows")] pub fn platform() {}'
  '#[cfg_attr(windows, allow(dead_code))] pub fn platform() {}'
  'pub const PLATFORM: bool = cfg!(windows);'
  '#[cfg(target_family = "windows")] pub fn platform() {}'
  '#[cfg(target_pointer_width = "64")] pub fn platform() {}'
  '#[cfg(target_arch = "x86_64")] pub fn platform() {}'
  'use std::os::windows::process::CommandExt;'
  '// windows-sys dependency'
  'use windows_sys::Win32;'
  '// winapi dependency'
)
for idx in "${!marker_labels[@]}"; do
  label="${marker_labels[$idx]}"
  body="${marker_bodies[$idx]}"
  HEAD="$(commit_case "marker-$label" crates/webfang_core/src/platform.rs "$body" "marker $label")"
  run_plan pull_request "$BASE" "$HEAD"
  expect_kv needs_crossplatform true "crossplatform marker: $label"
done

printf '#!/usr/bin/env bash\nexit 1\n' > "$T/fail-classifier.sh"
chmod +x "$T/fail-classifier.sh"
CLASSIFIER_OVERRIDE="$T/fail-classifier.sh"
run_plan pull_request "$BASE" "$DOCS_HEAD"
CLASSIFIER_OVERRIDE=""
expect_kv run_code_jobs true "classifier failure is full scope"
expect_kv needs_crossplatform true "classifier failure needs crossplatform"
expect_contains scope_reason "reason=classifier-failed" "classifier failure is explained"

# A diff-less event never consults the classifier (#3213 S3): with the same
# failing classifier installed, `schedule` must keep its non-diff reason and its
# full scope — never `classifier-failed`, which would mean the plan shelled out
# for an event that has no range to classify.
CLASSIFIER_OVERRIDE="$T/fail-classifier.sh"
run_plan schedule
CLASSIFIER_OVERRIDE=""
expect_kv run_code_jobs true "diff-less event does not consult the classifier"
expect_kv needs_crossplatform true "diff-less event with a failing classifier stays full scope"
expect_contains scope_reason "reason=non-diff-event" "diff-less event keeps its non-diff reason"
expect_not_contains scope_reason "classifier-failed" "diff-less event never reports classifier-failed"

# Fail-closed default for `docs_only` (#3154 S2): a classifier that answers with
# a usable plan but WITHOUT the key must not leave the output empty — `gate`
# reads a non-'true' value as "build the docs", and an empty output would make
# `doc-quality`'s `if:` true only by accident of string comparison.
printf '#!/usr/bin/env bash\necho "run_code_jobs=false"\necho "ci_only=true"\n' > "$T/no-docs-only-classifier.sh"
chmod +x "$T/no-docs-only-classifier.sh"
CLASSIFIER_OVERRIDE="$T/no-docs-only-classifier.sh"
run_plan pull_request "$BASE" "$DOCS_HEAD"
CLASSIFIER_OVERRIDE=""
expect_kv docs_only false "an absent docs_only key fails closed to false"

# `GITHUB_STEP_SUMMARY` is not required by the harness (#3213 T2.5): exporting
# it must leave the file untouched, because `run_plan` unsets it. A plan that
# inherited it would append a block here.
SUMMARY_SENTINEL="$T/step-summary.md"
: > "$SUMMARY_SENTINEL"
GITHUB_STEP_SUMMARY="$SUMMARY_SENTINEL"
export GITHUB_STEP_SUMMARY
run_plan schedule
unset GITHUB_STEP_SUMMARY
expect_kv run_code_jobs true "plan runs while GITHUB_STEP_SUMMARY is exported"
if [[ ! -s "$SUMMARY_SENTINEL" ]]; then
  ok "run_plan does not leak GITHUB_STEP_SUMMARY into the plan"
else
  bad "run_plan leaked GITHUB_STEP_SUMMARY: the plan appended a step-summary block"
  sed 's/^/      /' "$SUMMARY_SENTINEL"
fi

# The detector names its reason on stderr so an empty-range verdict is never
# inferred (#3213 S3). Its stderr is not forwarded on the success path, so the
# detector is called directly here — still hermetic: same fixture, no network.
CROSSPLATFORM_STDERR="$T/crossplatform.err"
(
  cd "$R"
  bash "$CROSSPLATFORM" --base "$BASE" --head "$BASE"
) >/dev/null 2>"$CROSSPLATFORM_STDERR"
if grep -q 'reason=empty-diff' "$CROSSPLATFORM_STDERR"; then
  ok "empty-range detector names its reason=empty-diff on stderr"
else
  bad "empty-range detector did not name reason=empty-diff on stderr"
  sed 's/^/      /' "$CROSSPLATFORM_STDERR"
fi

# --- Self-test: the harness never reuses a binary it did not build ----------
# The pin above is only real if a regression reds this harness. The case drops a
# fake `ci_plan` (a shell script that exits 1) at the exact path the old `-x`
# check trusted, sets CARGO_TARGET_DIR to that tree and re-invokes this harness
# at depth 1: a harness that reuses the file fails every plan invocation, so the
# nested run goes red and this case fails. `CI_PLAN` is unset on purpose —
# pinning it is the caller's explicit opt-out and must keep working.
if [[ "${CI_PLAN_SELFTEST_DEPTH:-0}" -eq 0 ]]; then
  SELFTEST_ROOT="$(mktemp -d)"
  mkdir -p "$SELFTEST_ROOT/target/debug"
  printf '#!/bin/sh\necho "stale ci_plan reused" >&2\nexit 1\n' >"$SELFTEST_ROOT/target/debug/ci_plan"
  chmod +x "$SELFTEST_ROOT/target/debug/ci_plan"
  if timeout 300 env -u CI_PLAN CARGO_TARGET_DIR="$SELFTEST_ROOT/target" \
       CI_PLAN_SELFTEST_DEPTH=1 bash "$0" >/dev/null 2>&1; then
    ok "self-test 'a prebuilt ci_plan at PLAN is rebuilt, never reused': the harness ignored it"
  else
    bad "self-test 'a prebuilt ci_plan at PLAN is rebuilt, never reused': the nested run trusted the file"
  fi
  rm -rf "$SELFTEST_ROOT"
fi

if [[ "$fail" -ne 0 ]]; then
  echo "FAILED: $PASSED assertion(s) passed, at least one failed"
  exit 1
fi
echo "OK: $PASSED assertions passed"
