#!/usr/bin/env bash
#
# Decide whether release-plz's `release` job succeeded — by verifying the tag.
#
# WHY NOT THE EXIT CODE
#   The duplicate-tag 422 (webfang#1341) makes `release-plz release` exit 1 AFTER
#   it has already created the correct tag, inside the SAME run. Measured on
#   v2.1.1: the tag is authored by `github-actions[bot]` at 18:04:23, inside the
#   run window 18:03:58-18:04:43, while the job failed on
#   `422 Reference already exists`.
#
# WHY THE TAG IS A COMPLETE SUCCESS CRITERION HERE
#   release-plz.toml sets git_only = true, publish = false and
#   git_release_enable = false, so the only side effect of `release-plz release`
#   is the git tag. Verifying that tag therefore decides the whole job.
#
# WHY THIS IS NOT THE `continue-on-error` ANTI-PATTERN (webfang#1476)
#   There, the job reported success with NOTHING re-evaluating the failure — the
#   signal was removed and the green kept. Here the failure is re-evaluated by
#   this script, which fails the job on anything that is not a verified correct
#   tag. Green means a verified tag, never a suppressed error.
#
# Input:  RELEASE_OUTCOME  mirrors `steps.release.outcome` (success|failure|...).
# Exit:   0 when the release is verifiably fine, 1 otherwise.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAGS_SCRIPT="$REPO_ROOT/scripts/release-plz-tags.sh"

# `steps.release.outcome` is the RAW result, before `continue-on-error` rewrites
# it — which is exactly what we need, since the whole point is to re-evaluate it.
OUTCOME="${RELEASE_OUTCOME:-unknown}"

