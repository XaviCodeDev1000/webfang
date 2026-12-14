#!/usr/bin/env bash
set -uo pipefail
# test_seed_publish_atomicity.sh — the seed must be atomic from the CONSUMER's
# point of view: resolving seeds/<key> yields either nothing or a complete,
# self-describing, immutable seed. Never a partial one.
#
# These are the three properties that were FALSE before the publish transaction
# was reordered. They are tested against the real publish function through
# --test-transaction, not against a reimplementation of it, and without a
# reference build — the transaction is what is under test, not the compiler.
#
# Manual: ~2 s. Not in CI, alongside scripts/test_seed_contamination.sh.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(git -C "$SCRIPT_DIR" rev-parse --show-toplevel)"
PUBLISH="$SCRIPT_DIR/seed_publish.sh"
KEYSH="$SCRIPT_DIR/seed_compat_key.sh"

export SEED_REPO_ROOT="$REPO_ROOT"
# The key is obtained through the SAME recipe production uses, never by calling
# seed_compat_key.sh directly with a hand-built argument list. A test that
# assembles the key's inputs itself is a second opinion about what the key means,
# and a second opinion is what drifted in the first place.
# shellcheck source=scripts/seed_recipe.sh
. "$SCRIPT_DIR/seed_recipe.sh"
seed_recipe_parse "$REPO_ROOT" --features ''
seed_recipe_compute_key "$REPO_ROOT"
mapfile -t KEY_ARGS < <(seed_recipe_key_args)
KEY="$SEED_RECIPE_KEY"
export CARGO_INCREMENTAL=0
unset RUSTC_WRAPPER RUSTUP_TOOLCHAIN

# Stage on the SAME filesystem production uses, never on mktemp's tmpfs.
# This is not tidiness: renaming a directory whose mode is a-w to a new name
# fails with EACCES on the real cache filesystem and succeeds on tmpfs. A test
# sandboxed on tmpfs therefore cannot observe the failure mode that actually
# broke a real publish — it would have gone green while production was broken.
SANDBOX="${SEED_ROOT:-$HOME/.cache/cargo-target/seeds}/.test-atomicity.$$"
SEEDS="$SANDBOX"
trap 'chmod -R u+w "$SANDBOX" 2>/dev/null; rm -rf "$SANDBOX" 2>/dev/null' EXIT
DEST="$SEEDS/$KEY"

PASS=0; FAIL=0
STAGE_N=0
ok()   { PASS=$((PASS+1)); printf '  ok   %s\n' "$1"; }
bad()  { FAIL=$((FAIL+1)); printf '  FAIL %s\n' "$1"; }
check(){ if [ "$2" = "$3" ]; then ok "$1"; else bad "$1 (expected '$3', got '$2')"; fi; }

# count_entries <dir> <prefix> — how many entries of <dir> have a name starting
# with <prefix>, counted the way a glob sees them. This replaces the
# `ls -A <dir> | grep [-c] '^...'` idiom (shellcheck SC2010) with the same set:
# `for entry in "$dir/$prefix"*` matches every name the prefix covers, a bash
# glob never matches a leading dot (so an EMPTY prefix is exactly the "not a
# dotfile" set), and the literal pattern bash leaves behind when nothing
# matches is rejected by `-e`/`-L`, so no nullglob state has to be touched.
count_entries() {
  local dir="$1" prefix="$2" n=0 entry
  for entry in "$dir/$prefix"*; do
    if [ -e "$entry" ] || [ -L "$entry" ]; then n=$((n + 1)); fi
  done
  printf '%s' "$n"
}

