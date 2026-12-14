#!/usr/bin/env bash
# Semantics harness for the bootstrap a producer performs on the tree it
# creates — T20c, #3125.
#
# THE DEFECT THIS PINS. `scripts/ci_batch_branch.sh` created a worktree and then
# PRINTED a recipe instead of performing it: four lines carrying a literal
# `$TREE`, plus a note telling the operator to run `scripts/worktree_identity.sh`
# themselves. `git worktree add` materialises neither file, so a fresh tree is
# uncommittable until a human remembers two steps — and following the printed
# text literally (a quoted heredoc, or skipping the `TREE=$(basename)` line)
# writes an `.envrc` declaring `.../cargo-target/$TREE`, a path no tree can own.
#
# That is not hypothetical. A real `.envrc` in this plan shipped with the
# literal, `githooks/identity-gate.sh` denied every commit in that tree, and
# `scripts/test_target_isolation_envrc.sh` stayed green throughout — because it
# proves the POLICY over fixtures it writes itself and never reads an artifact a
# producer produced. A guard that proves the copy leaves the copy free to rot.
#
# So this harness runs the mechanism and judges the ARTIFACT: the `.envrc` and
# the identity manifest the producer must leave behind, read back through the two
# real guards that decide whether a tree may be built and committed.
#
# NEGATION: case 5 rewrites `.envrc` in the historical defective form and
# requires BOTH guards to refuse it. If the artifact assertions could not go red,
# they would be the same decoration this file exists to remove.
#
# HERMETIC: one throwaway worktree under a scratch dir, removed on exit. No
# network, no cargo, no test suite.
#
# Usage: bash scripts/tests/test_batch_branch_bootstrap.sh
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BASH_DIR="$ROOT/scripts/lib/worktree_bootstrap.sh"
ISOLATION="$ROOT/scripts/check_target_isolation.sh"
IDENTITY="$ROOT/scripts/githooks/identity-gate.sh"
SCRATCH="$(mktemp -d)"
SUFFIX="$$-$RANDOM"
BRANCH="chore/t20c-boot-$SUFFIX"
WT="$SCRATCH/chore-t20c-boot-$SUFFIX"

# check_target_isolation.sh refuses a worktree when the MAIN checkout has no
# .envrc (reason=main-unbootstrapped). A CI checkout has no gitignored .envrc,
# so without a fixture main both artifact cases below fail for a reason that
# has nothing to do with what this harness judges. Supply a main declaration
# and restore the host's exact bytes — or its absence — when the harness exits.
MAIN_COMMON_GIT="$(git -C "$ROOT" rev-parse --path-format=absolute --git-common-dir)"
MAIN_ROOT="$(cd "$(dirname "$MAIN_COMMON_GIT")" && pwd)"
MAIN_ENVRC="$MAIN_ROOT/.envrc"
MAIN_ENVRC_BACKUP="$SCRATCH/main-envrc.backup"
MAIN_ENVRC_EXISTED=0
MAIN_ENV="$MAIN_ROOT/.env"
MAIN_ENV_BACKUP="$SCRATCH/main-env.backup"
MAIN_ENV_EXISTED=0

# The literal form a printed recipe produced, kept in one place: it is both the
# pattern the artifact is searched for and the text of the negative case.
literal_tree_form="\$TREE"

PASS=0
FAIL=0
pass() { PASS=$((PASS + 1)); echo "ok   $1"; }
fail() { FAIL=$((FAIL + 1)); echo "FAIL $1"; }

# shellcheck disable=SC1091 # resolved against ROOT at runtime
source "$ROOT/scripts/lib/worktree_paths.sh"

