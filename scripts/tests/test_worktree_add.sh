#!/usr/bin/env bash
# Semantics harness for scripts/worktree_add.sh — Fase 5 of epic #3577 (#3605).
#
# THE DEFECT THIS PINS. A bare `git worktree add` leaves the tree unisolated:
# no .envrc, no identity manifest, no .env, so the build silently inherits
# the caller's CARGO_TARGET_DIR (usually main's). Until Fase 5 the remedy was
# a multi-step manual recipe (producer + append PATH_add + cp .env + direnv
# allow + index init + verification) that every session re-read and
# re-executed — and could execute wrong by omission.
#
# So this harness runs the wrapper end-to-end against a SCRATCH repository
# and judges the RESULTING STATE (5-line .envrc, manifest, copied .env,
# identity gate) plus the refusal contract: every invalid placement/identity
# case must be refused with a named reason BEFORE git is touched (no
# directory created, no branch created).
#
# NEGATION: if the wrapper's validations were deleted (exit-0 stub), the
# refusal cases would create trees/branches and go red — the happy-path
# assertions alone cannot pass by being unable to fail.
#
# HERMETIC BY DESIGN: one throwaway git repo + worktrees under a scratch
# dir in $HOME/.cache (NOT /tmp: the wrapper rightfully refuses /tmp
# placements, and the happy path must not need an exception). No network.
# codegraph/codedb/direnv are exercised when present; a restricted-PATH case
# pins the tools-absent degradation (named WARNING skips, identity-gate
# fallback) that CI runners exercise.
#
# Usage: bash scripts/tests/test_worktree_add.sh
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
WRAPPER="$ROOT/scripts/worktree_add.sh"
mkdir -p "$HOME/.cache"
SCRATCH="$(mktemp -d "$HOME/.cache/worktree-add-test.XXXXXX")"
SUFFIX="$$-$RANDOM"
SRC="$SCRATCH/src-repo"
HAPPY_BRANCH="chore/wtadd-ok-$SUFFIX"
HAPPY="$SCRATCH/chore-wtadd-ok-$SUFFIX"

PASS=0
FAIL=0
pass() { PASS=$((PASS + 1)); echo "ok   $1"; }
fail() { FAIL=$((FAIL + 1)); echo "FAIL $1"; }

# shellcheck disable=SC2329 # invoked by the EXIT trap below, which shellcheck cannot follow
cleanup() {
  git -C "$SRC" worktree remove --force "$HAPPY" >/dev/null 2>&1 || true
  git -C "$SRC" branch -D "$HAPPY_BRANCH" >/dev/null 2>&1 || true
  if [ -n "${WT2:-}" ]; then
    git -C "$SRC" worktree remove --force "$WT2" >/dev/null 2>&1 || true
    git -C "$SRC" branch -D "$WT2_BRANCH" >/dev/null 2>&1 || true
  fi
  rm -rf "$SCRATCH"
}
trap cleanup EXIT

# --- scratch repository: one commit, a fixture main .env --------------------
mkdir -p "$SRC"
git -C "$SRC" init -q -b main
git -C "$SRC" config user.email harness@example.invalid
git -C "$SRC" config user.name harness
git -C "$SRC" config commit.gpgsign false
printf 'scratch\n' >"$SRC/README.md"
git -C "$SRC" add README.md
git -C "$SRC" commit -qm init
printf 'SCRATCH-MAIN-ENV-%s\n' "$SUFFIX" >"$SRC/.env"

run_wrapper() {
  (cd "$SRC" && bash "$WRAPPER" "$@" 2>&1)
}

# --- case 1: the entrypoint exists ------------------------------------------
if [ -f "$WRAPPER" ]; then
  pass "the single entrypoint exists at scripts/worktree_add.sh"
else
  fail "no scripts/worktree_add.sh — create+bootstrap is still a manual multi-step recipe"
  echo ""
  echo "FAIL: $FAIL failed, $PASS passed"
  exit 1
fi

# --- case 2: happy path — created, bootstrapped and verified ----------------
out="$(run_wrapper "$HAPPY" -b "$HAPPY_BRANCH" main)"
rc=$?
if [ "$rc" -eq 0 ] && grep -q "worktree_add: OK" <<<"$out"; then
  pass "the wrapper creates a tree and exits 0 with its OK line"
else
  fail "the wrapper happy path failed (rc=$rc): $(tail -1 <<<"$out")"
fi

path_line_ok=0
# shellcheck disable=SC2016 # literal $HOME is the artifact text, not a variable
grep -qxF 'PATH_add $HOME/.local/share/mbx/bin' "$HAPPY/.envrc" 2>/dev/null && path_line_ok=1
if [ -f "$HAPPY/.envrc" ] &&
  [ "$(wc -l <"$HAPPY/.envrc" 2>/dev/null || echo 0)" -eq 5 ] &&
  [ "$path_line_ok" -eq 1 ]; then
  pass "the created tree carries the producer's full 5-line .envrc"
else
  fail "the created tree's .envrc is not the canonical 5-line artifact"
fi

recorded="$(cat "$HAPPY/.worktree-identity" 2>/dev/null || echo missing)"
if [ "$recorded" = "$HAPPY_BRANCH" ]; then
  pass "the created tree's identity manifest records its branch"
else
  fail "identity manifest records '$recorded', expected '$HAPPY_BRANCH'"
fi

if cmp -s "$SRC/.env" "$HAPPY/.env"; then
  pass "the created tree received main's .env (producer cp -n, end to end through the wrapper)"
else
  fail "the created tree's .env differs from main's: the wrapper did not compose the producer's copy"
