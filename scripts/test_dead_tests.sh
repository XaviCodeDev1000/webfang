#!/usr/bin/env bash
# test_dead_tests.sh
#
# Semantics harness for scripts/check_dead_tests.sh (issue #1008/#1014).
#
# The guard answers one question: is every .rs file under a crate's tests/
# tree actually compiled by cargo? Cargo tells us exactly which test targets
# it builds and where each entry file lives, so the guard walks the `mod`
# declarations from those entries and reports whatever is left over.
#
# The walk has to follow RUST's module rules, not a guess:
#
#   * a crate root (any cargo target entry point) keeps its children in the
#     file's own directory;
#   * `foo.rs` — and `foo/mod.rs` — is the module `foo`, whose children live
#     in `foo/`.
#
# The guard used to resolve every `mod foo;` against the declaring file's own
# directory, so a `mod leaf;` inside `tests/sub.rs` looked for `tests/leaf.rs`
# and never for `tests/sub/leaf.rs` — the file Rust actually compiles. Live
# files were reported dead.
#
# What this harness proves, offline (a mktemp crate; `cargo metadata
# --no-deps` only, no build, no network):
#
#   1. a `mod` chain that Rust resolves through a NON-ROOT module
#      (`tests/sub.rs` -> `tests/sub/leaf.rs`) is reachable, not dead;
#   2. the same chain through a `mod.rs` is reachable too;
#   3. a file nothing references IS dead and is reported;
#   4. a file cargo auto-discovers as its own test target is not dead;
#   5. Mode 3's full scope: EVERY .rs under a crate's src/ (not only
#      `*_tests.rs`) and tests/ trees must be reachable from a cargo target
#      root — `src/bin` entries and `build.rs` are roots, never exemptions.
#
# Usage: bash scripts/test_dead_tests.sh

set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GATE="$SCRIPT_DIR/check_dead_tests.sh"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

passed=0
failed=0

ok() {
  printf '  ok   %-52s %s\n' "$1" "${2:-}"
  passed=$((passed + 1))
}

bad() {
  printf '  FAIL %-52s %s\n' "$1" "$2"
  if [ -n "${3:-}" ]; then
    printf '%s\n' "$3" | sed 's/^/        /' | head -20
  fi
  failed=$((failed + 1))
}

# --- cargo resolution --------------------------------------------------------
# The guard shells out to `cargo metadata`. The mbx shim must never be used for
# a build, and this harness does not build anything; resolve the real cargo
# explicitly so the run is reproducible on a machine where `cargo` is a
# wrapper.
CARGO_BIN_DIR=""
if command -v rustup >/dev/null 2>&1; then
  CARGO_REAL="$(rustup which cargo 2>/dev/null || true)"
  if [ -n "$CARGO_REAL" ] && [ ! -e "$CARGO_REAL" ]; then
    :
  fi
  if [ -n "$CARGO_REAL" ]; then
    case "$(readlink -f "$CARGO_REAL" 2>/dev/null || echo "$CARGO_REAL")" in
      *mbx*)
        echo "test_dead_tests.sh: refusing to run through the mbx shim ($CARGO_REAL)" >&2
        exit 2
        ;;
    esac
    CARGO_BIN_DIR="$(dirname "$CARGO_REAL")"
  fi
fi
if [ -z "$CARGO_BIN_DIR" ]; then
  CARGO_BIN_DIR="$(dirname "$(command -v cargo 2>/dev/null || echo /nonexistent/cargo)")"
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "test_dead_tests.sh: cargo not available; this harness needs it for 'cargo metadata'" >&2
  exit 2
fi

# --- fixture crate -----------------------------------------------------------
# new_crate <name> — a one-crate workspace with a test target `entry` whose
# entry file is `tests/entry.rs`.
new_crate() {
  local dir="$WORK/$1"
  mkdir -p "$dir/crates/fault/src" "$dir/crates/fault/tests"
  cat >"$dir/Cargo.toml" <<'EOF'
[workspace]
members = ["crates/fault"]
EOF
  cat >"$dir/crates/fault/Cargo.toml" <<'EOF'
[package]
name = "fault"
version = "0.0.0"
edition = "2021"

[lib]

[[test]]
name = "entry"
path = "tests/entry.rs"
EOF
  printf 'pub fn f() -> u8 { 0 }\n' >"$dir/crates/fault/src/lib.rs"
  printf 'mod sub;\n' >"$dir/crates/fault/tests/entry.rs"
  printf '%s' "$dir"
}

