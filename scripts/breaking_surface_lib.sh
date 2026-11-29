#!/usr/bin/env bash
# breaking_surface_lib.sh — the breaking-marker surface matrix, in ONE place.
#
# #2328. Two consumers apply the same invariant and must never drift:
#
#   - scripts/merge-when-green.sh   (local defense in depth, #2320/#2327)
#   - scripts/check_breaking_surface.sh (the required CI check, `breaking-surface`)
#
# The matrix (measured in #2321, motivated by #2078/#2081): GitHub's squash
# subject depends on the commit count — 1 commit keeps the COMMIT subject, 2+
# keep the PR title. A merge commit keeps every branch commit and DISCARDS the
# PR title. A breaking marker is canonical only as `type!:` or `type(scope)!:`
# in a subject; it must live on the surface the merge strategy keeps.
#
# This library exports the pure parts only — the regexes, the subject
# classifier, the commit counter and the verdict function. It prints no errors
# and exits on nothing: the callers own their messaging and their exit codes
# (the script refuses with exit 5/4; the CI check turns a violation into a red
# step). Message drift between the two consumers is therefore impossible for
# the DECISION, which is the part that must never diverge.
# shellcheck shell=bash

# Canonical marker: `type!:` or `type(scope)!:`. `type!(scope):` is malformed:
# it expresses the intent but release-plz does not parse it. A `!` outside the
# header (prose) is not a marker. A `BREAKING CHANGE:` footer alone is not
# accepted: the gate requires the `!`.
canonical_subject_re='^[A-Za-z]+(\([^)]*\))?!:'
footer_re='(?im)^BREAKING[ -]CHANGE:'

# subject_kind <subject> -> canonical | malformed | none
subject_kind() {
  local subject="$1" header="${1%% *}"
  if [[ "$header" =~ $canonical_subject_re ]]; then
    printf 'canonical'
  elif [[ "$header" == *'!'* ]]; then
    printf 'malformed'
  else
    printf 'none'
  fi
}

