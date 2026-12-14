#!/bin/bash
set -euo pipefail

# Detect test files that aren't discovered by cargo (dead tests).
#
# Source of truth: `cargo metadata`. Cargo tells us exactly which test targets
# it builds and where each one's entry file lives. A .rs file in any crate's
# tests/ tree that is NOT under any registered test target's entry (or its
# `mod` / trybuild subtree) is dead — it never gets compiled and never runs.
#
# This regression slipped `tests/infrastructure/` (84 dead tests, 1493 lines)
# through #1008/#1014 because the previous guard was a no-op (`[ -d "tests" ]`
# short-circuits in a virtual workspace). Ground the guard in cargo's own
# discovery so it can't slip through again.
#
# See:
#   * AGENTS.md §"Workspace structure" — root tests/ is dead.
#   * crates/webfang_core/Cargo.toml `[[test]]` entries — the explicit-wire
#     pattern for subdirectory test targets (e.g. `compile_fail/page_state.rs`).
#   * scripts/check_dependency_direction.sh — sibling policy guard.

DEAD=0

# ─────────────────────────────────────────────────────────────────────────────
# Collect the set of .rs files reachable from any cargo-registered test
# target, expressed as paths RELATIVE to the repo root (one per line).
#
# Reachability rules:
#   1. The entry itself (cargo metadata `src_path`).
#   2. Files reachable transitively via `mod foo;` declarations, which resolve
#      the way Rust resolves them: a crate root keeps its children in its own
#      directory, and a non-root module file `foo.rs` (or `foo/mod.rs`) keeps
#      them in `foo/`. Each submodule file can declare more submodules, so we
#      recurse. `#[path = "..."] mod foo;` declarations are followed too,
#      resolved (as rustc resolves them) relative to the declaring file's
#      directory — and EXCLUSIVELY there: the default candidate of a
#      path-carrying declaration is never loaded by rustc, so the walk
#      must not visit it either.
#   3. Files matched by `trybuild::TestCases::compile_fail("...glob...")` calls
#      in any reachable file — these are test INPUTS consumed by trybuild,
#      not Rust modules, so cargo doesn't compile them but they still belong
#      to a live test target. Globs resolve relative to the crate root.
#   4. Mode 3: EVERY `.rs` file under any crate's `src/` tree must be
#      reachable from SOME cargo target root (lib/bin/test entry) by the
#      rules above. `processor_resolution_tests.rs` (#3429) sat declared by
#      nothing, so it never compiled and its tests protected nothing; the
#      tests/-only walk could not see that class. The walk therefore starts
#      at every target root, not only at test targets, and Mode 3's scope is
#      the whole src/ tree — after #3429 the same class hid behind names
#      other than `*_tests.rs` (`tests.rs`, `test_support.rs`). `src/bin`
#      entries are target roots in their own right, never an exemption.
# ─────────────────────────────────────────────────────────────────────────────
REPO_ROOT="$(pwd)"
REACHABLE="$(REPO_ROOT="$REPO_ROOT" python3 - <<'PY'
import json, os, re, subprocess, sys
from pathlib import Path

repo_root = Path(os.environ["REPO_ROOT"]).resolve()
raw = subprocess.run(
    ["cargo", "metadata", "--format-version", "1", "--no-deps"],
    check=True, capture_output=True, text=True,
).stdout
meta = json.loads(raw)

# One declaration pattern carrying its attribute run, so a #[path] is bound
# to ITS mod (stacked attributes included) and never detached from it.
COMPILE_FAIL_RE = re.compile(r'compile_fail\(\s*"(?P<g>[^"]+)"\s*\)')