OUT=""
RC=0
run_gate() { # <dir>
  OUT="$(cd "$1" && env PATH="$CARGO_BIN_DIR:$PATH" bash "$GATE" 2>&1)"
  RC=$?
}

expect_pass() { # <label> <dir>
  run_gate "$2"
  if [ "$RC" -eq 0 ]; then
    ok "$1" "rc=0"
  else
    bad "$1" "expected PASS, got rc=$RC" "$OUT"
  fi
}

expect_fail_naming() { # <label> <dir> <needle>
  run_gate "$2"
  if [ "$RC" -ne 0 ] && printf '%s' "$OUT" | grep -qF "$3"; then
    ok "$1" "rc=$RC"
  else
    bad "$1" "expected FAIL naming '$3', got rc=$RC" "$OUT"
  fi
}

echo "check_dead_tests semantics harness"

# --- 1. a non-root module chain is reachable --------------------------------
# NEGATION: `tests/sub.rs` declares `mod leaf;` and Rust looks for
# `tests/sub/leaf.rs`. The old resolution looked for `tests/leaf.rs`, so the
# live file was reported dead.
D="$(new_crate nonroot_module)"
mkdir -p "$D/crates/fault/tests/sub"
printf 'mod leaf;\n' >"$D/crates/fault/tests/sub.rs"
printf '#[test]\nfn leaf_ok() {}\n' >"$D/crates/fault/tests/sub/leaf.rs"
expect_pass "non-root module chain is reachable" "$D"

# --- 2. the same chain through a mod.rs is reachable ------------------------
# NEGATION: the mirror shape must not be the only one that works, or a
# refactor that moves a file to `mod.rs` form changes the verdict.
D="$(new_crate mod_rs_module)"
mkdir -p "$D/crates/fault/tests/sub"
printf 'mod leaf;\n' >"$D/crates/fault/tests/sub/mod.rs"
printf '#[test]\nfn leaf_ok() {}\n' >"$D/crates/fault/tests/sub/leaf.rs"
expect_pass "mod.rs module chain is reachable" "$D"

# --- 3. a file nothing references is dead -----------------------------------
# NEGATION: the guard must not have been defanged into "everything is
# reachable" — the whole point is that an unreferenced file is reported.
D="$(new_crate orphan_file)"
mkdir -p "$D/crates/fault/tests/sub"
printf '#[test]\nfn orphan() {}\n' >"$D/crates/fault/tests/sub/orphan.rs"
expect_fail_naming "unreferenced file is reported dead" "$D" \
  "crates/fault/tests/sub/orphan.rs"

# --- 4. a cargo-discovered test target is not dead --------------------------
# NEGATION: `tests/foo.rs` is auto-discovered by cargo as its own test
# target, so it IS compiled and must not be reported.
D="$(new_crate discovered_target)"
printf '#[test]\nfn standalone() {}\n' >"$D/crates/fault/tests/standalone.rs"
expect_pass "cargo-discovered test target is reachable" "$D"

# --- 5. an orphaned *_tests.rs under src/ is dead (#3429) ----------------------
# NEGATION: `processor_resolution_tests.rs` sat under src/ declared by no
# mod/#[path], so it never compiled. The guard historically only walked
# crates/*/tests/, so that class was invisible to it.
D="$(new_crate orphan_src_tests)"
printf '#[test]\nfn orphan_src() {}\n' >"$D/crates/fault/src/orphan_tests.rs"
expect_fail_naming "orphaned src *_tests.rs is reported dead" "$D" \
  "crates/fault/src/orphan_tests.rs"

# --- 6. a src *_tests.rs wired via #[path] from the lib root is live ----------
D="$(new_crate wired_src_tests)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

#[cfg(test)]
#[path = "wired_tests.rs"]
mod wired_tests;
EOF
printf '#[test]\nfn wired() {}\n' >"$D/crates/fault/src/wired_tests.rs"
expect_pass "src *_tests.rs wired via #[path] is reachable" "$D"

