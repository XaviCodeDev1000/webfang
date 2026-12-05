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

run_case() {  # $1 = label, $2 = expected rc, $3 = dir
  local label="$1" want="$2" dir="$3" out rc
  out="$(python3 "$SCRIPT" "$dir" 2>&1)"
  rc=$?
  if [ "$rc" = "$want" ]; then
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

echo "release-plz coherence harness: $ok ok, $fail fail"
[ "$fail" -eq 0 ]
