#!/usr/bin/env bash
# check_shellcheck_baseline.sh — make the shellcheck and actionlint lints
# actually gate, with a shrinking baseline per tool.
#
# === Why this file exists (audit S8) ===
# Two lints ran on every PR and neither could fail anything:
#
#   - the `repo-guards` step passed `SHELLCHECK_IGNORE=(SC2010 SC2012 SC2027
#     SC2034 SC2046 SC2086 SC2126 SC2129)` to BOTH tools, so whole finding
#     CLASSES were invisible; measured on main@1bfd57ee, all 30 lint findings
#     in the repo are one of those eight codes — not one finding outside the
#     ignore list existed, so the step could not report anything either.
#   - the same step's `.pre-commit-config.yaml` twin carries the same list.
#
# This script is the per-finding replacement: NO code is ignored, and the only
# findings that pass are the ones named in a baseline file, one line each, with
# the reason it stays. Same contract as
# scripts/check_intra_crate_direction_allowlist.txt: the list may only shrink,
# and an entry that no longer matches a finding is an ERROR (a stale exemption
# is a lie about the tree), not a tolerated line.
#
# === ONE gate, TWO tools ===
# The half that matters is the matching engine, and it is identical for both
# tools: extract findings, subtract the baselined ones, report what is left and
# what went stale. A second copy of that engine would drift from this one, so
# the actionlint half lives here too, behind `--tool actionlint`. The filename
# is the one the wiring names; `--tool` selects the half.
#
# The existing `repo-guards` steps are NOT weakened: they still run with their
# historical ignore list (that list is what keeps the SC2086-style debt inside
# workflow `run:` blocks from being re-reported on every PR). This gate is an
# ADDITIONAL pair of steps that runs both tools with no code ignored.
#
# === Finding → substance, entry → needle ===
# The two tools report differently, so each half extracts its own fields:
#
#   the shell lint (`-x -f gcc`)  `file:line:col: severity: message [SCxxxx]`
#     code      the SCxxxx
#     substance the SOURCE LINE the finding points at
#     needle    the entry's `symbol` — it must appear on that line
#
#   actionlint (`-no-color`)  `file:line:col: message [kind]`
#     code      SCxxxx for a `[shellcheck]` finding (pulled out of the nested
#               `shellcheck reported issue in this script: SCxxxx:sev:l:c:
#               <message>` shape), otherwise the finding kind itself
#               (`expression`, `syntax-check`, ...)
#     substance the finding's own message
#     needle    the entry's optional `detail` — a substring of that message.
#               Omitted ⇒ the entry matches any message for that file+code.
#
# Matching is per `path` + `code`: entries and findings of the same pair are
# consumed one-for-one, in report order, and an entry's needle must be found in
# the substance of the finding it absorbs. That is the whole stringency budget:
# a baseline is a COUNT of accepted defects per file and code, with a
# hand-written reason, and nothing else. It is deliberately not line-numbered —
# line citations rot on every edit above them (AGENTS.md), which would turn
# every unrelated insertion in this file into a false "stale entry".
#
# === Fail-closed conditions ===
# A missing linter binary, an unreadable or malformed baseline, an empty
# corpus, a linter that could not run, or a failing matching engine are all
# exit 2 with the cause named. "The tool never ran" must never be
# indistinguishable from "no findings" — the failure mode that made the old
# steps decorative.
#
# Usage:
#   bash scripts/check_shellcheck_baseline.sh                    # both halves
#   bash scripts/check_shellcheck_baseline.sh --tool shellcheck
#   bash scripts/check_shellcheck_baseline.sh --tool actionlint
#
# Binary resolution, first hit wins:
#   $SHELLCHECK_BIN / $ACTIONLINT_BIN, then the linter on PATH.
# In CI the `repo-guards` job exports the paths of the pinned, checksum-verified
# binaries it already downloads, so this gate never downloads a second copy.
# The pin is declared twice — in the CI download step and in mise.toml for
# local runs — and the two declarations are kept equal by hand; nothing
# compares them yet, so a local version drift surfaces as finding drift.
#
# Environment, for the fixture harness (scripts/tests/test_check_shellcheck_baseline.sh):
#   SC_BASELINE_ROOT          the tree to lint (default: this script's parent)
#   SC_BASELINE_SHELLCHECK    the shell baseline (default: <root>/scripts/shellcheck_baseline.txt)
#   SC_BASELINE_ACTIONLINT    the actionlint baseline (default: <root>/scripts/actionlint_baseline.txt)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${SC_BASELINE_ROOT:-$(cd "$SCRIPT_DIR/.." && pwd)}"
while [[ "$ROOT" == */ ]]; do ROOT="${ROOT%/}"; done

