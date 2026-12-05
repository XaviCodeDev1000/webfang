#!/usr/bin/env bash
#
# Semantics harness for the release reconciliation scripts (webfang#1484).
#
# Two properties here are behavioral and cannot be proven by grepping:
#   1. the dispatch is actually RETRIED on a transient failure — a retry that
#      does not retry is worse than no retry, because it buys false confidence;
#   2. the sweep never dispatches a HUMAN tag — v1.0.0 has no GitHub Release, and
#      release.yml checks out the tag it is handed, so dispatching it would
#      publish binaries built from unrelated code.
#
# Everything runs against mktemp fixtures: a synthetic git repo and a fake `gh`
# on PATH. No network, no real tags, no real repository state.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
BIN="$WORK/bin"
STATE="$WORK/state"
mkdir -p "$BIN" "$STATE"

# ─── Fake `gh` ───────────────────────────────────────────────────────────────
# Four commands are modelled, each anchored to a measured fact (webfang#1535):
#
#   gh release view <tag>
#       The by-name asset view. Measured EMPTY for a COMPLETE release (id
#       394502300 / v2.3.0) while .../releases/<id>/assets returned all 5
#       (control v2.2.0: 5 everywhere). The fixture therefore answers success
#       with an EMPTY list whenever the release exists: a completeness check
#       that still reads assets from this path reports a complete release as
#       incomplete — exactly the spurious dispatch of run 35844323775.
#
#   gh api repos/<repo>/releases/tags/<tag>
#       `--jq '.id'` returns a valid id EVEN WHEN the by-tag object's embedded
#       .assets are empty (measured on 394502300: id fine, assets empty). Any
#       other projection of the by-tag object (notably .assets) returns EMPTY
#       for the same reason. Existence may be answered from here; assets may not.
#       A missing release 404s the way real gh does (body on stdout,
#       "gh: Not Found (HTTP 404)" on stderr, exit 1).
#
#   gh api repos/<repo>/releases/<id>/assets
#       The one endpoint measured to return the FULL asset list (5 for
#       394502300). Serves the $STATE/assets-<tag> fixture file. The fixture
#       id embeds the tag (`fixture-<tag>`) so this handler can reverse it
#       without a global table — the id is opaque to the caller.
#
#   gh workflow run
#       Records the dispatched tag and fails while $STATE/fail_remaining is
#       above zero, which is what lets the harness distinguish "retried" from
#       "gave up".
cat > "$BIN/gh" <<'FAKE'
#!/usr/bin/env bash
set -uo pipefail
state="$FAKE_STATE"
case "${1:-}" in
  release)
    [[ "${2:-}" == "view" ]] || { echo "fake gh: unhandled invocation: $*" >&2; exit 99; }
    tag="${3:-}"
    if [[ -f "$state/assets-$tag" ]]; then
      # Release exists — but its embedded .assets are EMPTY (measured on
      # release 394502300 / v2.3.0; see the fixture header). Exit 0 with no
      # asset lines: that is the incident-time shape of this view.
      exit 0
    fi
    exit 1
    ;;
  api)
    # Parse flags generically instead of assuming `<path> --jq <expr>` order.
    # The sweep now pages the asset list (`--paginate`, `?per_page=100`, #3149
    # H-03), and an exact-argv fake hid that behind a fabricated 404 — the test
    # was pinning the call shape, not the behaviour it exists to protect.
    shift # drop 'api'
    path=""
    jq_expr=""
    paginate="no"
    while [[ $# -gt 0 ]]; do
      case "$1" in
      --jq)
        jq_expr="${2:-}"
        shift 2 || shift
        ;;
      --paginate)
        paginate="yes"
        shift
        ;;
      --* | -X)
        shift
        ;;
      *)
        path="${1%%\?*}" # drop the query string: the fixture is keyed by path
        shift
        ;;
      esac
    done
    not_found() {
      # Faithful to real gh (measured): body on stdout, error on stderr, rc=1.
      printf '{"message":"Not Found","status":"404"}\n'
      echo "gh: Not Found (HTTP 404)" >&2
      exit 1
    }
    case "$path" in
      repos/*/releases/tags/*)
        tag="${path##*/}"
        [[ -f "$state/assets-$tag" ]] || not_found
        case "$jq_expr" in
          .id)
            # The id resolves even when embedded assets are empty — that is
            # precisely why existence may be answered from the by-tag view.
            printf 'fixture-%s\n' "$tag"
            ;;
          *)
            # Any other projection — notably .assets — is EMPTY at incident
            # time (release 394502300): a completeness check that reads
            # assets from here sees zero and dispatches spuriously.
            ;;
        esac
        exit 0
        ;;
      repos/*/releases/*/assets)
        idpart="${path#*/releases/}" # <id>/assets
        id="${idpart%/assets}"
        case "$id" in
          fixture-*)
            tag="${id#fixture-}"
            if [[ -f "$state/assets-$tag" ]]; then
              cat "$state/assets-$tag"
              # A paged fixture: <file>.page2 holds the rest of the inventory.
              # `gh api --paginate` emits one JSON array per page, so this second
              # cat is what the sweep's `jq -s ... | add` folds. Without the flag
              # the second page is invisible, which is the silent truncation the
              # REST default page size produces for a 30-asset inventory.
              if [[ -f "$state/assets-$tag.page2" && "$paginate" == "yes" ]]; then
                cat "$state/assets-$tag.page2"
              fi
              exit 0
            fi
            ;;
        esac
        not_found
        ;;
      *)
        echo "fake gh: unhandled api endpoint: $path" >&2
        exit 99
        ;;
    esac
    ;;
  workflow)
    [[ "${2:-}" == "run" ]] || { echo "fake gh: unhandled invocation: $*" >&2; exit 99; }
    tag=""
    expected_sha=""
    seen_ref=0
    for arg in "$@"; do
      [[ "$arg" == "--ref" ]] && seen_ref=1
      [[ "$arg" == tag=* ]] && tag="${arg#tag=}"
      [[ "$arg" == expected_sha=* ]] && expected_sha="${arg#expected_sha=}"
    done
    # Mark the record if the dispatch pinned --ref. The sweep must run the CURRENT
    # release.yml from the default branch; pinning --ref would run the historical
    # definition bundled with an old tag, so the tests below can catch a regression
    # by reading this marker instead of trusting the comment.
    (( seen_ref )) && tag="REF:$tag"
    printf '%s\n' "$tag" >>"$state/dispatched"
    # Record expected_sha separately so existing tag-only pins stay exact.
    # L1.1 Shape 2 (default-branch dispatch) requires this input; empty means
    # the real release.yml would die at preflight (webfang#1540).
    if [[ -n "$expected_sha" ]]; then
      printf '%s\n' "$expected_sha" >>"$state/dispatched_sha"
    else
      printf 'MISSING\n' >>"$state/dispatched_sha"
    fi
    remaining=0
    [[ -f "$state/fail_remaining" ]] && remaining="$(cat "$state/fail_remaining")"
    if (( remaining > 0 )); then
      printf '%s' "$((remaining - 1))" >"$state/fail_remaining"
      exit 1
    fi
    exit 0
    ;;
  *)
    echo "fake gh: unhandled invocation: $*" >&2
    exit 99
    ;;
