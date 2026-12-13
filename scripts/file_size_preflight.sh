#!/usr/bin/env bash
# file_size_preflight.sh -- the measurement/decision tool of the file-size
# policy v3 (umbrella #2584, phase F1a; ODD odd/tasks/file-size-preflight.md).
#
# The ratchet guard (check_file_size.sh) asks "is this file LEGAL". The
# preflight asks "what IS it, and what will a cut COST". Both answers used to
# live in prose, and the prose was wrong every time it was measured
# (crawl_loop "~490" vs 312, engine.rs 4063 vs 4064): until F1a no new split
# opens without this tool (policy 4.3).
#
# WHAT IT EMITS (--format, TAB separated, one fact per line): every number
# carries value, unit and the command that reproduces it ON THE SAME LINE
# (policy 6: every number carries its unit and the command that produces it
# on the same line). Indeterminable facts say "indeterminate" and carry a note:
# "0 commits" and "cannot know" are different facts. The inline-tests span is
# LEXED (strings, chars, comments and lifetimes do not move it), never
# brace-counted; an unbalanced file reports its span as indeterminate instead
# of inventing one.
#
# DIFF_BUDGET (P) -- the constant of policy 6: an ADVISORY diff warning,
# strict comparator, never blocks, moves DOWN only by amendment. A political
# election (not a derived value): the four diffs measured by the 2026-11-17
# review, cited on eea59eaa:
#   2246 (add+del) #2901 · 3018 #2896 · 3933 #2856 · 5101 #2893
# The PR-count formula is policy 6: prs = ceil(2 * moved / P).
#
# Exit codes: 0 ok · 1 tool failure (named cause) · 3 ratchet violation
# (--simulate) · 4 defective plan (--simulate, named) · 64 usage (EX_USAGE).
# (2 is reserved by the policy for file_size_done.sh's "parked" — issue #2928.)
#
# HERMETIC: nothing is ever written into the measured tree (all scratch lives
# in a mktemp dir). The corpus is NOT re-implemented: the find expression is
# extracted from check_file_size.sh at runtime; one corpus, one owner.
#
# The baseline is read through ONE embedded python3 reader (the guard's own
# pattern: named statuses, fail-closed). exceptions is a CLASSIFICATION signal
# only; it never exonerates a file from the limit (policy 5 and 7).

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BASELINE="$ROOT/scripts/quality-baselines.json"
GUARD="$ROOT/scripts/check_file_size.sh"

# Policy 6: see the header comment. Strictly `>` (like the guard), advisory.
DIFF_BUDGET=3000

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

declare -A GF=()      # ROOT-relative path -> grandfathered cap
declare -A EXC=()     # ROOT-relative path -> declared exception reason
declare -A PLAN_MOVED=()
declare -A PLAN_FROM=()
declare -A PLAN_TO=()
declare -A PLAN_HEADER=()
declare -A PLAN_CLIPPED=()

usage() {
  cat <<'USAGE'
Usage: bash scripts/file_size_preflight.sh [mode]

  (no arguments)        the budget block P (what ci.yml runs: --budget)
  --format <path>       the measurement block for one file (repo-relative path, as the guard spells it)
  --simulate <plan>...  with --format <source>: computes the cut; plan <dest>:<FROM>-<TO>[:header=<N>]
  --glue <file>=<N>     with --simulate: NON-moved lines the split adds to that file
                        (imports, re-exports; the file is the source or a plan destination)
  --corpus-literal      the guard's find expression, byte for byte
  --lex-span <path>     one SPAN line per top-level braced mod: start:end (1-based,
                        inclusive, attribute run included) and the mod's name; or
                        INDETERMINATE with the reason. The span question's single
                        owner: split_tests.sh (F2) consumes it — no second lexer.
  --help                this help

Modes: --format --simulate --corpus-literal --budget --lex-span; units are lines/commits/attrs/PRs.
Exit codes: 0 ok · 1 tool failure · 3 ratchet violation (--simulate) · 4 defective plan (--simulate) · 64 usage (EX_USAGE)
USAGE
}

die_tool() {   # rc=1: the tool cannot answer, with a NAMED cause
  printf 'error: %s\n' "$1" >&2
  exit 1
}

usage_error() {  # rc=64 (EX_USAGE): 2 is reserved by the policy for
                 # file_size_done.sh's "parked" verdict (issue #2928)
  printf 'error: %s\n' "$1" >&2
  usage >&2
  exit 64
}