# A staging tree shaped enough for the transaction: the transaction only writes
# a manifest, chmods, and renames. Each call gets its OWN directory — a published
# seed is left read-only, so reusing one path fails with EACCES on the next call.
# Sets the global $S rather than echoing: called via $( ), a function runs in a
# subshell and its STAGE_N increment would be discarded, handing the next call
# the same path — which the previous publish has just made read-only.
#
# Staged INSIDE the seeds root, exactly as production does. This is not cosmetic:
# `mv` of a directory whose own mode is a-w to a new name in a DIFFERENT parent
# fails with EACCES (reproduced), while the same move within one parent works.
# The seed transaction only ever renames within SEEDS_ROOT, and the test has to
# exercise that topology rather than a convenient one.
mkstage() {
  STAGE_N=$((STAGE_N+1))
  S="$SEEDS/.staging-test.$STAGE_N"
  mkdir -p "$S/debug/.fingerprint/dep-foo"
  printf 'marker-%s\n' "$1" >"$S/debug/.fingerprint/dep-foo/marker.txt"
}

# Verify a published seed is genuinely usable, not merely present.
seed_is_valid() {
  bash "$KEYSH" "${KEY_ARGS[@]}" --verify "$1" >/dev/null 2>&1
}

echo "seed publish atomicity (key=$KEY)"

# --- 1. failure before the manifest is written ------------------------------
mkstage pre-manifest
bash "$PUBLISH" --seeds-root "$SEEDS" --test-transaction "$S" --fail-at before-manifest >/dev/null 2>&1
if [ -e "$DEST" ]; then bad "fail before manifest: seeds/<key> appeared"
else ok "fail before manifest: seeds/<key> never appeared"; fi
if [ "$(count_entries "$SEEDS" '')" -gt 0 ]; then bad "fail before manifest: something published"
else ok "fail before manifest: nothing published at all"; fi

# --- 2. failure after the manifest, before the rename ------------------------
mkstage pre-rename
bash "$PUBLISH" --seeds-root "$SEEDS" --test-transaction "$S" --fail-at before-rename >/dev/null 2>&1
if [ -e "$DEST" ]; then bad "fail before rename: seeds/<key> appeared"
else ok "fail before rename: seeds/<key> never appeared"; fi

# --- 3. a VALID seed survives a failed refresh (the D-1 property) -----------
# The old, good seed must still be there AND still verify after a --force
# refresh dies before the rename. Deleting the only valid seed before its
# successor is ready is exactly what the old ordering did.
mkstage replacement
bash "$PUBLISH" --seeds-root "$SEEDS" --test-transaction "$S" >/dev/null 2>&1
check "baseline: seed published" "$([ -d "$DEST" ] && echo yes || echo no)" "yes"
check "baseline: seed verifies" "$(seed_is_valid "$DEST" && echo yes || echo no)" "yes"
GOOD_INODE_CONTENT="$(cat "$DEST/debug/.fingerprint/dep-foo/marker.txt")"

mkstage doomed-refresh
bash "$PUBLISH" --seeds-root "$SEEDS" --force --test-transaction "$S" --fail-at before-rename >/dev/null 2>&1
check "failed refresh: old seed still present" "$([ -d "$DEST" ] && echo yes || echo no)" "yes"
check "failed refresh: old seed still valid" "$(seed_is_valid "$DEST" && echo yes || echo no)" "yes"
check "failed refresh: old content untouched" \
  "$(cat "$DEST/debug/.fingerprint/dep-foo/marker.txt" 2>/dev/null)" "$GOOD_INODE_CONTENT"

# --- 4. the published seed is complete the instant it becomes visible ---------
# Regression for the ordering bug: the manifest used to be written AFTER the
# rename, leaving a visible seed with no manifest inside it.
if [ -f "$DEST/manifest.toml" ]; then ok "published seed contains its manifest"
else bad "published seed missing manifest"; fi
check "published seed verifies" "$(seed_is_valid "$DEST" && echo yes || echo no)" "yes"
# The top directory is deliberately left WRITABLE: renaming a directory whose own
# mode is a-w fails with EACCES on the real cache filesystem, so the publish
# transaction restores write on the top and nowhere else. Asserting it read-only
# would be asserting a bug. The immutability claim lives in the CONTENTS.
if [ -w "$DEST" ]; then ok "published seed top level is writable (required for the rename)"
else bad "published seed top level is read-only — the rename could not have worked"; fi
if [ -w "$DEST/debug" ]; then bad "published seed CONTENTS are writable (immutability is only cosmetic)"
else ok "published seed contents are read-only"; fi

