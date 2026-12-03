#!/usr/bin/env bash
# test_check_release_plz_token_free_update.sh — semantics harness for
# scripts/check_release_plz_token_free_update.sh (issue #3234, T2; specs S1/S2).
#
# WHAT IT PINS. Every verdict the guard's header documents, each case against a
# stub `release-plz` on a temp PATH and a throwaway `git init` fixture:
#   1. a stub that exits 0 and writes nothing      -> PASS, rc=0, and the CLI
#      version line it measured with is printed (S2);
#   2. a stub that exits 0 but writes into the SOURCE tree (the path it reads
#      from the environment)                      -> FAIL, rc=1, naming the
#      source-tree mutation. This is the assertion that keeps the guard from
#      "proving" the property by mutating the real tree;
#   3. a stub that exits 1 with the #3234 workspace-package error
#      (`cannot find package "webfang_sandbox_wrapper" in workspace`)
#                                                  -> FAIL, rc=1, naming that
#      cause: the exact regression the issue wants visible;
#   4. no CLI at all, with --require-cli           -> FAIL, rc=1,
#      "FAIL: release-plz is required but absent";
#   5. no CLI at all, without --require-cli        -> rc=0 and "SKIP:" on stderr,
#      never a silent exit 0;
#   6. a stub that exits 1 with the known duplicate-tag 422 shape
#                                                  -> tolerated, rc=0, "SKIP:"
#      naming the shape.
#
# Hermetic: bash + git only. No cargo, no network, no repository state — the
# fixture is a fresh `git init` under mktemp and the stub is a temp script — so
# THIS tree is never read as data and never mutated (asserted at the end).
#
# NEGATION: case 2 fails for a guard that only inspects the probe's own
# dirtiness, case 3 fails for a guard that swallows any non-zero exit, and
# cases 4/5 differ only by --require-cli, so no single always-SKIP or
# always-FAIL guard can satisfy both.
#
# Usage: bash scripts/tests/test_check_release_plz_token_free_update.sh
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
GUARD="$ROOT/scripts/check_release_plz_token_free_update.sh"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT

PASS=0
FAIL=0
pass() { PASS=$((PASS + 1)); echo "ok   $1"; }
fail() { FAIL=$((FAIL + 1)); echo "FAIL $1"; }

if [[ ! -f $GUARD ]]; then
  echo "FAIL missing $GUARD"
  exit 1
fi

# The live tree is never the subject of a case: it is snapshotted here and
# compared at the end, so a guard that writes into it is caught by the harness
# itself and not only by the guard's own assertion.
git -C "$ROOT" status --porcelain >"$SCRATCH/root.before" 2>/dev/null || true

new_fixture() { # name
  local dir="$SCRATCH/$1"
  mkdir -p "$dir/crates/webfang_core"
  git -C "$dir" init -q -b main
  printf '[workspace]\nmembers = ["crates/webfang_core"]\n' >"$dir/Cargo.toml"
  printf 'pub fn fixture() {}\n' >"$dir/crates/webfang_core/lib.rs"
  git -C "$dir" add -A
  git -C "$dir" -c user.email=harness@example.invalid -c user.name=harness \
    -c commit.gpgsign=false commit -qm 'fixture'
  printf '%s\n' "$dir"
}

# The stub CLI. Its behaviour is scripted through the environment so the guard
# can be driven through every verdict without a real release-plz: no network,
# no registry, no tag.
BIN="$SCRATCH/bin"
mkdir -p "$BIN"
cat >"$BIN/release-plz" <<'STUB'
#!/usr/bin/env bash
# Stub `release-plz`: --version answers, `update` does whatever the case asked.
set -uo pipefail
case "${1:-}" in
  --version)
    printf 'release-plz 0.0.0-stub\n'
    exit 0
    ;;
esac
if [[ -n ${STUB_MUTATE_SOURCE:-} ]]; then
  printf 'mutated by the stub\n' >>"$STUB_MUTATE_SOURCE/CHANGELOG.md"
fi
if [[ -n ${STUB_LOG:-} ]]; then printf '%s\n' "$STUB_LOG" >&2; fi
exit "${STUB_EXIT:-0}"
STUB
chmod +x "$BIN/release-plz"

# A PATH with no release-plz anywhere: every directory that provides one (the
# stub's, and any real install in $PATH) is dropped. Built by subtraction, not
# by guessing a minimal PATH, so the harness also works on a machine whose
# tools do not live in /usr/bin.
path_without_cli() { # path
  local dirs out='' d
  IFS=':' read -r -a dirs <<<"$1"
  for d in "${dirs[@]}"; do
    [[ -n $d ]] || continue
    [[ -x "$d/release-plz" ]] && continue
    out="${out:+$out:}$d"
  done
  printf '%s\n' "$out"
}
NO_CLI_PATH="$(path_without_cli "$BIN:$PATH")"
if env -u RELEASE_PLZ_BIN PATH="$NO_CLI_PATH" bash -c 'command -v release-plz >/dev/null 2>&1'; then
  echo "FAIL harness: could not build a PATH without release-plz, cases 4/5 cannot run"
  exit 1
fi

# run_guard <path-under-test> [guard args...] — sets OUT and RC and prints them,
# so every case's actual output is part of the record.
OUT=""
RC=0
run_guard() {
  local p="$1"
  shift
  OUT="$(env -u RELEASE_PLZ_BIN PATH="$p" bash "$GUARD" "$@" 2>&1)"
  RC=$?
  printf '%s\n' "$OUT" | sed 's/^/     | /'
  printf '     (rc=%s)\n' "$RC"
}