emit2() { printf '%s\t%s\n' "$1" "$2"; }
emit4() { printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4"; }
emit5() { printf '%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" "$5"; }  # the plan rows' note column (issue #2928)

# --- the corpus lives in the guard ---------------------------------------------
#
# extract_corpus: pulls the find expression out of check_file_size.sh VERBATIM
# (the same line the harness extracts), so the two tools can never drift. A
# guard whose line changed shape is a tool failure, never a re-implementation.
extract_corpus() {
  [ -f "$GUARD" ] || die_tool "guard $GUARD not found: the preflight's corpus lives in the guard and is never re-implemented"
  # the sed programs below keep \$ROOT literal ON PURPOSE: it is the guard's
  # own text being extracted, not an expansion.
  # shellcheck disable=SC2016
  EXEC_FIND="$(sed -n 's/^ *if ! \(find "\$ROOT\/crates" .*-print0\) \\$/\1/p' "$GUARD" | head -1)"
  [ -n "${EXEC_FIND:-}" ] || die_tool "could not extract the find expression from $GUARD (its shape changed): the corpus is never re-implemented; update the extraction together with the guard"
  # shellcheck disable=SC2016
  CORPUS_LITERAL="$(printf '%s' "$EXEC_FIND" | sed 's/find "\$ROOT\/crates"/find crates/; s/ -print0$//')"
}

CORPUS_READY=0

# ensure_corpus: runs the guard's find ONCE, NUL-safe into scratch. A find
# that fails is a tool failure (fail-closed), never "not in corpus".
ensure_corpus() {
  [ "$CORPUS_READY" -eq 1 ] && return 0
  eval "$EXEC_FIND" > "$WORK/corpus.nul" 2>/dev/null || die_tool "find failed over crates/: the corpus cannot be measured (fail-closed)"
  CORPUS_READY=1
}

# corpus_contains <rel>: 0 if <rel> is in the guard's corpus.
corpus_contains() {
  ensure_corpus
  local f
  while IFS= read -r -d '' f; do
    [ "${f#"$ROOT"/}" = "$1" ] && return 0
  done < "$WORK/corpus.nul"
  return 1
}

# --- the single baseline reader -------------------------------------------------
#
# One embedded python3 reader (the guard's own pattern: one reader, named
# statuses, fail-closed) fills WORK/gf.tsv ("path<TAB>count") and WORK/exc.tsv
# ("path<TAB>reason").
baseline_read() {
  local raw status
  local py3_rc=0
  raw="$(python3 -I - "$BASELINE" "$WORK/gf.tsv" "$WORK/exc.tsv" <<'PY'
import json
import sys


def emit(status, value=""):
    print("%s\t%s" % (status, value))
    sys.exit(0)


path, og, oe = sys.argv[1], sys.argv[2], sys.argv[3]
try:
    with open(path) as fh:
        data = json.load(fh)
except FileNotFoundError:
    emit("MISSING_FILE", path)
except OSError as exc:
    emit("UNREADABLE", str(exc))
except ValueError as exc:
    emit("BAD_JSON", str(exc))
if not isinstance(data, dict) or "file_size_rust" not in data:
    emit("MISSING_KEY", "file_size_rust")
ratchet = data["file_size_rust"]
if not isinstance(ratchet, dict):
    emit("NOT_AN_OBJECT", "file_size_rust")
if "hard_limit" not in ratchet:
    emit("MISSING_HARD_LIMIT", "file_size_rust.hard_limit")
limit = ratchet["hard_limit"]
if isinstance(limit, bool) or not isinstance(limit, int):
    emit("HARD_LIMIT_NOT_INT", repr(limit))
gf = ratchet.get("grandfathered")
if not isinstance(gf, dict):
    emit("GRANDFATHERED_NOT_OBJECT", "file_size_rust.grandfathered")
for key, value in gf.items():
    if isinstance(value, bool) or not isinstance(value, int):
        emit("ENTRY_NOT_INT", "%s=%r" % (key, value))
exc = ratchet.get("exceptions", {})
if not isinstance(exc, dict):
    emit("EXCEPTIONS_NOT_OBJECT", "file_size_rust.exceptions")
with open(og, "w") as out:
    for key in sorted(gf):
        out.write("%s\t%s\n" % (key, gf[key]))
with open(oe, "w") as out:
    for key in sorted(exc):
        out.write("%s\t%s\n" % (key, exc[key]))
emit("OK", str(limit))
PY
)" || py3_rc=$?
  if [ "$py3_rc" -ne 0 ] && [ -z "$raw" ]; then
    die_tool "python3 failed silently (rc=$py3_rc): the preflight never invents a measurement without its reader (fail-closed)"
  fi
  status="${raw%%$'\t'*}"
  case "$status" in
    OK) BASELINE_LIMIT="${raw#*$'\t'}" ;;
    MISSING_FILE) die_tool "baseline file not found: $BASELINE" ;;
    UNREADABLE) die_tool "cannot read the baseline $BASELINE: ${raw#*$'\t'}" ;;
    BAD_JSON) die_tool "the baseline $BASELINE is not valid JSON: ${raw#*$'\t'}" ;;
    *) die_tool "the baseline $BASELINE cannot be read ($status): ${raw#*$'\t'}" ;;
  esac
}

load_baseline_maps() {
  local p c r
  while IFS=$'\t' read -r p c; do
    [ -n "$p" ] && GF["$p"]="$c"
  done < "$WORK/gf.tsv"
  while IFS=$'\t' read -r p r; do
    [ -n "$p" ] && EXC["$p"]="$r"
  done < "$WORK/exc.tsv"
}