# The corpus. `scripts/githooks/*` has no `.sh` suffix on purpose: the three
# hooks that decide whether a commit/push is allowed (`pre-commit`,
# `pre-push`, `post-commit`) are shell with no extension, and a `*.sh` glob
# would leave the most load-bearing scripts in the tree unlinted.
# `scripts/lib/*.sh` holds production libraries the corpus scripts source or
# execute — one of them (`worktree_bootstrap.sh`) is only ever executed with
# `bash`, which `shellcheck -x` does not follow, so it must be named here to
# be linted at all. `fuzz.sh` is the repo-root fuzz driver.
#
# The patterns are QUOTED so they stay patterns: an unquoted glob in an array
# assignment expands right there, in whatever directory happened to invoke this
# script, which silently turns "lint $ROOT" into "lint the caller's tree" (that
# is exactly how the fixture harness first went red). The expansion happens
# once, below, after `cd "$ROOT"`.
SHELLCHECK_GLOBS=('scripts/*.sh' 'scripts/tests/*.sh' 'scripts/githooks/*' 'scripts/lib/*.sh' 'fuzz.sh')
# The actionlint half lints workflow files only. Composite actions under
# .github/actions/** are not passed to actionlint, so any `run:` steps they
# might grow are not covered by this gate (the only composite today has no
# `run:` steps at all).
ACTIONLINT_GLOB=".github/workflows/*.yml"

# The two shapes a maintainer has to write to accept a NEW finding. Declared
# once, next to the parsers that read them, so the message and the format
# cannot drift apart.
SHELLCHECK_ENTRY_HINT='<path>:SCxxxx:<symbol>   # <why it stays> (the symbol must appear on the finding'"'"'s line)'
ACTIONLINT_ENTRY_HINT='<path>:SCxxxx[:<part of the message>]   # <why it stays>'

WORKDIR="$(mktemp -d)"
trap 'rm -rf "$WORKDIR"' EXIT

die() {
  echo "::error::$1" >&2
  exit 2
}

TOOL="all"
usage() {
  sed -n '/^Usage:/,/^$/p' "$0"
}
while [[ $# -gt 0 ]]; do
  case "$1" in
    --tool)
      shift
      TOOL="${1:-}"
      ;;
    --tool=*) TOOL="${1#--tool=}" ;;
    -h | --help)
      usage
      exit 0
      ;;
    *) die "unknown argument '$1' (see --help)" ;;
  esac
  case "$TOOL" in
    shellcheck | actionlint | all) ;;
    *) die "--tool expects shellcheck|actionlint|all, got '$TOOL'" ;;
  esac
  shift
done

# Every path the linters print, and every path a baseline names, is RELATIVE TO
# $ROOT: that is what makes an entry mean the same thing on a developer's tree,
# in a runner's checkout and in a fixture. So the globs are expanded — and both
# tools are invoked — from inside $ROOT, never from the caller's directory.
cd "$ROOT" || die "cannot enter $ROOT"

