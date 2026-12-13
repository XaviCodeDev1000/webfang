#!/usr/bin/env bash
# Semantics harness for scripts/sweep_orphan_codedb_indexes.sh.
#
# Fixtures live in a mktemp tree: one orphan index (recorded path gone), one
# live index (recorded path exists) and one directory without project.txt.
# Pins the safety invariants: dry-run deletes nothing, --execute needs the
# owner token, a live path is never a candidate (even via --path), and a
# directory without project.txt is never touched.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SWEEP="$SCRIPT_DIR/sweep_orphan_codedb_indexes.sh"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

ROOT="$WORK/projects"
LIVE="$WORK/live-tree"
mkdir -p "$ROOT/orphan123" "$ROOT/live456" "$ROOT/notxt789" "$LIVE"
printf '/nonexistent/removed-worktree\n' > "$ROOT/orphan123/project.txt"
printf 'x%.0s' {1..4096} > "$ROOT/orphan123/payload.bin"
printf '%s\n' "$LIVE" > "$ROOT/live456/project.txt"
printf 'keep me\n' > "$ROOT/live456/payload.bin"
printf 'untouchable\n' > "$ROOT/notxt789/payload.bin"

PASSED=0
FAILED=0
pass() { PASSED=$((PASSED + 1)); printf '  ok   %s\n' "$1"; }
fail() { FAILED=$((FAILED + 1)); printf '  FAIL %s\n' "$1"; }

# 1. Dry-run: exactly the orphan is a candidate; nothing is deleted.
out="$("$SWEEP" --root "$ROOT")"
if grep -q $'^candidate\t.*orphan123\t' <<<"$out" \
    && grep -q 'candidates=1' <<<"$out" \
    && [[ -d "$ROOT/orphan123" && -d "$ROOT/live456" && -d "$ROOT/notxt789" ]]; then
    pass "dry-run lists only the orphan and deletes nothing"
else
    fail "dry-run lists only the orphan and deletes nothing"
fi

# 2. --execute without the owner token fails closed.
if "$SWEEP" --root "$ROOT" --execute >/dev/null 2>&1; then
    fail "--execute without SWEEP_CONFIRM_TOKEN is refused"
elif [[ -d "$ROOT/orphan123" ]]; then
    pass "--execute without SWEEP_CONFIRM_TOKEN is refused"
else
    fail "--execute without SWEEP_CONFIRM_TOKEN is refused"
fi

# 3. --path against a live tree never makes it a candidate.
out="$("$SWEEP" --root "$ROOT" --path "$LIVE")"
if grep -q 'candidates=0' <<<"$out" && grep -q 'skipped_live=1' <<<"$out"; then
    pass "--path <live> is skipped as live, not swept"
else
    fail "--path <live> is skipped as live, not swept"
fi

# 4. --execute with the token deletes only the orphan.
if SWEEP_CONFIRM_TOKEN=owner "$SWEEP" --root "$ROOT" --execute >/dev/null \
    && [[ ! -d "$ROOT/orphan123" && -d "$ROOT/live456" && -d "$ROOT/notxt789" ]]; then
    pass "execute with token deletes only the orphan"
else
    fail "execute with token deletes only the orphan"
fi

printf 'passed=%s failed=%s\n' "$PASSED" "$FAILED"
[[ "$FAILED" -eq 0 ]]