esac
FAKE
chmod +x "$BIN/gh"

# ─── Fixture repo ────────────────────────────────────────────────────────────
FIXTURE="$WORK/repo"
git -C "$WORK" init -q repo
git -C "$FIXTURE" config user.email tester@example.com
git -C "$FIXTURE" config user.name tester
git -C "$FIXTURE" commit -q --allow-empty -m "chore: init"
# The trusted tag: annotated, tagged by the Actions bot, release-plz subject.
git -C "$FIXTURE" -c user.name='github-actions[bot]' -c user.email='bot@github.com' \
  tag -a v9.9.9 -m "chore: Release package webfang_core version 9.9.9"
# The human tag: same shape, wrong provenance. v1.0.0 has no GitHub Release.
git -C "$FIXTURE" tag -a v1.0.0 -m "v1.0.0"
mkdir -p "$FIXTURE/scripts"
# release-tag-trust.sh travels with release-plz-tags.sh: the latter SOURCES it for
# the shared trust predicate. Copying only the caller makes the `source` fail inside
# the fixture, `mapfile` swallows the error, and the sweep silently reports "no
# trusted tags" — a red that looks like a missing tag, not a missing file.
cp "$REPO_ROOT/scripts/release-plz-tags.sh" \
   "$REPO_ROOT/scripts/release-tag-trust.sh" \
   "$REPO_ROOT/scripts/ensure-release.sh" \
   "$REPO_ROOT/scripts/sweep-releases.sh" \
   "$REPO_ROOT/scripts/reconcile-releases.sh" "$FIXTURE/scripts/"

COMPLETE_ASSETS="$STATE/assets-v9.9.9"

# Asset fixtures are the raw REST shape the completeness probe consumes
# (audit B8: name + size are BOTH load-bearing — an asset present at size 0
# is a corrupt upload, and every asset needs its sigstore bundle).
# write_assets <file> name:size [name:size ...]
write_assets() {
  local f="$1"; shift
  local out="[" first=1 pair n s
  for pair in "$@"; do
    n="${pair%:*}"; s="${pair#*:}"
    (( first )) || out+=",
  "
    out+="{\"name\":\"$n\",\"size\":$s}"
    first=0
  done
  printf '%s]\n' "$out" >"$f"
}
# The full inventory: the canonical list + every asset's sigstore bundle.
write_complete_assets() {
  local f="$1"
  write_assets "$f" \
    webfang-x86_64-unknown-linux-gnu.tar.gz:1234 \
    webfang-x86_64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
    webfang-aarch64-unknown-linux-gnu.tar.gz:2345 \
    webfang-aarch64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
    webfang-aarch64-apple-darwin.tar.gz:3456 \
    webfang-aarch64-apple-darwin.tar.gz.sigstore.json:567 \
    webfang-x86_64-pc-windows-msvc.zip:4567 \
    webfang-x86_64-pc-windows-msvc.zip.sigstore.json:567 \
    webfang-mcp-x86_64-unknown-linux-gnu.tar.gz:1234 \
    webfang-mcp-x86_64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
    webfang-mcp-aarch64-unknown-linux-gnu.tar.gz:2345 \
    webfang-mcp-aarch64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
    webfang-mcp-aarch64-apple-darwin.tar.gz:3456 \
    webfang-mcp-aarch64-apple-darwin.tar.gz.sigstore.json:567 \
    webfang-mcp-x86_64-pc-windows-msvc.zip:4567 \
    webfang-mcp-x86_64-pc-windows-msvc.zip.sigstore.json:567 \
    webfang-mcp-stdio-x86_64-unknown-linux-gnu.tar.gz:1234 \
    webfang-mcp-stdio-x86_64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
    webfang-mcp-stdio-aarch64-unknown-linux-gnu.tar.gz:2345 \
    webfang-mcp-stdio-aarch64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
    webfang-mcp-stdio-aarch64-apple-darwin.tar.gz:3456 \
    webfang-mcp-stdio-aarch64-apple-darwin.tar.gz.sigstore.json:567 \
    webfang-mcp-stdio-x86_64-pc-windows-msvc.zip:4567 \
    webfang-mcp-stdio-x86_64-pc-windows-msvc.zip.sigstore.json:567 \
    SHA256SUMS.txt:89 \
    SHA256SUMS.txt.sigstore.json:567 \
    webfang.spdx.json:1011 \
    webfang.spdx.json.sigstore.json:567 \
    THIRD_PARTY_NOTICES.txt:1213 \
    THIRD_PARTY_NOTICES.txt.sigstore.json:567
}
write_complete_assets "$COMPLETE_ASSETS"