# --- 7. plain mod from file-module and mod.rs parents reach stem children -----
# Rust rules: `mod child_tests;` in `parent.rs` resolves under
# `parent/child_tests.rs`; in `parent2/mod.rs` under `parent2/child2_tests.rs`.
D="$(new_crate plain_mod_src_tests)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }
pub mod parent;
pub mod parent2;
EOF
mkdir -p "$D/crates/fault/src/parent" "$D/crates/fault/src/parent2"
printf '#[cfg(test)]\nmod child_tests;\n' >"$D/crates/fault/src/parent.rs"
printf '#[test]\nfn child() {}\n' >"$D/crates/fault/src/parent/child_tests.rs"
printf '#[cfg(test)]\nmod child2_tests;\n' >"$D/crates/fault/src/parent2/mod.rs"
printf '#[test]\nfn child2() {}\n' >"$D/crates/fault/src/parent2/child2_tests.rs"
expect_pass "plain-mod src *_tests.rs (file-module + mod.rs) reachable" "$D"

# --- 8. an orphaned plain src tests.rs is dead (full Mode 3 scope) ----------------
# NEGATION: Mode 3 used to scope only `*_tests.rs`; the dominant src test-file
# name is `tests.rs`, so an undeclared one sat outside the guard entirely.
D="$(new_crate orphan_src_plain_tests_rs)"
printf '#[test]\nfn orphan_plain() {}\n' >"$D/crates/fault/src/tests.rs"
expect_fail_naming "orphaned src tests.rs is reported dead" "$D" \
  "crates/fault/src/tests.rs"

# --- 9. an orphaned src test_support.rs is dead (full Mode 3 scope) ---------------
D="$(new_crate orphan_src_test_support)"
printf '#[test]\nfn orphan_support() {}\n' >"$D/crates/fault/src/test_support.rs"
expect_fail_naming "orphaned src test_support.rs is reported dead" "$D" \
  "crates/fault/src/test_support.rs"

# --- 10. an orphaned file in a tests/ subdirectory is dead -------------------------
D="$(new_crate orphan_tests_subdir)"
mkdir -p "$D/crates/fault/tests/deep/nested"
printf '#[test]\nfn deep_orphan() {}\n' >"$D/crates/fault/tests/deep/nested/orphan.rs"
expect_fail_naming "orphaned tests/ subdirectory file is reported dead" "$D" \
  "crates/fault/tests/deep/nested/orphan.rs"

# --- 11. a src/bin target root and its child are reachable -------------------------
# NEGATION: `src/bin/*.rs` is a cargo target root, not an exception: the bin
# entry itself and the helper it declares are compiled, so neither is dead.
D="$(new_crate bin_root_reachable)"
mkdir -p "$D/crates/fault/src/bin"
printf 'mod helper;\nfn main() { helper::h(); }\n' >"$D/crates/fault/src/bin/tool.rs"
printf 'pub fn h() {}\n' >"$D/crates/fault/src/bin/helper.rs"
expect_pass "src/bin target root and its child are reachable" "$D"

# --- 12. mirrors: wired plain src files are reachable -------------------------------
D="$(new_crate wired_plain_src)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "test_support.rs"]
mod test_support;
EOF
printf '#[test]\nfn wired_plain() {}\n' >"$D/crates/fault/src/tests.rs"
printf '#[test]\nfn wired_support() {}\n' >"$D/crates/fault/src/test_support.rs"
expect_pass "wired src tests.rs/test_support.rs are reachable" "$D"

# --- 13. a build.rs target root is reachable ----------------------------------------
D="$(new_crate build_root_reachable)"
printf 'mod build_helper;\nfn main() { build_helper::bh(); }\n' >"$D/crates/fault/build.rs"
printf 'pub fn bh() {}\n' >"$D/crates/fault/build_helper.rs"
expect_pass "build.rs target root is reachable" "$D"

# --- 14. a #[path] mod never reaches its default candidate (Q-11) -------------------
# NEGATION: `mod foo_tests;` with #[path = "real_tests.rs"] loads ONLY
# real_tests.rs; a foo_tests.rs beside it is declared by nobody and must be
# reported, not silently treated as reachable through the default rule.
D="$(new_crate path_exclusive_orphan)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

