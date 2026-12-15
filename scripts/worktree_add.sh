#!/usr/bin/env bash
#
# worktree_add.sh — the single entrypoint that CREATES and BOOTSTRAPS a
# worktree. Fase 5 of epic #3577 (origin #3605).
#
# WHY A WRAPPER, NOT A post-checkout HOOK. `git worktree add` fires the
# post-checkout hook (verified), but that hook also fires on every checkout,
# is shared by the whole repository, and only runs when core.hooksPath is
# wired — automation must be deterministic and opt-in, never ambient. A bare
# `git worktree add` leaves the tree unisolated (no .envrc, no manifest, no
# .env) and the build silently inherits the parent shell's CARGO_TARGET_DIR,
# usually main's. This wrapper cannot be skipped by omission: one
# invocation validates placement/identity, creates the tree, runs the
# producer, initialises both indexes when present, and verifies isolation —
# exiting nonzero with a named stage on any failure.
#
# It composes, never duplicates: the artifact is written only by
# scripts/lib/worktree_bootstrap.sh, and the identity verdict only by
# scripts/githooks/identity-gate.sh.
#
# Usage (from the target repository root):
#   scripts/worktree_add.sh <abs-sibling-path> -b <type/desc> [base-ref]
#   base-ref defaults to origin/main when resolvable, else HEAD.
#
# Exit codes:
#   0  tree created, bootstrapped and verified (checks whose tool is absent
#      are named WARNING skips, never silent passes).
#   1  a stage failed after validation (create/bootstrap/verify); the named
#      stage says where, and a created-but-unverified tree is left in place
#      for inspection rather than silently removed.
#   2  refused BEFORE touching git: usage, relative path, /tmp or in-repo
#      placement, reserved name, missing parent, existing path, duplicate
#      or checked-out branch, branch/directory identity mismatch.
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PRODUCER="$SCRIPT_DIR/lib/worktree_bootstrap.sh"
IDENTITY_GATE="$SCRIPT_DIR/githooks/identity-gate.sh"

refuse() {
    echo "worktree_add: REFUSAL: $*" >&2
    exit 2
}

fail() {
    echo "worktree_add: FAILURE: $*" >&2
    exit 1
}

WARN_COUNT=0
warn() {
    echo "worktree_add: WARNING: $*" >&2
    WARN_COUNT=$((WARN_COUNT + 1))
}

TARGET_PATH="${1:-}"
[[ -n "$TARGET_PATH" ]] ||
    refuse "usage: worktree_add.sh <abs-sibling-path> -b <type/desc> [base-ref]"
shift
[[ "${1:-}" == "-b" ]] ||
    refuse "expected -b <type/desc> after the target path (usage: worktree_add.sh <abs-sibling-path> -b <type/desc> [base-ref])"
BRANCH="${2:-}"
[[ -n "$BRANCH" ]] || refuse "-b requires a branch name (e.g. -b chore/my-change)"
shift 2
BASE_REF="${1:-}"
[[ -z "${2:-}" ]] || refuse "unexpected extra argument '${2}'"

# --- validation: everything here runs before git is touched ----------------