# ─── Harness ──────────────────────────────────────────────────────────────────
PASS=0
FAIL=0
check() {
  local label="$1" expected="$2" actual="$3"
  if [[ "$expected" == "$actual" ]]; then
    printf '  OK   %s\n' "$label"
    PASS=$((PASS + 1))
  else
    printf '  FAIL %s — expected [%s], got [%s]\n' "$label" "$expected" "$actual"
    FAIL=$((FAIL + 1))
  fi
}

# Runs a fixture script the way CI does: fake gh first on PATH, backoff disabled
# so the retry cases do not spend real time sleeping.
run_fixture() {
  local script="$1"
  shift
  ( cd "$FIXTURE" && \
    PATH="$BIN:$PATH" \
    FAKE_STATE="$STATE" \
    GITHUB_REPOSITORY="owner/repo" \
    RELEASE_DISPATCH_BACKOFF_SECONDS=0 \
    bash "scripts/$script" "$@" )
}

reset_state() {
  rm -f "$STATE/dispatched" "$STATE/dispatched_sha"
  printf '0' >"$STATE/fail_remaining"
}
dispatched() { [[ -f "$STATE/dispatched" ]] && cat "$STATE/dispatched" || true; }
dispatched_sha() { [[ -f "$STATE/dispatched_sha" ]] && cat "$STATE/dispatched_sha" || true; }

echo "test_release_reconcile: behavioral checks for the reconciliation path"

# 1. The trust predicate over HISTORY must exclude the human tag. This is the
#    property that decides whether the sweep can publish wrong binaries.
check "--all lists only the trusted tag" \
  "v9.9.9" \
  "$( cd "$FIXTURE" && bash scripts/release-plz-tags.sh --all | tr '\n' ' ' | sed 's/ $//' )"

# 2. A complete Release is a no-op: nothing to dispatch.
reset_state
if run_fixture ensure-release.sh v9.9.9 >/dev/null 2>&1; then rc=0; else rc=$?; fi
check "complete Release -> exit 0" "0" "$rc"
check "complete Release -> no dispatch" "" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"

# 3. An incomplete Release with two transient failures must still end green after
#    the retry — and the retry must be observable as three attempts.
reset_state
write_assets "$COMPLETE_ASSETS" webfang-x86_64-unknown-linux-gnu.tar.gz:1234 webfang-x86_64-unknown-linux-gnu.tar.gz.sigstore.json:567
printf '2' >"$STATE/fail_remaining"
if run_fixture ensure-release.sh v9.9.9 >/dev/null 2>&1; then rc=0; else rc=$?; fi
check "transient failures -> retried to success (exit 0)" "0" "$rc"
check "transient failures -> 3 attempts recorded" "3" "$(dispatched | grep -c . || true)"

# 4. A terminal failure must be loud and name the tag, never exit 0.
reset_state
printf '99' >"$STATE/fail_remaining"
if err="$(run_fixture ensure-release.sh v9.9.9 2>&1 >/dev/null)"; then rc=0; else rc=$?; fi
check "terminal failure -> exit 1" "1" "$rc"
case "$err" in
  *v9.9.9*) check "terminal failure -> names the tag" "yes" "yes" ;;
  *) check "terminal failure -> names the tag" "yes" "no" ;;
esac

# 5. The sweep must dispatch the trusted tag ONLY. If this ever passes with
#    v1.0.0 dispatched, the sweep can publish binaries built from unrelated code.
#    And every sweep dispatch must carry expected_sha (L1.1 Shape 2, webfang#1540):
#    without it release.yml dies at preflight and the tag stays binary-less forever.
reset_state
rm -f "$COMPLETE_ASSETS" # neither tag has a Release now
if run_fixture reconcile-releases.sh >/dev/null 2>&1; then rc=0; else rc=$?; fi
check "sweep -> exit 0" "0" "$rc"
check "sweep -> dispatched exactly once" "v9.9.9" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"
if dispatched | grep -qxF 'v1.0.0'; then
  check "sweep -> never dispatches the human tag" "yes" "no"
else
  check "sweep -> never dispatches the human tag" "yes" "yes"
fi
if dispatched | grep -q '^REF:'; then
  check "sweep -> dispatch does not pin --ref" "current release.yml" "historical release.yml"
else
  check "sweep -> dispatch does not pin --ref" "current release.yml" "current release.yml"
fi
# L1.1 pin: the sweep must resolve and pass expected_sha for the trusted tag.
# Vacuity guard first: the fixture tag must resolve, or the pin below is empty.
expected_v999="$(git -C "$FIXTURE" rev-parse 'refs/tags/v9.9.9^{commit}')"
check "fixture: trusted tag resolves to a commit" "40" "${#expected_v999}"
check "sweep -> dispatch carries expected_sha (L1.1 Shape 2)" \
  "$expected_v999" "$(dispatched_sha | tr '\n' ' ' | sed 's/ $//')"

