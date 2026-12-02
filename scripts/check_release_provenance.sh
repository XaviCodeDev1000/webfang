#!/usr/bin/env bash
#
# Release provenance L1 gate — enforces TAG^{commit} == EXPECTED_SHA == COMMIT_VALIDATED == COMMIT_BUILT == COMMIT_PUBLISHED
#
# Subcommands: preflight, publish, ruleset
# All inputs arrive via environment variables so a test harness can drive them without GitHub.
#
# Exit 0 = proceed. Non-zero = block, and every block prints exactly one ::error:: line
# naming WHICH L1 clause failed and WHAT was observed.
#
# WHY THIS EXISTS
#   Today release.yml checks only that the tag *name* matches Cargo.toml (version
#   correctness). Nothing asserts WHICH COMMIT the tag points at, WHICH LINE that
#   commit belongs to, or that the published release is the validated commit.
#   Incidents that motivated this:
#     * v2.1.1 shipped a tag with no Release at all (#1484)
#     * #1478: tag-push suppression — GITHUB_TOKEN events don't trigger workflows
#     * #1484: silent dispatch failure — a dispatch that never happened produces no run
#   These scripts close that gap. Ancestry is SECONDARY defense, never the primary control.
set -euo pipefail

SUBCOMMAND="${1:-}"
[[ -n "$SUBCOMMAND" ]] || { echo "usage: $(basename "$0") {preflight|publish|ruleset}" >&2; exit 2; }

# Source the shared trust predicate for --tag mode.
# shellcheck source=scripts/release-tag-trust.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/release-tag-trust.sh"

# Resolve the repository root (for scripts that need it).
# PROV_REPO_ROOT allows a test harness to drive against a synthetic repo.
# Defaults to the derivation from BASH_SOURCE (current behaviour).
REPO_ROOT="${PROV_REPO_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"

