#!/usr/bin/env bash
# artifact-ignore-guard.sh — deny the commit when an untracked derived artefact
# of a known class is sitting in the tree (issue #3133, spec S3).
#
# WHY THIS EXISTS. `.gitignore` (S2, the "Coverage / profile artefacts" block)
# keeps a derived artefact out of `git add`, but an ignored file is invisible,
# not absent: during the T3 measurement 427 `default_<pid>_<n>.profraw` files
# accumulated under `crates/webfang_core/` and nothing ever said a word. The
# ignore rule is the NET; this guard is the SENTENCE that tells the developer
# the tree is dirty. They are independent on purpose — neither covers a
# misconfigured tool on its own.
#
# WHY `git ls-files --others` AND NOT `--exclude-standard`. `--exclude-standard`
# HIDES ignored files, which is exactly the set this guard must see: once the
# `*.profraw` rule from S2 lands, an untracked profile artefact IS ignored and
# therefore invisible to `git ls-files --others --exclude-standard`. A guard
# built on that flag would be green over the very defect it exists for. The
# plain form lists untracked paths whether or not an ignore rule covers them,
# and the pathspec arguments below bound the listing to the classes, so nothing
# large is enumerated.
#
# WHY THE BOUND IS NARROW. `git ls-files --others` also reports legitimate
# untracked work a developer is about to `git add` — a new module, a new
# harness, a note. Failing on that set would deny every commit in progress, so
# DERIVED_CLASSES is an explicit allowlist of BUILD/COVERAGE OUTPUTS, matched as
# git pathspecs: a class may only be added here when the file it names is never
# source and never authored by hand.
#
# Cheap by construction: one `git ls-files` pass, no cargo, no jq, no network,
# no tool installation, and it works on a fresh checkout — the contract every
# scripts/githooks/static-guards.sh guard must satisfy.
#
# Exit 1 when an untracked artefact of a known class exists, naming each file
# and the class; exit 0 otherwise.
#
# Usage: bash scripts/githooks/artifact-ignore-guard.sh

set -uo pipefail

ROOT="$(git rev-parse --show-toplevel 2>/dev/null)" || {
  printf '::error::artifact-ignore-guard: not inside a git worktree\n' >&2
  exit 1
}
cd "$ROOT" || exit 1

# Keep in sync with the "Coverage / profile artefacts" block in .gitignore: the
# same delivery writes both, and a class present in one but not the other is a
# class whose untracked instance stays invisible somewhere.
#   *.profraw  — an instrumented binary writes `default_<pid>_<n>.profraw` into
#                its CWD when LLVM_PROFILE_FILE is unset;
#   lcov.info  — `cargo llvm-cov nextest ... --lcov --output-path lcov.info`
#                (the `coverage` job writes it at the repository root).
DERIVED_CLASSES=( '*.profraw' 'lcov.info' )
MAX_REPORTED=20

FOUND=()
while IFS= read -r -d '' path; do
  FOUND+=( "$path" )
done < <(git ls-files --others -z -- "${DERIVED_CLASSES[@]}")

if (( ${#FOUND[@]} > 0 )); then
  printf '::error::artifact-ignore-guard: %d untracked derived artefact(s) of a known class (%s) in the tree\n' \
    "${#FOUND[@]}" "${DERIVED_CLASSES[*]}" >&2
  printf '  %s\n' "${FOUND[@]:0:MAX_REPORTED}" >&2
  if (( ${#FOUND[@]} > MAX_REPORTED )); then
    printf '  ... and %d more\n' "$(( ${#FOUND[@]} - MAX_REPORTED ))" >&2
  fi
  printf 'These are build/coverage OUTPUTS, never source. Delete them, and point the producer outside\n' >&2
  printf 'the tree (LLVM_PROFILE_FILE / CARGO_LLVM_COV_TARGET_DIR) so the next run does not recreate them.\n' >&2
  exit 1
fi

printf 'OK: artifact-ignore-guard: no untracked %s in the tree\n' "${DERIVED_CLASSES[*]}"
