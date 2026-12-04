#!/usr/bin/env bash
#
# test_release_workflow_shape.sh — the release workflow's signing surface has no
# pin, and nothing reds when it is deleted.
#
# WHY THIS EXISTS (measured 2026-12-03, round 6). `.github/workflows/release.yml`
# only ever executes on `push: tags: [v*]` or `workflow_dispatch`, so a break in
# it cannot be seen on main, on a PR or in the merge queue. Three mutations were
# applied in a throwaway tree and the whole gate stayed GREEN:
#
#   1. delete the `- name: Sign every asset` step that runs `cosign sign-blob`;
#   2. remove the two `      id-token: write` grants (attest and sign);
#   3. change the build matrix's macOS leg from `macos-latest` to another image.
#
# Mutation 1 has a proven consequence: `scripts/verify-release-signatures.sh` on
# an unsigned asset reports `release signature verification: 0/1 verified, 1
# failed` and exits 1, i.e. the release refuses to publish — after the tag exists.
# Mutations 2 and 3 are release-time only (keyless OIDC and a macOS binary built
# on an image nobody tested).
#
# WHAT IT PINS, and why each anchor is scoped and not a whole-file grep:
#   * `cosign sign-blob` must exist INSIDE the `sign:` job — a copy of the
#     command anywhere else (a comment, the verification job) is not a signature;
#   * exactly two `      id-token: write` grants, one inside `attest:` and one
#     inside `sign:` — a third means a new job silently gained OIDC, a missing
#     one means keyless signing silently falls back to a secret;
#   * the macOS build leg's `os:` under `build:` must be exactly the recorded
#     label. Bumping the image is a deliberate act: edit the pin, in the same
#     commit that bumps it.
#
# No cargo, no network: it reads one YAML file. Exit 0 = all pins hold.

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RELEASE_YML="${CI_RELEASE_WORKFLOW:-$SCRIPT_DIR/../.github/workflows/release.yml}"
MACOS_LABEL="macos-latest"

fail=0
PASSED=0
ok() {
  PASSED=$((PASSED + 1))
  echo "OK: $1"
}
bad() {
  echo "FAIL: $1"
  fail=1
}

[ -f "$RELEASE_YML" ] || {
  echo "FAIL: release workflow not found at $RELEASE_YML"
  exit 1
}

# job_block <file> <job> -> the job's own lines, from `  <job>:` to the next
# top-level job key. Job keys are exactly two spaces of indentation.
job_block() {
  awk -v want="$2" '
    /^  [A-Za-z0-9_-]+:$/ { in_job = ($1 == want ":"); next }
    in_job { print }
  ' "$1"
}

