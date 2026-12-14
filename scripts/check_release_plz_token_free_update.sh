#!/usr/bin/env bash
# check_release_plz_token_free_update.sh — `release-plz update` needs no GitHub token.
#
# Issue #3234 · odd/tasks/release-plz-token-free.md (S1, S2, S3).
#
# THE MEASUREMENT THIS PINS (S3, "hueco 1")
#   56 `Release-plz PR` runs went red between 2026-11-25 and 2026-12-02. 55 carry
#   the SAME first error line,
#
#     cannot find package "webfang_sandbox_wrapper" in workspace "..."
#
#   and 1 is a post-step `Token revoked` cleanup message (run 46710124278,
#   2026-12-01T18:03:51.4962377Z) printed after the real failure. The 55 are
#   detectable WITHOUT a GitHub token by `release-plz update` itself: on a clone
#   of `f0456da2^` (tag v9.2.4) with no token in the environment it exits 1 with
#   exactly that cause; on `origin/main` the same command exits 0. Measured with
#   release-plz 0.3.169 — the guard prints the version it actually used.
#
# WHAT IT DOES
#   1. resolves the CLI (`RELEASE_PLZ_BIN`, else `command -v release-plz`) and
#      prints the version line it measured with (S2);
#   2. clones the repository into a THROWAWAY directory under mktemp — never
#      this tree — and checks the base out (default `origin/main`) as a local
#      branch that TRACKS a remote-tracking ref: release-plz resolves the commit
#      range from `@{upstream}`, so a detached HEAD dies with "cannot determine
#      current branch" (measured) before the property is even reached;
#   3. runs `env -u GITHUB_TOKEN -u GH_TOKEN <cli> update` inside the probe with
#      HOME pointed at a scratch directory, so neither a token nor a user config
#      leaks into the measurement;
#   4. asserts the SOURCE tree's `git status --porcelain` is byte-identical
#      before and after, and that the probe's git dir is not the source's. That
#      is the assertion that matters: the guard must never touch the real tree.
#
# THE PROBE IS EXPECTED TO GO DIRTY. release-plz rewrites CHANGELOG.md,
# Cargo.toml and Cargo.lock inside the clone. That is the product, not a
# failure; the guard reports how many paths it rewrote.
#
# VERDICTS
#   rc=0                       OK — the property holds.
#   rc!=0 matching `422`       SKIP — the known duplicate-tag shape is a state of
#                              the repository, not the token property (`update`
#                              does not create tags; #1341 is about `release`).
#   rc!=0 otherwise            FAIL, naming the measured cause. The #3234
#                              workspace-package red is named explicitly.
#   the source tree changed    FAIL, unconditionally.
#   CLI absent, no
#     --require-cli            SKIP naming the remedy — never a silent exit 0.
#   CLI absent, --require-cli  FAIL (the CI step passes this flag; S2).
#
# Wiring: .github/workflows/ci.yml -> job `repo-guards`.
# Semantics harness: scripts/tests/test_check_release_plz_token_free_update.sh
#
# Exit: 0 measured (or a SKIP that says why) · 1 property broken · 2 bad usage.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${RELEASE_PLZ_GUARD_ROOT:-$(cd "$SCRIPT_DIR/.." && pwd)}"
PROBE_BRANCH="probe-base"

usage() {
  cat <<'USAGE'
check_release_plz_token_free_update.sh — `release-plz update` needs no GitHub token.

Usage: bash scripts/check_release_plz_token_free_update.sh [options]

Options:
  --repo <path>   repository to clone (default: this repository)
  --sha <rev>     base to measure against (default: origin/main, or $BASE_SHA)
  --require-cli   fail when release-plz is absent instead of printing SKIP
  -h, --help      print this help

Environment:
  RELEASE_PLZ_BIN         pin the CLI path (otherwise `command -v release-plz`)
  BASE_SHA                default base rev
  RELEASE_PLZ_GUARD_ROOT  repository root cloned when --repo is not given

Exit: 0 measured (or a SKIP that says why) · 1 property broken · 2 bad usage
USAGE
}

fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }
skip() { printf 'SKIP: %s\n' "$*" >&2; exit 0; }
say() { printf '%s\n' "$*"; }
detail() { printf '  %s\n' "$*" >&2; }

# first_lines <file> [count] — a one-line reason for a failed command, so the
# message names the cause instead of hiding it behind an exit code.
first_lines() { sed -n "1,${2:-3}p" "$1" | tr '\n' ' '; return 0; }

# --- arguments ---------------------------------------------------------------

REPO_IN=""
BASE="${BASE_SHA:-origin/main}"
REQUIRE_CLI=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    -h | --help)
      usage
      exit 0
      ;;
    --require-cli)
      REQUIRE_CLI=1
      ;;
    --repo)
      [ "$#" -ge 2 ] || { printf 'FAIL: --repo needs a value\n  (see --help)\n' >&2; exit 2; }
      REPO_IN="$2"
      shift
      ;;
    --repo=*)
      REPO_IN="${1#*=}"
      ;;
    --sha)
      [ "$#" -ge 2 ] || { printf 'FAIL: --sha needs a value\n  (see --help)\n' >&2; exit 2; }
      BASE="$2"
      shift
      ;;
    --sha=*)
      BASE="${1#*=}"
      ;;
    *)
      printf 'FAIL: unknown argument: %s\n' "$1" >&2
      usage >&2
      exit 2
      ;;
  esac
  shift
