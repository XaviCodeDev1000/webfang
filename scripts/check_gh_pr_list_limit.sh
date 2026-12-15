#!/usr/bin/env bash
# check_gh_pr_list_limit.sh
#
# CI gate for one silent-truncation class (A-4z Z9): a `gh pr list`
# invocation with no explicit `--limit` reads gh's default window (30) and
# quietly loses every PR beyond it — measured shape: release lookups in
# scripts/apply_release_pins.sh and scripts/declare_pending_publication.sh
# deciding "no Release PR exists" from an arbitrary first page. This gate
# FAILS on any `gh pr list` invocation under `scripts/` +
# `.github/workflows/` whose own command segment carries no `--limit`
# token (spaced or `=`-joined). It is silent and green otherwise.
#
# WHAT THIS GATE IS NOT
#
# This is a statement-shape check over shell/YAML text, not a proof, in
# the same shape as scripts/check_nextest_invocation_lint.sh:
#   * Matching is per command SEGMENT, in this order: (1) backslash
#     continuations are joined into one logical line, (2) quoted spans and
#     an inline `#` comment outside quotes are stripped, (3) the logical
#     line is split at shell operators (`&&`, `||`, `;`, `|`), (4) the
#     invocation regex fires only when a segment holds BOTH a
#     `gh pr list` command token AND no `--limit` token. Step 1 is
#     load-bearing: these call sites put `--jq` on the continuation line,
#     so a `--limit` there shares no physical line with `gh pr list`.
#     Step 2 is what keeps MESSAGES from firing: `err "gh pr list failed"`
#     and `echo "gh pr list ..."` have their quoted text removed before
#     matching, a full-line `#` comment is ignored outright, and a YAML
#     step `- name:` line is a label that never executes, so it is
#     ignored too (its following `run:` lines are not).
#   * The composition is fail-closed where it matters: `--limit` belonging
#     to ANOTHER command on the same line (`gh pr list ...; echo
#     --limit 5`) never excuses the unflagged segment, and a token like
#     `--limitations` is not a limit (full-token match).
#   * Declared known limits: an apostrophe inside an unquoted word opens
#     a quote span for the rest of the line (a `gh pr list` after it on
#     that line is missed); a `--limit` assembled by variable expansion
#     (`"$LIMIT_FLAG"`) is invisible to a text scan and must be spelled
#     out at the call site — which is the point of the gate.
#   * Only `gh pr list` is in scope. `gh issue list`, `gh run list` and
#     friends have their own windows and their own call-site reasons;
#     this gate does not generalize silently to them.
#   * This script and its harness contain the banned pattern as literals,
#     so both exclude themselves by basename (see SELF below).
#
# `scripts/tests/test_check_gh_pr_list_limit.sh` proves every rule FIRES
# on fixtures and passes on the real tree; a grep that cannot fail is not
# a gate.
#
# Scope: *.sh under scripts/, *.yml/*.yaml under .github/workflows/, at or
# above the repo root. Override the root with
# CHECK_GH_PR_LIST_LIMIT_ROOT (the harness does).

set -euo pipefail

ROOT="${CHECK_GH_PR_LIST_LIMIT_ROOT:-$(git rev-parse --show-toplevel)}"
SELF_CHECK="check_gh_pr_list_limit.sh"
SELF_HARNESS="test_check_gh_pr_list_limit.sh"

# Fail CLOSED on missing scan dirs: a tree without scripts/ or
# .github/workflows/ is not a clean tree, it is a broken invocation.
if [ ! -d "$ROOT/scripts" ] || [ ! -d "$ROOT/.github/workflows" ]; then
  echo "check_gh_pr_list_limit.sh: FAILED — scan dirs not found under $ROOT" >&2
  exit 1
fi

# One awk process for the whole file list, passed as ARGUMENTS
# (NUL-delimited, sorted) — same shape as
# scripts/check_nextest_invocation_lint.sh, for the same reason: a fork
# per line turns a one-second gate into a forty-minute one.
rc=0
# shellcheck disable=SC2016
{
  find "$ROOT/scripts" -name '*.sh' -type f -print0
  find "$ROOT/.github/workflows" \( -name '*.yml' -o -name '*.yaml' \) -type f -print0
} \
  | sort -z \
  | xargs -0 -r awk -v root="$ROOT" -v self_check="$SELF_CHECK" -v self_harness="$SELF_HARNESS" '