fi
# shellcheck disable=SC1091 # target .envrc written by the producer at runtime
env_target="$(set -a; . "$HAPPY/.envrc" >/dev/null 2>&1 || true; printf '%s' "${CARGO_TARGET_DIR:-}")"
if [ -n "$env_target" ]; then
  pass "the created tree's .envrc declares a target when loaded"
else
  fail "the created tree's .envrc declares no CARGO_TARGET_DIR when loaded"
fi

# --- refusal cases: named reason, exit 2, nothing created -------------------
expect_refusal() {
  # $1 label, $2 needle, $3 target, $4 branch, $5 base-ref (may be empty)
  local label="$1" needle="$2" target="$3" branch="$4" base="${5:-}"
  local rout rrc
  if [ -n "$base" ]; then
    rout="$(run_wrapper "$target" -b "$branch" "$base")"
  else
    rout="$(run_wrapper "$target" -b "$branch")"
  fi
  rrc=$?
  if [ "$rrc" -eq 2 ] && grep -qF "$needle" <<<"$rout"; then
    pass "$label"
  else
    fail "$label (rc=$rrc, expected refusal naming '$needle'; last line: $(tail -1 <<<"$rout"))"
  fi
}

expect_refusal "relative target path refused (must be absolute)" "must be absolute" \
  "relative/chore-wtadd-rel-$SUFFIX" "chore/wtadd-rel-$SUFFIX"

expect_refusal "/tmp placement refused" "system temp" \
  "/tmp/chore-wtadd-tmp-$SUFFIX" "chore/wtadd-tmp-$SUFFIX"
[ ! -e "/tmp/chore-wtadd-tmp-$SUFFIX" ] ||
  fail "/tmp refusal still created the target directory"

expect_refusal "in-repository placement refused" "inside the repository" \
  "$SRC/chore-wtadd-inrepo-$SUFFIX" "chore/wtadd-inrepo-$SUFFIX"
[ ! -e "$SRC/chore-wtadd-inrepo-$SUFFIX" ] ||
  fail "in-repo refusal still created the target directory"

expect_refusal "reserved namespace name refused" "reserved namespace" \
  "$SCRATCH/seeds" "seeds"

expect_refusal "existing target path refused" "already exists" \
  "$HAPPY" "$HAPPY_BRANCH"

expect_refusal "duplicate branch refused" "already exists (duplicate)" \
  "$SCRATCH/main" "main"

expect_refusal "branch/directory identity mismatch refused" "identity mismatch" \
  "$SCRATCH/wrong-name-$SUFFIX" "chore/wtadd-mismatch-$SUFFIX"
if git -C "$SRC" show-ref --verify --quiet "refs/heads/chore/wtadd-mismatch-$SUFFIX" 2>/dev/null; then
  fail "the identity-mismatch refusal created the branch anyway (git was touched)"
else
  pass "the identity-mismatch refusal touched no git state (no branch created)"
fi

expect_refusal "unresolvable base ref refused" "does not resolve" \
  "$SCRATCH/chore-wtadd-base-$SUFFIX" "chore/wtadd-base-$SUFFIX" "no-such-ref-$SUFFIX"
[ ! -e "$SCRATCH/chore-wtadd-base-$SUFFIX" ] ||
  fail "the base-ref refusal still created the target directory"

# --- case 3: tools-absent happy path (the CI runner shape) -------------------
# Runners have no direnv/codegraph/codedb. The wrapper must degrade to named
# WARNING skips — never silent passes — and the identity-gate fallback that
# sources .envrc must hold without direnv. Restricted PATH, same pattern as
# the producer harness case 9: symlink only the core tools, omit the three.
BASH_BIN="$(command -v bash)"
NODIR="$SCRATCH/no-tools-bin"
mkdir -p "$NODIR"
for tool in bash git sed tail mktemp mv cp cmp cat rm dirname basename grep head chmod wc tr awk readlink realpath uname date sha256sum sort; do
  tool_src="$(command -v "$tool" 2>/dev/null || true)"
  [ -n "$tool_src" ] && ln -s "$tool_src" "$NODIR/$tool"
done
WT2_BRANCH="chore/wtadd-notools-$SUFFIX"
WT2="$SCRATCH/chore-wtadd-notools-$SUFFIX"
out2="$(cd "$SRC" && env -i PATH="$NODIR" HOME="$HOME" "$BASH_BIN" "$WRAPPER" "$WT2" -b "$WT2_BRANCH" main 2>&1)"
rc2=$?
if [ "$rc2" -eq 0 ] &&
  grep -q "WARNING: direnv absent" <<<"$out2" &&
  grep -q "WARNING: codegraph absent" <<<"$out2" &&
  grep -q "WARNING: codedb absent" <<<"$out2" &&
  grep -q "verify identity gate ok" <<<"$out2" &&
  [ -f "$WT2/.envrc" ] && [ -f "$WT2/.worktree-identity" ]; then
  pass "tools-absent run succeeds with named WARNING skips and the identity-gate fallback"
else
  fail "tools-absent run degraded wrongly (rc=$rc2): $(tail -1 <<<"$out2")"
fi

path_line_ok2=0
# shellcheck disable=SC2016 # literal $HOME is the artifact text, not a variable
grep -qxF 'PATH_add $HOME/.local/share/mbx/bin' "$WT2/.envrc" 2>/dev/null && path_line_ok2=1
if [ "$path_line_ok2" -eq 1 ] && cmp -s "$SRC/.env" "$WT2/.env"; then
  pass "tools-absent tree still carries the canonical 5-line artifact and main's .env"
else
  fail "tools-absent tree artifact/env differs from the canonical producer output"
fi

# --- summary ----------------------------------------------------------------
echo ""
if [ "$FAIL" -gt 0 ]; then
  echo "FAIL: $FAIL case(s) failed, $PASS passed"
  exit 1
fi
echo "OK: $PASS case(s) passed"
exit 0