case "$TARGET_PATH" in
/*) ;;
*) refuse "target path must be absolute: '$TARGET_PATH' (a bare name silently resolves to main in the intelligence tools)" ;;
esac
TARGET_PATH="${TARGET_PATH%/}"
[[ -n "$TARGET_PATH" && "$TARGET_PATH" != "/" ]] ||
    refuse "target path '$TARGET_PATH' has no directory name to own"

case "$TARGET_PATH" in
/tmp | /tmp/* | /var/tmp | /var/tmp/*)
    refuse "target '$TARGET_PATH' is under system temp: worktrees there leak environment state and vanish; use a sibling directory of the repository under your home" ;;
esac
if [[ -n "${TMPDIR:-}" ]]; then
    TMPDIR_CLEAN="${TMPDIR%/}"
    case "$TARGET_PATH" in
    "$TMPDIR_CLEAN" | "$TMPDIR_CLEAN"/*)
        refuse "target '$TARGET_PATH' is under TMPDIR ('$TMPDIR_CLEAN'): same hazard as /tmp; use a sibling directory" ;;
    esac
fi

REPO_ROOT="$(git rev-parse --show-toplevel 2>/dev/null)" ||
    refuse "not inside a git repository: run from the target repository root"
COMMON_GIT="$(git -C "$REPO_ROOT" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" ||
    refuse "cannot resolve the git common dir from '$REPO_ROOT'"
MAIN_ROOT="$(dirname "$COMMON_GIT")"

case "$TARGET_PATH" in
"$MAIN_ROOT" | "$MAIN_ROOT"/* | "$REPO_ROOT" | "$REPO_ROOT"/*)
    refuse "target '$TARGET_PATH' is inside the repository ('$MAIN_ROOT'): worktrees live in sibling directories, never inside the repo" ;;
esac

TREE_NAME="$(basename "$TARGET_PATH")"
case "$TREE_NAME" in
seeds | seeds-webfang | quarantine | quarantine-webfang)
    refuse "target name '$TREE_NAME' is in the reserved namespace (seeds/quarantine stores are never worktree targets)" ;;
esac

PARENT="$(dirname "$TARGET_PATH")"
[[ -d "$PARENT" ]] ||
    refuse "parent directory does not exist: '$PARENT' (create the sibling root first)"
[[ ! -e "$TARGET_PATH" && ! -L "$TARGET_PATH" ]] ||
    refuse "target path already exists: '$TARGET_PATH'"

[[ "$BRANCH" != *[[:space:]]* && "$BRANCH" != -* ]] ||
    refuse "invalid branch name '$BRANCH'"

if git -C "$REPO_ROOT" show-ref --verify --quiet "refs/heads/$BRANCH" 2>/dev/null; then
    refuse "branch '$BRANCH' already exists (duplicate): pick a new branch or remove the old one deliberately"
fi
if git -C "$REPO_ROOT" worktree list --porcelain 2>/dev/null |
    grep -qxF "branch refs/heads/$BRANCH"; then
    refuse "branch '$BRANCH' is already checked out in another worktree (duplicate): one branch, one tree"
fi

EXPECTED_DIR="${BRANCH//\//-}"
[[ "$TREE_NAME" == "$EXPECTED_DIR" ]] ||
    refuse "branch/directory identity mismatch: branch '$BRANCH' requires directory name '$EXPECTED_DIR', got '$TREE_NAME' (the identity gate compares basename to the dashed branch)"

[[ -f "$PRODUCER" ]] ||
    refuse "bootstrap producer not found at '$PRODUCER' (this wrapper must live in scripts/ of the repository it bootstraps)"
[[ -f "$IDENTITY_GATE" ]] ||
    refuse "identity gate not found at '$IDENTITY_GATE' (verification would be a claim without a checker)"

if [[ -z "$BASE_REF" ]]; then
    if git -C "$REPO_ROOT" rev-parse --verify -q "origin/main^{commit}" >/dev/null 2>&1; then
        BASE_REF="origin/main"
    else
        BASE_REF="HEAD"
    fi
fi
git -C "$REPO_ROOT" rev-parse --verify -q "${BASE_REF}^{commit}" >/dev/null 2>&1 ||
    refuse "base ref '$BASE_REF' does not resolve to a commit"

# --- create + bootstrap ------------------------------------------------------

echo "worktree_add: creating '$BRANCH' at $TARGET_PATH from $BASE_REF"
git -C "$REPO_ROOT" worktree add -q -b "$BRANCH" "$TARGET_PATH" "$BASE_REF" ||
    fail "stage=create git worktree add failed for '$TARGET_PATH' (branch '$BRANCH', base '$BASE_REF')"

bash "$PRODUCER" "$TARGET_PATH" ||
    fail "stage=bootstrap the producer failed for '$TARGET_PATH': the tree exists but is NOT isolated; re-run scripts/lib/worktree_bootstrap.sh $TARGET_PATH after fixing the cause"

# --- isolation verification --------------------------------------------------
# Each named check either passes observably, is skipped with a WARNING naming
# the absent tool, or fails the run nonzero. No silent green.

if command -v direnv >/dev/null 2>&1; then
    activation="$(cd "$TARGET_PATH" && direnv export bash 2>/dev/null)"
    if printf '%s' "$activation" | grep -qF "cargo-target/$TREE_NAME"; then
        echo "worktree_add: verify direnv activation ok"
    else
        fail "stage=verify-direnv direnv export does not activate CARGO_TARGET_DIR for '$TREE_NAME' (blocked .envrc? run: (cd $TARGET_PATH && direnv allow))"
    fi
else
    warn "direnv absent: activation check skipped (the .envrc is written; interactive shells there will need direnv installed + allowed)"
fi

if command -v codegraph >/dev/null 2>&1; then
    if [[ ! -d "$TARGET_PATH/.codegraph" ]]; then
        (cd "$TARGET_PATH" && codegraph init >/dev/null 2>&1) ||
            fail "stage=index-init codegraph init failed in '$TARGET_PATH'"
    fi
    cg_status="$(cd "$TARGET_PATH" && codegraph status 2>&1)" ||
        fail "stage=verify-codegraph codegraph status failed in '$TARGET_PATH'"
    if printf '%s' "$cg_status" | grep -qF "Project: $TARGET_PATH"; then
        echo "worktree_add: verify codegraph ok"
    else
        fail "stage=verify-codegraph codegraph status does not name '$TARGET_PATH' (it would silently resolve to another tree)"
    fi
else
    warn "codegraph absent: index init/verification skipped (the tree will silently resolve to main in CodeGraph until initialised)"
fi

if command -v codedb >/dev/null 2>&1; then
    codedb "$TARGET_PATH" reindex >/dev/null 2>&1 ||
        fail "stage=index-init codedb reindex failed for '$TARGET_PATH'"
    db_status="$(codedb "$TARGET_PATH" status 2>&1)" ||
        fail "stage=verify-codedb codedb status failed for '$TARGET_PATH'"
    HEAD_SHORT="$(git -C "$TARGET_PATH" rev-parse --short HEAD 2>/dev/null)"
    if printf '%s' "$db_status" | grep -qF "$TARGET_PATH" &&
        printf '%s' "$db_status" | grep -Eq "head[[:space:]]+${HEAD_SHORT}"; then
        echo "worktree_add: verify codedb ok"
    else
        fail "stage=verify-codedb codedb status does not report root='$TARGET_PATH' head='$HEAD_SHORT' (stale or wrong index)"
    fi
else
    warn "codedb absent: index init/verification skipped (the tree will silently resolve to main in CodeDB until initialised)"
fi

gate_ok=0
if command -v direnv >/dev/null 2>&1; then
    if (cd "$TARGET_PATH" && eval "$(direnv export bash)" >/dev/null 2>&1 && bash "$IDENTITY_GATE" >/dev/null 2>&1); then
        gate_ok=1
    fi
else
    if (
        cd "$TARGET_PATH" || exit 1
        set -a
        # shellcheck disable=SC1091 # per-tree .envrc written by the producer at runtime
        . ./.envrc >/dev/null 2>&1 || true
        set +a
        bash "$IDENTITY_GATE" >/dev/null 2>&1
    ); then
        gate_ok=1
    fi
fi
[[ "$gate_ok" -eq 1 ]] ||
    fail "stage=verify-identity-gate scripts/githooks/identity-gate.sh denied the bootstrapped tree '$TARGET_PATH'"
echo "worktree_add: verify identity gate ok"

echo "worktree_add: OK '$TARGET_PATH' (branch '$BRANCH') created, bootstrapped and verified"
if [[ "$WARN_COUNT" -gt 0 ]]; then
    echo "worktree_add: completed with $WARN_COUNT skipped check(s) — see WARNING lines above; absent tools are not verified isolation" >&2
fi
exit 0