# 6. The sweep must be idempotent: a second pass over a now-complete Release
#    dispatches nothing.
reset_state
write_assets "$COMPLETE_ASSETS" webfang-x86_64-unknown-linux-gnu.tar.gz:1234
run_fixture reconcile-releases.sh >/dev/null 2>&1 || true
before="$(dispatched | grep -c . || true)"
write_complete_assets "$COMPLETE_ASSETS"
run_fixture reconcile-releases.sh >/dev/null 2>&1 || true
after="$(dispatched | grep -c . || true)"
check "sweep is idempotent once complete (no new dispatch)" "$before" "$after"

# 7. A BROKEN TRUST PREDICATE MUST NEVER READ AS "nothing to reconcile".
#    This is the regression that made the library split dangerous: release-plz-tags.sh
#    sources release-tag-trust.sh, and a failed `source` exits non-zero with EMPTY
#    stdout. `mapfile` discards that status, so the sweep used to print "No release-plz
#    tags in history; nothing to reconcile." and exit 0 - a green safety net sitting on
#    top of a dead filter (the webfang#1476 shape: failure signal removed, green kept).
#    The fixture is copied into a scratch dir so this check never mutates the real one.
BROKEN="$WORK/repo-broken"
cp -r "$FIXTURE" "$BROKEN"
rm -f "$BROKEN/scripts/release-tag-trust.sh"
if err="$( cd "$BROKEN" && PATH="$BIN:$PATH" FAKE_STATE="$STATE" \
            GITHUB_REPOSITORY="owner/repo" \
            bash scripts/reconcile-releases.sh 2>&1 )"; then rc=0; else rc=$?; fi
check "dead trust predicate -> sweep does NOT exit 0" "1" "$rc"
case "$err" in
  *"nothing to reconcile"*) check "dead predicate -> no false 'nothing to reconcile'" "absent" "present" ;;
  *) check "dead predicate -> no false 'nothing to reconcile'" "absent" "absent" ;;
esac
# The producer itself must be loud, not empty-and-nonzero.
rm -f "$FIXTURE/scripts/release-tag-trust.sh"
if err="$( cd "$FIXTURE" && bash scripts/release-plz-tags.sh --all 2>&1 >/dev/null )"; then rc=0; else rc=$?; fi
check "producer with missing library -> non-zero" "1" "$(( rc > 0 ? 1 : 0 ))"
case "$err" in
  *"missing trust predicate library"*) check "producer -> names the missing library" "yes" "yes" ;;
  *) check "producer -> names the missing library" "yes" "no" ;;
esac
# Restore the fixture for any later check; the trap cleans the whole tree anyway.
cp "$REPO_ROOT/scripts/release-tag-trust.sh" "$FIXTURE/scripts/"

# 8. Bug B (webfang#1535): a COMPLETE release whose by-tag view shows EMPTY
#    assets must NOT be dispatched. Measured on release 394502300 / tag
#    v2.3.0: the by-tag/by-name .assets array came back empty while
#    .../releases/<id>/assets returned all 5, so the completeness check called
#    a complete release incomplete and dispatched spuriously (run 35844323775).
#    Two vacuity guards first: the pin below only means something while the
#    fake really models the incident-time asymmetry. Then the behavioural pin:
#    by-tag empty + by-id complete -> exit 0 and NO dispatch.
reset_state
write_complete_assets "$COMPLETE_ASSETS"
bytag_view="$(PATH="$BIN:$PATH" FAKE_STATE="$STATE" \
  gh api repos/owner/repo/releases/tags/v9.9.9 --jq '.assets[].name')"
check "fixture: by-tag embedded assets empty (incident 394502300)" "" "$bytag_view"
byid_view="$(PATH="$BIN:$PATH" FAKE_STATE="$STATE" \
  gh api repos/owner/repo/releases/fixture-v9.9.9/assets --jq '.[].name')"
check "fixture: by-id assets complete (15 assets + 15 bundles, sizes > 0)" "30" "$(jq -r 'length' <<<"$byid_view")"
check "fixture: every by-id asset has size > 0" "0" "$(jq '[.[]|select(.size<=0)]|length' <<<"$byid_view")"
if run_fixture ensure-release.sh v9.9.9 >/dev/null 2>&1; then rc=0; else rc=$?; fi
check "by-tag empty + by-id complete -> exit 0" "0" "$rc"
check "by-tag empty + by-id complete -> no dispatch" "" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"

# ─── New B8 rows: completeness equals the FULL inventory, size included ───
#    Audit B8: "already complete" used to be gated on the 5 base names alone,
#    so a release carrying just those — no SBOM, no notices, no bundles —
#    reported complete with rc 0, and a zero-size dist counted as shipped.
#    These rows pin the three new incomplete shapes as DISPATCH-worthy.

reset_state
write_complete_assets "$COMPLETE_ASSETS"
# drop the SBOM + its bundle from the fixture
jq 'map(select(.name != "webfang.spdx.json" and .name != "webfang.spdx.json.sigstore.json"))' "$COMPLETE_ASSETS" >"$COMPLETE_ASSETS.tmp" && mv "$COMPLETE_ASSETS.tmp" "$COMPLETE_ASSETS"
if run_fixture ensure-release.sh v9.9.9 >/dev/null 2>&1; then rc=0; else rc=$?; fi
check "complete minus spdx (+bundle) -> dispatched (not complete)" "v9.9.9" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"
check "complete minus spdx -> rc 0 via dispatch" "0" "$rc"