# breaking_count_commits <commits-json> ->
#   "<n_commits>\t<n_canonical>\t<n_malformed>\t<n_footer>"
#
# commits-json is the array the consumers assemble, each element carrying
# `messageHeadline` and `messageBody` (the fields the classification reads).
# Callers shape-validate BEFORE counting: a zero-commit or malformed array is
# a fail-closed case at their boundary, never a silent "2+ commits" default.
breaking_count_commits() {
  local commits_json="$1"
  # shellcheck disable=SC2016  # $canon/$footer are jq variables passed with --arg
  printf '%s' "$commits_json" | jq -r \
    --arg canon "$canonical_subject_re" --arg footer "$footer_re" '
      def header: (. // "") | split(" ")[0];
      def canonical: header | test($canon);
      def malformed: (header | test($canon) | not) and (header | contains("!"));
      def footer: (. // "") | test($footer);
      (. // []) as $c
      | [
          ($c | length),
          ([$c[] | select((.messageHeadline // "") | canonical)] | length),
          ([$c[] | select((.messageHeadline // "") | malformed)] | length),
          ([$c[] | select((.messageBody // "") | footer)] | length)
        ] | @tsv
    '
}

# breaking_verdict <strategy> <n_commits> <title_kind> <n_canonical> <n_malformed> <n_footer>
#
# Prints exactly one verdict token and exits 0:
#
#   ok                   the kept surface carries a canonical marker, or
#                        nothing declares a break at all
#   commit-malformed     a kept commit subject has a `!` but is malformed
#                        (`type!(scope):`); refused under every strategy
#   commit-footer        a kept commit declares the break only with a
#                        `BREAKING CHANGE:` footer; refused under every strategy
#   title-malformed-n1   squash N=1: malformed title marker (title is dropped)
#   title-only-n1        squash N=1: the `!` lives only in the title
#                        (#2078's shape; the title is the dropped surface)
#   title-malformed-n2   squash N=2+: malformed title marker (title is kept)
#   commit-only-squash   squash N=2+: the `!` lives only in the commits, which
#                        the squash collapses into the title
#   title-only-merge     merge/rebase: the `!` lives only in the title, which a
#                        merge commit discards
#
# The verdict order IS the priority: a canonical marker on the kept surface
# wins, then the loud malformations, then the lost-surface cases. Both
# consumers must map every token; an unmapped token is a bug in the consumer,
# not a pass.
breaking_verdict() {
  local strategy="$1" n_commits="$2" title_kind="$3"
  local n_canonical="$4" n_malformed="$5" n_footer="$6"

  if [[ "$strategy" == "squash" ]]; then
    if (( n_commits == 1 )); then
      if (( n_canonical > 0 )); then
        printf 'ok'; return 0
      fi
      if (( n_malformed > 0 )); then
        printf 'commit-malformed'; return 0
      fi
      if (( n_footer > 0 )); then
        printf 'commit-footer'; return 0
      fi
      if [[ "$title_kind" == "malformed" ]]; then
        printf 'title-malformed-n1'; return 0
      fi
      if [[ "$title_kind" != "none" ]]; then
        printf 'title-only-n1'; return 0
      fi
      printf 'ok'; return 0
    fi
    # 2+ commits: the PR title is the squash subject.
    if [[ "$title_kind" == "canonical" ]]; then
      printf 'ok'; return 0
    fi
    if [[ "$title_kind" == "malformed" ]]; then
      printf 'title-malformed-n2'; return 0
    fi
    if (( n_canonical > 0 || n_malformed > 0 || n_footer > 0 )); then
      printf 'commit-only-squash'; return 0
    fi
    printf 'ok'; return 0
  fi

  # MERGE (and a REBASE queue, whose commits also survive): the branch commits
  # are kept and the PR title is discarded.
  if (( n_canonical > 0 )); then
    printf 'ok'; return 0
  fi
  if (( n_malformed > 0 )); then
    printf 'commit-malformed'; return 0
  fi
  if (( n_footer > 0 )); then
    printf 'commit-footer'; return 0
  fi
  if [[ "$title_kind" != "none" ]]; then
    printf 'title-only-merge'; return 0
  fi
  printf 'ok'; return 0
}

# breaking_queue_method_from_mirror <mirror-file> <base> -> method (or empty)
#
# Reads the tracked mirror of the queue configuration (.github/merge-queue.json)
# and prints the method recorded for <base>. Prints NOTHING when the file is
# unreadable, invalid, or has no entry for <base>: the caller decides
# fail-closed. Two consumers share this reader (the CI check and the local
# guard) so they cannot drift; more than one entry for the same base prints
# every match, which no caller's method case accepts — a duplicated base is
# therefore a fail-closed outcome too, not a silent pick.
breaking_queue_method_from_mirror() {
  local mirror_file="$1" base="$2"
  jq -r --arg base "$base" '
    (.queues // [])[]? | select((.base // "") == $base) | (.method // "")
  ' "$mirror_file" 2>/dev/null || true
}

# breaking_queue_method_live <owner/name> <base> -> method (or empty)
#
# The SAME GraphQL read scripts/merge-when-green.sh performs at the merge
# boundary, so the check decides on the configuration the queue will actually
# apply — not on a mirror that can drift from it (T20c #3125, finding (c)). The
# reader is additive: breaking_queue_method_from_mirror keeps its signature, and
# merge-when-green.sh keeps its own call site untouched.
#
# Prints NOTHING and returns 0 when the live read is unavailable: GITHUB_TOKEN
# as an integration answers FORBIDDEN on Repository.mergeQueue.configuration
# (#2412), and `gh` may be absent or offline. The caller then falls back to the
# tracked mirror. An unavailable read is never a method, and worst of all never a
# guessed one — the method decides WHICH surface is kept. A raw GraphQL error
# body printed on stdout is NOT an answer either, even when gh exits 0: only a
# known method token is accepted.
breaking_queue_method_live() {
  local repo="$1" base="$2" owner name answer
  owner="${repo%%/*}"
  name="${repo#*/}"
  [[ -n "$repo" && -n "$owner" && -n "$name" && "$name" != "$repo" && -n "$base" ]] || return 0
  command -v gh >/dev/null 2>&1 || return 0
  # shellcheck disable=SC2016  # $owner/$repo/$branch are GraphQL variables
  local query='query($owner:String!,$repo:String!,$branch:String!){repository(owner:$owner,name:$repo){mergeQueue(branch:$branch){configuration{mergeMethod}}}}'
  answer="$(gh api graphql \
    -f query="$query" \
    -F owner="$owner" -F repo="$name" -F branch="$base" \
    --jq '.data.repository.mergeQueue.configuration.mergeMethod // empty' 2>/dev/null)" || return 0
  case "$answer" in
    SQUASH|MERGE|REBASE) printf '%s\n' "$answer" ;;
    *) return 0 ;;
  esac
  return 0
}