function basename(path,    n, parts) {
    n = split(path, parts, "/")
    return parts[n]
}
# strip_code <line> — the line with quoted spans removed and any inline
# `#` comment (outside quotes, at a word boundary) cut. Char-by-char
# because a regex cannot track quote state. Escapes are honoured inside
# double quotes only (single quotes have none in shell). The body of a
# command substitution `$(...)` opened INSIDE double quotes is code, not
# string content — `rows="$(gh pr list ...)"` is the shape both real call
# sites use, and stripping it blind would make this gate blind exactly
# where it matters (measured by the continuation case in the harness). So a
# `$(` inside double quotes suspends the quote, paren depth is tracked
# until the matching `)`, and quoting resumes after it.
BEGIN { SQ = sprintf("%c", 39) }
function strip_code(s,    out, i, c, nxt, in_s, in_d, subst) {
    out = ""
    in_s = 0
    in_d = 0
    subst = 0
    for (i = 1; i <= length(s); i++) {
        c = substr(s, i, 1)
        nxt = substr(s, i + 1, 1)
        if (in_s) {
            if (c == SQ) in_s = 0
            continue
        }
        if (in_d) {
            if (c == "\\") { i++; continue }
            if (c == "$" && nxt == "(") {
                in_d = 0
                subst++
                out = out " ("
                i++
                continue
            }
            if (c == "\"") in_d = 0
            continue
        }
        if (c == SQ) { in_s = 1; continue }
        if (c == "\"") { in_d = 1; continue }
        if (c == "#" && (i == 1 || substr(s, i - 1, 1) == " " || substr(s, i - 1, 1) == "\t")) break
        if (subst > 0 && c == "(") subst++
        else if (subst > 0 && c == ")") {
            subst--
            if (subst == 0) { in_d = 1; continue }
        }
        out = out c
    }
    return out
}
function check_segment(seg, file, lineno, logical,    code) {
    code = strip_code(seg)
    if (code ~ /(^|[ \t(`])gh[ \t]+pr[ \t]+list([ \t]|$)/ \
        && code !~ /(^|[ \t])--limit([ \t=]|$)/) {
        printf "::error file=%s,line=%d::gh pr list without an explicit --limit reads the default window of 30 and silently truncates (A-4z Z9); name the window at the call site\n      %s\n", file, lineno, logical
        failed = 1
    }
}
function flush(    n, segs, i, file) {
    if (buf == "") return
    # Full-line comments are ignored, including inside YAML `run: |`
    # blocks (a `#` there is still shell, still a comment).
    if (buf ~ /^[ \t]*#/) { buf = ""; return }
    # A YAML step `name:` is a LABEL, not an invocation: `- name: gh pr
    # list limit gate` never executes anything. The `run:` lines that
    # follow are separate logical lines and still checked (harness-pinned).
    if (buf ~ /^[ \t]*-[ \t]+name[ \t]*:/) { buf = ""; return }
    if (buf ~ /^[ \t]*$/) { buf = ""; return }
    # buf_file, not FILENAME: at a file boundary the pending logical
    # line belongs to the previous file (trailing `\` at EOF).
    file = buf_file
    sub("^" root "/", "", file)
    # Split FIRST at shell operators, then match per segment: a `--limit`
    # that belongs to another command never excuses this segment.
    n = split(buf, segs, /&&|\|\||;|\|/)
    for (i = 1; i <= n; i++) {
        check_segment(segs[i], file, startline, buf)
    }
    buf = ""
}
FNR == 1 {
    flush()
    base = basename(FILENAME)
    # Self-exclusion: this gate and its harness hold the banned pattern
    # as literals, so both skip themselves explicitly.
    skip = (base == self_check || base == self_harness)
    buf = ""
}
{
    if (skip) next
    line = $0
    sub(/\r$/, "", line)
    if (buf == "") { startline = FNR; buf_file = FILENAME }
    if (line ~ /\\[ \t]*$/) {
        sub(/\\[ \t]*$/, "", line)
        buf = buf line " "
        next
    }
    buf = buf line
    flush()
}
END {
    flush()
    exit failed
}
' || rc=$?

if [ "$rc" -ne 0 ]; then
  echo "check_gh_pr_list_limit.sh: FAILED (a gh pr list invocation carries no explicit --limit)" >&2
  exit 1
fi

echo "check_gh_pr_list_limit.sh: OK (every gh pr list invocation names its --limit window)"