reset_state
write_complete_assets "$COMPLETE_ASSETS"
jq '(.[] | select(.name=="webfang-x86_64-unknown-linux-gnu.tar.gz")).size = 0' "$COMPLETE_ASSETS" >"$COMPLETE_ASSETS.tmp" && mv "$COMPLETE_ASSETS.tmp" "$COMPLETE_ASSETS"
if run_fixture ensure-release.sh v9.9.9 >/dev/null 2>&1; then rc=0; else rc=$?; fi
check "zero-size dist -> dispatched (not complete)" "v9.9.9" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"

reset_state
write_complete_assets "$COMPLETE_ASSETS"
jq 'map(select(.name != "webfang.spdx.json.sigstore.json"))' "$COMPLETE_ASSETS" >"$COMPLETE_ASSETS.tmp" && mv "$COMPLETE_ASSETS.tmp" "$COMPLETE_ASSETS"
if run_fixture ensure-release.sh v9.9.9 >/dev/null 2>&1; then rc=0; else rc=$?; fi
check "asset bundle missing -> dispatch (attestation surface incomplete)" "v9.9.9" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"

reset_state
# The API answer must be validated: a payload jq cannot parse is data loss
# masquerading as an inventory answer.
printf 'not-json-at-all\n' >"$COMPLETE_ASSETS"
if err="$(run_fixture ensure-release.sh v9.9.9 2>&1 >/dev/null)"; then rc=0; else rc=$?; fi
check "unparseable asset payload -> exit 1" "1" "$rc"
case "$err" in
  *"not parseable JSON"*) check "unparseable payload -> named, not guessed" "yes" "yes" ;;
  *) check "unparseable payload -> named, not guessed" "yes" "no" ;;
esac
reset_state
write_complete_assets "$COMPLETE_ASSETS" # restore for later sections

# 9. Bug A (webfang#1535): release-plz creates the annotated tag via the
#    GitHub API (POST /git/refs) AFTER actions/checkout ran with
#    fetch-tags: true, and release-plz.yml has no fetch between `Run
#    release-plz` and `Verify the release tag`. Measured on run 35842521329:
#    `git tag --points-at HEAD` on that stale clone saw no tag and
#    outcome=failure hard-failed, while the dispatch job (fresh checkout)
#    worked. verify-release-tag.sh must fetch tags itself before trusting the
#    predicate — covered offline here with a local bare remote whose trusted
#    tag lands only AFTER the clone is taken.
BUG_A_BARE="$WORK/bug-a-remote.git"
BUG_A_SRC="$WORK/bug-a-src"
BUG_A_STALE="$WORK/bug-a-clone"
git init -q --bare -b main "$BUG_A_BARE"
git init -q -b main "$BUG_A_SRC"
git -C "$BUG_A_SRC" config user.email tester@example.com
git -C "$BUG_A_SRC" config user.name tester
# The manifest travels with the commit: verify-release-tag.sh now decides the
# duplicate-tag 422 by comparing the verified tag against the workspace version,
# and the real repository always has a Cargo.toml at HEAD. A fixture without one
# would exercise a state no release ever has.
printf '[workspace]\nversion = "9.9.9"\n' >"$BUG_A_SRC/Cargo.toml"
git -C "$BUG_A_SRC" add Cargo.toml
git -C "$BUG_A_SRC" commit -q -m "chore: init"
git -C "$BUG_A_SRC" remote add origin "$BUG_A_BARE"
git -C "$BUG_A_SRC" push -q -u origin main
# The clone stands in for actions/checkout: taken BEFORE the tag exists.
git clone -q "$BUG_A_BARE" "$BUG_A_STALE"
mkdir -p "$BUG_A_STALE/scripts"
cp "$REPO_ROOT/scripts/verify-release-tag.sh" \
   "$REPO_ROOT/scripts/release-plz-tags.sh" \
   "$REPO_ROOT/scripts/release-tag-trust.sh" "$BUG_A_STALE/scripts/"
# The trusted tag lands AFTER the clone (release-plz's API-created ref).
git -C "$BUG_A_SRC" -c user.name='github-actions[bot]' -c user.email='bot@github.com' \
  tag -a v9.9.9 -m "chore: Release package webfang_core version 9.9.9"
git -C "$BUG_A_SRC" push -q origin v9.9.9

# The fixed verifier fetches and sees it: outcome=failure (the measured run's
# state) plus the API-created tag must end green on the "Verified:" path. The
# pre-fix script hard-failed here — that failure IS the pin.
if out="$(cd "$BUG_A_STALE" && RELEASE_OUTCOME=failure bash scripts/verify-release-tag.sh 2>&1)"; then rc=0; else rc=$?; fi
check "verify: tag created after clone -> exit 0 (fetch before predicate)" "0" "$rc"
case "$out" in
  *"Verified: v9.9.9"*) check "verify: tag created after clone -> Verified path" "yes" "yes" ;;
  *) check "verify: tag created after clone -> Verified path" "yes" "no" ;;
esac

# The fetch is load-bearing, not decoration: remove the remote (fetch fails)
# and the now-local tag. outcome=success must NOT turn the unverifiable empty
# list into a green "Nothing to release" — failed fetch + no visible tag fails
# closed, which is the second half of the Bug A contract.
git -C "$BUG_A_STALE" tag -d v9.9.9 >/dev/null
git -C "$BUG_A_STALE" remote remove origin
if out="$(cd "$BUG_A_STALE" && RELEASE_OUTCOME=success bash scripts/verify-release-tag.sh 2>&1)"; then rc=0; else rc=$?; fi
check "verify: failed fetch + no local tag + outcome=success -> exit 1" "1" "$rc"
case "$out" in
  *"Nothing to release"*) check "verify: failed fetch never green-lights 'nothing to release'" "absent" "present" ;;
  *) check "verify: failed fetch never green-lights 'nothing to release'" "absent" "absent" ;;
