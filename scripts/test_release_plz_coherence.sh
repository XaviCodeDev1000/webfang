#!/usr/bin/env bash
# Harness for scripts/check_release_plz_coherence.py (#3225 sibling: #3222).
# Cases: a coherent workspace passes, an incoherent one fails closed, git_only off is a pass.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$ROOT/scripts/check_release_plz_coherence.py"
ok=0
fail=0

fixture() {  # $1 = dir, $2 = extra [[package]] body, $3 = git_only, $4 = was beta in the tag?
  local d="$1" extra="$2" git_only="$3" in_tag="$4"
  mkdir -p "$d/crates/alpha"
  printf '[workspace]\ngit_only = %s\ngit_tag_name = "v{{ version }}"\n%b' "$git_only" "$extra" >"$d/release-plz.toml"
  printf '[workspace]\nmembers = ["crates/alpha", "crates/beta"]\n' >"$d/Cargo.toml"
  printf '[package]\nname = "alpha"\nversion = "1.0.0"\n' >"$d/crates/alpha/Cargo.toml"
  git -C "$d" init -q
  if [ "$in_tag" = "yes" ]; then
    mkdir -p "$d/crates/beta"
    printf '[package]\nname = "beta"\nversion = "1.0.0"\n' >"$d/crates/beta/Cargo.toml"
  fi
  git -C "$d" -c user.email=t@t -c user.name=t add -A >/dev/null
  git -C "$d" -c user.email=t@t -c user.name=t commit -qm base
  git -C "$d" -c tag.gpgSign=false tag v1.0.0
  if [ "$in_tag" = "no" ]; then
    mkdir -p "$d/crates/beta"
    printf '[package]\nname = "beta"\nversion = "1.0.0"\n' >"$d/crates/beta/Cargo.toml"
    git -C "$d" -c user.email=t@t -c user.name=t add -A >/dev/null
    git -C "$d" -c user.email=t@t -c user.name=t commit -qm add-beta
  fi
}

run_case() {  # $1 = label, $2 = expected rc, $3 = dir [, $4 = extra script arg] [, $5 = expect NOTE] [, $6 = required output substring]
  local label="$1" want="$2" dir="$3" extra="${4:-}" want_note="${5:-}" want_msg="${6:-}" out rc
  if [ -n "$extra" ]; then
    out="$(python3 "$SCRIPT" "$extra" "$dir" 2>&1)"
  else
    out="$(python3 "$SCRIPT" "$dir" 2>&1)"
  fi
  rc=$?
  if [ "$rc" = "$want" ] && { [ "$want_note" != "note" ] || printf '%s\n' "$out" | grep -q 'NOTE:'; } && { [ -z "$want_msg" ] || printf '%s\n' "$out" | grep -qF "$want_msg"; }; then
    echo "  ok   $label (rc=$rc)"
    ok=$((ok + 1))
  else
    echo "  FAIL $label: expected rc=$want, got rc=$rc"
    while IFS= read -r line; do printf '       %s\n' "$line"; done <<<"$out"
    fail=$((fail + 1))
  fi
}

fixture_publish() {  # $1 = dir, $2 = publish=false on alpha?, $3 = exclusion block
  local d="$1" publish="$2" extra="$3"
  mkdir -p "$d/crates/alpha"
  printf '[workspace]\ngit_only = true\ngit_tag_name = "v{{ version }}"\n%b' "$extra" >"$d/release-plz.toml"
  printf '[workspace]\nmembers = ["crates/alpha"]\n' >"$d/Cargo.toml"
  if [ "$publish" = "yes" ]; then
    printf '[package]\nname = "alpha"\nversion = "1.0.0"\npublish = false\n' >"$d/crates/alpha/Cargo.toml"
  else
    printf '[package]\nname = "alpha"\nversion = "1.0.0"\n' >"$d/crates/alpha/Cargo.toml"
  fi
  git -C "$d" init -q
  git -C "$d" -c user.email=t@t -c user.name=t add -A >/dev/null
  git -C "$d" -c user.email=t@t -c user.name=t commit -qm base
  git -C "$d" -c tag.gpgSign=false tag v1.0.0
}

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT

fixture "$T/coherent" "" "true" "yes"
run_case "a member present in the last tag is coherent" 0 "$T/coherent"

fixture "$T/incoherent" '[[package]]\nname = "beta"\nrelease = false\n' "true" "no"
run_case "a member absent from the last tag with the shared template fails closed" 1 "$T/incoherent"

fixture "$T/own-tag" '[[package]]\nname = "beta"\nrelease = false\ngit_tag_name = "beta-v{{ version }}"\n' "true" "no"
run_case "a per-package git_tag_name makes the lookup harmless" 0 "$T/own-tag"

fixture "$T/off" "" "false" "no"
run_case "git_only off never reaches the tag lookup" 0 "$T/off"

fixture_publish "$T/publish-excluded" "yes" '\n[[package]]\nname = "alpha"\nrelease = false\n'
run_case "a publish = false crate with release = false is coherent" 0 "$T/publish-excluded"

fixture_publish "$T/publish-dies" "yes" ''
run_case "a publish = false crate without release = false fails closed" 1 "$T/publish-dies"

fixture_publish "$T/publishable" "no" ''
run_case "a publishable crate needs no exclusion" 0 "$T/publishable"

# --- #3287: a per-package tag on a tree WITHOUT the crate -------------------
# The guard used to skip every package with its own git_tag_name ("the lookup
# finds nothing") — true only while NO such tag exists. Once a
# `beta-v0.1.0` tag sits on a commit that predates the crate (the measured
# reproducer: wrapper tag on the parent of the commit that adds it),
# release-plz resolves THAT tag, checks out its tree, and dies with
# `cannot find package "beta" in workspace`. The guard must fail first.
fixture_pkg_tag() { # $1 = dir, $2 = tag placed pre|post crate
  local d="$1" when="$2"
  mkdir -p "$d/crates/alpha"
  printf '[workspace]\ngit_only = true\ngit_tag_name = "v{{ version }}"\n[[package]]\nname = "beta"\nrelease = false\ngit_tag_name = "beta-v{{ version }}"\n' >"$d/release-plz.toml"
  printf '[workspace]\nmembers = ["crates/alpha", "crates/beta"]\n' >"$d/Cargo.toml"
  printf '[package]\nname = "alpha"\nversion = "1.0.0"\n' >"$d/crates/alpha/Cargo.toml"
  git -C "$d" init -q
  git -C "$d" -c user.email=t@t -c user.name=t add -A >/dev/null
  git -C "$d" -c user.email=t@t -c user.name=t commit -qm base
  git -C "$d" -c tag.gpgSign=false tag v1.0.0
  if [ "$when" = "pre" ]; then
    git -C "$d" -c user.email=t@t -c user.name=t -c tag.gpgSign=false tag -a beta-v0.1.0 -m probe
  fi
  mkdir -p "$d/crates/beta"
  printf '[package]\nname = "beta"\nversion = "0.1.0"\n' >"$d/crates/beta/Cargo.toml"
  git -C "$d" -c user.email=t@t -c user.name=t add -A >/dev/null
  git -C "$d" -c user.email=t@t -c user.name=t commit -qm add-beta
  if [ "$when" = "post" ]; then
    git -C "$d" -c user.email=t@t -c user.name=t -c tag.gpgSign=false tag -a beta-v0.1.0 -m probe
  fi
}

fixture_pkg_tag "$T/pkg-pre" pre
run_case "a per-package tag on a tree without the crate fails closed (#3287)" 1 "$T/pkg-pre"

fixture_pkg_tag "$T/pkg-post" post
run_case "a per-package tag on a tree with the crate passes (#3287 control)" 0 "$T/pkg-post"