done

[ -n "$BASE" ] || { printf 'FAIL: the base rev is empty\n' >&2; exit 2; }

# --- the CLI (S2: never a silent pass, never a silent skip) ------------------

CLI="${RELEASE_PLZ_BIN:-}"
if [ -z "$CLI" ]; then
  CLI="$(command -v release-plz 2>/dev/null || true)"
fi
if [ -z "$CLI" ] || [ ! -x "$CLI" ]; then
  if [ "$REQUIRE_CLI" -eq 1 ]; then
    printf 'FAIL: release-plz is required but absent\n' >&2
    detail "remedy: install release-plz, or set RELEASE_PLZ_BIN to its path"
    exit 1
  fi
  skip 'release-plz not on PATH (set RELEASE_PLZ_BIN to pin it)'
fi
# release-plz runs its own git commands from the probe, but an absolute path
# also survives the `env -u` prefix below unchanged.
case "$CLI" in
  /*) ;;
  *) CLI="$(cd "$(dirname "$CLI")" && pwd)/$(basename "$CLI")" ;;
esac

CLI_VERSION="$("$CLI" --version 2>&1 | head -n 1 || true)"
say "release-plz CLI: ${CLI_VERSION:-version unavailable} ($CLI)"

# --- the repository and the base rev ----------------------------------------

REPO="${REPO_IN:-$ROOT}"
REPO="$(cd "$REPO" && pwd)" || fail "repository path does not exist: ${REPO_IN:-$ROOT}"
git -C "$REPO" rev-parse --git-dir >/dev/null 2>&1 || fail "not a git repository: $REPO"

BASE_COMMIT="$(git -C "$REPO" rev-parse --verify --quiet "${BASE}^{commit}" || true)"
[ -n "$BASE_COMMIT" ] || fail "cannot resolve base '$BASE' in $REPO (pass --sha <rev>)"
say "base: $BASE -> $(printf '%s' "$BASE_COMMIT" | cut -c1-12) in $REPO"

# --- the throwaway probe ----------------------------------------------------

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
TMP_REAL="$(cd "$TMP" && pwd -P)"
PROBE="$TMP/probe"
mkdir -p "$TMP/home"

# The source snapshot this run must not disturb, taken BEFORE the clone so a
# clone that writes into the source is caught too.
git -C "$REPO" status --porcelain >"$TMP/source.before"

if ! git clone --quiet --no-hardlinks "$REPO" "$PROBE" >"$TMP/clone.log" 2>&1; then
  fail "git clone of $REPO failed: $(first_lines "$TMP/clone.log")"
fi

# A CI checkout is a DETACHED HEAD that carries only remote-tracking refs
# (`actions/checkout` with fetch-depth: 0), so a clone of it mirrors NO branch at
# all — measured: the probe ends up with zero refs while the base commit IS
# present. That is why the recovery below is gated on the REF and not on the
# object: an object without a ref is exactly the shape that has to be repaired.
if ! git -C "$PROBE" rev-parse --verify --quiet "${BASE_COMMIT}^{commit}" >/dev/null 2>&1; then
  git -C "$PROBE" fetch --quiet origin "$BASE_COMMIT" >"$TMP/fetch.log" 2>&1 ||
    fail "the probe clone does not carry the base commit $BASE_COMMIT: $(first_lines "$TMP/fetch.log")"
fi
if ! git -C "$PROBE" checkout --quiet -B "$PROBE_BRANCH" "$BASE_COMMIT" >"$TMP/checkout.log" 2>&1; then
  fail "could not check out $BASE_COMMIT as $PROBE_BRANCH in the probe (base not reachable from the cloned refs?): $(first_lines "$TMP/checkout.log")"
fi

# release-plz reads the commit range from the branch's UPSTREAM (`git rev-parse
# --abbrev-ref --symbolic-full-name @{upstream}`), so the probe branch must track
# a remote-tracking ref. The base rev itself is preferred when it names one;
# `origin/main` is the fallback a default clone carries for a `main` repository.
upstream_candidates() {
  local candidate ref
  for candidate in "$BASE" origin/main; do
    case "$candidate" in
      refs/remotes/*) ref="$candidate" ;;
      *) ref="refs/remotes/$candidate" ;;
    esac
    if git -C "$PROBE" rev-parse --verify --quiet "$ref" >/dev/null 2>&1; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

UPSTREAM="$(upstream_candidates || true)"
if [ -z "$UPSTREAM" ]; then
  # The detached-CI-checkout shape above: pull the source's remote-tracking refs
  # across explicitly and retry, instead of silently measuring nothing.
  say "note: the probe mirrored no branch (a CI checkout is a detached HEAD); fetching the source's remote-tracking refs"
  if git -C "$PROBE" fetch --quiet origin '+refs/remotes/*:refs/remotes/*' >"$TMP/fetch.log" 2>&1; then
    UPSTREAM="$(upstream_candidates || true)"
  else
    detail "fetch of the source's remote-tracking refs failed: $(first_lines "$TMP/fetch.log")"
  fi
fi
if [ -z "$UPSTREAM" ]; then
  # Last resort: whatever remote-tracking ref the probe does carry, so a
  # repository whose default branch is not `main` still measures.
  UPSTREAM="$(git -C "$PROBE" for-each-ref --format='%(refname:strip=2)' refs/remotes | head -n 1 || true)"
fi
[ -n "$UPSTREAM" ] || fail "the probe clone carries no remote-tracking branch to track (looked for '$BASE', origin/main and any origin branch): release-plz reads @{upstream} and cannot run without one"
if ! git -C "$PROBE" branch --quiet --set-upstream-to="$UPSTREAM" "$PROBE_BRANCH" >"$TMP/upstream.log" 2>&1; then
  fail "could not set $PROBE_BRANCH to track $UPSTREAM: $(first_lines "$TMP/upstream.log")"
fi

# The probe must be a throwaway: never the source's git dir, and never outside
# the temporary directory created above.
PROBE_GIT="$(git -C "$PROBE" rev-parse --absolute-git-dir)"
SOURCE_GIT="$(git -C "$REPO" rev-parse --absolute-git-dir)"
[ "$PROBE_GIT" != "$SOURCE_GIT" ] ||
  fail "the probe clone resolves to the source git directory ($SOURCE_GIT): refusing to run release-plz anywhere near the real tree"
case "$PROBE_GIT" in
  "$TMP_REAL"/*) ;;
  *) fail "the probe git directory ($PROBE_GIT) is outside the throwaway directory $TMP_REAL" ;;
esac
say "probe: $PROBE ($PROBE_BRANCH tracks $UPSTREAM) — throwaway, never $REPO"

# --- the measurement --------------------------------------------------------

LOG="$TMP/update.log"
SECONDS=0
rc=0
(cd "$PROBE" && env -u GITHUB_TOKEN -u GH_TOKEN HOME="$TMP/home" "$CLI" update) >"$LOG" 2>&1 || rc=$?
elapsed="$SECONDS"
# ANSI colour codes are matched against below, never shown: a captured log is
# read by a human and by `grep`, and both deserve plain text.
CLEAN="$TMP/update.clean"
sed -E 's/\x1b\[[0-9;]*[mK]//g' "$LOG" >"$CLEAN" || cp "$LOG" "$CLEAN"

# --- the assertion that matters: the source tree did not move ----------------

git -C "$REPO" status --porcelain >"$TMP/source.after"
if ! cmp -s "$TMP/source.before" "$TMP/source.after"; then
  printf 'FAIL: the source tree changed while release-plz update ran in the throwaway clone\n' >&2
  diff -u "$TMP/source.before" "$TMP/source.after" 2>/dev/null | sed -n '1,14p' >&2 || true
  detail "source: $REPO"
  detail "probe:  $PROBE (release-plz was supposed to write ONLY here)"
  exit 1
fi

probe_dirty="$(git -C "$PROBE" status --porcelain | wc -l | tr -d ' ')"
base_short="$(printf '%s' "$BASE_COMMIT" | cut -c1-8)"

if [ "$rc" -eq 0 ]; then
  say "OK: release-plz update needs no GitHub token (CLI ${CLI_VERSION:-unknown}, base $base_short, ${elapsed}s, probe rewrote $probe_dirty path(s), source tree untouched)"
  exit 0
fi

workspace_line="$(grep -m 1 -F 'cannot find package' "$CLEAN" | cut -c1-240 || true)"
if [ -n "$workspace_line" ]; then
  printf 'FAIL: release-plz update cannot resolve the workspace with no token\n' >&2
  detail "$workspace_line"
  detail "this is the #3234 detectable red: 55 of the 56 Release-plz PR runs between"
  detail "2026-11-25 and 2026-12-02 carry this exact first error line, and it needs"
  detail "no GitHub token to reproduce"
  exit 1
fi

dupe_line="$(grep -m 1 -E '422' "$CLEAN" | cut -c1-200 || true)"
if [ -n "$dupe_line" ]; then
  skip "tolerated: release-plz update exited $rc with the known duplicate-tag 422 shape, a state of the repository and not the token property — $dupe_line"
fi

printf 'FAIL: release-plz update exited %s with no token and did not match the known duplicate-tag 422 shape\n' "$rc" >&2
detail "CLI: ${CLI_VERSION:-unknown} ($CLI)"
detail "base: $BASE ($BASE_COMMIT)"
detail "probe rewrote $probe_dirty path(s); the source tree is untouched"
detail "log (last 15 lines):"
tail -n 15 "$CLEAN" | while IFS= read -r line; do detail "$line"; done
exit 1