#[cfg(test)]
#[path = "real_tests.rs"]
mod foo_tests;
EOF
printf '#[test]\nfn real_one() {}\n' >"$D/crates/fault/src/real_tests.rs"
printf '#[test]\nfn shadow_orphan() {}\n' >"$D/crates/fault/src/foo_tests.rs"
expect_fail_naming "path-declared mod does not reach its default candidate" "$D" \
  "crates/fault/src/foo_tests.rs"

# --- 15. mirror: without the shadow file the same declaration is live --------------
D="$(new_crate path_exclusive_live)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

#[cfg(test)]
#[path = "real_tests.rs"]
mod foo_tests;
EOF
printf '#[test]\nfn real_one() {}\n' >"$D/crates/fault/src/real_tests.rs"
expect_pass "#[path] mod reaches only its declared target" "$D"

# --- 16. stacked attributes: #[path] is still bound to its own declaration ---------
D="$(new_crate path_stacked_attrs)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

#[cfg(test)]
#[path = "real2_tests.rs"]
#[allow(dead_code)]
mod bar_tests;
EOF
printf '#[test]\nfn real_two() {}\n' >"$D/crates/fault/src/real2_tests.rs"
printf '#[test]\nfn bar_shadow() {}\n' >"$D/crates/fault/src/bar_tests.rs"
expect_fail_naming "stacked-attribute #[path] is exclusive too" "$D" \
  "crates/fault/src/bar_tests.rs"

# --- 17a. a // comment between #[path] and its mod does not detach it -------------
D="$(new_crate path_comment_between)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

#[cfg(test)]
#[path = "real_tests.rs"]
// a comment between the attribute and its mod
mod foo_tests;
EOF
printf '#[test]\nfn real_one() {}\n' >"$D/crates/fault/src/real_tests.rs"
printf '#[test]\nfn shadow_orphan() {}\n' >"$D/crates/fault/src/foo_tests.rs"
expect_fail_naming "a // comment does not detach #[path] from its mod" "$D" \
  "crates/fault/src/foo_tests.rs"

# --- 17b. a /// doc comment between #[path] and its mod does not detach it ---------
D="$(new_crate path_doccomment_between)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

#[cfg(test)]
#[path = "real_tests.rs"]
/// a doc comment between the attribute and its mod
mod foo_tests;
EOF
printf '#[test]\nfn real_one() {}\n' >"$D/crates/fault/src/real_tests.rs"
printf '#[test]\nfn shadow_orphan() {}\n' >"$D/crates/fault/src/foo_tests.rs"
expect_fail_naming "a /// doc comment does not detach #[path] from its mod" "$D" \
  "crates/fault/src/foo_tests.rs"

# --- 18. cfg_attr(path = ...) makes BOTH destinations reachable (documented) ------
# The textual guard cannot evaluate the cfg_attr predicate, so it cannot
# know whether rustc loads the #[path] target or the default candidate.
# Both count as reachable: no false dead report, and the shadow-file
# detection is knowingly lost for this declaration shape.
D="$(new_crate cfg_attr_path_both)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

#[cfg_attr(test, path = "real_tests.rs")]
mod foo_tests;
EOF
printf '#[test]\nfn real_one() {}\n' >"$D/crates/fault/src/real_tests.rs"
printf '#[test]\nfn shadow_both() {}\n' >"$D/crates/fault/src/foo_tests.rs"
expect_pass "cfg_attr(path) counts both destinations reachable" "$D"

# --- 19. a bare mod inside an inline mod resolves under the inline dir ------------
D="$(new_crate inline_mod_correct)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

mod a {
    pub mod w;
}
EOF
mkdir -p "$D/crates/fault/src/a"
printf 'pub fn w() {}\n' >"$D/crates/fault/src/a/w.rs"
expect_pass "inline-nested mod resolves under a/ (correct location)" "$D"

# --- 20. mirror: the same file at the wrong location is dead -----------------------
D="$(new_crate inline_mod_wrong)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

mod a {
    pub mod w;
}
EOF
printf 'pub fn w() {}\n' >"$D/crates/fault/src/w.rs"
expect_fail_naming "inline-nested mod at the wrong location is dead" "$D" \
  "crates/fault/src/w.rs"

