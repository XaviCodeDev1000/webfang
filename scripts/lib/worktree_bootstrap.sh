#!/usr/bin/env bash
#
# worktree_bootstrap.sh — perform the per-worktree bootstrap that a producer
# owes the tree it just created. T20c (#3125).
#
# WHY THIS IS A SCRIPT AND NOT A RECIPE. `git worktree add` materialises neither
# `.envrc` (it is gitignored) nor `.worktree-identity`, so a fresh tree inherits
# the invoking shell's CARGO_TARGET_DIR — normally main's — and builds into
# another tree's cache. No guard can see that: the hazard lives in the
# environment, not in a file. Printing the four lines instead of writing them
# leaves the artefact to human transcription, and the historical literal `$TREE`
# paste produced a path no tree can own: `identity-gate.sh` denied every commit
# in that tree while `test_target_isolation_envrc.sh` stayed green, because it
# proved the POLICY over fixtures it wrote itself and never read an artefact a
# producer produced.
#
# So the producer CALLS this, and the harness proves the artefact it produced.
#
# WHAT IT WRITES
#   <tree>/.envrc              CARGO_TARGET_DIR built from the tree's OWN name,
#                              never derived by rewriting another tree's file.
#                              Only `$HOME` stays literal; the tree name is
#                              substituted, so the file needs no shell logic to
#                              be correct.
#   <tree>/.worktree-identity  the exact (unnormalised) branch name, via the
#                              one implementation in scripts/worktree_identity.sh.
#
# Usage: bash scripts/lib/worktree_bootstrap.sh <worktree-path> [--force]
#   --force  replace an existing .envrc that declares a DIFFERENT tree.
#
# Exit codes:
#   0  ARTEFACTS WRITTEN (or already correct — idempotent).
#   1  a write failed; the tree is left as it was found where possible.
#   2  input refused: missing path, not a directory, detached HEAD (no identity
#      to record), or an existing .envrc belonging to another tree without
#      --force. Refusing beats clobbering a deliberate isolation policy.
#
# Idempotent: re-running on a correctly bootstrapped tree changes nothing.
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_SCRIPTS="$(cd "$SCRIPT_DIR/.." && pwd)"

die() {
    echo "worktree_bootstrap: $*" >&2
    exit 2
}

TREE_PATH="${1:-}"
FORCE=0
case "${2:-}" in
'') ;;
--force) FORCE=1 ;;
*) die "unknown argument '${2}' (only --force is accepted)" ;;
esac

[[ -n "$TREE_PATH" ]] || die "usage: worktree_bootstrap.sh <worktree-path> [--force]"
[[ -d "$TREE_PATH" ]] || die "not a directory: $TREE_PATH"
TREE_PATH="$(cd "$TREE_PATH" && pwd)" || die "cannot resolve: $TREE_PATH"

TREE_NAME="$(basename "$TREE_PATH")"
[[ -n "$TREE_NAME" && "$TREE_NAME" != "." && "$TREE_NAME" != "/" ]] ||
    die "cannot derive a tree name from '$TREE_PATH'"

# The branch is the whole reason the manifest exists: the identity gate compares
# the directory name against the dashed branch name. A detached HEAD has no
# branch to record, so bootstrapping it would produce an artefact that lies.
BRANCH="$(git -C "$TREE_PATH" symbolic-ref --quiet --short HEAD 2>/dev/null || true)"
[[ -n "$BRANCH" ]] || die "detached HEAD in $TREE_PATH: no branch identity to record"

TARGET="$HOME/.cache/cargo-target/$TREE_NAME"
ENVRC="$TREE_PATH/.envrc"

# Read the LAST declaration, the way check_target_isolation.sh does: a file that
# declares one target and then overrides it is judged by the override.
declared_target() {
    local v
    [[ -f "$ENVRC" ]] || return 1
    v="$(sed -n 's/^[[:space:]]*export[[:space:]]\{1,\}CARGO_TARGET_DIR=[[:space:]]*//p' "$ENVRC" 2>/dev/null | tail -1)"
    v="${v%"${v##*[![:space:]]}"}"
    [[ -n "$v" ]] || return 1
    printf '%s' "$v"
}

write_envrc() {
    local tmp
    tmp="$(mktemp "$TREE_PATH/.envrc.XXXXXX")" || die "cannot create a temporary file in $TREE_PATH"
    # Exactly what the guards parse, with the tree name already substituted.
    cat >"$tmp" <<EOF
export CARGO_TARGET_DIR=\$HOME/.cache/cargo-target/$TREE_NAME
export CARGO_INCREMENTAL=0
unset RUSTC_WRAPPER
export CARGO_LLVM_COV_TARGET_DIR=\$HOME/.cache/cargo-target/$TREE_NAME-llvm-cov
EOF
    mv "$tmp" "$ENVRC" || die "cannot write $ENVRC"
}

# The declaration is written with a literal $HOME (the guards expand it), so a
# comparison against the expanded TARGET has to expand it too. Without this the
# script refuses its own correct output on every re-run: the bootstrap would be
# a one-shot that turns into a false error, and "already bootstrapped" would be
# indistinguishable from "bootstrapped by someone else".
normalize_declaration() {
    local v="$1"
    if [[ ${#v} -ge 2 ]]; then
        case "$v" in
        \"*\") v="${v:1:${#v}-2}" ;;
        \'*\') v="${v:1:${#v}-2}" ;;
        esac
    fi
    v="${v//\$\{HOME\}/$HOME}"
    v="${v//\$HOME/$HOME}"
    if [[ "$v" == \~/* ]]; then
        v="$HOME/${v:2}"
    elif [[ "$v" == \~ ]]; then
        v="$HOME"
    fi
    printf '%s' "$v"
}

envrc_state="written"
if [[ -f "$ENVRC" ]]; then
    current="$(normalize_declaration "$(declared_target || true)")"
    if [[ "$current" == "$TARGET" ]]; then
        envrc_state="already correct, left unchanged"
    elif [[ "$FORCE" -eq 1 ]]; then
        write_envrc
        envrc_state="replaced (--force)"
    else
        die "$ENVRC declares '${current:-nothing}', not '$TARGET'; refusing to clobber a deliberate policy (use --force)"
    fi
else
    write_envrc
fi

# One implementation of the manifest, reused rather than copied: a second writer
# is a second format waiting to drift.
if ! (cd "$TREE_PATH" && bash "$REPO_SCRIPTS/worktree_identity.sh" >/dev/null); then
    die "could not write the identity manifest in $TREE_PATH"
fi

echo "worktree_bootstrap: $TREE_NAME"
echo "  .envrc             $envrc_state"
echo "  CARGO_TARGET_DIR   $TARGET"
echo "  .worktree-identity branch '$BRANCH'"
echo "  next: ( cd $TREE_PATH && direnv allow ) — the guards read the file, direnv only caches it"
exit 0