# --- the inline-tests span lexer -------------------------------------------------
#
# lex_span <abs-path> [named]: prints "SPANS<TAB>s:e s:e ...<TAB>total" (1-based,
# inclusive) or "INDETERMINATE<TAB><reason>". The aggregate counts ONLY mods
# whose attribute run carries a test cfg predicate (#2958: a top-level braced
# PRODUCTION mod is production lines, never inline tests); each counted span
# starts at its attribute run and closes at the mod's closing brace. Strings,
# byte strings, raw strings, comments and lifetimes never move it. With the
# second argument "named", prints instead one "SPAN<TAB>start:end<TAB><name>"
# line per top-level braced TEST mod — the same predicate (the --lex-span
# mode's contract; split_tests.sh selects by name from these spans and
# re-verifies with the same rule) — plus one "NOTTEST<TAB>start:end<TAB><name>"
# line per braced non-test mod, so a consumer can tell "exists but carries
# no cfg(test)" apart from "does not exist".
lex_span() {
  python3 -I - "$1" "${2:-}" <<'PY'
import re
import sys

path = sys.argv[1]
NAMED = len(sys.argv) > 2 and sys.argv[2] == "named"
try:
    with open(path, encoding="utf-8", errors="replace") as fh:
        text = fh.read()
except OSError as exc:
    print("INDETERMINATE\t%s" % exc)
    sys.exit(0)

lines = text.split("\n")
if lines and lines[-1] == "":
    lines.pop()

CODE, LC, BC, STR, RAW = range(5)
STATE_NAMES = {
    BC: "block comment", STR: "string", RAW: "raw string",
}
state = CODE
raw_hashes = 0
block_depth = 0
depth = 0
reason = None

row_code = []
row_start = []
row_end = []

for raw_line in lines:
    start = depth
    buf = []
    i = 0
    L = raw_line
    m = len(L)
    while i < m:
        c = L[i]
        if state == CODE:
            if c == "/" and i + 1 < m and L[i + 1] == "/":
                state = LC
                buf.append(" " * (m - i))
                i = m
                continue
            if c == "/" and i + 1 < m and L[i + 1] == "*":
                state = BC
                block_depth = 1
                buf.append("  ")
                i += 2
                continue
            if c == '"':
                state = STR
                buf.append(" ")
                i += 1
                continue
            if c in ("r", "b"):
                k = i
                is_raw = False
                if L[k] == "b":
                    k += 1
                if k < m and L[k] == "r":
                    k += 1
                    is_raw = True
                if is_raw and k < m:
                    # r"..." (0 hashes) or r#*"..."#* : the hash run sits
                    # BETWEEN the r and the quote (r#"{ ... }"# — the JSON-in-
                    # raw-string shape). No escapes inside; the closing mark
                    # is '"' plus the same run. Multi-line: RAW persists.
                    hh = 0
                    while k + hh < m and L[k + hh] == "#":
                        hh += 1
                    if k + hh < m and L[k + hh] == '"':
                        state = RAW
                        raw_hashes = hh
                        buf.append(" " * (k + hh + 1 - i))
                        i = k + hh + 1
                        continue
                elif k < m and L[k] == '"':
                    state = STR  # b"..." : escapes apply
                    buf.append(" " * (k + 1 - i))
                    i = k + 1
                    continue
                buf.append(c)
                i += 1
                continue
            if c == "'":
                # char literals are consumed INLINE (they never span lines, so
                # no state is entered); anything that is not a complete literal
                # is a lifetime, and the quote itself is not a brace.
                if i + 1 < m and L[i + 1] == "\\":
                    if i + 3 < m and L[i + 3] == "'" and L[i + 2] != "u":
                        buf.append("    ")
                        i += 4
                        continue
                    if i + 3 < m and L[i + 2] == "u" and L[i + 3] == "{":
                        close = L.find("}", i + 4)
                        if close != -1 and close + 1 < m and L[close + 1] == "'":
                            buf.append(" " * (close + 2 - i))
                            i = close + 2
                            continue
                    i += 1  # a lifetime, not a char literal
                    buf.append(" ")
                    continue
                if i + 2 < m and L[i + 2] == "'":
                    buf.append("   ")
                    i += 3
                    continue
                i += 1  # a lifetime: the quote itself is not a brace
                buf.append(" ")
                continue
            if c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth < 0:
                    reason = "closing brace without an opener"
            buf.append(c)
            i += 1
        elif state == LC:
            buf.append(" " * (m - i))
            i = m
            continue
        elif state == BC:
            j = i
            while j < m:
                if L[j] == "/" and j + 1 < m and L[j + 1] == "*":
                    block_depth += 1
                    j += 2
                elif L[j] == "*" and j + 1 < m and L[j + 1] == "/":
                    block_depth -= 1
                    j += 2
                    if block_depth == 0:
                        state = CODE
                        break
                else:
                    j += 1
            buf.append(" " * (min(j, m) - i))
            i = min(j, m)
            continue
        elif state == STR:
            j = i
            while j < m:
                if L[j] == "\\":
                    j += 2
                    continue
                if L[j] == '"':
                    j += 1
                    state = CODE
                    break
                j += 1
            buf.append(" " * (min(j, m) - i))
            i = min(j, m)
            continue
        elif state == RAW:
            j = i
            while j < m:
                if L[j] == '"':
                    h = 0
                    while j + 1 + h < m and L[j + 1 + h] == "#":
                        h += 1
                    if h == raw_hashes:
                        j = j + 1 + h
                        state = CODE
                        break
                j += 1
            buf.append(" " * (min(j, m) - i))
            i = min(j, m)
            continue
    row_code.append("".join(buf))
    row_start.append(start)
    row_end.append(depth)
    if state == LC:  # a line comment ends at the newline
        state = CODE

if depth != 0 or state in (BC, STR, RAW) or reason is not None:
    reason = reason or "the file ends in an unclosed state (%s)" % STATE_NAMES.get(
        state, "brace depth %d" % depth
    )
    print("INDETERMINATE\t%s" % reason)
    sys.exit(0)

mod_re = re.compile(r"^\s*(pub(\s*\([a-zA-Z ]+\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{\s*$")
attr_re = re.compile(r"^\s*#\[.*\]\s*$")
spans = []
for idx, code in enumerate(row_code):
    if row_start[idx] != 0 or row_end[idx] != 1:
        continue
    mod_match = mod_re.match(code)
    if not mod_match:
        continue
    end = None
    for j in range(idx + 1, len(row_code)):
        if row_end[j] == 0:
            end = j
            break
    if end is None:
        print("INDETERMINATE\tthe mod on line %d opens braces that never close" % (idx + 1))
        sys.exit(0)
    a = idx
    while a - 1 >= 0 and attr_re.match(row_code[a - 1]):
        a -= 1
    spans.append((a, end, mod_match.group(3), idx))

# The ONE cfg(test) predicate (#2958): the aggregate, the named mode and
# split_tests.sh's verification classify a mod as test by the same rule the
# extractor uses — cfg(test), cfg(all(test, …)) and cfg(any(test, …)) count
# (recursively); cfg(not(test)) and name=value predicates (feature = "…")
# never do. The old regex stopped at the first `)`, so every all(…) mod was
# misclassified as production here while the extractor excluded it.
def _cfg_items(pred):
    items = []
    depth = 0
    cur = ""
    for ch in pred:
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        if ch == "," and depth == 0:
            items.append(cur)
            cur = ""
        else:
            cur += ch
    items.append(cur)
    return items


def _mentions_test(pred):
    for part in _cfg_items(pred):
        p = part.strip()
        if p == "test":
            return True
        for kw in ("all(", "any("):
            if p.startswith(kw) and p.endswith(")"):
                if _mentions_test(p[len(kw) : -1]):
                    return True
    return False


def is_test_cfg_attr(code):
    m = re.match(r"^\s*#\[\s*cfg\s*\((.*)\)\s*\]\s*$", code)
    return bool(m and _mentions_test(m.group(1)))


# the aggregate (--format) counts ONLY test-attributed mods as inline tests
# (#2958): a top-level braced production mod is production lines.
test_spans = []
nontest_spans = []
for (a, e, nm, mod_idx) in spans:
    if any(is_test_cfg_attr(row_code[k]) for k in range(a, mod_idx)):
        test_spans.append((a, e, nm))
    else:
        nontest_spans.append((a, e, nm))

if NAMED:
    # the --lex-span contract: one SPAN line per top-level braced TEST mod,
    # by the same predicate the aggregate counts with (split_tests.sh
    # selects by name from these and re-verifies with the same rule). A
    # braced mod that is NOT a test mod is still reported, as NOTTEST, so
    # a consumer can tell "exists but is not cfg(test)" apart from "does
    # not exist" instead of conflating both into a missing name.
    for (a, e2, name) in test_spans:
        print("SPAN\t%d:%d\t%s" % (a + 1, e2 + 1, name))
    for (a, e2, name) in nontest_spans:
        print("NOTTEST\t%d:%d\t%s" % (a + 1, e2 + 1, name))
    sys.exit(0)

# a bare #[test] FUNCTION outside the cfg(test) mod spans (depth 0) means the
# inline-test figure would UNDERCOUNT: the fn's lines are tests the span never
# covered. A determinate-but-wrong number is worse than none: the span goes
# indeterminate with the offender's line. cfg(test) attrs gating a declared
# `mod` or a `use` do NOT undercount this file (the tests live elsewhere /
# nothing is added here), so only fn-shaped items fire the guard. The scan
# covers the whole top level, not just the tail after the last span: a bare
# test fn BEFORE the first test mod undercounts exactly the same.
test_attr_re = re.compile(r"^\s*#\[\s*test\s*\]$")
fn_re = re.compile(r"^\s*(pub(\s*\([a-zA-Z ]+\))?\s+)?(async\s+)?fn\b")
idx = 0
while idx < len(row_code):
    if row_start[idx] == 0:
        code = row_code[idx]
        if test_attr_re.match(code):
            print(
                "INDETERMINATE\tline %d has a bare #[test] fn OUTSIDE the cfg(test) mod spans: the inline-tests total would undercount"
                % (idx + 1)
            )
            sys.exit(0)
        if is_test_cfg_attr(code):
            j = idx + 1
            while j < len(row_code) and (attr_re.match(row_code[j]) or not row_code[j].strip()):
                j += 1
            if j < len(row_code) and fn_re.match(row_code[j]):
                print(
                    "INDETERMINATE\tline %d has a #[cfg(test)] fn OUTSIDE the cfg(test) mod spans: the inline-tests total would undercount"
                    % (idx + 1)
                )
                sys.exit(0)
            idx = j  # mod/use items: no undercount here, keep scanning
    idx += 1

if not test_spans:
    print("SPANS\t\t0")
    sys.exit(0)

pairs = " ".join("%d:%d" % (s + 1, e + 1) for (s, e, _name) in test_spans)
total = sum(e - s + 1 for (s, e, _name) in test_spans)
print("SPANS\t%s\t%d" % (pairs, total))
PY
}

