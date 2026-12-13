//! A `#[cfg(test)]` mod declared with its content in another file makes the
//! declared child file a test region.
//!
//! The file-size program extracts inline `#[cfg(test)]` mods into `*_tests.rs`
//! siblings wired from the parent (`#[cfg(test)] #[path = "..."] mod tests;`).
//! The gate lives at the declaration site, so the child file carries no `cfg`
//! attribute of its own — without the declaration pass the extractor would
//! scan it as production code and report the intra-crate references that the
//! same references never produced while they lived inline in the parent.
//!
//! A bare `#[cfg(test)] mod x;` (no `#[path]`) resolves the way Rust resolves
//! it (#3475): from a file module `a/b.rs` the child is `a/b/x.rs` (or
//! `a/b/x/mod.rs`); from a `mod.rs`/`lib.rs`/`main.rs` root it is the sibling
//! `<dir>/x.rs` (or `<dir>/x/mod.rs`).

#[path = "common/mod.rs"]
mod common;

use common::TempTree;
use intra_crate_lint::extract_tree;

/// Records of a scan whose root is a subdirectory of the tree — how the
/// production gate scans (`root` = a crate's `src/` dir), so the
/// root-shape rules see a `src`-named scanned root.
fn records_under(tree: &TempTree, sub: &str) -> Vec<String> {
    let extraction = extract_tree(&tree.root.join(sub)).expect("scan the src subdir");
    assert!(
        extraction.errors.is_empty(),
        "unexpected extraction errors: {:?}",
        extraction.errors
    );
    extraction
        .sites
        .iter()
        .map(|site| format!("{}\t{}\t{}", site.line, site.kind, site.path))
        .collect()
}

const PARENT: &str = r#"//! The production module.
use crate::domain::Production;

#[cfg(test)]
#[path = "wired_tests.rs"]
mod tests;

// The B36 property survives: production code after the declaration is still
// scanned.
use crate::infrastructure::AfterDeclaration;
"#;

const WIRED_TEST_FILE: &str = r#"//! The extracted test file: its gate is the parent's declaration.
use super::*;
use crate::infrastructure::InsideWiredTestFile;
"#;

const UNGATED_PARENT: &str = r#"//! A declaration without a `cfg(test)` predicate is NOT a test region.
use crate::domain::Production;

#[path = "unwired_tests.rs"]
mod tests;
"#;

const UNWIRED_TEST_FILE: &str = r#"use crate::infrastructure::InsideUnwiredFile;
"#;

const BARE_PARENT: &str = r#"//! Default resolution for a FILE MODULE (`parent.rs`): Rust loads
//! `#[cfg(test)] mod tests;` from `parent/tests.rs` (or `parent/tests/mod.rs`),
//! NOT from a `tests.rs` sibling next to `parent.rs` (#3475).
use crate::domain::Production;

#[cfg(test)]
mod tests;
"#;

const BARE_TEST_FILE: &str = r#"use crate::infrastructure::InsideBareTestFile;
"#;

const MOD_RS_PARENT: &str = r#"//! Default resolution for a `mod.rs` parent: `#[cfg(test)] mod tests;`
//! loads the `tests.rs` sibling in the same directory.
use crate::domain::Production;

#[cfg(test)]
mod tests;
"#;

const ROOT_PARENT: &str = r#"//! Default resolution for a crate root (`lib.rs`): `#[cfg(test)] mod tests;`
//! loads the `tests.rs` sibling in the same directory.
use crate::domain::Production;

#[cfg(test)]
mod tests;
"#;

#[test]
fn wired_test_file_is_excluded_whole() {
    let tree = TempTree::new("declared-wired");
    tree.write("application/parent.rs", PARENT);
    tree.write("application/wired_tests.rs", WIRED_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideWiredTestFile")),
        "the wired test file must be a test region by declaration: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("AfterDeclaration")),
        "production code after the declaration is still scanned: {records:?}"
    );
}

#[test]
fn ungated_declaration_is_not_a_test_region() {
    let tree = TempTree::new("declared-ungated");
    tree.write("application/parent.rs", UNGATED_PARENT);
    tree.write("application/unwired_tests.rs", UNWIRED_TEST_FILE);
    let records = tree.records();
    assert!(
        records.iter().any(|r| r.contains("InsideUnwiredFile")),
        "without the cfg(test) predicate the file is production code: {records:?}"
    );
}