# --- 21. single-line inline mod: correct location reachable, wrong one dead -------
D="$(new_crate inline_oneline_correct)"
printf 'pub fn f() -> u8 { 0 }\nmod a { pub mod w; }\n' >"$D/crates/fault/src/lib.rs"
mkdir -p "$D/crates/fault/src/a"
printf 'pub fn w() {}\n' >"$D/crates/fault/src/a/w.rs"
expect_pass "single-line inline mod resolves under a/" "$D"

D="$(new_crate inline_oneline_wrong)"
printf 'pub fn f() -> u8 { 0 }\nmod a { pub mod w; }\n' >"$D/crates/fault/src/lib.rs"
printf 'pub fn w() {}\n' >"$D/crates/fault/src/w.rs"
expect_fail_naming "single-line inline mod's wrong location is dead" "$D" \
  "crates/fault/src/w.rs"

# --- 22. two inline levels resolve under both components --------------------------
D="$(new_crate inline_two_levels)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

mod a {
    pub mod b {
        pub mod w;
    }
}
EOF
mkdir -p "$D/crates/fault/src/a/b"
printf 'pub fn w() {}\n' >"$D/crates/fault/src/a/b/w.rs"
expect_pass "two-level inline mod resolves under a/b/" "$D"

D="$(new_crate inline_two_levels_wrong)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

mod a {
    pub mod b {
        pub mod w;
    }
}
EOF
printf 'pub fn w() {}\n' >"$D/crates/fault/src/w.rs"
expect_fail_naming "two-level inline mod's wrong location is dead" "$D" \
  "crates/fault/src/w.rs"

# --- 23. a declaration inside a comment does not count ----------------------------
D="$(new_crate comment_ghost)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

// mod ghost_tests;
EOF
printf '#[test]\nfn ghost() {}\n' >"$D/crates/fault/src/ghost_tests.rs"
expect_fail_naming "a mod declaration in a comment does not count" "$D" \
  "crates/fault/src/ghost_tests.rs"

# --- 24. pub(crate) visibility still resolves ---------------------------------------
D="$(new_crate pub_crate_mod)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

pub(crate) mod z_tests;
EOF
printf '#[test]\nfn zed() {}\n' >"$D/crates/fault/src/z_tests.rs"
expect_pass "pub(crate) mod declaration is reachable" "$D"

# --- 25. a benches target root and its child are reachable --------------------------
D="$(new_crate benches_root_reachable)"
cat >>"$D/crates/fault/Cargo.toml" <<'EOF'

[[bench]]
name = "b"
path = "benches/b.rs"
harness = false
EOF
mkdir -p "$D/crates/fault/benches"
printf 'mod helper;\nfn main() { helper::h(); }\n' >"$D/crates/fault/benches/b.rs"
printf 'pub fn h() {}\n' >"$D/crates/fault/benches/helper.rs"
expect_pass "benches target root and its child are reachable" "$D"

# --- 26. a tests/<name>/main.rs [[test]] target root and its child ------------------
D="$(new_crate tests_main_root_reachable)"
cat >>"$D/crates/fault/Cargo.toml" <<'EOF'

[[test]]
name = "xmain"
path = "tests/x/main.rs"
EOF
mkdir -p "$D/crates/fault/tests/x"
printf 'mod helper;\n' >"$D/crates/fault/tests/x/main.rs"
printf '#[test]\nfn helpered() {}\n' >"$D/crates/fault/tests/x/helper.rs"
expect_pass "tests/<name>/main.rs target root and its child are reachable" "$D"

# --- 27. a src/main.rs [[bin]] target root and its child ----------------------------
D="$(new_crate src_main_root_reachable)"
cat >>"$D/crates/fault/Cargo.toml" <<'EOF'

[[bin]]
name = "mainbin"
path = "src/main.rs"
EOF
printf 'mod helper;\nfn main() { helper::h(); }\n' >"$D/crates/fault/src/main.rs"
printf 'pub fn h() {}\n' >"$D/crates/fault/src/helper.rs"
expect_pass "src/main.rs bin root and its child are reachable" "$D"

# --- 28. an escaped-quote char literal does not desync the scan -------------------
# NEGATION: `'\''` consumed halfway left the closing quote to start a
# phantom literal/lifetime that swallowed the #[path] declaration after
# it, so the real target read as dead and the shadow as reachable.
D="$(new_crate char_literal_escape)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