# shellcheck disable=SC2329  # invoked by the EXIT trap below, which shellcheck cannot follow
cleanup() {
  git -C "$ROOT" worktree remove --force "$WT" >/dev/null 2>&1 || true
  git -C "$ROOT" branch -D "$BRANCH" >/dev/null 2>&1 || true
  if [ -n "${SIB:-}" ]; then
    git -C "$ROOT" worktree remove --force "$SIB" >/dev/null 2>&1 || true
    git -C "$ROOT" branch -D "$SIB_BRANCH" >/dev/null 2>&1 || true
  fi
  if [ -n "${WT2:-}" ]; then
    git -C "$ROOT" worktree remove --force "$WT2" >/dev/null 2>&1 || true
    git -C "$ROOT" branch -D "$WT2_BRANCH" >/dev/null 2>&1 || true
  fi
  if [ -n "${WT3:-}" ]; then
    git -C "$ROOT" worktree remove --force "$WT3" >/dev/null 2>&1 || true
    git -C "$ROOT" branch -D "$WT3_BRANCH" >/dev/null 2>&1 || true
  fi
  if [ "$MAIN_ENVRC_EXISTED" -eq 1 ]; then
    cp "$MAIN_ENVRC_BACKUP" "$MAIN_ENVRC" >/dev/null 2>&1 || true
  else
    rm -f "$MAIN_ENVRC"
  fi
  if [ "$MAIN_ENV_EXISTED" -eq 1 ]; then
    cp "$MAIN_ENV_BACKUP" "$MAIN_ENV" >/dev/null 2>&1 || true
  else
    rm -f "$MAIN_ENV"
  fi
  rm -rf "$SCRATCH"
}
trap cleanup EXIT

# --- case 1: the mechanism the producer is supposed to share exists ----------
if [ -f "$BASH_DIR" ]; then
  pass "the bootstrap mechanism exists at scripts/lib/worktree_bootstrap.sh"
else
  fail "no scripts/lib/worktree_bootstrap.sh — the producer still prints a recipe instead of performing it"
fi

# --- case 2: the producer calls that mechanism -------------------------------
# A mechanism nobody invokes is a library, not a fix.
if grep -qE 'worktree_bootstrap\.sh' "$ROOT/scripts/ci_batch_branch.sh" 2>/dev/null; then
  pass "ci_batch_branch.sh performs the bootstrap instead of printing it"
else
  fail "ci_batch_branch.sh never calls the bootstrap mechanism: the recipe stays a human step"
fi

if [ ! -f "$BASH_DIR" ]; then
  echo ""
  echo "FAIL: the bootstrap mechanism is missing, so the artifact cases cannot run."
  echo "      $PASS passed, $((FAIL + 1)) failed"
  exit 1
fi

# --- a real tree, created the way a producer creates one --------------------
git -C "$ROOT" worktree add -q -b "$BRANCH" "$WT" HEAD >/dev/null 2>&1
if [ ! -d "$WT" ]; then
  fail "could not create a scratch worktree ($WT)"
  echo "      $PASS passed, $FAIL failed"
  exit 1
fi

bash "$BASH_DIR" "$WT" >/dev/null 2>&1
rc=$?

# --- case 3: the produced .envrc declares the tree's OWN name ---------------
if [ "$rc" -ne 0 ]; then
  fail "the bootstrap mechanism exited $rc on a normal tree"
elif [ ! -f "$WT/.envrc" ]; then
  fail "the bootstrap wrote no .envrc: the tree inherits the caller's target dir"
elif grep -qF "$literal_tree_form" "$WT/.envrc"; then
  fail "the produced .envrc still carries the literal \$TREE — no tree can own that path"
else
  declared="$(sed -n 's/^export CARGO_TARGET_DIR=//p' "$WT/.envrc" | head -1)"
  if [ "$(basename "$WT")" = "$(basename "${declared%/}")" ] || [[ "$declared" == *"/$(basename "$WT")" ]]; then
    pass "the produced .envrc declares this tree's own name"
  else
    fail "the produced .envrc declares '$declared', not this tree"
  fi
fi

# --- case 4: the identity manifest is produced, not remembered --------------
if [ -f "$WT/.worktree-identity" ]; then
  pass "the bootstrap wrote the identity manifest"