# The tag this run was supposed to create: `v<workspace version>`. Measured need
# (#3275 round 4): with only "one trusted tag at HEAD" as the predicate, ANY
# non-zero release-plz exit was reported as the duplicate-tag 422. A real
# failure that happens to have a trusted tag at HEAD — a retried job, a token
# that dies after the tag, a wrong expected version — produced the same green
# line. Comparing the tag against the manifest version is the strongest
# evidence available inside the step: the release-plz log is not exposed to it,
# so "the error text said 422" cannot be asserted here and is NOT claimed.
# The tag SET this tree expects, one per line. Not "one trusted tag": a release
# can leave more than one, and accepting any single trusted tag is what turned a
# real failure into a green claim (round 4). The set is derived from the same two
# files release-plz reads:
#   * every released package with the shared name contributes `v<version>`;
#   * a package with its own `git_tag_name` contributes THAT name, and only when
#     it is actually released (`release = false` packages never tag — measured:
#     `git tag --points-at 201ed11a` = `v11.0.0` only, `d4124fba` = `v10.0.0`
#     only, with webfang_benchmark / webfang_test_utils /
#     webfang_sandbox_wrapper all at `release = false`).
EXPECTED_TAGS=""
if [[ -f "$REPO_ROOT/Cargo.toml" ]]; then
  VERSION="$(sed -n 's/^version *= *"\([^"]*\)"/\1/p' "$REPO_ROOT/Cargo.toml" | head -1)"
  if [[ -n "$VERSION" ]]; then
    EXPECTED_TAGS="v$VERSION"
    if [[ -f "$REPO_ROOT/release-plz.toml" ]]; then
      EXTRA="$(awk '
        /^\[\[package\]\]/ { name=""; rel="true"; tmpl=""; in_pkg=1; next }
        /^\[|^\[\[/ { in_pkg=0 }
        in_pkg && /^name *=/ { n=$0; sub(/^name *= */, "", n); gsub(/"/, "", n); name=n }
        in_pkg && /^release *=/ { r=$0; sub(/^release *= */, "", r); gsub(/"/, "", r); rel=r }
        in_pkg && /^git_tag_name *=/ { t=$0; sub(/^git_tag_name *= */, "", t); gsub(/"/, "", t); tmpl=t }
        in_pkg && /^$/ { }
        in_pkg && tmpl != "" && name != "" && rel != "false" { print tmpl; tmpl="" }
      ' "$REPO_ROOT/release-plz.toml" | sed "s/{{ *version *}}/$VERSION/g")"
      [[ -n "$EXTRA" ]] && EXPECTED_TAGS="$EXPECTED_TAGS
$EXTRA"
      EXPECTED_TAGS="$(printf '%s\n' "$EXPECTED_TAGS" | grep -v '^$' | sort -u)"
    fi
  fi
fi

# Refresh tags BEFORE trusting `git tag --points-at HEAD`.
#
# WHY (webfang#1535): release-plz creates the annotated tag via the GitHub API
# (POST /git/refs) AFTER actions/checkout already ran with `fetch-tags: true`,
# and release-plz.yml has no `git fetch` between `Run release-plz` and
# `Verify the release tag`. The local clone is therefore STALE at verification
# time: `git tag --points-at HEAD` sees an empty list, and under
# RELEASE_OUTCOME=failure this script hard-failed ("no trusted releasable tag
# exists at HEAD") even when the remote tag it had to verify was correct.
# Measured on run 35842521329: verify failed on that stale clone while the
# dispatch job still worked — it does a FRESH checkout, so it fetched the tag.
#
# The fetch lives HERE, not in the workflow, so every caller gets a clone that
# can see tags created after checkout. A failed fetch must NOT become a green
# verdict: below, "no trusted tag + failed fetch" fails closed (an empty list
# from an unrefreshable clone is indistinguishable from staleness), while a
# trusted tag that IS visible — fetched now or already local — takes the
# existing success path unchanged.
fetch_rc=0
git fetch origin --tags --force || fetch_rc=$?
if [[ "$fetch_rc" -ne 0 ]]; then
  echo "::warning::git fetch origin --tags failed (exit $fetch_rc) - tags created after checkout may be invisible; the outcome below will fail closed unless a trusted tag is already visible." >&2
fi

# Capture the producer's exit status instead of letting `mapfile` discard it. With a
# broken trust predicate the list comes back EMPTY, and an empty list under
# OUTCOME=success is exactly the "nothing to release" branch below - so a dead filter
# would report green. That is the webfang#1476 shape (failure signal removed, green
# kept), and it is why this script exists at all.
rc=0
trusted_list="$(bash "$TAGS_SCRIPT")" || rc=$?
if [[ "$rc" -ne 0 ]]; then
  echo "::error::the trust predicate could not run (exit $rc) - refusing to decide the release outcome from an unreadable filter." >&2
  exit 1
fi
if [[ -n "$trusted_list" ]]; then
  mapfile -t trusted <<<"$trusted_list"
else
  trusted=()
fi

case "${#trusted[@]}" in
  1)
    echo "Verified: ${trusted[0]} is a release-plz tag at HEAD."
    if [[ "$OUTCOME" != "success" ]]; then
      # Only the exact expected SET can be explained by the duplicate-tag 422.
      if [[ -z "$EXPECTED_TAGS" ]]; then
        echo "::error::release-plz failed (outcome=$OUTCOME) and the expected tag set could not be derived from Cargo.toml, so '${trusted[0]}' cannot be shown to be the tag this run was creating. Refusing to report the duplicate-tag 422 on an unverified expectation." >&2
        exit 1
      fi
      if [[ "$(printf '%s\n' "${trusted[@]}" | sort -u)" != "$EXPECTED_TAGS" ]]; then
        echo "::error::release-plz failed (outcome=$OUTCOME) and HEAD carries [$(printf '%s ' "${trusted[@]}")] while this tree expects [$(printf '%s ' $EXPECTED_TAGS)] — that is not the duplicate-tag 422 (webfang#1341), it is a real failure with the wrong tag set in the way." >&2
        exit 1
      fi
      echo "release-plz exited non-zero (outcome=$OUTCOME) with exactly the expected tag set [$(printf '%s ' "${trusted[@]}")] at HEAD: consistent with the duplicate-tag 422 (webfang#1341). The tags it left behind are the intended ones, so this run succeeded."
    fi
    exit 0
    ;;
  0)
    if [[ "$OUTCOME" != "success" ]]; then
      echo "::error::release-plz failed (outcome=$OUTCOME) AND no trusted releasable tag exists at HEAD - a real failure, not the duplicate-tag 422. See the release-plz log above." >&2
      exit 1
    fi
    # release-plz succeeded with no trusted tag at HEAD. Before calling this a
    # no-op, the empty list must be TRUSTWORTHY — and it only is if the tag
    # refresh above succeeded. A failed fetch leaves the clone exactly as stale
    # as the defect this guard now covers (API-created tag never fetched, run
    # 35842521329), so "no tag + broken fetch" cannot be told apart from "the
    # tag exists remotely but we cannot see it". Fail closed; a green
    # "nothing to release" must never be built on an unverifiable empty list.
    if [[ "$fetch_rc" -ne 0 ]]; then
      echo "::error::git fetch origin --tags failed (exit $fetch_rc) and no trusted releasable tag exists at HEAD - refusing to report 'nothing to release' from a clone whose tag list could not be refreshed (webfang#1535, run 35842521329)." >&2
      exit 1
    fi
    # release-plz succeeded. Before calling this a no-op, check whether a v* tag
    # landed that the fingerprint does NOT recognise: that means the tag format
    # moved and the dispatcher would refuse to hand it over too. Failing here is
    # the difference between a loud breakage and a silent tag-without-binaries
    # — the exact shape that lost v2.1.1.
    rc=0
    unrecognised_list="$(bash "$TAGS_SCRIPT" --any)" || rc=$?
    if [[ "$rc" -ne 0 ]]; then
      echo "::error::the diagnostic tag listing failed (exit $rc) - cannot tell 'no tag landed' from 'the filter is dead', so this cannot be called a no-op." >&2
      exit 1
    fi
    if [[ -n "$unrecognised_list" ]]; then
      mapfile -t unrecognised <<<"$unrecognised_list"
    else
      unrecognised=()
    fi
    if [[ "${#unrecognised[@]}" -gt 0 ]]; then
      echo "::error::${unrecognised[*]} points at HEAD but does not match the release-plz fingerprint (annotated + automation tagger + 'chore: Release package ...'). Either release-plz changed its tag format - update scripts/release-plz-tags.sh - or a human tag landed here. This tag would ship with no binaries." >&2
      exit 1
    fi
    echo "No releasable tag at HEAD and release-plz succeeded: this push carried no version bump. Nothing to release."
    exit 0
    ;;
  *)
    # More than one trusted tag. Legitimate when the expected SET has more than
    # one member (a future released package with its own `git_tag_name`); a
    # mismatch is a real failure, not "refusing to pick one".
    if [[ -n "$EXPECTED_TAGS" ]] \
      && [[ "$(printf '%s\n' "${trusted[@]}" | sort -u)" == "$EXPECTED_TAGS" ]]; then
      echo "Verified: the expected tag set [$(printf '%s ' "${trusted[@]}")] is at HEAD."
      if [[ "$OUTCOME" != "success" ]]; then
        echo "release-plz exited non-zero (outcome=$OUTCOME) with exactly the expected tag set [$(printf '%s ' "${trusted[@]}")] at HEAD: consistent with the duplicate-tag 422 (webfang#1341). The tags it left behind are the intended ones, so this run succeeded."
      fi
      exit 0
    fi
    echo "::error::release-plz tags at HEAD [$(printf '%s ' "${trusted[@]}")] are not the set this tree expects [$(printf '%s ' $EXPECTED_TAGS)] - refusing to pick a subset." >&2
    exit 1
    ;;
esac