esac

# ─── Eras: a release is judged by ITS era, not by today's inventory ───────
#    webfang#2493: the expected inventory grew (bundles at v2.7.1, the MCP
#    archives at v7.0.0), so judging an old release against today's list made a
#    release that was complete on the day it shipped read as incomplete
#    forever — 33 doomed dispatches a day. Each row below is one era, plus the
#    floor: a tag whose tree the current pipeline cannot build is a PERMANENT
#    gap, reported and never dispatched.
ERA="$WORK/era-repo"
git -C "$WORK" init -q era-repo
git -C "$ERA" config user.email tester@example.com
git -C "$ERA" config user.name tester
git -C "$ERA" commit -q --allow-empty -m "chore: init"
for t in v2.1.0 v2.5.0 v3.0.0 v7.0.0; do
  git -C "$ERA" -c user.name='github-actions[bot]' -c user.email='bot@github.com' \
    tag -a "$t" -m "chore: Release package webfang_core version ${t#v}"
done
mkdir -p "$ERA/scripts"
cp "$REPO_ROOT/scripts/release-plz-tags.sh" \
   "$REPO_ROOT/scripts/release-tag-trust.sh" \
   "$REPO_ROOT/scripts/ensure-release.sh" \
   "$REPO_ROOT/scripts/sweep-releases.sh" \
   "$REPO_ROOT/scripts/reconcile-releases.sh" "$ERA/scripts/"

run_in() {
  local dir="$1" script="$2"
  shift 2
  ( cd "$dir" && \
    PATH="$BIN:$PATH" \
    FAKE_STATE="$STATE" \
    GITHUB_REPOSITORY="owner/repo" \
    RELEASE_DISPATCH_BACKOFF_SECONDS=0 \
    bash "scripts/$script" "$@" )
}

# Pre-signing era: 4 CLI archives + the checksums manifest, no bundles.
write_assets "$STATE/assets-v2.1.0" \
  webfang-x86_64-unknown-linux-gnu.tar.gz:1234 \
  webfang-aarch64-unknown-linux-gnu.tar.gz:2345 \
  webfang-aarch64-apple-darwin.tar.gz:3456 \
  webfang-x86_64-pc-windows-msvc.zip:4567 \
  SHA256SUMS.txt:89
# Signed era: the same 5 plus SBOM and notices, each with its bundle (14).
write_assets "$STATE/assets-v3.0.0" \
  webfang-x86_64-unknown-linux-gnu.tar.gz:1234 \
  webfang-x86_64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
  webfang-aarch64-unknown-linux-gnu.tar.gz:2345 \
  webfang-aarch64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
  webfang-aarch64-apple-darwin.tar.gz:3456 \
  webfang-aarch64-apple-darwin.tar.gz.sigstore.json:567 \
  webfang-x86_64-pc-windows-msvc.zip:4567 \
  webfang-x86_64-pc-windows-msvc.zip.sigstore.json:567 \
  SHA256SUMS.txt:89 \
  SHA256SUMS.txt.sigstore.json:567 \
  webfang.spdx.json:1011 \
  webfang.spdx.json.sigstore.json:567 \
  THIRD_PARTY_NOTICES.txt:1213 \
  THIRD_PARTY_NOTICES.txt.sigstore.json:567
write_assets "$STATE/assets-v7.0.0" \
  webfang-x86_64-unknown-linux-gnu.tar.gz:1234 \
  webfang-x86_64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
  webfang-aarch64-unknown-linux-gnu.tar.gz:2345 \
  webfang-aarch64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
  webfang-aarch64-apple-darwin.tar.gz:3456 \
  webfang-aarch64-apple-darwin.tar.gz.sigstore.json:567 \
  webfang-x86_64-pc-windows-msvc.zip:4567 \
  webfang-x86_64-pc-windows-msvc.zip.sigstore.json:567 \
  webfang-mcp-x86_64-unknown-linux-gnu.tar.gz:1234 \
  webfang-mcp-x86_64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
  webfang-mcp-aarch64-unknown-linux-gnu.tar.gz:2345 \
  webfang-mcp-aarch64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
  webfang-mcp-aarch64-apple-darwin.tar.gz:3456 \
  webfang-mcp-aarch64-apple-darwin.tar.gz.sigstore.json:567 \
  webfang-mcp-x86_64-pc-windows-msvc.zip:4567 \
  webfang-mcp-x86_64-pc-windows-msvc.zip.sigstore.json:567 \
  webfang-mcp-stdio-x86_64-unknown-linux-gnu.tar.gz:1234 \
  webfang-mcp-stdio-x86_64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
  webfang-mcp-stdio-aarch64-unknown-linux-gnu.tar.gz:2345 \
  webfang-mcp-stdio-aarch64-unknown-linux-gnu.tar.gz.sigstore.json:567 \
  webfang-mcp-stdio-aarch64-apple-darwin.tar.gz:3456 \
  webfang-mcp-stdio-aarch64-apple-darwin.tar.gz.sigstore.json:567 \
  webfang-mcp-stdio-x86_64-pc-windows-msvc.zip:4567 \
  webfang-mcp-stdio-x86_64-pc-windows-msvc.zip.sigstore.json:567 \
  SHA256SUMS.txt:89 \
  SHA256SUMS.txt.sigstore.json:567 \
  webfang.spdx.json:1011 \
  webfang.spdx.json.sigstore.json:567 \
  THIRD_PARTY_NOTICES.txt:1213 \
  THIRD_PARTY_NOTICES.txt.sigstore.json:567