# --- the matching engine ---------------------------------------------------------
#
# match_baseline <entries.tsv> <findings.tsv> <new.tsv> <stale.tsv>
#
# Both files are TAB separated.
#   entries   path  code  needle  baseline-line-number
#   findings  path  line  col   code  label  substance
#
# `needle` empty ⇒ wildcard (actionlint's optional detail). Otherwise the
# needle must occur in the finding's substance. Entries and findings are
# consumed one-for-one per (path, code), findings in report order and entries
# in baseline order, so the file order of two entries for the same
# (path, code) is what decides which finding each one absorbs.
match_baseline() {
  local entries="$1" findings="$2" new_out="$3" stale_out="$4"
  : > "$new_out"
  : > "$stale_out"
  awk -F'\t' -v OFS='\t' -v new_out="$new_out" -v stale_out="$stale_out" '
    FILENAME == ARGV[1] {
      # entries.tsv. NOTE: `FNR == NR` is WRONG here — an EMPTY entries file
      # makes FNR == NR true on the first record of the findings file, so every
      # finding would be read as a baseline entry and reported stale, not new.
      idx = ++entry_count
      e_path[idx] = $1
      e_code[idx] = $2
      e_needle[idx] = $3
      e_lineno[idx] = $4
      used[idx] = 0
      next
    }
    {
      picked = 0
      for (i = 1; i <= entry_count; i++) {
        if (used[i]) continue
        if (e_path[i] != $1 || e_code[i] != $4) continue
        if (e_needle[i] != "" && index($6, e_needle[i]) == 0) continue
        used[i] = 1
        picked = 1
        break
      }
      if (!picked) print $1, $2, $3, $4, $5, $6 >> new_out
    }
    END {
      for (i = 1; i <= entry_count; i++) {
        if (used[i]) continue
        print e_path[i], e_code[i], e_needle[i], e_lineno[i] >> stale_out
      }
    }
  ' "$entries" "$findings" || die "the matching engine failed on $findings: nothing below can be trusted (fail-closed)"
  return 0
}