# --- 5. a successful --force refresh actually replaces ------------------------
mkstage good-refresh
bash "$PUBLISH" --seeds-root "$SEEDS" --force --test-transaction "$S" >/dev/null 2>&1
check "successful refresh: replaced" \
  "$(cat "$DEST/debug/.fingerprint/dep-foo/marker.txt" 2>/dev/null)" "marker-good-refresh"
check "successful refresh: still valid" "$(seed_is_valid "$DEST" && echo yes || echo no)" "yes"
check "no .retired left behind" "$(count_entries "$SEEDS" '.retired')" "0"

# --- 6. a crash between retire and publish leaves a RECOVERABLE key ---------
# Two renames cannot be made atomic with each other. If the process dies after
# the old seed is retired, the key is absent — safe (the consumer goes cold) but
# it must not be permanent. What makes recovery possible is the key being part
# of the retired name, so seed_recover.sh can attribute the orphan without
# guessing. Simulated here by performing the retire by hand, exactly as the
# transaction does, and leaving the publish undone.
mkstage x crash-donor
chmod -R a-w "$S"; chmod 555 "$S"
chmod -R u+w "$DEST" 2>/dev/null || true
mv "$DEST" "$SEEDS/.retired.$KEY.99999"
check "crash: key is absent" "$([ -d "$DEST" ] && echo yes || echo no)" "no"
check "crash: backup carries the key in its name" \
  "$([ -d "$SEEDS/.retired.$KEY.99999" ] && echo yes || echo no)" "yes"
OUT="$(bash "$SCRIPT_DIR/seed_recover.sh" --seeds-root "$SEEDS" 2>&1)"
check "crash: seed_recover restores the key" "$([ -d "$DEST" ] && echo yes || echo no)" "yes"
check "crash: restored seed still valid" "$(seed_is_valid "$DEST" && echo yes || echo no)" "yes"
check "crash: no backup left" "$(count_entries "$SEEDS" '.retired')" "0"
case "$OUT" in *restored=1*) ok "crash: recovery reported the restore" ;;
  *) bad "crash: recovery did not report the restore ($OUT)" ;; esac

# The restored seed must be the PUBLISHED seed, mode for mode. A published
# seed keeps its CONTENTS read-only and only its top writable (the rename
# needs the top, and a consumer widens the copy it clones out of it).
#
# The recovery used to `chmod -R u+w` the retired seed before renaming it
# back, so a restored seed was writable all the way down — a seed whose
# interior can be modified is not the published seed it claims to be. The
# atomicity test only checked that the restored seed still verified, and a
# seed verifies no matter what its mode is.
RESTORED_MODE="$(stat -c '%a' "$DEST/debug/.fingerprint/dep-foo/marker.txt" 2>/dev/null || echo missing)"
case "$RESTORED_MODE" in
  *2*|*3*|*6*|*7*) bad "crash: the restored seed's CONTENTS are writable (mode $RESTORED_MODE)" ;;
  *) ok "crash: the restored seed's CONTENTS are read-only (mode $RESTORED_MODE)" ;;
esac
RESTORED_TOP="$(stat -c '%a' "$DEST" 2>/dev/null || echo missing)"
case "$RESTORED_TOP" in
  6*|7*) ok "crash: the restored seed's top level is writable (mode $RESTORED_TOP)" ;;
  *) bad "crash: the restored seed's top level is read-only (mode $RESTORED_TOP)" ;;
esac