def _tokenize(text):
    """Tokens (kind, value): ident, str, char, or single-char punct.

    Line/doc/block comments (nested) vanish, so a comment between an
    attribute and its mod cannot detach them, and a declaration inside a
    comment tokenizes to nothing. String/raw-string/char contents stay
    inside their single token, so braces and `mod` words inside them
    never reach the declaration scan.
    """
    toks = []
    i = 0
    n = len(text)
    block = 0
    while i < n:
        c = text[i]
        if block:
            if text.startswith("/*", i):
                block += 1
                i += 2
            elif text.startswith("*/", i):
                block -= 1
                i += 2
            else:
                i += 1
            continue
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j == -1 else j
            continue
        if text.startswith("/*", i):
            block = 1
            i += 2
            continue
        if c == '"' or (c == "b" and i + 1 < n and text[i + 1] == '"'):
            j = i + 2 if c == "b" else i + 1
            buf = []
            while j < n:
                if text[j] == "\\" and j + 1 < n:
                    buf.append(text[j + 1])
                    j += 2
                    continue
                if text[j] == '"':
                    break
                buf.append(text[j])
                j += 1
            toks.append(("str", "".join(buf)))
            i = j + 1
            continue
        if c == "r" or (c == "b" and i + 1 < n and text[i + 1] == "r"):
            j = i + 2 if c == "b" else i + 1
            hashes = 0
            while j + hashes < n and text[j + hashes] == "#":
                hashes += 1
            if j + hashes < n and text[j + hashes] == '"':
                start = j + hashes + 1
                marker = '"' + "#" * hashes
                k = text.find(marker, start)
                if k == -1:
                    k = n
                toks.append(("str", text[start:k]))
                i = k + len(marker)
                continue
            # not a raw string: fall through to identifier handling
        if c == "'":
            # Consume a char literal WHOLE, escapes included: '\'' must
            # not end at the escaped quote and leave its real closing
            # quote to start a phantom token over the code that follows.
            j = i + 1
            if j < n and text[j] == "\\":
                esc = text[j + 1] if j + 1 < n else ""
                j += 2
                if esc == "x":
                    # \xNN: both hex digits belong to the literal.
                    for _ in range(2):
                        if j < n and text[j] in "0123456789abcdefABCDEF":
                            j += 1
                elif esc == "u" and j < n and text[j] == "{":
                    while j < n and text[j] != "}":
                        j += 1
                    j += 1
            elif j < n:
                j += 1
            if j < n and text[j] == "'":
                toks.append(("char", text[i:j + 1]))
                i = j + 1
                continue
            toks.append(("punct", "'"))
            i += 1
            continue
        if c.isalpha() or c == "_":
            j = i + 1
            while j < n and (text[j].isalnum() or text[j] == "_"):
                j += 1
            toks.append(("ident", text[i:j]))
            i = j
            continue
        if c in "{}();[]=,#":
            toks.append(("punct", c))
        i += 1
    return toks


def _attr_path(attr):
    """('path' | 'cfg_attr_path', value) for path-carrying attrs, else None."""
    if not attr or attr[0][0] != "ident":
        return None
    if attr[0][1] == "path" and len(attr) >= 3 and attr[1] == ("punct", "=") and attr[2][0] == "str":
        return ("path", attr[2][1])
    if attr[0][1] == "cfg_attr":
        for k in range(len(attr) - 2):
            if (
                attr[k] == ("ident", "path")
                and attr[k + 1] == ("punct", "=")
                and attr[k + 2][0] == "str"
            ):
                return ("cfg_attr_path", attr[k + 2][1])
    return None

entries: dict[Path, Path] = {}  # entry → crate root
target_roots: set[Path] = set()  # every cargo target entry point (a crate ROOT)
for pkg in meta["packages"]:
    crate_root = Path(pkg["manifest_path"]).parent.resolve()
    for t in pkg["targets"]:
        src = Path(t["src_path"]).resolve()
        target_roots.add(src)
        if t["kind"] == ["test"]:
            entries[src] = crate_root

reachable: set[Path] = set()