# range_cmd <rel> <s-e ...> -- a command reproducing the summed line count of
# 1-based inclusive ranges; the single-range form stays plain awk.
range_cmd() {
  local rel="$1"
  shift
  if [ "$#" -eq 0 ]; then
    printf "awk 'NR>=1 && NR<=0' '%s' | wc -l" "$rel"
    return 0
  fi
  local parts=() seg
  for seg in "$@"; do
    parts+=("awk 'NR>=${seg%%-*} && NR<=${seg##*-}' '$rel'")
  done
  if [ "${#parts[@]}" -eq 1 ]; then
    printf '%s | wc -l' "${parts[0]}"
  else
    printf '( %s ) | wc -l' "$(printf '%s; ' "${parts[@]}" | sed 's/; $//')"
  fi
}

# --- argument parsing ------------------------------------------------------------

MODE="budget"
FORMAT_PATH=""
LEXSPAN_PATH=""
PLAN_ARGS=()
GLUE_ARGS=()

while [ $# -gt 0 ]; do
  case "$1" in
    --format)
      [ $# -ge 2 ] || usage_error "--format requires the path to measure"
      FORMAT_PATH="$2"
      # --format is the SOURCE for --simulate; it must not clobber the mode
      [ "$MODE" = "simulate" ] || MODE="format"
      shift 2
      ;;
    --simulate)
      MODE="simulate"
      shift
      while [ $# -gt 0 ] && [[ "$1" != -* ]]; do
        PLAN_ARGS+=("$1")
        shift
      done
      [ "${#PLAN_ARGS[@]}" -gt 0 ] || usage_error "--simulate requires at least one plan <dest>:<FROM>-<TO>[:header=<N>]"
      ;;
    --glue)
      [ $# -ge 2 ] || usage_error "--glue requires <file>=<N> (non-moved lines the split adds to that file)"
      GLUE_ARGS+=("$2")
      shift 2
      ;;
    --corpus-literal)
      MODE="corpus"
      shift
      ;;
    --lex-span)
      [ $# -ge 2 ] || usage_error "--lex-span requires the path whose top-level braced mods are reported"
      MODE="lexspan"
      LEXSPAN_PATH="$2"
      shift 2
      ;;
    --budget)
      MODE="budget"
      shift
      ;;
    -h | --help)
      usage
      exit 0
      ;;
    *)
      usage_error "unknown argument: '$1'"
      ;;
  esac