else
  fail "no .worktree-identity: the tree is uncommittable until a human remembers"
fi

# --- case 4b: the artifact is the FULL 5-line policy, mbx line included ------
# The live policy is five lines; the producer used to write four and every
# fresh tree still needed the PATH_add append by hand. The producer owns the
# whole artifact now, so the fifth line must be produced, not appended.
line_count="$(wc -l <"$WT/.envrc" 2>/dev/null || echo 0)"
# shellcheck disable=SC2016 # literal $HOME is the artifact text, not a variable
if [ "$line_count" -eq 5 ] && grep -qxF 'PATH_add $HOME/.local/share/mbx/bin' "$WT/.envrc" 2>/dev/null; then
  pass "the produced .envrc is the full 5-line policy (mbx PATH_add produced, not appended)"
else
  fail "the produced .envrc has $line_count line(s) and no exact mbx PATH_add line: the 5th policy line is still a manual step"
fi

# --- case 5: both real guards accept the produced artifact ------------------
if [ -f "$MAIN_ENVRC" ]; then
  MAIN_ENVRC_EXISTED=1
  cp "$MAIN_ENVRC" "$MAIN_ENVRC_BACKUP"
else
  printf 'export CARGO_TARGET_DIR=%s\n' \
    "$HOME/.cache/cargo-target/webfang-main-fixture-$SUFFIX" > "$MAIN_ENVRC"
fi

# Same fixture discipline for main's .env, the file the producer copies from:
# back up the host's bytes (never printed), or install a sentinel fixture.
if [ -f "$MAIN_ENV" ]; then
  MAIN_ENV_EXISTED=1
  cp "$MAIN_ENV" "$MAIN_ENV_BACKUP"
else
  printf 'MAIN-FIXTURE-ENV-%s\n' "$SUFFIX" > "$MAIN_ENV"
fi

set -a
# shellcheck disable=SC1090,SC1091 # $WT/.envrc is written by the bootstrap at runtime (case 3 above)
. "$WT/.envrc" 2>/dev/null
set +a
out="$(bash "$ISOLATION" --root "$WT" 2>&1)"; iso_rc=$?
if [ "$iso_rc" -eq 0 ] && grep -q 'own-registered-target' <<<"$out"; then
  pass "check_target_isolation.sh accepts the tree the producer bootstrapped"
else
  fail "check_target_isolation.sh refused the produced tree (rc=$iso_rc): $(tail -1 <<<"$out")"
fi

( cd "$WT" && touch .harness-probe && git add -A ) >/dev/null 2>&1
( cd "$WT" && bash "$IDENTITY" ) >/dev/null 2>&1; id_rc=$?
if [ "$id_rc" -eq 0 ]; then
  pass "the identity gate accepts a commit in the produced tree"
else
  fail "the identity gate denied the produced tree (rc=$id_rc): the artifact is not committable"
fi

# --- case 6: the ambient hazard, which has no file to read ------------------
# Without direnv, the invoking shell's CARGO_TARGET_DIR survives into the new
# tree. The produced .envrc is then correct and every assertion above passes
# while the build writes into ANOTHER live tree's cache — silently, because the
# hazard lives in the environment, not in an artefact. A harness that only reads
# files cannot see it; it appears only when the guard is asked with the ambient
# value a build would actually carry.
#
# The owning sibling is created HERE rather than borrowed from the invoking
# tree: a CI checkout has no .envrc (gitignored), so borrowing would make this
# case unrunnable exactly where it needs to run.
SIB_BRANCH="chore/t20c-sib-$SUFFIX"
SIB="$SCRATCH/chore-t20c-sib-$SUFFIX"
if git -C "$ROOT" worktree add -q -b "$SIB_BRANCH" "$SIB" HEAD >/dev/null 2>&1 &&
  bash "$BASH_DIR" "$SIB" >/dev/null 2>&1; then
  sibling_target="$(wt_envrc_target "$SIB/.envrc" 2>/dev/null || true)"