case "$SUBCOMMAND" in
  preflight)
    # ========================================================================
    # L1.1 Identity — resolve EXPECTED_SHA per trigger, then prove the tag points at it.
    # Three trigger shapes, NOT equivalent:
    #   1. push                    -> EXPECTED_SHA = $PROV_EVENT_SHA (platform-attested)
    #   2. workflow_dispatch (default branch) -> EXPECTED_SHA = $PROV_EXPECTED_SHA (required)
    #   3. workflow_dispatch (pinned to tag)  -> EXPECTED_SHA = $PROV_EVENT_SHA + assert tag ref
    # ========================================================================

    PROV_EVENT_NAME="${PROV_EVENT_NAME:-}"
    PROV_EVENT_SHA="${PROV_EVENT_SHA:-}"
    PROV_REF="${PROV_REF:-}"
    PROV_REF_TYPE="${PROV_REF_TYPE:-}"
    PROV_TAG="${PROV_TAG:-}"
    PROV_EXPECTED_SHA="${PROV_EXPECTED_SHA:-}"
    GITHUB_REPOSITORY="${GITHUB_REPOSITORY:-}"

    [[ -n "$PROV_EVENT_NAME" ]] || { echo "::error::L1.1 Identity: PROV_EVENT_NAME is required" >&2; exit 1; }
    [[ -n "$PROV_TAG" ]] || { echo "::error::L1.1 Identity: PROV_TAG is required" >&2; exit 1; }
    [[ -n "$GITHUB_REPOSITORY" ]] || { echo "::error::L1.1 Identity: GITHUB_REPOSITORY is required" >&2; exit 1; }

    # ---- Channel gate FIRST: is this even a release tag name? ----
    # Deliberately before the server round-trip. A name like "v2.1" is not a release
    # tag at all, so spending an API call on it - and then reporting it under whichever
    # unrelated clause tripped first - tells the operator the wrong story. This is the
    # same acceptance rule release.yml applied inline before it moved here: stable
    # vX.Y.Z -> prerelease=false, RC vX.Y.Z-rc.N -> prerelease=true, anything else -> block.
    if [[ ! "$PROV_TAG" =~ $RELEASE_TAG_NAME_RE ]]; then
      echo "::error::L1.2 Version: tag '$PROV_TAG' is not a release tag name (expected vX.Y.Z or vX.Y.Z-rc.N)" >&2
      exit 1
    fi
    if [[ "$PROV_TAG" =~ -rc\.[0-9]+$ ]]; then
      PRERELEASE="true"
    else
      PRERELEASE="false"
    fi

    EXPECTED_SHA=""
    case "$PROV_EVENT_NAME" in
      push)
        [[ -n "$PROV_EVENT_SHA" ]] || { echo "::error::L1.1 Identity: push event requires PROV_EVENT_SHA" >&2; exit 1; }
        EXPECTED_SHA="$PROV_EVENT_SHA"
        ;;
      workflow_dispatch)
        if [[ "$PROV_REF" == "refs/tags/$PROV_TAG" ]]; then
          # Shape 3: dispatch pinned with --ref <tag>
          [[ -n "$PROV_EVENT_SHA" ]] || { echo "::error::L1.1 Identity: pinned tag dispatch requires PROV_EVENT_SHA" >&2; exit 1; }
          [[ "$PROV_REF_TYPE" == "tag" ]] || { echo "::error::L1.1 Identity: pinned dispatch requires PROV_REF_TYPE=tag, got '$PROV_REF_TYPE'" >&2; exit 1; }
          EXPECTED_SHA="$PROV_EVENT_SHA"
        else
          # Shape 2: dispatch from default branch (dispatch-release, release-reconcile, ensure-release.sh)
          # TRAP: github.sha here is the DEFAULT-BRANCH HEAD, NOT the tag's commit.
          # Never infer provenance from github.sha in this shape.
          [[ -n "$PROV_EXPECTED_SHA" ]] || { echo "::error::L1.1 Identity: default-branch dispatch requires PROV_EXPECTED_SHA input" >&2; exit 1; }
          EXPECTED_SHA="$PROV_EXPECTED_SHA"
        fi
        ;;
      *)
        echo "::error::L1.1 Identity: unsupported PROV_EVENT_NAME='$PROV_EVENT_NAME'" >&2
        exit 1
        ;;
    esac

    # Resolve the tag SERVER-SIDE, not from the local checkout.
    # This is the primary identity control — the local checkout may be stale or spoofed.
    tag_ref_response="$(gh api --method GET "repos/$GITHUB_REPOSITORY/git/ref/tags/$PROV_TAG" 2>/dev/null)" || {
      echo "::error::L1.1 Identity: failed to resolve tag '$PROV_TAG' via GitHub API (tag missing or no access)" >&2
      exit 1
    }

    # Extract object SHA and type from the ref response.
    tag_obj_sha="$(jq -r '.object.sha // empty' <<<"$tag_ref_response" 2>/dev/null || true)"
    tag_obj_type="$(jq -r '.object.type // empty' <<<"$tag_ref_response" 2>/dev/null || true)"
    [[ -n "$tag_obj_sha" && -n "$tag_obj_type" ]] || {
      echo "::error::L1.1 Identity: unparseable tag ref response for '$PROV_TAG'" >&2
      exit 1
    }

    # Dereference annotated tag to the commit it points at.
    resolved_commit=""
    case "$tag_obj_type" in
      commit)
        # Lightweight tag — ref points directly to commit.
        # REJECTED: every release tag MUST be annotated so the fingerprint has something to read.
        echo "::error::L1.1 Identity: tag '$PROV_TAG' is lightweight (ref object type=commit) — release tags must be annotated" >&2
        exit 1
        ;;
      tag)
        # Annotated tag — fetch the tag object to get the commit it points to.
        tag_obj_response="$(gh api "repos/$GITHUB_REPOSITORY/git/tags/$tag_obj_sha" 2>/dev/null)" || {
          echo "::error::L1.1 Identity: failed to dereference annotated tag '$PROV_TAG' (oid=$tag_obj_sha)" >&2
          exit 1
        }
        resolved_commit="$(jq -r '.object.sha // empty' <<<"$tag_obj_response" 2>/dev/null || true)"
        [[ -n "$resolved_commit" ]] || {
          echo "::error::L1.1 Identity: unparseable tag object response for '$PROV_TAG'" >&2
          exit 1
        }
        ;;
      *)
        echo "::error::L1.1 Identity: unexpected tag ref object type '$tag_obj_type' for '$PROV_TAG'" >&2
        exit 1
        ;;
    esac

    # Compare resolved commit to EXPECTED_SHA — this is the primary identity check.
    if [[ "$resolved_commit" != "$EXPECTED_SHA" ]]; then
      echo "::error::L1.1 Identity: tag '$PROV_TAG' resolves to $resolved_commit but EXPECTED_SHA=$EXPECTED_SHA" >&2
      exit 1
    fi

    # Apply trust predicate to the tag via release-plz-tags.sh --tag.
    # NOTE: this dereferences the LOCAL tag object, so it is only meaningful when
    # the local ref agrees with the server-side resolution. Assert that agreement.
    local_commit=""
    rc=0
    local_commit="$(bash "$REPO_ROOT/scripts/release-plz-tags.sh" --tag "$PROV_TAG" 2>/dev/null)" || rc=$?
    if [[ $rc -ne 0 ]]; then
      case $rc in
        3) echo "::error::L1.1 Identity: tag '$PROV_TAG' exists locally but is not trusted (not a release-plz tag)" >&2; exit 1 ;;
        4) echo "::error::L1.1 Identity: tag '$PROV_TAG' exists server-side but not locally — local checkout missing fetch-tags: true" >&2; exit 1 ;;
        *) echo "::error::L1.1 Identity: release-plz-tags.sh --tag '$PROV_TAG' failed with exit $rc" >&2; exit 1 ;;
      esac
    fi

    # Assert local == server-side resolution (fail closed on divergence).
    if [[ "$local_commit" != "$resolved_commit" ]]; then
      echo "::error::L1.1 Identity: local resolution ($local_commit) disagrees with server-side ($resolved_commit) for '$PROV_TAG' — fetch-depth: 0 + fetch-tags: true required" >&2
      exit 1
    fi

    # ========================================================================
    # L1.2 Version — root Cargo.toml version must equal the tag version EXACTLY.
    #
    # Invariant: tag version == Cargo.toml version, both taken VERBATIM, with no
    # suffix stripped or normalized on either side. release-plz owns the tag and
    # emits v{version} verbatim (release-plz.toml: git_tag_name = "v{{ version }}"),
    # so a tag and its manifest always carry the SAME full semver, prerelease
    # suffix included. A tag therefore validates exactly ONE manifest.
    #
    # The old comparison stripped -rc.* from the TAG only and compared base
    # versions. That asymmetry was wrong in BOTH directions (audit B5, 2026-10-18):
    #   * vX.Y.Z-rc.N against its CORRECT manifest X.Y.Z-rc.N was REJECTED
    #     (false reject — blocked every legitimate RC release), and
    #   * vX.Y.Z-rc.N against a STABLE manifest X.Y.Z was ACCEPTED (false accept —
    #     a release candidate certified a stable build, then published as an RC
    #     release of a version the manifest never declared).
    # Exact equality is the control; there is no "close enough" version.
    # ========================================================================
    cargo_version="$(grep -m1 '^version' "$REPO_ROOT/Cargo.toml" | sed -E 's/version = "(.*)"/\1/')"
    tag_version="${PROV_TAG#v}"

    if [[ "$tag_version" != "$cargo_version" ]]; then
      # Name the grammar divergence when either side is an RC: it is the failure
      # the old asymmetric strip hid, and a bare "version mismatch" would not tell
      # that operator that the suffix itself is the problem.
      if [[ "$PROV_TAG" =~ -rc\.[0-9]+$ ]]; then
        echo "::error::L1.2 Version: tag '$PROV_TAG' is a release candidate but Cargo.toml says '$cargo_version' — RC/stable divergence: release-plz tags v{version} verbatim, so tag and manifest must carry the same full semver and an RC tag must never validate a stable manifest" >&2
      elif [[ "$cargo_version" =~ -rc\.[0-9]+$ ]]; then
        echo "::error::L1.2 Version: tag '$PROV_TAG' is stable but Cargo.toml says '$cargo_version' — RC/stable divergence: tag and manifest must carry the same full semver and a stable tag must never validate a release-candidate manifest" >&2
      else
        echo "::error::L1.2 Version: tag '$PROV_TAG' version '$tag_version' != Cargo.toml '$cargo_version'" >&2
      fi
      exit 1
    fi

    # ========================================================================
    # L1.3 Lineage — derived, never supplied.
    #   -rc.N -> main; stable -> main.
    # Ancestry is SECONDARY: ancestor-of-main is necessary, not sufficient.
    # The identity check (L1.1) is what governs.
    # ========================================================================
    # Lineage is DERIVED, never supplied: a caller-selectable line is not a control.
    #
    # DERIVED FROM THE INVENTORY, not from a literal (#3149, H-01). `.github/support.json`
    # is the file that already renders SUPPORT.md and that the maintainer manages; a
    # line that declares a `branch` lives on that branch, and a line that declares
    # `null` was released from main (which is every line today, including EOL ones —
    # an old patch tag stays an ancestor of main, so `release-reconcile` keeps working).
    # The moment a support/* branch is declared for a line, its patch tags no longer
    # satisfy `ancestor-of-main`, and a hardcoded `main` would fail this gate AFTER
    # the tag was already pushed.
    #
    # `-rc.N` stays on main regardless: the RC channel never ships from a maintenance
    # branch. Ancestry is SECONDARY: ancestor-of-lineage is necessary, not sufficient.
    # The identity check (L1.1) is what governs.
    # LINEAGE_SOURCE names the ROUTE that produced EXPECTED_LINE, never just
    # "support.json" (#3149 review R3-02): a value that came from a default must
    # never be reported as an inventory reading. Three routes, and only these:
    #   support.json:<branch>      the line exists and names a branch
    #   default:main               no branch declared (or the line is not in the
    #                              inventory yet — a brand-new line ships from main)
    #   default:main (rc channel)  -rc.N never ships from a maintenance branch
    EXPECTED_LINE="main"
    EXPECTED_LINE_SOURCE="default:main"
    if [[ "$PRERELEASE" == "true" ]]; then
      EXPECTED_LINE_SOURCE="default:main (rc channel)"
    else
      line_minor="$(printf '%s' "${PROV_TAG#v}" | cut -d. -f1,2)"
      support_inventory="$REPO_ROOT/.github/support.json"
      # A MISSING inventory is a failure, not a fallback (#3149 review R3-02).
      # The previous shape validated the inventory only when the file existed:
      # absent or unreadable, the gate fell back to `main` in silence — the
      # exact silent fallback the malformed-inventory check below was written to
      # remove, one branch over. Lineage is derived, never guessed.
      if [[ ! -f "$support_inventory" || ! -r "$support_inventory" ]]; then
        echo "::error::L1.3 Lineage: .github/support.json is missing or unreadable, so the lineage for tag $PROV_TAG cannot be derived without the inventory. Fix (or restore) the inventory; refusing to assume main." >&2
        exit 1
      fi
      # Validate BEFORE looking anything up (#3149 review R3-02). A malformed
      # inventory used to make jq fail silently: line_branch came back empty,
      # the gate fell back to main, and the error message still claimed the
      # lineage was derived from support.json. Silent fallback + a message that
      # lies about its source is worse than failing closed.
      if ! jq -e '.lines | type == "array"' "$support_inventory" >/dev/null 2>&1; then
        echo "::error::L1.3 Lineage: .github/support.json has no readable \"lines\" array, so the lineage for tag $PROV_TAG cannot be derived from the inventory. Fix the inventory; refusing to assume main." >&2
        exit 1
      fi
      line_branch="$(jq -r --arg m "$line_minor" '[.lines[]? | select(.minor == $m)][0].branch // empty' "$support_inventory" 2>/dev/null)" || line_branch=""
      if [[ -n "$line_branch" ]]; then
        EXPECTED_LINE="$line_branch"
        EXPECTED_LINE_SOURCE="support.json:$line_branch"
      fi
    fi

    # PROV_LINE_REF allows a test harness to drive against a synthetic repo with no 'origin'.
    # Defaults to origin/$EXPECTED_LINE (current behaviour).
    # Fail closed when the lineage ref is unresolvable.
    LINEAGE_REF="${PROV_LINE_REF:-origin/$EXPECTED_LINE}"
    if ! git merge-base --is-ancestor "$EXPECTED_SHA" "$LINEAGE_REF" 2>/dev/null; then
      echo "::error::L1.3 Lineage: EXPECTED_SHA $EXPECTED_SHA is not an ancestor of $LINEAGE_REF (expected line $EXPECTED_LINE for tag $PROV_TAG, source: $EXPECTED_LINE_SOURCE) — fetch-depth: 0 + fetch-tags: true required, and a maintainer must declare the line's branch before cutting a patch tag from it" >&2
      exit 1
    fi

    # Outputs for downstream jobs (append to GITHUB_OUTPUT when present).
    if [[ -n "${GITHUB_OUTPUT:-}" && -f "$GITHUB_OUTPUT" ]]; then
      {
        echo "validated_commit=$EXPECTED_SHA"
        echo "expected_line=$EXPECTED_LINE"
        echo "expected_line_source=$EXPECTED_LINE_SOURCE"
        echo "tag=$PROV_TAG"
        echo "prerelease=$PRERELEASE"
      } >> "$GITHUB_OUTPUT"
    fi

    # Also print for visibility.
    echo "L1 preflight passed: tag=$PROV_TAG validated_commit=$EXPECTED_SHA expected_line=$EXPECTED_LINE source=$EXPECTED_LINE_SOURCE prerelease=$PRERELEASE"
    ;;

  publish)
    # ========================================================================
    # L1.4 TOCTOU re-read — re-run server-side tag resolution and compare
    # against PROV_VALIDATED_COMMIT; any drift blocks.
    # Runs at the publish boundary because gh release create addresses the
    # release BY NAME, so the ref can move between validation and publication.
    # ========================================================================
    PROV_VALIDATED_COMMIT="${PROV_VALIDATED_COMMIT:-}"
    PROV_TAG="${PROV_TAG:-}"
    GITHUB_REPOSITORY="${GITHUB_REPOSITORY:-}"

    [[ -n "$PROV_VALIDATED_COMMIT" ]] || { echo "::error::L1.4 TOCTOU: PROV_VALIDATED_COMMIT is required" >&2; exit 1; }
    [[ -n "$PROV_TAG" ]] || { echo "::error::L1.4 TOCTOU: PROV_TAG is required" >&2; exit 1; }
    [[ -n "$GITHUB_REPOSITORY" ]] || { echo "::error::L1.4 TOCTOU: GITHUB_REPOSITORY is required" >&2; exit 1; }

    # Re-resolve server-side (same logic as preflight).
    tag_ref_response="$(gh api --method GET "repos/$GITHUB_REPOSITORY/git/ref/tags/$PROV_TAG" 2>/dev/null)" || {
      echo "::error::L1.4 TOCTOU: failed to resolve tag '$PROV_TAG' via GitHub API" >&2
      exit 1
    }

    tag_obj_sha="$(jq -r '.object.sha // empty' <<<"$tag_ref_response" 2>/dev/null || true)"
    tag_obj_type="$(jq -r '.object.type // empty' <<<"$tag_ref_response" 2>/dev/null || true)"
    [[ -n "$tag_obj_sha" && -n "$tag_obj_type" ]] || {
      echo "::error::L1.4 TOCTOU: unparseable tag ref response for '$PROV_TAG'" >&2
      exit 1
    }

    current_commit=""
    case "$tag_obj_type" in
      commit)
        echo "::error::L1.4 TOCTOU: tag '$PROV_TAG' became lightweight (was annotated at preflight)" >&2
        exit 1
        ;;
      tag)
        tag_obj_response="$(gh api "repos/$GITHUB_REPOSITORY/git/tags/$tag_obj_sha" 2>/dev/null)" || {
          echo "::error::L1.4 TOCTOU: failed to dereference annotated tag '$PROV_TAG'" >&2
          exit 1
        }
        current_commit="$(jq -r '.object.sha // empty' <<<"$tag_obj_response" 2>/dev/null || true)"
        [[ -n "$current_commit" ]] || {
          echo "::error::L1.4 TOCTOU: unparseable tag object response for '$PROV_TAG'" >&2
          exit 1
        }
        ;;
      *)
        echo "::error::L1.4 TOCTOU: unexpected tag ref object type '$tag_obj_type' for '$PROV_TAG'" >&2
        exit 1
        ;;
    esac

    if [[ "$current_commit" != "$PROV_VALIDATED_COMMIT" ]]; then
      echo "::error::L1.4 TOCTOU: tag '$PROV_TAG' drifted from $PROV_VALIDATED_COMMIT to $current_commit between preflight and publish" >&2
      exit 1
    fi

    echo "L1.4 TOCTOU passed: tag=$PROV_TAG still points to $PROV_VALIDATED_COMMIT"
    ;;

  ruleset)
    # Delegate to apply-tag-ruleset.sh check.
    # Capture the real exit code to distinguish 1 (not protected) from 2 (cannot tell).
    #
    # GITHUB_REPOSITORY is required to even ask the API. Without it we cannot tell
    # whether the tags are protected — that is a "cannot tell" (exit 2), NOT
    # "not protected" (exit 1), matching the preflight/publish fail-closed style.
    GITHUB_REPOSITORY="${GITHUB_REPOSITORY:-}"
    if [[ -z "$GITHUB_REPOSITORY" ]]; then
      echo "::error::L1.5 Ruleset: GITHUB_REPOSITORY is required - cannot tell whether the tags are protected" >&2
      exit 2
    fi
    rc=0
    bash "$REPO_ROOT/scripts/apply-tag-ruleset.sh" check || rc=$?
    case $rc in
      0)
        echo "L1.5 Ruleset: tag protection ruleset is active and correct"
        ;;
      1)
        # apply-tag-ruleset.sh already printed the ::error:: with details.
        echo "::error::L1.5 Ruleset: tags are not protected by the required ruleset" >&2
        exit 1
        ;;
      2)
        echo "::error::L1.5 Ruleset: protection status could not be determined (API failure or unparseable response)" >&2
        exit 2
        ;;
      *)
        echo "::error::L1.5 Ruleset: apply-tag-ruleset.sh check failed with unexpected exit $rc" >&2
        exit 2
        ;;
    esac
    ;;

  *)
    echo "::error::unknown subcommand '$SUBCOMMAND'" >&2
    exit 2
    ;;
esac