#[test]
fn bare_declaration_from_a_file_module_resolves_under_its_stem_dir() {
    let tree = TempTree::new("declared-bare-file-module");
    tree.write("application/parent.rs", BARE_PARENT);
    tree.write("application/parent/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "a bare `#[cfg(test)] mod tests;` in parent.rs makes parent/tests.rs a test region (#3475): {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("Production")),
        "production code in the file module is still scanned: {records:?}"
    );
}

#[test]
fn bare_declaration_from_a_file_module_resolves_a_mod_rs_child() {
    let tree = TempTree::new("declared-bare-file-module-modrs");
    tree.write("application/parent.rs", BARE_PARENT);
    tree.write("application/parent/tests/mod.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "parent/tests/mod.rs is the file-module child form (#3475): {records:?}"
    );
}

#[test]
fn bare_declaration_from_a_mod_rs_resolves_the_sibling() {
    let tree = TempTree::new("declared-bare-modrs");
    tree.write("application/parent/mod.rs", MOD_RS_PARENT);
    tree.write("application/parent/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "a bare declaration in mod.rs makes the sibling tests.rs a test region (#3475): {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("Production")),
        "production code in mod.rs is still scanned: {records:?}"
    );
}

#[test]
fn bare_declaration_from_a_crate_root_resolves_the_sibling() {
    let tree = TempTree::new("declared-bare-root");
    tree.write("src/lib.rs", ROOT_PARENT);
    tree.write("src/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "a bare declaration in lib.rs makes the sibling tests.rs a test region: {records:?}"
    );
}

const INLINE_PARENT: &str = r#"//! A bare mod inside an inline mod: Rust resolves it under the inline
//! component (`parent/inner/tests.rs` from `parent.rs`), never as a sibling
//! of the declaring file.
use crate::domain::Production;

mod inner {
    #[cfg(test)]
    mod tests;
}

use crate::infrastructure::AfterInline;
"#;

const INLINE_PATH_PARENT: &str = r#"//! A #[path] inside an inline mod of a file module: the path resolves
//! relative to the stem directory plus the inline components
//! (`parent/inner/real.rs`).
use crate::domain::Production;

mod inner {
    #[cfg(test)]
    #[path = "real.rs"]
    mod tests;
}
"#;

const CFG_INLINE_PARENT: &str = r#"//! A bare mod inside a #[cfg(test)] inline mod is a test region by
//! ancestry: the inline gate compiles it only under test.
use crate::domain::Production;

#[cfg(test)]
mod inner {
    mod tests;
}
"#;

const DECOY_FILE: &str = r#"use crate::infrastructure::DecoySite;
"#;

#[test]
fn bare_mod_inside_an_inline_mod_in_a_file_module_resolves_under_the_inline_dir() {
    let tree = TempTree::new("declared-inline-file-module");
    tree.write("application/parent.rs", INLINE_PARENT);
    tree.write("application/parent/inner/tests.rs", BARE_TEST_FILE);
    tree.write("application/parent/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "parent/inner/tests.rs is the inline child file-module resolution: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "parent/tests.rs beside parent.rs is NOT the inline declaration's child: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("AfterInline")),
        "production code after the inline mod is still scanned: {records:?}"
    );
}

#[test]
fn bare_mod_inside_an_inline_mod_in_a_mod_rs_resolves_under_the_inline_dir() {
    let tree = TempTree::new("declared-inline-modrs");
    tree.write("application/parent/mod.rs", INLINE_PARENT);
    tree.write("application/parent/inner/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "a bare declaration inside an inline mod of mod.rs makes parent/inner/tests.rs a test region: {records:?}"
    );
}

#[test]
fn path_attr_inside_an_inline_mod_resolves_relative_to_stem_plus_inline() {
    let tree = TempTree::new("declared-inline-path");
    tree.write("application/parent.rs", INLINE_PATH_PARENT);
    tree.write("application/parent/inner/real.rs", BARE_TEST_FILE);
    tree.write("application/parent/real.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "parent/inner/real.rs is the #[path] target inside the inline mod: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "parent/real.rs is not the #[path] target: {records:?}"
    );
}

#[test]
fn bare_mod_inside_a_cfg_test_inline_mod_is_a_test_region_by_ancestry() {
    let tree = TempTree::new("declared-cfg-inline-ancestor");
    tree.write("application/parent.rs", CFG_INLINE_PARENT);
    tree.write("application/parent/inner/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "a bare mod under #[cfg(test)] mod inner is test-only by ancestry: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("Production")),
        "production code in the file module is still scanned: {records:?}"
    );
}

#[test]
fn a_main_rs_in_a_subdirectory_is_a_file_module_not_a_root() {
    let tree = TempTree::new("declared-subdir-main");
    tree.write("application/main.rs", BARE_PARENT);
    tree.write("application/main/tests.rs", BARE_TEST_FILE);
    tree.write("application/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "application/main/tests.rs is the stem child of a file module named main.rs: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "the sibling beside a subdirectory main.rs is NOT its child: {records:?}"
    );
}

#[test]
fn a_lib_rs_in_a_subdirectory_is_a_file_module_not_a_root() {
    let tree = TempTree::new("declared-subdir-lib");
    tree.write("application/lib.rs", BARE_PARENT);
    tree.write("application/lib/tests.rs", BARE_TEST_FILE);
    tree.write("application/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "application/lib/tests.rs is the stem child of a file module named lib.rs: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "the sibling beside a subdirectory lib.rs is NOT its child: {records:?}"
    );
}

#[test]
fn a_src_bin_entry_is_a_root_with_children_beside_it() {
    let tree = TempTree::new("declared-bin-root");
    tree.write("src/bin/tool.rs", BARE_PARENT);
    tree.write("src/bin/tests.rs", BARE_TEST_FILE);
    tree.write("src/bin/tool/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "src/bin/tests.rs is the sibling child of the bin root tool.rs: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "src/bin/tool/tests.rs is NOT the bin root's child: {records:?}"
    );
}

const ALL_PARENT: &str = r#"//! `#[cfg(all(test, …))]` on the declaration gates the child file just
//! as `#[cfg(test)]` does (the extractor's predicate).
use crate::domain::Production;

#[cfg(all(test, unix))]
mod tests;
"#;

const ANY_PARENT: &str = r#"//! `#[cfg(any(test, …))]` on the declaration gates the child file.
use crate::domain::Production;

#[cfg(any(test, feature = "x"))]
mod tests;
"#;

const NOT_PARENT: &str = r#"//! `#[cfg(not(test))]` is a production gate: the declared file is
//! production code, compiled exactly when NOT testing.
use crate::domain::Production;

#[cfg(not(test))]
mod tests;
"#;

const INLINE2_PATH_PARENT: &str = r#"//! A #[path] two inline levels deep in a file module resolves under
//! stem + both inline components (`parent/o1/o2/real.rs`).
use crate::domain::Production;

mod o1 {
    pub mod o2 {
        #[cfg(test)]
        #[path = "real.rs"]
        mod tests;
    }
}
"#;

#[test]
fn a_src_main_rs_is_a_crate_root() {
    let tree = TempTree::new("declared-src-main-root");
    tree.write("src/main.rs", BARE_PARENT);
    tree.write("src/tests.rs", BARE_TEST_FILE);
    tree.write("src/main/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "src/tests.rs beside src/main.rs is the crate-root child: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "src/main/tests.rs is not the crate root's child: {records:?}"
    );
}

#[test]
fn a_src_bin_entry_dir_main_rs_is_a_root() {
    let tree = TempTree::new("declared-bin-entry-main");
    tree.write("src/bin/t/main.rs", BARE_PARENT);
    tree.write("src/bin/t/tests.rs", BARE_TEST_FILE);
    tree.write("src/bin/t/main/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "src/bin/t/tests.rs beside the bin entry main.rs is its child: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "src/bin/t/main/tests.rs is not the bin entry's child: {records:?}"
    );
}

#[test]
fn a_tests_file_is_a_target_root() {
    let tree = TempTree::new("declared-tests-root");
    tree.write("tests/x.rs", BARE_PARENT);
    tree.write("tests/tests.rs", BARE_TEST_FILE);
    tree.write("tests/x/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "tests/tests.rs beside tests/x.rs is the target root's child: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "tests/x/tests.rs is not the target root's child: {records:?}"
    );
}

#[test]
fn a_tests_entry_dir_main_rs_is_a_target_root() {
    let tree = TempTree::new("declared-tests-entry-main");
    tree.write("tests/x/main.rs", BARE_PARENT);
    tree.write("tests/x/tests.rs", BARE_TEST_FILE);
    tree.write("tests/x/main/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "tests/x/tests.rs beside tests/x/main.rs is the target root's child: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "tests/x/main/tests.rs is not the target root's child: {records:?}"
    );
}

#[test]
fn a_build_rs_is_a_target_root() {
    let tree = TempTree::new("declared-build-root");
    tree.write("build.rs", BARE_PARENT);
    tree.write("tests.rs", BARE_TEST_FILE);
    tree.write("build/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "tests.rs beside build.rs is the build root's child: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "build/tests.rs is not the build root's child: {records:?}"
    );
}

#[test]
fn a_benches_file_is_a_target_root() {
    let tree = TempTree::new("declared-benches-root");
    tree.write("benches/b.rs", BARE_PARENT);
    tree.write("benches/tests.rs", BARE_TEST_FILE);
    tree.write("benches/b/tests.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "benches/tests.rs beside benches/b.rs is the bench root's child: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "benches/b/tests.rs is not the bench root's child: {records:?}"
    );
}

#[test]
fn path_attr_two_inline_levels_deep_resolves_under_both_components() {
    let tree = TempTree::new("declared-inline2-path");
    tree.write("application/parent.rs", INLINE2_PATH_PARENT);
    tree.write("application/parent/o1/o2/real.rs", BARE_TEST_FILE);
    tree.write("application/parent/real.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "parent/o1/o2/real.rs is the two-level inline #[path] target: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "parent/real.rs is not the two-level inline #[path] target: {records:?}"
    );
}

#[test]
fn cfg_all_on_a_declaration_gates_the_child_file() {
    let tree = TempTree::new("declared-cfg-all");
    tree.write("application/parent.rs", ALL_PARENT);
    tree.write("application/parent/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "cfg(all(test, unix)) on the declaration makes the child a test region: {records:?}"
    );
}

#[test]
fn cfg_any_on_a_declaration_gates_the_child_file() {
    let tree = TempTree::new("declared-cfg-any");
    tree.write("application/parent.rs", ANY_PARENT);
    tree.write("application/parent/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "cfg(any(test, feature)) on the declaration makes the child a test region: {records:?}"
    );
}

#[test]
fn cfg_not_on_a_declaration_does_not_gate_the_child_file() {
    let tree = TempTree::new("declared-cfg-not");
    tree.write("application/parent.rs", NOT_PARENT);
    tree.write("application/parent/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        records.iter().any(|r| r.contains("InsideBareTestFile")),
        "cfg(not(test)) is a production gate: the declared file stays production: {records:?}"
    );
}

const FILE_MODULE_C_PARENT: &str = r#"//! A bare `mod c;` declaration: the child resolves by the declaring
//! file's shape (beside a root, under the stem dir for a file module).
use crate::domain::Production;

#[cfg(test)]
mod c;
"#;

#[test]
fn under_a_src_root_only_lib_main_and_bin_entries_are_roots() {
    // Scanned root is the crate's src/ dir: tests/, benches/ and
    // examples/ entries under it are plain file modules (stem dir),
    // while lib.rs and bin entries keep children beside them.
    let tree = TempTree::new("declared-src-root-shapes");
    tree.write("src/lib.rs", FILE_MODULE_C_PARENT);
    tree.write("src/c.rs", BARE_TEST_FILE);
    tree.write("src/lib/c.rs", DECOY_FILE);
    tree.write("src/bin/t.rs", FILE_MODULE_C_PARENT);
    tree.write("src/bin/c.rs", BARE_TEST_FILE);
    tree.write("src/bin/t/c.rs", DECOY_FILE);
    tree.write("src/tests/x.rs", FILE_MODULE_C_PARENT);
    tree.write("src/tests/x/c.rs", BARE_TEST_FILE);
    tree.write("src/tests/c.rs", DECOY_FILE);
    tree.write("src/benches/b.rs", FILE_MODULE_C_PARENT);
    tree.write("src/benches/b/c.rs", BARE_TEST_FILE);
    tree.write("src/benches/c.rs", DECOY_FILE);
    tree.write("src/examples/e.rs", FILE_MODULE_C_PARENT);
    tree.write("src/examples/e/c.rs", BARE_TEST_FILE);
    tree.write("src/examples/c.rs", DECOY_FILE);
    tree.write("src/tests/x/main.rs", FILE_MODULE_C_PARENT);
    tree.write("src/tests/x/main/c.rs", BARE_TEST_FILE);
    tree.write("src/tests/x/c.rs", DECOY_FILE);
    let records = records_under(&tree, "src");
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "every declared child (beside roots, under stems) is a test region: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "every decoy at the wrong location stays production: {records:?}"
    );
}

#[test]
fn a_bin_directly_under_a_crate_root_is_not_a_root() {
    // Crate-root scan: bin/<name>.rs is a root only under src/bin/, never
    // directly under the crate root.
    let tree = TempTree::new("declared-crate-bin-direct");
    tree.write("bin/x.rs", FILE_MODULE_C_PARENT);
    tree.write("bin/x/c.rs", BARE_TEST_FILE);
    tree.write("bin/c.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "bin/x/c.rs is the stem child of the file module bin/x.rs: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "bin/c.rs beside bin/x.rs is not its child: {records:?}"
    );
}

const FILE_MODULE_D_PARENT: &str = r#"//! A bare `mod d;` declaration (the d-row twin of FILE_MODULE_C_PARENT).
use crate::domain::Production;

#[cfg(test)]
mod d;
"#;

#[test]
fn equivalence_tree_classifies_the_same_shapes_as_split_tests() {
    // The same synthetic crate layout split_tests.sh extracts from
    // (with Cargo.toml): src/tests/x.rs is a file module (stem child),
    // tests/x.rs is a target root (beside child), src/bin/t/main.rs
    // is a bin entry root (beside child), tests/x/main.rs is a target
    // root (beside child), benches/b.rs is a bench root (beside child),
    // and bin/x.rs directly under the crate root is NOT a root (stem
    // child). Scanned as a crate root; the src/-root scan of the same
    // shapes is under_a_src_root_only_lib_main_and_bin_entries_are_roots.
    let tree = TempTree::new("declared-equivalence-tree");
    tree.write(
        "Cargo.toml",
        "[package]\nname = \"equiv\"\nversion = \"0.0.0\"\n",
    );
    tree.write("src/tests/x.rs", FILE_MODULE_C_PARENT);
    tree.write("src/tests/x/c.rs", BARE_TEST_FILE);
    tree.write("src/tests/c.rs", DECOY_FILE);
    tree.write("tests/x.rs", FILE_MODULE_C_PARENT);
    tree.write("tests/c.rs", BARE_TEST_FILE);
    tree.write("tests/x/c.rs", DECOY_FILE);
    tree.write("src/bin/t/main.rs", FILE_MODULE_C_PARENT);
    tree.write("src/bin/t/c.rs", BARE_TEST_FILE);
    tree.write("src/bin/t/main/c.rs", DECOY_FILE);
    tree.write("tests/x/main.rs", FILE_MODULE_D_PARENT);
    tree.write("tests/x/d.rs", BARE_TEST_FILE);
    tree.write("tests/x/main/d.rs", DECOY_FILE);
    tree.write("benches/b.rs", FILE_MODULE_C_PARENT);
    tree.write("benches/c.rs", BARE_TEST_FILE);
    tree.write("benches/b/c.rs", DECOY_FILE);
    tree.write("bin/x.rs", FILE_MODULE_C_PARENT);
    tree.write("bin/x/c.rs", BARE_TEST_FILE);
    tree.write("bin/c.rs", DECOY_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "every declared child in the equivalence tree is a test region: {records:?}"
    );
    assert!(
        records.iter().any(|r| r.contains("DecoySite")),
        "every decoy at the wrong location stays production: {records:?}"
    );
}

#[test]
fn a_sibling_next_to_a_file_module_is_not_its_declared_child() {
    // The mirror of the file-module case: `tests.rs` BESIDE `parent.rs` is
    // not what Rust loads for `mod tests;` inside `parent.rs`, so it stays
    // production code. (This is the layout the pre-#3475 extractor wrongly
    // treated as the declared child.)
    let tree = TempTree::new("declared-bare-not-sibling");
    tree.write("application/parent.rs", BARE_PARENT);
    tree.write("application/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        records.iter().any(|r| r.contains("InsideBareTestFile")),
        "a tests.rs sibling of a file module is NOT resolved by its bare declaration: {records:?}"
    );
}