else
  sibling_target=""
fi
if [[ -z "$sibling_target" ]]; then
  fail "could not create a sibling worktree to own the ambient target"
else
  out="$(cd "$WT" && CARGO_TARGET_DIR="$sibling_target" bash "$ISOLATION" --root "$WT" 2>&1)"
  amb_rc=$?
  if [ "$amb_rc" -ne 0 ] && grep -q 'target-owned-by-other-worktree' <<<"$out"; then
    pass "an ambient target owned by another live worktree is refused, not inherited"
  else
    fail "ambient CARGO_TARGET_DIR='$sibling_target' was accepted (rc=$amb_rc): a direnv-less build writes into another tree's cache"
  fi
fi

# --- case 6b: the bootstrap accepts its OWN artefact on a re-run -----------
# The first version compared the file's literal $HOME against an EXPANDED target,
# so it refused its own correct output on every re-run — a bootstrap that works
# once and then reports a false error. Nothing caught it, because the harness
# only ever bootstrapped a fresh tree: the idempotent path was untested.
before_sum="$(cksum <"$WT/.envrc" 2>/dev/null || echo none)"
if bash "$BASH_DIR" "$WT" >/dev/null 2>&1; then
  after_sum="$(cksum <"$WT/.envrc" 2>/dev/null || echo none)"
  if [ "$before_sum" = "$after_sum" ]; then
    pass "a re-run accepts the correct artifact and leaves it byte-identical"
  else
    fail "a re-run rewrote an artifact that was already correct"
  fi
else
  fail "the bootstrap refused its own correct artifact on a re-run"
fi

# --- and it still refuses a declaration that belongs to another tree -------
printf 'export CARGO_TARGET_DIR=%s\n' "$HOME/.cache/cargo-target/some-other-tree" >"$WT/.envrc"
if bash "$BASH_DIR" "$WT" >/dev/null 2>&1; then
  fail "the bootstrap overwrote an artifact declaring another tree"
elif grep -q 'some-other-tree' "$WT/.envrc"; then
  pass "the bootstrap refuses to clobber a declaration belonging to another tree"
else
  fail "the bootstrap exited non-zero but rewrote the foreign declaration anyway"
fi
bash "$BASH_DIR" "$WT" --force >/dev/null 2>&1 || fail "could not restore the correct artifact"

# --- and a same-target 4-line artifact is upgraded, not refused -------------
# Trees bootstrapped by the historical producer carry four lines and the
# CORRECT target. Refusing them would strand every existing tree; rewriting
# a different target would clobber someone else's policy (case above). The
# producer upgrades its own target's artifact to the canonical five lines.
grep -v '^PATH_add ' "$WT/.envrc" >"$WT/.envrc.tmp" && mv "$WT/.envrc.tmp" "$WT/.envrc"
if bash "$BASH_DIR" "$WT" >/dev/null 2>&1 &&
  [ "$(wc -l <"$WT/.envrc" 2>/dev/null || echo 0)" -eq 5 ]; then
  pass "a same-target 4-line artifact is upgraded to the canonical 5-line form"
else
  fail "a same-target 4-line artifact was not upgraded to five lines"
fi

# --- case 7 (NEGATION): the historical defective form must be refused -------
# This is the part that makes the file a harness. The literal `$TREE` form is
# exactly what the printed recipe produced in a real tree; both guards must
# reject it, or the assertions above prove nothing.
cat > "$WT/.envrc" <<'DEFECTIVE'
export CARGO_TARGET_DIR=$HOME/.cache/cargo-target/$TREE
export CARGO_INCREMENTAL=0
unset RUSTC_WRAPPER
export CARGO_LLVM_COV_TARGET_DIR=$HOME/.cache/cargo-target/$TREE-llvm-cov
PATH_add $HOME/.local/share/mbx/bin
DEFECTIVE
out="$(bash "$ISOLATION" --root "$WT" 2>&1)"; iso_rc=$?
if [ "$iso_rc" -ne 0 ]; then
  pass "the isolation guard refuses the literal \$TREE form"
