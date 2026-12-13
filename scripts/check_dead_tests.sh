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
MOD_DECL_RE = re.compile(
    r"^\s*(?P<attrs>(?:#\[[^\]]*\]\s*)*)"
    r"(?:pub(?:\([^)]*\))?\s+)?mod\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)\s*;",
    re.MULTILINE,
)
PATH_ATTR_RE = re.compile(r'#\[\s*path\s*=\s*"(?P<g>[^"]+)"\s*\]')
COMPILE_FAIL_RE = re.compile(r'compile_fail\(\s*"(?P<g>[^"]+)"\s*\)')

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

    # One pass over every `mod x;` declaration with its attribute run:
    # a declaration carrying #[path] resolves ONLY to that target (rustc
    # never loads the default candidate for it — visiting both marked
    # shadow files reachable that nothing compiles); a bare declaration
    # follows the default candidates in every child directory the
    # declaring file allows. #[path] resolves relative to the directory
    # of the file carrying the declaration (for checkpoint.rs:
    # #[path = "checkpoint/backup_refusal_tests.rs"] under crawler/).
    for m in MOD_DECL_RE.finditer(text):
        pm = PATH_ATTR_RE.search(m.group("attrs") or "")
        if pm is not None:
            candidate = rp.parent / pm.group("g")
            if candidate.is_file():
                visit(candidate)
            continue
        name = m.group("name")
        for child_dir in module_dirs(rp):
            for candidate in (child_dir / f"{name}.rs", child_dir / name / "mod.rs"):
                if candidate.is_file():
                    visit(candidate)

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