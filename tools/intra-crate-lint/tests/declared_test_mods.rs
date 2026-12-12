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
    tree.write("src/lib.rs", ROOT_PARENT);
    tree.write("src/tests.rs", BARE_TEST_FILE);
    let records = tree.records();
    assert!(
        !records.iter().any(|r| r.contains("InsideBareTestFile")),
        "a bare declaration in lib.rs makes the sibling tests.rs a test region: {records:?}"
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