def module_dirs(rp: Path) -> list:
    """Every directory a module's CHILDREN can live in, per Rust's own rules.

    A file can play two roles at once, and Rust resolves the children
    differently in each:

    * crate root -- any cargo target entry point (lib.rs, main.rs, a test
      target's entry file, and also `tests/foo.rs`, which cargo auto-discovers
      as its own test target). Its children live in the file's own directory.
    * non-root module -- `foo.rs` (or `foo/mod.rs`) declared as `mod foo;` by
      another file. Its children live in `foo/`.

    `tests/sub.rs` is BOTH (cargo discovers it as a test target, and an entry
    test may also declare `mod sub;`), so its children are looked for in
    `tests/` AND in `tests/sub/`. Every candidate found is compiled by one of
    those compilations, so every candidate found is reachable.

    The old resolution used the declaring file's directory for every case, so a
    `mod leaf;` inside `tests/sub.rs` looked for `tests/leaf.rs` and never for
    `tests/sub/leaf.rs` -- the file Rust actually compiles. Live files were
    reported dead, and (in the mirror shape) dead files stayed reachable.
    """
    dirs = []
    if rp in target_roots:
        dirs.append(rp.parent)
    if rp.name == "mod.rs":
        dirs.append(rp.parent)
    else:
        dirs.append(rp.parent / rp.stem)
    out = []
    for d in dirs:
        if d not in out:
            out.append(d)
    return out


def _visit_decl(rp: Path, name: str, inline: list, pending: list) -> None:
    """Follow one `mod name;` leaf: #[path] is exclusive to its target,
    cfg_attr(path = ...) counts BOTH destinations reachable (the textual
    walk cannot evaluate the cfg_attr predicate, so it cannot know which
    file rustc loads — documented loss of shadow detection for that one
    declaration shape), and a bare declaration follows the default
    candidates under module_dirs plus any inline components."""
    direct = next((v for (k2, v) in pending if k2 == "path"), None)
    cfgattr = next((v for (k2, v) in pending if k2 == "cfg_attr_path"), None)

    def explicit_dirs():
        if not inline:
            return [rp.parent]
        return [d.joinpath(*inline) for d in module_dirs(rp)]

    def bare_candidates():
        for d in module_dirs(rp):
            base = d.joinpath(*inline) if inline else d
            yield base / f"{name}.rs"
            yield base / name / "mod.rs"

    if direct is not None:
        for d in explicit_dirs():
            cand = d / direct
            if cand.is_file():
                visit(cand)
        return
    if cfgattr is not None:
        for d in explicit_dirs():
            cand = d / cfgattr
            if cand.is_file():
                visit(cand)
    for cand in bare_candidates():
        if cand.is_file():
            visit(cand)


def visit(rs_path: Path) -> None:
    rp = rs_path.resolve()
    if rp in reachable:
        return
    reachable.add(rp)
    if not rp.is_file():
        return
    try:
        text = rp.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return

    # Token scan (comments stripped by _tokenize, so they can neither
    # detach an attribute from its mod nor fake a declaration): a stack
    # tracks inline `mod a { … }` nesting at any depth, the pending
    # attribute run attaches to the next item only, and every leaf
    # declaration is followed by _visit_decl under the inline path.
    toks = _tokenize(text)
    stack = []
    pending = []
    i = 0
    while i < len(toks):
        kind, val = toks[i]
        if kind == "punct" and val == "#" and i + 1 < len(toks) and toks[i + 1] == ("punct", "["):
            depth = 0
            attr = []
            j = i + 2
            while j < len(toks):
                tk = toks[j]
                if tk == ("punct", "["):
                    depth += 1
                elif tk == ("punct", "]"):
                    if depth == 0:
                        break
                    depth -= 1
                attr.append(tk)
                j += 1
            found = _attr_path(attr)
            if found is not None:
                pending.append(found)
            i = j + 1
            continue
        j = i
        if (kind, val) == ("ident", "pub"):
            j = i + 1
            if j < len(toks) and toks[j] == ("punct", "("):
                depth = 0
                while j < len(toks):
                    if toks[j] == ("punct", "("):
                        depth += 1
                    elif toks[j] == ("punct", ")"):
                        depth -= 1
                        if depth == 0:
                            j += 1
                            break
                    j += 1
            if not (j < len(toks) and toks[j] == ("ident", "mod")):
                pending = []
                i = j
                continue
            kind, val = toks[j]
            i = j
        if (kind, val) == ("ident", "mod") and i + 2 < len(toks) and toks[i + 1][0] == "ident":
            name = toks[i + 1][1]
            nxt = toks[i + 2]
            if nxt == ("punct", "{"):
                stack.append(("mod", name))
            elif nxt == ("punct", ";"):
                inline = [nm for (tp, nm) in stack if tp == "mod"]
                _visit_decl(rp, name, inline, pending)
            pending = []
            i += 3
            continue
        if (kind, val) == ("punct", "{"):
            stack.append(("brace", None))
            pending = []
            i += 1
            continue
        if (kind, val) == ("punct", "}"):
            if stack:
                stack.pop()
            pending = []
            i += 1
            continue
        pending = []
        i += 1

    crate_root = entries.get(rp)
    if crate_root is not None:
        for gm in COMPILE_FAIL_RE.finditer(text):
            for match_path in crate_root.glob(gm.group("g")):
                if match_path.is_file():
                    reachable.add(match_path.resolve())