# load_entries <baseline-file> <out.tsv> <require-symbol 0|1>
#
# One entry per non-blank, non-comment line:
#   <path>:<CODE>[:<needle>]     # reason
# The ` # reason` tail is required (whitespace, then `#`, then actual reason
# text): a bare `#` inside the KEY is legal, so a symbol such as `#2.19`
# survives the split. Comments (`#` in column 1) and blank lines are
# structure, never entries. require-symbol=1 (the shell half) additionally
# rejects an entry with no needle: without a symbol the entry would match
# any finding of its path+code instead of the one line it names.
load_entries() {
  local file="$1" out="$2" require_symbol="$3"
  [[ -r "$file" ]] || die "cannot read the baseline $file (fail-closed: an unreadable baseline is a red gate, never a green one)"
  awk -v OFS='\t' -v require_symbol="$require_symbol" '
    {
      line = $0
      sub(/^[[:space:]]+/, "", line)
      if (line == "" || substr(line, 1, 1) == "#") next
      if (!match(line, /[[:space:]]+#/)) {
        printf("::error::baseline line %d of %s has no `# reason` (%s): every accepted finding states why it stays\n", NR, FILENAME, line) > "/dev/stderr"
        bad = 1
        next
      }
      reason = substr(line, RSTART + RLENGTH)
      sub(/^[[:space:]]+/, "", reason)
      sub(/[[:space:]]+$/, "", reason)
      body = substr(line, 1, RSTART - 1)
      sub(/[[:space:]]+$/, "", body)
      if (reason == "") {
        printf("::error::baseline line %d of %s has no `# reason` (%s): every accepted finding states why it stays\n", NR, FILENAME, line) > "/dev/stderr"
        bad = 1
        next
      }
      n = split(body, parts, ":")
      if (n < 2) {
        printf("::error::baseline line %d of %s is not `path:CODE[:needle]` (%s)\n", NR, FILENAME, body) > "/dev/stderr"
        bad = 1
        next
      }
      path = parts[1]
      code = parts[2]
      needle = ""
      if (n >= 3) {
        needle = parts[3]
        for (i = 4; i <= n; i++) needle = needle ":" parts[i]
      }
      if (path == "" || code == "") {
        printf("::error::baseline line %d of %s has an empty path or code (%s)\n", NR, FILENAME, body) > "/dev/stderr"
        bad = 1
        next
      }
      if (require_symbol && needle == "") {
        printf("::error::baseline line %d of %s has no symbol (%s): a shell entry must name the symbol on the finding line, or it matches any finding of that path and code\n", NR, FILENAME, body) > "/dev/stderr"
        bad = 1
        next
      }
      print path, code, needle, NR
    }
    END { exit (bad ? 1 : 0) }
  ' "$file" > "$out" || die "the baseline $file is malformed (see the ::error lines above)"
  return 0
}

# --- reporting ---------------------------------------------------------------------

report() { # <tool> <baseline> <findings-count> <baselined-count> <new.tsv> <stale.tsv> <how-to-add>
  local tool="$1" baseline="$2" findings="$3" baselined="$4" new_file="$5" stale_file="$6" howto="$7"
  local new_count stale_count rc=0

  new_count="$(wc -l < "$new_file" | tr -d ' ')"
  stale_count="$(wc -l < "$stale_file" | tr -d ' ')"

  while IFS=$'\t' read -r path line col code label substance; do
    [[ -n "$path" ]] || continue
    printf '::error::NEW %s finding, not in %s: %s:%s:%s %s\n' "$tool" "$baseline" "$path" "$line" "$col" "$code"
    printf '::error::  %s\n' "${label//$'\n'/ }"
    printf '::error::  source: %s\n' "${substance//$'\n'/ }"
    printf '::error::  fix it, or accept it with a line like: %s\n' "$howto"
  done < "$new_file"

  while IFS=$'\t' read -r path code needle lineno; do
    [[ -n "$path" ]] || continue
    printf '::error::STALE %s baseline entry at %s line %s: %s:%s%s has no matching finding\n' \
      "$tool" "$baseline" "$lineno" "$path" "$code" "${needle:+:$needle}"
    printf '::error::  the finding is gone or changed shape, so the entry exempts nothing. Remove that exact line from %s.\n' "$baseline"
  done < "$stale_file"

  if [[ "$new_count" != "0" ]]; then
    echo "::error::$tool gate: RED ($new_count new finding(s), $baselined matched, $findings total)."
    rc=1
  fi
  if [[ "$stale_count" != "0" ]]; then
    echo "::error::$tool gate: RED ($stale_count stale baseline entr(ies) — the baseline may only shrink, and a stale entry must be deleted)."
    rc=1
  fi
  if [[ "$rc" == "0" ]]; then
    echo "OK: $tool gate holds ($findings finding(s), all baselined in $baseline)."
  fi
  return "$rc"
}

# --- shell half ------------------------------------------------------------------------
run_shellcheck() {
  local baseline="${SC_BASELINE_SHELLCHECK:-$ROOT/scripts/shellcheck_baseline.txt}"
  local bin=""
  if [[ -n "${SHELLCHECK_BIN:-}" ]]; then
    # An explicit binary is used EXCLUSIVELY: when it is not an executable file
    # the gate fails closed naming it, because a request that cannot be honoured
    # must not silently become a different binary (the check_intra_crate
    # direction gate's rule for its extractor).
    [[ -x "$SHELLCHECK_BIN" ]] || die "SHELLCHECK_BIN is set to '$SHELLCHECK_BIN' but that path is not an executable file: the shell lint never ran, so no script was checked"
    bin="$SHELLCHECK_BIN"
  else
    bin="$(command -v shellcheck || true)"
    [[ -n "$bin" ]] || die "shellcheck not found (set SHELLCHECK_BIN or put it on PATH): the shell lint never ran, so no script was checked"
  fi

  local -a files=()
  shopt -s nullglob
  # shellcheck disable=SC2206 # deliberate: an unquoted array expansion is what
  # makes each element a GLOB, which is exactly what the corpus is made of.
  files=(${SHELLCHECK_GLOBS[@]})
  shopt -u nullglob
  [[ ${#files[@]} -gt 0 ]] || die "the shellcheck corpus (scripts/*.sh, scripts/tests/*.sh, scripts/githooks/*, scripts/lib/*.sh, fuzz.sh) is empty: there is nothing to decide on (fail-closed)"

  local raw="$WORKDIR/shellcheck.raw" status=0
  "$bin" -x -f gcc "${files[@]}" > "$raw" 2>&1 || status=$?
  # The shell linter's contract: 0 = clean, 1 = findings, everything else = it
  # could not run. "Could not run" must never read as "clean".
  if [[ "$status" -gt 1 ]]; then
    cat "$raw" >&2
    die "shellcheck exited $status: the lint did not run to completion, so nothing below is trustworthy"
  fi
  if [[ "$status" -eq 1 && ! -s "$raw" ]]; then
    die "shellcheck exited 1 with no parseable output: the lint did not run to completion"
  fi

  local parsed="$WORKDIR/shellcheck.parsed" findings="$WORKDIR/shellcheck.findings"
  # `file:line:col: severity: message [SCxxxx]`
  awk -F'[:]' -v OFS='\t' '
    /^[^:]+:[0-9]+:[0-9]+: / {
      rest = $0
      sub(/^[^:]+:[0-9]+:[0-9]+: /, "", rest)
      if (!match(rest, /\[SC[0-9]+\]$/)) next
      print $1, $2, $3, substr(rest, RSTART + 1, RLENGTH - 2), rest
    }
  ' "$raw" > "$parsed" || die "could not parse the shellcheck report: nothing below can be trusted"
  # Same shape the actionlint half dies on: a non-zero exit whose output
  # parses to zero findings means the lint did not report, it does not mean
  # the corpus is clean. Without this, non-empty garbage plus an empty
  # baseline would read as "0 findings, all baselined" (exit 0).
  if [[ "$status" -ne 0 && ! -s "$parsed" ]]; then
    cat "$raw" >&2
    die "shellcheck exited $status with no parseable findings: the lint did not run to completion"
  fi
  : > "$findings"

  # Attach the source line each finding points at: that line is the substance
  # an entry's `symbol` has to appear in. One read per file, cached.
  if [[ -s "$parsed" ]]; then
    awk -F'\t' -v OFS='\t' '
      {
        if (!($1 in line_count)) {
          n = 0
          while ((getline text < $1) > 0) {
            n++
            line_text[n] = text
          }
          close($1)
          line_count[$1] = n
        }
        n = line_count[$1]
        wanted = $2 + 0
        print $1, $2, $3, $4, $5, (wanted >= 1 && wanted <= n) ? line_text[wanted] : ""
      }
    ' "$parsed" > "$findings" || die "could not attach source lines to the shellcheck findings"
  fi

  local entries="$WORKDIR/shellcheck.entries"
  load_entries "$baseline" "$entries" 1

  local new_file="$WORKDIR/shellcheck.new" stale_file="$WORKDIR/shellcheck.stale"
  match_baseline "$entries" "$findings" "$new_file" "$stale_file"

  local total baselined rc=0
  total="$(wc -l < "$findings" | tr -d ' ')"
  # "Baselined" in the report means entries that actually matched a finding:
  # total entries minus the stale ones. Counting raw entries made RED lines
  # read "30 baselined, 16 total" when 17 of the 30 matched nothing.
  baselined=$(( $(wc -l < "$entries") - $(wc -l < "$stale_file") ))
  report "shellcheck" "$baseline" "$total" "$baselined" "$new_file" "$stale_file" \
    "$SHELLCHECK_ENTRY_HINT" || rc=$?
  return "$rc"
}

# --- actionlint half -----------------------------------------------------------------
run_actionlint() {
  local baseline="${SC_BASELINE_ACTIONLINT:-$ROOT/scripts/actionlint_baseline.txt}"
  local bin=""
  if [[ -n "${ACTIONLINT_BIN:-}" ]]; then
    # Same exclusivity rule as the shell half above.
    [[ -x "$ACTIONLINT_BIN" ]] || die "ACTIONLINT_BIN is set to '$ACTIONLINT_BIN' but that path is not an executable file: the workflow lint never ran, so no workflow was checked"
    bin="$ACTIONLINT_BIN"
  else
    bin="$(command -v actionlint || true)"
    [[ -n "$bin" ]] || die "actionlint not found (set ACTIONLINT_BIN or put it on PATH): the workflow lint never ran, so no workflow was checked"
  fi

  local -a files=()
  shopt -s nullglob
  # shellcheck disable=SC2206 # deliberate glob expansion: these ARE path patterns
  files=($ACTIONLINT_GLOB)
  shopt -u nullglob
  [[ ${#files[@]} -gt 0 ]] || die "no workflow matches $ACTIONLINT_GLOB: there is nothing to decide on (fail-closed)"

  local raw="$WORKDIR/actionlint.raw" status=0
  # actionlint reports most of this tree's findings through its shellcheck
  # integration, and it SILENTLY DISABLES that integration when the binary is
  # not found — a 0-finding run that would then read as "clean" (and turn every
  # lint-backed baseline entry stale). So the shell linter is resolved here,
  # from the same place the shell half resolves it, and passed explicitly: the
  # pinned binary in CI, `shellcheck` on PATH locally.
  local sc_bin=""
  if [[ -n "${SHELLCHECK_BIN:-}" ]]; then
    [[ -x "$SHELLCHECK_BIN" ]] || die "SHELLCHECK_BIN is set to '$SHELLCHECK_BIN' but that path is not an executable file: actionlint's run: block findings never ran"
    sc_bin="$SHELLCHECK_BIN"
  else
    sc_bin="$(command -v shellcheck || true)"
    [[ -n "$sc_bin" ]] || die "shellcheck not found (set SHELLCHECK_BIN or put it on PATH): actionlint disables its shell integration silently without it, so the workflow findings would be incomplete"
  fi
  "$bin" -no-color -shellcheck "$sc_bin" "${files[@]}" > "$raw" 2>&1 || status=$?

  local findings="$WORKDIR/actionlint.findings"
  # actionlint's own failure modes are not documented as distinct exit codes,
  # so the parse decides: a non-zero exit with nothing parseable means it never
  # reported anything, which is a red gate, not a clean one.
  awk -F'\t' -v OFS='\t' '
    # Header line of a finding: `path:line:col: message [kind]`. The context
    # lines actionlint prints under it start with spaces, never with the path.
    /^[^[:space:]][^:]*:[0-9]+:[0-9]+: / {
      head = $0
      if (!match(head, /\[[a-z-]+\]$/)) next
      kind = substr(head, RSTART + 1, RLENGTH - 2)
      body = substr(head, 1, RSTART - 1)
      sub(/[[:space:]]+$/, "", body)
      n = split(body, parts, ":")
      rest = body
      sub(/^[^:]+:[0-9]+:[0-9]+:[[:space:]]*/, "", rest)
      code = kind
      detail = rest
      if (kind == "shellcheck" && match(rest, /SC[0-9]+:[a-z]+:[0-9]+:[0-9]+: /)) {
        split(substr(rest, RSTART, RLENGTH - 2), sc, ":")
        code = sc[1]
        detail = substr(rest, RSTART + RLENGTH)
      }
      print parts[1], parts[2], parts[3], code, rest, detail
    }
  ' "$raw" > "$findings" || die "could not parse the actionlint report: nothing below can be trusted"
  if [[ "$status" -ne 0 && ! -s "$findings" ]]; then
    cat "$raw" >&2
    die "actionlint exited $status and printed no parseable finding: the workflow lint did not run to completion"
  fi

  local entries="$WORKDIR/actionlint.entries"
  # The actionlint half keeps its optional detail: the needle is a substring
  # of the finding message, and omitting it matches any message of that
  # path+code. That weaker match is documented in the baseline header.
  load_entries "$baseline" "$entries" 0

  local new_file="$WORKDIR/actionlint.new" stale_file="$WORKDIR/actionlint.stale"
  match_baseline "$entries" "$findings" "$new_file" "$stale_file"

  local total baselined rc=0
  total="$(wc -l < "$findings" | tr -d ' ')"
  baselined=$(( $(wc -l < "$entries") - $(wc -l < "$stale_file") ))
  report "actionlint" "$baseline" "$total" "$baselined" "$new_file" "$stale_file" \
    "$ACTIONLINT_ENTRY_HINT" || rc=$?
  return "$rc"
}

# --- dispatch -------------------------------------------------------------------------
#
# 0 = every finding is baselined (or there are none); 1 = a new finding or a
# stale entry; 2 = the gate never ran (already named on stderr by `die`).
# The halves are dispatched WITHOUT relying on errexit alone: under `set -e`,
# wrapping a function call in `cmd || rc=$?` disables errexit for its entire
# body, which is exactly how a failed linter would turn into a green gate. So
# errexit is released explicitly for each half and its return code is checked.
rc=0
half_rc=0

if [[ "$TOOL" == "shellcheck" || "$TOOL" == "all" ]]; then
  set +e
  run_shellcheck
  half_rc=$?
  set -e
  case "$half_rc" in
    0) ;;
    1) rc=1 ;;
    *) exit 2 ;;
  esac
fi

if [[ "$TOOL" == "actionlint" || "$TOOL" == "all" ]]; then
  set +e
  run_actionlint
  half_rc=$?
  set -e
  case "$half_rc" in
    0) ;;
    1) rc=1 ;;
    *) exit 2 ;;
  esac
fi

exit "$rc"