# --- #3287: the resolved tag is chosen by HIGHEST version, not ancestry -----
# A stray annotated v99.0.0 on a commit that is NOT an ancestor of HEAD made
# release-plz report every package "already up to date" and propose no bump
# (rc=0, silent freeze). The guard resolves the same highest tag and must
# fail when it is not an ancestor of HEAD — `git describe` (reachable-only)
# never even sees it.
fixture_stray() { # $1 = dir
  local d="$1" foreign tree
  mkdir -p "$d/crates/alpha"
  printf '[workspace]\ngit_only = true\ngit_tag_name = "v{{ version }}"\n' >"$d/release-plz.toml"
  printf '[workspace]\nmembers = ["crates/alpha"]\n' >"$d/Cargo.toml"
  printf '[package]\nname = "alpha"\nversion = "1.0.0"\n' >"$d/crates/alpha/Cargo.toml"
  git -C "$d" init -q
  git -C "$d" -c user.email=t@t -c user.name=t add -A >/dev/null
  git -C "$d" -c user.email=t@t -c user.name=t commit -qm base
  git -C "$d" -c tag.gpgSign=false tag v1.0.0
  printf 'foreign\n' >"$d/foreign.txt"
  git -C "$d" add foreign.txt >/dev/null
  tree="$(git -C "$d" write-tree)"
  foreign="$(git -C "$d" -c user.email=t@t -c user.name=t commit-tree "$tree" -m foreign)"
  git -C "$d" -c user.email=t@t -c user.name=t -c tag.gpgSign=false tag -a v99.0.0 -m stray "$foreign"
}

fixture_stray "$T/stray-v99"
run_case "a highest shared tag that is not an ancestor of HEAD fails closed (#3287)" 1 "$T/stray-v99"

# --- relaxed ancestry: only for PRs targeting release/support lines ----------
# A base cut before the highest tag legitimately lacks that tag in its
# ancestry, so the relaxed mode skips only the ancestry half (with a NOTE);
# the strict mode on the same stray tree still fails closed, and a tag that
# predates the crate still fails on the member-manifest half even relaxed.
fixture_stray "$T/stray-relaxed"
run_case "a non-ancestor highest tag passes relaxed with a NOTE" 0 "$T/stray-relaxed" --allow-non-ancestor-tag note
run_case "a non-ancestor highest tag still fails strictly" 1 "$T/stray-relaxed"
fixture_pkg_tag "$T/pkg-pre-relaxed" pre
run_case "a tag predating the crate still fails relaxed (manifest half)" 1 "$T/pkg-pre-relaxed" --allow-non-ancestor-tag "" "points at a tree without crates/beta/Cargo.toml"

# The relaxed mode must not become a fail-open: a highest tag that is neither
# an ancestor of HEAD nor carrying the member still fails on the manifest
# half, and both the ancestry NOTE and the manifest error must be reported.
fixture_pkg_tag "$T/pkg-foreign" pre
(
  cd "$T/pkg-foreign" || exit 1
  ftree="$(git rev-parse 'beta-v0.1.0^{tree}')"
  fparent="$(git rev-parse 'beta-v0.1.0^0')"
  foreign="$(git -c user.email=t@t -c user.name=t commit-tree "$ftree" -p "$fparent" -m foreign)"
  git -c user.email=t@t -c user.name=t -c tag.gpgSign=false tag -a -f beta-v99.0.0 -m stray "$foreign"
)
run_case "a non-ancestor tag without the crate still fails relaxed (ancestry NOTE + manifest)" 1 "$T/pkg-foreign" --allow-non-ancestor-tag note "points at a tree without crates/beta/Cargo.toml"

# A resolved tag that does not point at a commit makes the ancestry question
# unanswerable (merge-base exits neither 0 nor 1): that must fail closed even
# in relaxed mode, where only a proven non-ancestor is skipped.
fixture_stray "$T/blob-tag"
(
  cd "$T/blob-tag" || exit 1
  printf 'blobby\n' > blob.txt
  blob="$(git hash-object -w blob.txt)"
  rm blob.txt
  git -c user.email=t@t -c user.name=t -c tag.gpgSign=false tag -f v99.0.0 "$blob" >/dev/null 2>&1
)
run_case "a tag pointing at a non-commit fails closed even relaxed" 1 "$T/blob-tag" --allow-non-ancestor-tag "" "cannot prove"

echo "release-plz coherence harness: $ok ok, $fail fail"
[ "$fail" -eq 0 ]