# --- 1. stub exits 0, writes nothing: the property holds --------------------
echo ""
echo "--- 1. stub CLI exits 0 and writes nothing"
fx="$(new_fixture clean)"
run_guard "$BIN:$PATH" --repo "$fx" --sha main
if [[ $RC -eq 0 ]] &&
  printf '%s\n' "$OUT" | grep -q '^OK: release-plz update needs no GitHub token'; then
  pass "a token-free \`update\` that exits 0 passes (rc=0)"
else
  fail "expected rc=0 with the OK line, got rc=$RC"
fi
if printf '%s\n' "$OUT" | grep -q 'release-plz CLI: release-plz 0.0.0-stub'; then
  pass "the CLI version line it measured with is printed (S2)"
else
  fail "the output does not name the CLI version"
fi

# --- 2. stub exits 0 but writes into the SOURCE tree ------------------------
echo ""
echo "--- 2. stub CLI exits 0 but mutates the SOURCE tree"
fx2="$(new_fixture mutated)"
export STUB_MUTATE_SOURCE="$fx2"
run_guard "$BIN:$PATH" --repo "$fx2" --sha main
unset STUB_MUTATE_SOURCE
if [[ $RC -eq 1 ]]; then
  pass "a run that mutates the source tree fails (rc=1)"
else
  fail "expected rc=1 for a source-tree mutation, got rc=$RC"
fi
if printf '%s\n' "$OUT" | grep -q 'FAIL: the source tree changed'; then
  pass "the failure names the source-tree mutation"
else
  fail "the failure does not name the source-tree mutation"
fi
if printf '%s\n' "$OUT" | grep -q 'CHANGELOG.md'; then
  pass "the mutated path is named"
else
  fail "the mutated path is not named"
fi

# --- 3. the #3234 workspace-package red ------------------------------------
echo ""
echo "--- 3. stub CLI exits 1 with the #3234 workspace-package error"
export STUB_EXIT=1
export STUB_LOG='error: cannot find package "webfang_sandbox_wrapper" in workspace "/tmp/probe/Cargo.toml"'
fx3="$(new_fixture workspace-red)"
run_guard "$BIN:$PATH" --repo "$fx3" --sha main
unset STUB_EXIT STUB_LOG
if [[ $RC -eq 1 ]]; then
  pass "the detectable #3234 red fails the guard (rc=1)"
else
  fail "expected rc=1 for the workspace-package red, got rc=$RC"
fi
if printf '%s\n' "$OUT" | grep -q 'cannot find package "webfang_sandbox_wrapper" in workspace'; then
  pass "the failure names the measured cause"
else
  fail "the failure does not name the workspace-package cause"
fi
if printf '%s\n' "$OUT" | grep -q '#3234'; then
  pass "the failure points at the issue"
else
  fail "the failure does not point at the issue"
fi

# --- 4. no CLI at all, --require-cli: fail loudly (S2) ----------------------
echo ""
echo "--- 4. no release-plz on PATH, --require-cli"
fx4="$(new_fixture absent-required)"
run_guard "$NO_CLI_PATH" --require-cli --repo "$fx4" --sha main
if [[ $RC -eq 1 ]]; then
  pass "an absent CLI under --require-cli fails (rc=1)"
else
  fail "expected rc=1 for an absent CLI under --require-cli, got rc=$RC"
fi
if printf '%s\n' "$OUT" | grep -q 'FAIL: release-plz is required but absent'; then
  pass "the failure says the CLI is required but absent"
else
  fail "the failure does not say the CLI is required but absent"
fi

# --- 5. no CLI at all, no --require-cli: a loud SKIP -----------------------
echo ""
echo "--- 5. no release-plz on PATH, without --require-cli"
fx5="$(new_fixture absent-optional)"
run_guard "$NO_CLI_PATH" --repo "$fx5" --sha main
if [[ $RC -eq 0 ]]; then
  pass "an absent CLI without --require-cli is not a failure (rc=0)"
else
  fail "expected rc=0 without --require-cli, got rc=$RC"
fi
if printf '%s\n' "$OUT" | grep -q 'SKIP: release-plz not on PATH (set RELEASE_PLZ_BIN to pin it)'; then
  pass "the skip is loud and names the remedy"
else
  fail "the skip is silent or unnamed"
fi

# --- 6. the known duplicate-tag 422 shape is tolerated, never silent -------
echo ""
echo "--- 6. stub CLI exits 1 with the known duplicate-tag 422 shape"
export STUB_EXIT=1
export STUB_LOG='Error: 422 Unprocessable Entity: tag v1.2.3 already exists'
fx6="$(new_fixture duplicate-tag)"
run_guard "$BIN:$PATH" --repo "$fx6" --sha main
unset STUB_EXIT STUB_LOG
if [[ $RC -eq 0 ]]; then
  pass "the known duplicate-tag 422 shape is tolerated (rc=0)"
else
  fail "expected rc=0 for the tolerated 422 shape, got rc=$RC"
fi
if printf '%s\n' "$OUT" | grep -q 'SKIP: tolerated' && printf '%s\n' "$OUT" | grep -q '422'; then
  pass "the tolerance is announced as a SKIP that names the shape"
else
  fail "the tolerated shape was not announced as a SKIP naming 422"
fi

# --- the live tree was never the subject ----------------------------------
echo ""
git -C "$ROOT" status --porcelain >"$SCRATCH/root.after" 2>/dev/null || true
if cmp -s "$SCRATCH/root.before" "$SCRATCH/root.after"; then
  pass "this tree is byte-identical: every case ran on a mktemp fixture"
else
  fail "the harness or the guard mutated this tree"
fi

echo ""
if [[ $FAIL -eq 0 ]]; then
  echo "OK: $PASS assertions across 6 cases of the release-plz token-free guard"
  exit 0
fi
echo "FAIL: $FAIL assertion(s) failed ($PASS passed)"
exit 1