else
  fail "the isolation guard accepted the literal \$TREE form: it cannot fail"
fi

( cd "$WT" && CARGO_TARGET_DIR="$HOME/.cache/cargo-target/$(basename "$WT")" bash "$IDENTITY" ) >/dev/null 2>&1; id_rc=$?
if [ "$id_rc" -ne 0 ]; then
  pass "the identity gate refuses the literal \$TREE form"
else
  fail "the identity gate accepted the literal \$TREE form: it cannot fail"
fi

# --- case 8: main's .env is copied best-effort and NEVER overwritten ---------
# A fresh tree without .env would run secretless builds (or fail oddly); a
# producer that clobbered an existing per-tree .env would destroy local
# config. cp -n semantics: copy when absent, preserve when present.
WT2_BRANCH="chore/t20c-env-$SUFFIX"
WT2="$SCRATCH/chore-t20c-env-$SUFFIX"
if git -C "$ROOT" worktree add -q -b "$WT2_BRANCH" "$WT2" HEAD >/dev/null 2>&1 &&
  bash "$BASH_DIR" "$WT2" >/dev/null 2>&1; then
  if cmp -s "$MAIN_ENV" "$WT2/.env"; then
    pass "the producer copies main's .env into a fresh tree"
  else
    fail "the producer did not copy main's .env (WT2/.env missing or different): fresh trees stay secretless"
  fi
  printf 'WT2-OWN-ENV-%s\n' "$SUFFIX" >"$WT2/.env"
  if bash "$BASH_DIR" "$WT2" >/dev/null 2>&1 && grep -q "WT2-OWN-ENV-$SUFFIX" "$WT2/.env"; then
    pass "the producer never overwrites an existing per-tree .env"
  else
    fail "a producer re-run overwrote the tree's own .env"
  fi
else
  fail "could not create/bootstrap the .env-copy scratch tree"
fi

# --- case 9: the bootstrap never fails when direnv is absent -----------------
# Batch and CI contexts have no direnv. The producer must skip `direnv allow`
# there and still exit 0 with correct artifacts — absence is not an error.
BASH_BIN="$(command -v bash)"
NODIR="$SCRATCH/no-direnv-bin"
mkdir -p "$NODIR"
for tool in bash git sed tail mktemp mv cp cmp cat rm dirname basename grep head chmod; do
  tool_src="$(command -v "$tool" 2>/dev/null || true)"
  [ -n "$tool_src" ] && ln -s "$tool_src" "$NODIR/$tool"
done
WT3_BRANCH="chore/t20c-nodirenv-$SUFFIX"
WT3="$SCRATCH/chore-t20c-nodirenv-$SUFFIX"
if git -C "$ROOT" worktree add -q -b "$WT3_BRANCH" "$WT3" HEAD >/dev/null 2>&1; then
  if env -i PATH="$NODIR" HOME="$HOME" "$BASH_BIN" "$BASH_DIR" "$WT3" >/dev/null 2>&1 &&
    [ -f "$WT3/.envrc" ] && [ -f "$WT3/.worktree-identity" ]; then
    pass "the bootstrap succeeds with direnv absent from PATH (allow skipped, artifacts written)"
  else
    fail "the bootstrap failed or wrote no artifacts with direnv absent: batch/CI would break"
  fi
else
  fail "could not create the direnv-absent scratch tree"
fi

# --- summary ----------------------------------------------------------------
echo ""
if [ "$FAIL" -gt 0 ]; then
  echo "FAIL: $FAIL case(s) failed, $PASS passed"
  exit 1
fi
echo "OK: $PASS case(s) passed"
exit 0