# Each era's own inventory is complete for that era: no dispatch. Before the
# fix every one of these rows dispatched, which is the 33-a-day noise.
reset_state
if out="$(run_in "$ERA" ensure-release.sh v2.1.0 2>&1)"; then rc=0; else rc=$?; fi
check "pre-signing era: 5 assets -> complete (rc 0)" "0" "$rc"
case "$out" in
  *"already complete"*) check "pre-signing era: says already complete" "yes" "yes" ;;
  *) check "pre-signing era: says already complete" "yes" "no" ;;
esac
if out="$(run_in "$ERA" ensure-release.sh v3.0.0 2>&1)"; then rc=0; else rc=$?; fi
check "signed era: 7 assets + 7 bundles -> complete (rc 0)" "0" "$rc"
case "$out" in
  *"already complete"*) check "signed era: says already complete" "yes" "yes" ;;
  *) check "signed era: says already complete" "yes" "no" ;;
esac
if out="$(run_in "$ERA" ensure-release.sh v7.0.0 2>&1)"; then rc=0; else rc=$?; fi
check "current era: 15 assets + 15 bundles -> complete (rc 0)" "0" "$rc"
check "era rows -> nothing dispatched" "" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"

# Below the rebuildable floor an incomplete Release is a PERMANENT gap: the
# tree pins its own toolchain, so no dispatch can fill it. Left alone, named,
# and NOT reported as complete.
reset_state
write_assets "$STATE/assets-v2.1.0" \
  webfang-x86_64-unknown-linux-gnu.tar.gz:1234 \
  webfang-aarch64-unknown-linux-gnu.tar.gz:2345 \
  webfang-aarch64-apple-darwin.tar.gz:3456 \
  webfang-x86_64-pc-windows-msvc.zip:4567
if out="$(run_in "$ERA" ensure-release.sh v2.1.0 2>&1)"; then rc=0; else rc=$?; fi
check "legacy tag incomplete -> exit 0 (not a failure of this run)" "0" "$rc"
check "legacy tag incomplete -> NOT dispatched" "" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"
case "$out" in
  *"cannot be rebuilt"*) check "legacy tag incomplete -> named a permanent gap" "yes" "yes" ;;
  *) check "legacy tag incomplete -> named a permanent gap" "yes" "no" ;;
esac

# Same floor, no Release at all: 11 of the 33 daily dispatches were this shape.
reset_state
rm -f "$STATE/assets-v2.5.0"
if out="$(run_in "$ERA" ensure-release.sh v2.5.0 2>&1)"; then rc=0; else rc=$?; fi
check "legacy tag with no Release -> exit 0" "0" "$rc"
check "legacy tag with no Release -> NOT dispatched" "" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"

# The floor must NOT become a blanket exemption: the current era stays strict,
# and a missing bundle there is still dispatch-worthy (audit B8).
reset_state
write_assets "$STATE/assets-v7.0.0" \
  webfang-x86_64-unknown-linux-gnu.tar.gz:1234 \
  webfang-x86_64-unknown-linux-gnu.tar.gz.sigstore.json:567
if out="$(run_in "$ERA" ensure-release.sh v7.0.0 2>&1)"; then rc=0; else rc=$?; fi
check "current era missing assets -> still dispatched" "v7.0.0" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"

# The sweep must agree with the helper: legacy gaps are counted as gaps, not as
# dispatches, and not as complete. Only the current-era tag is dispatched.
reset_state
if out="$(run_in "$ERA" reconcile-releases.sh 2>&1)"; then rc=0; else rc=$?; fi
check "era sweep -> exit 0" "0" "$rc"
check "era sweep -> dispatched only the current-era tag" "v7.0.0" "$(dispatched | tr '\n' ' ' | sed 's/ $//')"
case "$out" in
  *"permanent legacy gap"*) check "era sweep -> legacy gap is announced" "yes" "yes" ;;
  *) check "era sweep -> legacy gap is announced" "yes" "no" ;;
esac
# ─── Wiring: the workflow inventory and the completeness probe must agree ───
#    The single definition of "complete" lives twice on purpose: the workflow
#    checklists (sign/verify/publish) and this probe (push path + sweep). If
#    they ever drift, one side requires an asset the other stops counting —
#    the same silent-shrink class B7 closed. Diff them as text.
WF_LIST="$(awk '/RELEASE_EXPECTED_ASSETS: \|/{f=1;next} f&&/^[A-Za-z.#-]/{exit} f&&/^[[:space:]]*$/{next} f&&/^    /{sub(/^    /,"");print}' "$REPO_ROOT/.github/workflows/release.yml" | grep . | sort)"
SC_LIST="$(sed -n '/^EXPECTED_ASSETS=(/,/^)/p' "$REPO_ROOT/scripts/ensure-release.sh" | grep -E '^  [a-zA-Z0-9]' | tr -d ' "' | sort)"
check "wiring: release.yml inventory == ensure-release.sh inventory" "" "$(diff <(printf '%s\n' "$WF_LIST") <(printf '%s\n' "$SC_LIST") | grep . || true)"
check "wiring: inventory is not empty on either side" "15 15" "$(printf '%s\n' "$WF_LIST" | grep -c .) $(printf '%s\n' "$SC_LIST" | grep -c .)"