# A stale backup must be reported, never silently deleted: a seed at the same key
# means something was published after it, and deciding which to keep is not this
# script's call.
mkstage x stale-donor; chmod -R a-w "$S"; chmod 555 "$S"
mkdir -p "$SEEDS/.retired.$KEY.88888"; echo x >"$SEEDS/.retired.$KEY.88888/marker"
OUT="$(bash "$SCRIPT_DIR/seed_recover.sh" --seeds-root "$SEEDS" 2>&1)"
check "stale backup: kept" "$([ -d "$SEEDS/.retired.$KEY.88888" ] && echo yes || echo no)" "yes"
# Asserted on the summary counter, not on the word: "stale" legitimately appears
# in the per-item line, the summary and the closing note.
case "$OUT" in *"stale=1"*) ok "stale backup: reported in the summary" ;;
  *) bad "stale backup: not reported as stale=1 ($OUT)" ;; esac
rm -rf "$SEEDS/.retired.$KEY.88888" 2>/dev/null

# An orphaned staging tree is reported, never restored: a half-built reference is
# not a seed, and promoting it would be the exact failure mode this file exists to
# prevent.
mkdir -p "$SEEDS/.staging.orphan"
OUT="$(bash "$SCRIPT_DIR/seed_recover.sh" --seeds-root "$SEEDS" 2>&1)"
check "orphan staging: not restored" "$([ -d "$SEEDS/.staging.orphan" ] && echo yes || echo no)" "yes"
check "orphan staging: reported" "$(printf '%s' "$OUT" | grep -c 'orphaned staging' || true)" "1"

# --- 7. a NON-force publish never replaces a seed that appeared meanwhile ----
# The lane-start check can only see the seeds that existed when the run
# began. A seed published by somebody else DURING the build is invisible to
# it, and the transaction used to retire and replace it anyway: a non-force
# publish destroying a valid, immutable seed it never saw, under a verdict
# that said "published".
#
# The race is made deterministic instead of timed: the transaction verifies
# the staged manifest before the rename, and the verification hashes the
# lock, so a sha256sum that takes a second widens the window to a size no
# scheduling accident can close. The "other publisher" fires the moment the
# staged manifest exists — which is, by construction, after the lane-start
# check has already passed.
REAL_SHA256SUM="$(command -v sha256sum)"
mkdir -p "$SANDBOX/bin"
cat >"$SANDBOX/bin/sha256sum" <<STUB
#!/usr/bin/env bash
sleep 1
exec "$REAL_SHA256SUM" "\$@"
STUB
chmod +x "$SANDBOX/bin/sha256sum"

mkstage window-donor
SEEDS_WINDOW="$SANDBOX/seeds-window"
mkdir -p "$SEEDS_WINDOW"
DEST_WINDOW="$SEEDS_WINDOW/$KEY"
( while [ ! -f "$S/manifest.toml" ]; do sleep 0.05; done
  mkdir -p "$DEST_WINDOW"; echo concurrent >"$DEST_WINDOW/concurrent.txt" ) &
BG=$!
PATH="$SANDBOX/bin:$PATH" bash "$PUBLISH" --seeds-root "$SEEDS_WINDOW" \
  --test-transaction "$S" >"$SANDBOX/window.out" 2>&1
RC_WINDOW=$?
wait "$BG" 2>/dev/null
check "mid-window: the publish refuses (exit 2)" "$RC_WINDOW" "2"
check "mid-window: the concurrent seed survived" \
  "$([ -f "$DEST_WINDOW/concurrent.txt" ] && echo yes || echo no)" "yes"
check "mid-window: nothing was retired" \
  "$(count_entries "$SEEDS_WINDOW" '.retired')" "0"
check "mid-window: the concurrent seed was not overwritten by a manifest" \
  "$([ -f "$DEST_WINDOW/manifest.toml" ] && echo yes || echo no)" "no"

echo
echo "PASS=$PASS FAIL=$FAIL"
[ "$FAIL" -eq 0 ] || exit 1
echo "publish is atomic: seeds/<key> is never observable in a partial state"