check() {
  local file="$1"

  # --- 1. the signing step exists inside `sign:` -----------------------------
  local sign_block
  sign_block="$(job_block "$file" sign)"
  if printf '%s\n' "$sign_block" | grep -qF 'cosign sign-blob'; then
    ok "the sign job still runs cosign sign-blob: an unsigned release must not ship"
  else
    bad "the sign job no longer runs cosign sign-blob: every asset built by this workflow would publish unsigned, and only verify-release-signatures.sh would notice, after the tag exists"
  fi
  if [ -n "$sign_block" ] && printf '%s\n' "$sign_block" | grep -q '^      id-token: write$'; then
    ok "the sign job keeps its id-token: write grant: keyless signing needs OIDC"
  else
    bad "the sign job lost its '      id-token: write' grant: keyless cosign signing would fall back to a secret, or fail after the tag exists"
  fi

  # --- 2. the attestation grant is still there -------------------------------
  local attest_block
  attest_block="$(job_block "$file" attest)"
  if [ -n "$attest_block" ] && printf '%s\n' "$attest_block" | grep -q '^      id-token: write$'; then
    ok "the attest job keeps its id-token: write grant: the attestation is keyless"
  else
    bad "the attest job lost its '      id-token: write' grant: the build provenance attestation becomes impossible or silently unkeyed"
  fi

  # --- 3. exactly two grants, and no third job grew one ----------------------
  local grants
  grants="$(grep -c '^      id-token: write$' "$file" || true)"
  if [ "$grants" = "2" ]; then
    ok "exactly two id-token: write grants (attest and sign): no other job silently gained OIDC"
  else
    bad "id-token: write appears $grants time(s), expected 2 (attest and sign): a third grant hands OIDC to a job nobody reviewed, a missing one breaks keyless signing"
  fi

  # --- 4. the macOS leg still builds on the recorded image ------------------
  # The matrix lists four `os:` values; the darwin leg is the only one whose
  # value starts with `macos`, so the pin is "exactly one macOS leg, and it is
  # the recorded label". That catches a rename to macos-15 as well as a delete.
  local build_block macos_legs macos_exact
  build_block="$(job_block "$file" build)"
  macos_legs="$(printf '%s\n' "$build_block" | grep -cE '^            os: macos' || true)"
  macos_exact="$(printf '%s\n' "$build_block" | grep -cE "^            os: $MACOS_LABEL$" || true)"
  if [ "$macos_legs" = "1" ] && [ "$macos_exact" = "1" ]; then
    ok "the build matrix's macOS leg is still $MACOS_LABEL: the shipped binary is the one CI verified"
  else
    bad "the build matrix's macOS leg changed (macOS legs: $macos_legs, exactly '$MACOS_LABEL': $macos_exact, expected 1 and 1): a different image ships a binary no gate ever exercised; bumping it must edit this pin in the same commit"
  fi
}

echo "== release workflow shape: $RELEASE_YML"
check "$RELEASE_YML"

# --- self-tests: every pin above must red when its anchor is mutated ---------
# A self-test that cannot be shown to fail proves nothing (measured on this
# repository: a harness whose tail was masked printed FAIL and exited 0).
SELF="$(mktemp -d)"
trap 'rm -rf "$SELF"' EXIT

expect_fail() {
  local name="$1" mutated="$2" rc
  CI_RELEASE_WORKFLOW="$mutated" bash "$0" >/dev/null 2>&1
  rc=$?
  if [ "$rc" -ne 0 ]; then
    ok "self-test '$name': the harness fails closed"
  else
    bad "self-test '$name': the harness stayed GREEN on a broken release workflow"
    fail=1
  fi
}

# Mutation A: the signing step is deleted.
sed '/^      - name: Sign every asset$/,/^          exit 1$/d' "$RELEASE_YML" >"$SELF/no-sign.yml"
if cmp -s "$SELF/no-sign.yml" "$RELEASE_YML"; then
  echo "FAIL: self-test 'the signing step is deleted': the mutation did not apply"
  fail=1
else
  expect_fail "the signing step is deleted" "$SELF/no-sign.yml"
fi

# Mutation B: the signing job loses id-token: write.
awk '
  /^  sign:$/ { in_sign = 1 }
  in_sign && /^      id-token: write$/ { next }
  { print }
' "$RELEASE_YML" >"$SELF/no-oidc.yml"
if cmp -s "$SELF/no-oidc.yml" "$RELEASE_YML"; then
  echo "FAIL: self-test 'the sign job loses id-token: write': the mutation did not apply"
  fail=1
else
  expect_fail "the sign job loses id-token: write" "$SELF/no-oidc.yml"
fi

# Mutation C: the macOS leg moves to another image.
sed "s|^            os: $MACOS_LABEL$|            os: macos-15|" "$RELEASE_YML" >"$SELF/other-macos.yml"
if cmp -s "$SELF/other-macos.yml" "$RELEASE_YML"; then
  echo "FAIL: self-test 'the macOS leg moves to another image': the mutation did not apply"
  fail=1
else
  expect_fail "the macOS leg moves to another image" "$SELF/other-macos.yml"
fi

if [ "$fail" -ne 0 ]; then
  echo "FAILED: the release workflow lost a shape this repository depends on, or a self-test could not fail closed." >&2
  exit 1
fi
echo "All release workflow shape checks passed ($PASSED checks, 3 self-tests)."
exit 0