const Q: char = '\'';

#[cfg(test)]
#[path = "real_tests.rs"]
mod foo_tests;
EOF
printf '#[test]\nfn real_one() {}\n' >"$D/crates/fault/src/real_tests.rs"
printf '#[test]\nfn shadow_orphan() {}\n' >"$D/crates/fault/src/foo_tests.rs"
expect_fail_naming "an escaped-quote char literal does not desync the scan" "$D" \
  "crates/fault/src/foo_tests.rs"

# --- 29. mirror: without the shadow the same declaration is live -------------------
D="$(new_crate char_literal_live)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

const Q: char = '\'';

#[cfg(test)]
#[path = "real_tests.rs"]
mod foo_tests;
EOF
printf '#[test]\nfn real_one() {}\n' >"$D/crates/fault/src/real_tests.rs"
expect_pass "char literal before a #[path] mod keeps it live" "$D"

# --- 30. a src/bin/<name>/main.rs bin root and its child are reachable --------------
D="$(new_crate bin_entry_main_root)"
cat >>"$D/crates/fault/Cargo.toml" <<'EOF'

[[bin]]
name = "t"
path = "src/bin/t/main.rs"
EOF
mkdir -p "$D/crates/fault/src/bin/t"
printf 'mod helper;\nfn main() { helper::h(); }\n' >"$D/crates/fault/src/bin/t/main.rs"
printf 'pub fn h() {}\n' >"$D/crates/fault/src/bin/t/helper.rs"
expect_pass "src/bin/<name>/main.rs bin root and its child are reachable" "$D"

# --- 31. mirror: an undeclared file beside the bin entry root is dead ---------------
D="$(new_crate bin_entry_main_shadow)"
cat >>"$D/crates/fault/Cargo.toml" <<'EOF'

[[bin]]
name = "t"
path = "src/bin/t/main.rs"
EOF
mkdir -p "$D/crates/fault/src/bin/t"
printf 'mod helper;\nfn main() { helper::h(); }\n' >"$D/crates/fault/src/bin/t/main.rs"
printf 'pub fn h() {}\n' >"$D/crates/fault/src/bin/t/helper.rs"
printf 'pub fn shadow() {}\n' >"$D/crates/fault/src/bin/t/shadow.rs"
expect_fail_naming "an undeclared file beside the bin entry root is dead" "$D" \
  "crates/fault/src/bin/t/shadow.rs"

# --- 35. a pile of tricky char/byte literals does not desync the scan -------------
# `'\x41'` has TWO hex digits after the x: consuming only `\x` would leave
# `41` (and the closing quote) to tokenize as phantom code over whatever
# declaration follows. Pins the whole-literal consumption for '\\',
# '\u{1F600}', '\x41', '"' and b'\'' in one file.
D="$(new_crate char_literals_pile)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

const A: [char; 3] = ['\\', '\u{1F600}', '\x41'];
const B: char = '"';
const C: u8 = b'\'';

#[cfg(test)]
#[path = "real_tests.rs"]
mod foo_tests;
EOF
printf '#[test]\nfn real_one() {}\n' >"$D/crates/fault/src/real_tests.rs"
printf '#[test]\nfn shadow_orphan() {}\n' >"$D/crates/fault/src/foo_tests.rs"
expect_fail_naming "mixed char/byte literals do not desync the scan" "$D" \
  "crates/fault/src/foo_tests.rs"

# --- 36. mirror: without the shadow the same declarations stay live ----------------
D="$(new_crate char_literals_live)"
cat >"$D/crates/fault/src/lib.rs" <<'EOF'
pub fn f() -> u8 { 0 }

const A: [char; 3] = ['\\', '\u{1F600}', '\x41'];
const B: char = '"';
const C: u8 = b'\'';

#[cfg(test)]
#[path = "real_tests.rs"]
mod foo_tests;
EOF
printf '#[test]\nfn real_one() {}\n' >"$D/crates/fault/src/real_tests.rs"
expect_pass "mixed char/byte literals keep the #[path] mod live" "$D"

echo
echo "check_dead_tests semantics harness: $passed passed, $failed failed"
[ "$failed" -eq 0 ]