# Start at test entries (the tests/ walk) AND at every other cargo target
# root (lib/bin/...): a `*_tests.rs` under src/ is declared from src code,
# so only a walk rooted at lib/bin entries can see whether it is declared
# at all (#3429, rule 4).
for e in entries:
    visit(e)
for r in sorted(target_roots):
    visit(r)

out = []
for p in sorted(reachable):
    try:
        rel = p.relative_to(repo_root)
    except ValueError:
        continue
    out.append(str(rel))
print("\n".join(out))
PY
)"

if [ -z "$REACHABLE" ]; then
  echo "ERROR: cargo metadata returned zero test targets — cannot cross-check."
  exit 2
fi

# ─────────────────────────────────────────────────────────────────────────────
# Mode 1 — root tests/ has no .rs files (workspace is virtual, no [package])
# ─────────────────────────────────────────────────────────────────────────────
if [ -d "tests" ]; then
  ROOT_RS="$(find tests -type f -name '*.rs' 2>/dev/null || true)"
  if [ -n "$ROOT_RS" ]; then
    echo "ERROR: Root tests/ has .rs files — workspace root is virtual (no [package]), so these never compile."
    echo "Move them under crates/<crate>/tests/ or wire them with [[test]] entries."
    printf '%s\n' "  ${ROOT_RS//$'\n'/$'\n'  }"
    DEAD=$((DEAD+1))
  fi
fi

# ─────────────────────────────────────────────────────────────────────────────
# Mode 2 — any .rs under crates/*/tests/ not in REACHABLE is dead.
# ─────────────────────────────────────────────────────────────────────────────
while IFS= read -r -d '' rs_file; do
  # Skip support directories (#[path]-included, not registered as test targets):
  # common/ is for shared test helpers, fixtures/ holds static test data,
  # snapshots/ stores insta baseline files.
  case "$rs_file" in
    */tests/common/*|*/tests/fixtures/*|*/tests/snapshots/*) continue ;;
  esac

  if ! grep -qxF "$rs_file" <<< "$REACHABLE"; then
    echo "ERROR: Dead test file (not under any cargo-registered test target): $rs_file"
    DEAD=$((DEAD+1))
  fi
done < <(find crates -path "*/tests/*" -name "*.rs" -print0 2>/dev/null)

# ─────────────────────────────────────────────────────────────────────────────
# Mode 3 — any `.rs` under crates/*/src/ not reachable from a cargo target
# root is dead (declared by no `mod`/`#[path]`; #3429 full scope). Together
# with Mode 2 (tests/) this is the whole crate: every source file must be
# compiled by some target. `src/bin/*.rs` entries are cargo target roots
# (visited above), so bin helpers declared from them stay reachable — they
# are roots, not a blind exemption.
# ─────────────────────────────────────────────────────────────────────────────
while IFS= read -r -d '' rs_file; do
  if ! grep -qxF "$rs_file" <<< "$REACHABLE"; then
    echo "ERROR: Orphaned src file (declared by no mod/#[path] reachable from a cargo target): $rs_file"
    DEAD=$((DEAD+1))
  fi
done < <(find crates -path "*/src/*" -name "*.rs" -print0 2>/dev/null)

# ─────────────────────────────────────────────────────────────────────────────
# Verdict
# ─────────────────────────────────────────────────────────────────────────────
if [ $DEAD -gt 0 ]; then
  echo "FAILED: $DEAD dead test issue(s) found"
  exit 1
fi

echo "OK: No dead tests detected"
exit 0