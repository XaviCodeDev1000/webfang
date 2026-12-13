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
    tree.write("lib.rs", ROOT_PARENT);
    tree.write("tests.rs", BARE_TEST_FILE);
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