# ═══════════════════════════════════════════════════════════════════════════════
# 12. A tag whose OWN rust-toolchain.toml pins a channel the pipeline does not
#     install is a permanent gap, not a pending dispatch (#3149, H-04, review
#     R3-01). rustup lets the tree's channel file outrank the toolchain the
#     workflow installs, so such a tag builds its cross targets where they never
#     were and dies with E0463 — three times a day, forever. The static floor
#     ($REBUILDABLE_FROM_TAG) cannot see this: v7.5.0 is ABOVE the floor and
#     still unbuildable, which is exactly the drift the constant recorded.
# ═══════════════════════════════════════════════════════════════════════════════
mkdir -p "$FIXTURE/.github/workflows"
printf '      toolchain: 1.100.0\n' >"$FIXTURE/.github/workflows/release.yml"
printf 'channel = "1.88.0"\n' >"$FIXTURE/rust-toolchain.toml"
# `git add -A` is load-bearing: rust-toolchain.toml is a NEW file, and `commit -a`
# only stages tracked paths, so without this the tag's tree has no channel file
# and the guard silently finds nothing to compare.
git -C "$FIXTURE" add -A
git -C "$FIXTURE" -c user.email=fixture@example.invalid -c user.name=fixture -c commit.gpgsign=false \
  commit -q -m "fixture: pin an older channel"
git -C "$FIXTURE" tag -a v7.5.0 -m "v7.5.0"

# Precondition, asserted rather than assumed: the tag's tree must really carry
# the older channel, or the case below would pass by luck.
check "12 fixture tag carries the channel file" 'channel = "1.88.0"' \
  "$(git -C "$FIXTURE" show v7.5.0:rust-toolchain.toml 2>/dev/null | head -1)"
check "12 fixture pipeline pin is readable" "1.100.0" \
  "$(sed -n 's/^[[:space:]]*toolchain:[[:space:]]*\([^[:space:]]*\).*/\1/p' "$FIXTURE/.github/workflows/release.yml" | head -1)"

reset_state
out="$(run_fixture ensure-release.sh v7.5.0 2>&1)"
rc=$?
check "12 tag pinning an older channel -> exit 0 (permanent gap, not a failure)" "0" "$rc"
if grep -qi 'cannot be rebuilt by the current pipeline' <<<"$out"; then
  check "12 older channel -> announces a permanent gap" "yes" "yes"
else
  check "12 older channel -> announces a permanent gap" "yes" "no"
fi
check "12 older channel -> dispatched nothing" "" "$(dispatched)"

# Control: the same tag geography with a matching channel DOES dispatch. Without
# this the case above would pass for the wrong reason (any early exit).
printf 'channel = "1.100.0"\n' >"$FIXTURE/rust-toolchain.toml"
git -C "$FIXTURE" add -A
git -C "$FIXTURE" -c user.email=fixture@example.invalid -c user.name=fixture -c commit.gpgsign=false \
  commit -q -m "fixture: match the pipeline channel"
git -C "$FIXTURE" tag -a v7.6.0 -m "v7.6.0"
reset_state
run_fixture ensure-release.sh v7.6.0 >/dev/null 2>&1 || true
check "12 matching channel -> dispatches (control)" "v7.6.0" "$(dispatched)"

# ═══════════════════════════════════════════════════════════════════════════════
# 13. A paged asset inventory (#3149, H-03). The REST default page is 30 items and
#     the current-era inventory IS 30, so a sweep that reads only page 1 calls a
#     COMPLETE release incomplete — and, once an artifact is added, a TRUNCATED
#     one complete. Both directions dispatch a rebuild of something already there.
# ═══════════════════════════════════════════════════════════════════════════════
PAGED="$STATE/assets-v8.0.0"
jq -c '.[0:14]' "$COMPLETE_ASSETS" >"$PAGED"
jq -c '.[14:]' "$COMPLETE_ASSETS" >"$PAGED.page2"
check "13 the inventory really is split in two pages" "14" \
  "$(jq 'length' "$PAGED")"

reset_state
out="$(run_fixture ensure-release.sh v8.0.0 2>&1)"
rc=$?
check "13 two pages folded -> exit 0" "0" "$rc"
if grep -q 'already complete' <<<"$out"; then
  check "13 two pages folded -> release seen as complete" "yes" "yes"
else
  check "13 two pages folded -> release seen as complete" "yes" "no"
fi
check "13 two pages folded -> dispatched nothing" "" "$(dispatched)"

# Control: with page 2 unavailable the same release looks incomplete and the
# sweep dispatches — the failure mode pagination fixes. Without this the case
# above could pass on any other early exit.
reset_state
mv "$PAGED.page2" "$PAGED.page2.off"
run_fixture ensure-release.sh v8.0.0 >/dev/null 2>&1 || true
mv "$PAGED.page2.off" "$PAGED.page2"
check "13 page 2 unavailable -> dispatches (control)" "v8.0.0" "$(dispatched)"

echo "test_release_reconcile: PASS=$PASS FAIL=$FAIL"
if (( FAIL > 0 )); then
  exit 1
fi
echo "OK: retry and sweep tag-selection behave as specified."

# ─── Squash-merge coverage rides on this CI step ────────────────────────────
# scripts/test_release_squash_dispatch.sh (webfang#1674) proves the immediate
# dispatch path on the same fixtures and fake `gh` this harness uses. It is
# invoked from here rather than from a new .github/workflows/ci.yml step so the
# coverage lands without a second edit of ci.yml; this step is the single CI
# entry point for the release hand-off semantics. Both files also run standalone:
#   bash scripts/test_release_squash_dispatch.sh
echo "--- squash-merge dispatch harness (webfang#1674)"
if ! bash "$REPO_ROOT/scripts/test_release_squash_dispatch.sh"; then
  echo "FAILED: test_release_squash_dispatch.sh (squash-merged Release PR dispatch)"
  exit 1
fi