done

case "$MODE" in

  corpus)
    extract_corpus
    printf '%s\n' "$CORPUS_LITERAL"
    ;;

  lexspan)
    command -v python3 >/dev/null 2>&1 || die_tool "python3 is not available: the span lexer needs it (install it or run on a station that has python3)"
    [ -f "$LEXSPAN_PATH" ] || die_tool "file not found: $LEXSPAN_PATH"
    [ -r "$LEXSPAN_PATH" ] || die_tool "file cannot be read: $LEXSPAN_PATH"
    SPAN_RC=0
    SPAN_RAW="$(lex_span "$LEXSPAN_PATH" named)" || SPAN_RC=$?
    if [ -z "$SPAN_RAW" ] && [ "$SPAN_RC" -ne 0 ]; then
      die_tool "python3 failed silently (rc=$SPAN_RC): the span lexer never invents a span (fail-closed)"
    fi
    printf '%s\n' "$SPAN_RAW"
    ;;

  budget)
    emit4 "budget_diff" "$DIFF_BUDGET" "(add+del)" "warning at diff strictly > $DIFF_BUDGET (add+del); does not block; moves down only"
    emit4 "sample" "2246" "(add+del)" "gh pr view 2901 --json additions,deletions -q '.additions+.deletions'"
    emit4 "sample" "3018" "(add+del)" "gh pr view 2896 --json additions,deletions -q '.additions+.deletions'"
    emit4 "sample" "3933" "(add+del)" "gh pr view 2856 --json additions,deletions -q '.additions+.deletions'"
    emit4 "sample" "5101" "(add+del)" "gh pr view 2893 --json additions,deletions -q '.additions+.deletions'"
    emit4 "prs" "0" "PRs" "ceil(2*moved/$DIFF_BUDGET); moved=0 with no plan"
    ;;

  format | simulate)
    [ -n "$FORMAT_PATH" ] || usage_error "the mode needs --format <path> (the source of the measurement and of the ranges)"
    command -v python3 >/dev/null 2>&1 || die_tool "python3 is not available: the baseline reader and the preflight lexer need it (install it or run on a station that has python3)"
    extract_corpus
    baseline_read
    load_baseline_maps

    # resolve the path ROOT-relative (the guard's vocabulary); an absolute
    # path under ROOT is accepted as-is.
    FORMAT_PATH="${FORMAT_PATH#"$ROOT"/}"
    ABSPATH="$ROOT/$FORMAT_PATH"
    [ -f "$ABSPATH" ] || die_tool "file not found: $FORMAT_PATH (is it the repo-relative path the guard uses?)"
    [ -r "$ABSPATH" ] || die_tool "file cannot be read: $FORMAT_PATH"
    REL="$FORMAT_PATH"

    if corpus_contains "$REL"; then
      IN_CORPUS=1
    else
      IN_CORPUS=0
    fi

    TOTAL="$(wc -l < "$ABSPATH")"
    emit2 "path" "$REL"
    if [ "$IN_CORPUS" -eq 1 ]; then
      emit2 "in_corpus" "true"
    else
      emit2 "in_corpus" "false"
    fi
    emit4 "total" "$TOTAL" "lines" "wc -l < '$REL'"

    LEX_RC=0
    LEXED="$(lex_span "$ABSPATH")" || LEX_RC=$?
    if [ "$LEX_RC" -ne 0 ]; then
      # A crashed lexer measured nothing: report indeterminate, never an
      # invented 0 over an unmeasured file.
      LEXED="INDETERMINATE	lex_span failed (rc=$LEX_RC): the span is not invented"
    fi
    LEX_TAG="${LEXED%%$'\t'*}"
    LEX_REST="${LEXED#*$'\t'}"
    PAIRS="${LEX_REST%%$'\t'*}"
    SPAN_TOTAL="${LEX_REST##*$'\t'}"
    INLINE_N=""
    if [ "$LEX_TAG" = "INDETERMINATE" ]; then
      emit4 "production" "indeterminate" "-" "-"
      emit4 "inline_tests" "indeterminate" "-" "-"
      emit2 "inline_tests_note" "$PAIRS: the span is not invented; re-measure the repaired file"
    else
      SPAN_RANGES=()
      GAP_RANGES=()
      PREV=1
      if [ -n "$PAIRS" ]; then
        for pair in $PAIRS; do
          S="${pair%%:*}"
          E="${pair##*:}"
          SPAN_RANGES+=("$S-$E")
          [ "$S" -gt "$PREV" ] && GAP_RANGES+=("$PREV-$((S - 1))")
          PREV=$((E + 1))
        done
      fi
      [ "$PREV" -le "$TOTAL" ] && GAP_RANGES+=("$PREV-$TOTAL")
      INLINE_N="$SPAN_TOTAL"
      PROD_N=$((TOTAL - INLINE_N))
      if [ "${#SPAN_RANGES[@]}" -gt 0 ]; then
        emit4 "production" "$PROD_N" "lines" "$(range_cmd "$REL" "${GAP_RANGES[@]}")"
        emit4 "inline_tests" "$INLINE_N" "lines" "$(range_cmd "$REL" "${SPAN_RANGES[@]}")"
      else
        emit4 "production" "$PROD_N" "lines" "wc -l < '$REL'"
        emit4 "inline_tests" "0" "lines" "$(range_cmd "$REL")"
      fi
    fi

    CHURN="$(git -C "$ROOT" rev-list --count HEAD -- "$REL" 2>/dev/null)"
    if [ -n "$CHURN" ]; then
      emit4 "churn_commits" "$CHURN" "commits" "git -C '$ROOT' rev-list --count HEAD -- '$REL'"
    else
      emit4 "churn_commits" "indeterminate" "-" "-"
      emit2 "churn_commits_note" "not a git repo or no HEAD: 0 and cannot-know are different facts"
    fi

    ALLOW_N="$(grep -c 'allow(clippy::too_many_lines)' "$ABSPATH" 2>/dev/null)" || true
    ALLOW_N="${ALLOW_N:-0}"
    emit4 "allow" "$ALLOW_N" "attrs" "grep -c 'allow(clippy::too_many_lines)' '$REL'"

    emit4 "functions" "" "-" "reserved (F1a): needs clippy/rustc, not available in the offline preflight"
    emit4 "blast_radius" "indeterminate" "-" "-"
    emit2 "blast_radius_note" "codegraph explore / codedb callers on '$REL' (intelligence tools; the preflight is offline)"
    emit4 "overlap_prs" "indeterminate" "-" "-"
    emit2 "overlap_prs_note" "gh pr list --state open and scripts/ci_pr_overlap.sh <N1> <N2>; the preflight is offline"

    # the suggested §5 classification: MEASURED predicates only. The semantic
    # §5 signals (glued modules, cohesive declarative, high risk,
    # architectural) are maintainer calls per §5's own Signals column.
    if [ "$IN_CORPUS" -eq 0 ]; then
      emit2 "classification" "na"
      emit2 "classification_note" "outside the ratchet's corpus (the guard's find); no §5 classification"
    elif [ -n "${EXC["$REL"]:-}" ]; then
      emit2 "classification" "exception"
      emit2 "classification_note" "declared in the baseline's exceptions map; does not waive the limit or the net-zero"
    elif [ -n "$INLINE_N" ] && [ "$((2 * INLINE_N))" -gt "$TOTAL" ]; then
      emit2 "classification" "tests-majority"
    elif [ "$ALLOW_N" -gt 0 ]; then
      emit2 "classification" "giant-function"
    else
      emit2 "classification" "needs-review"
      emit2 "classification_note" "non-mechanical §5 signals (glued modules, cohesive declarative, high risk, architectural — cited from §5): a review decision"
    fi

    [ "$MODE" = "format" ] && exit 0

    # --- simulate: plan arithmetic first, then the verdict -------------------
    # Policy 4.3 (the original criterion is Spanish, translated): "--simulate takes the plan
    # (destination <- ranges) and computes the resulting size of every file with total wc -l,
    # plus headers."
    PARENT="$(dirname "$ABSPATH")"
    BASE_DIR="$(dirname "$PARENT")"
    [ "$BASE_DIR" = "$PARENT" ] && BASE_DIR="$PARENT"  # a root-level file
    SRC_KEY="${ABSPATH#"$BASE_DIR"/}"

    PLAN_ORDER=()
    DEFECTS=()
    VIOLATIONS=()
    NOTICES=()

    for plan in "${PLAN_ARGS[@]}"; do
      if [[ ! "$plan" =~ ^([^:]+):([0-9]+)-([0-9]+)(:header=([0-9]+))?$ ]]; then
        DEFECTS+=("malformed plan: '$plan' (format <dest>:<FROM>-<TO>[:header=<N>])")
        continue
      fi
      DEST="${BASH_REMATCH[1]}"
      FROM="${BASH_REMATCH[2]}"
      TO="${BASH_REMATCH[3]}"
      HEADER="${BASH_REMATCH[5]:-0}"
      if [ "$FROM" -eq 0 ] || [ "$FROM" -gt "$TO" ]; then
        DEFECTS+=("inverted range in '$plan': lines are 1-based and FROM <= TO")
        continue
      fi
      if [ "$DEST" = "$SRC_KEY" ]; then
        DEFECTS+=("destination == source in '$plan': moving lines from a file to itself is not a cut")
        continue
      fi
      # overlap on the RAW ranges, pairwise against the accepted plans
      overlap=0
      for other in "${PLAN_ORDER[@]}"; do
        if [ "$FROM" -le "${PLAN_TO[$other]}" ] && [ "${PLAN_FROM[$other]}" -le "$TO" ]; then
          DEFECTS+=("overlapping ranges: '$plan' against the plan of '$other' (same source file)")
          overlap=1
          break
        fi
      done
      [ "$overlap" -eq 1 ] && continue
      PLAN_FROM["$DEST"]="$FROM"
      PLAN_TO["$DEST"]="$TO"
      PLAN_HEADER["$DEST"]="$HEADER"
      PLAN_ORDER+=("$DEST")
      # prs arithmetic uses the range CLAMPED to EOF (harness 13.6: a range
      # past EOF is a defect AND prs counts the lines that do exist)
      MOVED=$((TO - FROM + 1))
      if [ "$TO" -gt "$TOTAL" ]; then
        MOVED=$((TOTAL - FROM + 1))
        [ "$MOVED" -lt 0 ] && MOVED=0
        PLAN_CLIPPED["$DEST"]=1
        DEFECTS+=("range past EOF in '$plan': the source measures $TOTAL lines")
      fi
      PLAN_MOVED["$DEST"]="$MOVED"
    done

    # --- glue (§4.3 "plus headers"): the non-moved lines a real split adds --
    # (import blocks, re-exports). It may target a plan destination or the
    # source itself — the server.rs split added 29 lines of glue to the
    # source, which is exactly the delta a pure-move model cannot see.
    declare -A GLUE=()
    for gspec in "${GLUE_ARGS[@]}"; do
      if [[ ! "$gspec" =~ ^([^=]+)=([0-9]+)$ ]]; then
        DEFECTS+=("malformed glue: '$gspec' (format <file>=<N>, N >= 0)")
        continue
      fi
      GKEY="${BASH_REMATCH[1]}"
      GVAL="${BASH_REMATCH[2]}"
      if [ "$GKEY" != "$SRC_KEY" ] && [[ ! " ${PLAN_ORDER[*]} " == *" $GKEY "* ]]; then
        DEFECTS+=("glue on a file the plan does not touch: '$GKEY' (the plan moves to ${#PLAN_ORDER[@]} destination(s) and the source '$SRC_KEY')")
        continue
      fi
      if [ -n "${GLUE[$GKEY]:-}" ]; then
        DEFECTS+=("duplicate glue for '$GKEY': one --glue per file (summing silently would hide a plan typo)")
        continue
      fi
      GLUE["$GKEY"]="$GVAL"
    done

    # plan rows: per destination, then the source once
    TOTAL_MOVED=0
    for dest in "${PLAN_ORDER[@]}"; do
      FROM="${PLAN_FROM[$dest]}"
      MOVED="${PLAN_MOVED[$dest]}"
      HEADER="${PLAN_HEADER[$dest]}"
      TOTAL_MOVED=$((TOTAL_MOVED + MOVED))
      DEST_ABS="$BASE_DIR/$dest"
      DEST_REL="${DEST_ABS#"$ROOT"/}"
      if [ -f "$DEST_ABS" ]; then
        DEST_CUR="$(wc -l < "$DEST_ABS")"
      else
        DEST_CUR=0
      fi
      DEST_FINAL=$((DEST_CUR + HEADER + MOVED + ${GLUE["$dest"]:-0}))
      NOTE="header $HEADER + $MOVED moved"
      [ -n "${PLAN_CLIPPED[$dest]:-}" ] && NOTE="$NOTE (clamped to EOF)"
      [ -n "${GLUE["$dest"]:-}" ] && NOTE="$NOTE + glue ${GLUE[$dest]}"
      if [ -n "${GF["$DEST_REL"]:-}" ]; then
        CAP="${GF["$DEST_REL"]}"
        CAP_DESC="its baseline ($CAP)"
      else
        CAP="$BASELINE_LIMIT"
        CAP_DESC="hard_limit ($CAP)"
      fi
      emit5 "plan" "$dest" "$DEST_FINAL" "lines" "$NOTE"
      if [ "$DEST_FINAL" -gt "$CAP" ]; then
        if [ -n "${GF["$DEST_REL"]:-}" ]; then
          VIOLATIONS+=("destination '$dest' would land at $DEST_FINAL > $CAP_DESC: grandfathered files cannot grow")
        else
          VIOLATIONS+=("destination '$dest' would land at $DEST_FINAL > $CAP_DESC and is not grandfathered: split the plan into smaller extractions")
        fi
      fi
    done

    SRC_FINAL=$((TOTAL - TOTAL_MOVED + ${GLUE["$SRC_KEY"]:-0}))
    emit5 "plan" "$SRC_KEY" "$SRC_FINAL" "lines" "$TOTAL lines - $TOTAL_MOVED moved${GLUE["$SRC_KEY"]:+ + glue ${GLUE[$SRC_KEY]}}"

    if [ "${#PLAN_ORDER[@]}" -gt 0 ]; then
      PRS=$(((2 * TOTAL_MOVED + DIFF_BUDGET - 1) / DIFF_BUDGET))
      emit4 "prs" "$PRS" "PRs" "ceil(2*$TOTAL_MOVED/$DIFF_BUDGET)"
    fi

    # ratchet verdicts on the source
    if [ "$TOTAL" -le "$BASELINE_LIMIT" ] && [ -z "${GF["$REL"]:-}" ]; then
      VIOLATIONS+=("nothing to preflight: '$REL' measures <= hard_limit ($BASELINE_LIMIT); if it is grandfathered at or under the limit, consolidate with --remove — splitting it is forced arithmetic")
    fi
    if [ -n "${GF["$REL"]:-}" ] && [ "$SRC_FINAL" -le "$BASELINE_LIMIT" ]; then
      NOTICES+=("the source would land at $SRC_FINAL <= hard_limit ($BASELINE_LIMIT): consolidate the win with bash scripts/check_file_size.sh --remove '$REL' in the same PR")
    fi

    for notice in "${NOTICES[@]}"; do
      printf 'notice: %s\n' "$notice" >&2
    done
    for defect in "${DEFECTS[@]}"; do
      printf 'defect: %s\n' "$defect" >&2
    done
    for violation in "${VIOLATIONS[@]}"; do
      printf 'violation: %s\n' "$violation" >&2
    done
    if [ "${#DEFECTS[@]}" -gt 0 ]; then
      exit 4
    fi
    if [ "${#VIOLATIONS[@]}" -gt 0 ]; then
      exit 3
    fi
    exit 0
    ;;
esac
