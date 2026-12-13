//! The differential measurement against the real tree.
//!
//! The golden set is the extractor's complete output over
//! `crates/webfang_core/src` at the moment it was measured. It pins the
//! extractor's behaviour on the real code — semantically (#3442): the
//! comparison is over the multiset of `(file, kind, path)` sites, so a
//! comment-only edit that merely shifts line numbers does not invalidate
//! the golden set. Line numbers stay in the fixture (and in the extractor's
//! output) for humans; they are dropped only for this comparison.
//!
//! The golden set is only meaningful for the tree it was measured on: a change
//! to `crates/webfang_core/src` legitimately changes it, and the set is
//! refreshed in the same commit that changes the tree. The writer that
//! regenerates it is `scripts/refresh_real_tree_golden.sh`: run it from the
//! repository root and commit its output together with the tree change.
//!
//! The property that makes the extractor worth its cost — it sees the sites
//! the old awk scanner could not — is proved by a SYNTHETIC tree below, not by
//! a real violation in the repository. It used to be proved by a live site
//! (`domain/ssrf_guard.rs` — the `LLM_SSRF_TEST_HATCH_ENV` import, a
//! `domain` module importing `application`,
//! which the awk scanner missed because a doc comment mentioning
//! `#[cfg(test)]` blinded the rest of that file). That site was FIXED — the
//! constant it named moved to the domain — and a witness that stops existing
//! when the defect is closed is a witness that rots: it would fail the moment
//! the repository is repaired. The property is a property of the extractor, so
//! it is now asserted on a fixture.

#[path = "common/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use common::{real_tree_root, TempTree};
use intra_crate_lint::{extract_tree, Kind, Site};

fn golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("real_tree_sites.txt")
}

/// The remedy the golden-mismatch asserts must name: until #2499 the refresh
/// procedure lived nowhere in the tree, so a red differential test told the
/// contributor WHAT changed without telling them HOW to reconcile it.
const GOLDEN_REMEDY: &str = "refresh the golden set with `bash scripts/refresh_real_tree_golden.sh` from the repository root and commit it in the SAME commit that changes the tree";

#[test]
fn the_real_tree_parses_without_errors_and_matches_the_golden_set() {
    let root = real_tree_root();
    assert!(
        root.is_dir(),
        "the real tree is missing: {}",
        root.display()
    );

    let extraction = extract_tree(&root).expect("scan the real tree");
    assert!(
        extraction.errors.is_empty(),
        "the real tree must parse without errors: {:?}",
        extraction.errors
    );

    let golden = fs::read_to_string(golden_path()).expect("read the golden set");
    let produced = produced_keys(&extraction.sites);
    let golden = golden_keys(&golden);

    assert_eq!(
        produced.len(),
        golden.len(),
        "the number of sites changed — {GOLDEN_REMEDY}"
    );
    let diff = semantic_diff(&produced, &golden);
    assert!(
        diff.is_empty(),
        "the extracted site set changed (compared as file/kind/path multisets, \
         line-insensitive, #3442):\n{}\n{GOLDEN_REMEDY}",
        diff.join("\n")
    );
}

/// A module whose DOC COMMENT mentions `#[cfg(test)]` before the import.
///
/// The mention is prose, not an attribute. A scanner that classifies by the
/// text of the line mistakes the rest of the file for a test region and
/// reports nothing from it — the blind spot that let a `domain` module import
/// `application` for months without the gate seeing it.
const BLIND_SPOT_FILE: &str = r#"//! A module whose doc comment mentions `#[cfg(test)]`.
//!
//! The mention is prose, not an attribute: a scanner that classifies by the
//! text of the line mistakes the rest of this file for a test region.

/// The read sits behind `#[cfg(test)]` in production builds.
use crate::application::llm_extraction::LLM_SSRF_TEST_HATCH_ENV;
"#;

/// The semantic identity of one site: `(file, kind, path)`. The line field
/// of the `<file>\t<line>\t<kind>\t<path>` record is deliberately dropped
/// (#3442): line numbers are layout, not behaviour, so a comment-only edit
/// above a site must not invalidate the golden set. Multiplicity is kept —
/// two identical keys on different lines are two sites.
type SiteKey = (String, String, String);

fn produced_keys(sites: &[Site]) -> Vec<SiteKey> {
    sites
        .iter()
        .map(|site| (site.file.clone(), site.kind.to_string(), site.path.clone()))
        .collect()
}

fn golden_keys(golden: &str) -> Vec<SiteKey> {
    golden
        .lines()
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(
                fields.len(),
                4,
                "malformed golden record (want <file>\\t<line>\\t<kind>\\t<path>): {line:?}"
            );
            // The line field is validated (a non-numeric line means a
            // malformed fixture) but not compared (#3442). Strictness is
            // fail-closed on every field the extractor can emit: a line
            // below 1, a kind outside use|inline|choke, or an empty file
            // or path is a malformed fixture, never a comparable record.
            let line_no: usize = fields[1]
                .parse()
                .expect("golden record line field must be a number");
            assert!(
                line_no >= 1,
                "malformed golden record (line must be >= 1): {line:?}"
            );
            assert!(
                matches!(fields[2], "use" | "inline" | "choke"),
                "malformed golden record (kind must be one of use|inline|choke): {line:?}"
            );
            assert!(
                !fields[0].is_empty() && !fields[3].is_empty(),
                "malformed golden record (file and path must be non-empty): {line:?}"
            );
            (
                fields[0].to_string(),
                fields[2].to_string(),
                fields[3].to_string(),
            )
        })
        .collect()
}

/// The symmetric difference of two site-key multisets, one line per
/// mismatched key: `+` for keys produced more often than golden, `-` for
/// keys golden has more often. Empty means the multisets are equal.
fn semantic_diff(produced: &[SiteKey], golden: &[SiteKey]) -> Vec<String> {
    let mut counts: BTreeMap<&SiteKey, (usize, usize)> = BTreeMap::new();
    for key in produced {
        counts.entry(key).or_default().0 += 1;
    }
    for key in golden {
        counts.entry(key).or_default().1 += 1;
    }
    counts
        .into_iter()
        .filter(|(_, (p, g))| p != g)
        .map(|((file, kind, path), (p, g))| {
            let sign = if p > g { "+" } else { "-" };
            format!("{sign}{file}\t{kind}\t{path} (produced {p}, golden {g})")
        })
        .collect()
}

const SHIFT_BASE: &str = "use crate::domain::Production;\n";

const SHIFTED: &str = "\
// A comment-only edit above the site: three lines added, no code change.
// Second added line.
// Third added line.
use crate::domain::Production;
";

#[test]
fn a_pure_line_shift_passes_the_semantic_comparison() {
    let base = TempTree::new("golden-shift-base");
    base.write("domain/mod_a.rs", SHIFT_BASE);
    let golden: String = base
        .sites()
        .iter()
        .map(|site| format!("{site}\n"))
        .collect();

    let shifted = TempTree::new("golden-shifted");
    shifted.write("domain/mod_a.rs", SHIFTED);
    let shifted_sites = shifted.sites();

    // Sanity: the shift is real — the site sits on a different line.
    assert_ne!(
        base.sites()[0].line,
        shifted_sites[0].line,
        "fixture must actually shift the line"
    );

    let diff = semantic_diff(&produced_keys(&shifted_sites), &golden_keys(&golden));
    assert!(
        diff.is_empty(),
        "a pure line-number shift must pass the semantic comparison (#3442): {diff:?}"
    );
}

#[test]
fn a_genuine_site_change_still_fails_the_semantic_comparison() {
    let base = TempTree::new("golden-genuine-base");
    base.write("domain/mod_a.rs", SHIFT_BASE);
    let golden: String = base
        .sites()
        .iter()
        .map(|site| format!("{site}\n"))
        .collect();

    let changed = TempTree::new("golden-genuine-changed");
    changed.write(
        "domain/mod_a.rs",
        "use crate::domain::Production;\nuse crate::infrastructure::ExtraSite;\n",
    );
    let diff = semantic_diff(&produced_keys(&changed.sites()), &golden_keys(&golden));
    // The diff is compared COMPLETE and exact: a genuinely new site appears
    // alone, and nothing unchanged leaks into it (#3442 strictness).
    assert_eq!(
        diff,
        vec!["+domain/mod_a.rs\tuse\tcrate::infrastructure::ExtraSite (produced 1, golden 0)"]
    );
}

#[test]
fn multiplicity_is_preserved_in_the_semantic_comparison() {
    let site = |line| Site {
        file: "domain/mod_a.rs".to_string(),
        line,
        kind: Kind::Use,
        path: "crate::domain::Production".to_string(),
    };
    // Same key on DIFFERENT lines: still two sites (multiplicity is kept
    // even though the line field is dropped, #3442).
    let produced = vec![site(7), site(9)];
    let golden = vec![site(7)];
    let diff = semantic_diff(&produced_keys(&produced), &produced_keys(&golden));
    assert_eq!(
        diff,
        vec!["+domain/mod_a.rs\tuse\tcrate::domain::Production (produced 2, golden 1)"]
    );
}

// --- malformed golden records: strict parsing, one form per test ----------------
// The golden is a fixture other tools regenerate; a record it cannot read
// must fail loudly here instead of comparing as something else.

#[test]
#[should_panic(expected = "malformed golden record")]
fn a_golden_record_with_too_few_fields_is_malformed() {
    let _ = golden_keys("domain/mod_a.rs\t7\tuse\n");
}

#[test]
#[should_panic(expected = "golden record line field must be a number")]
fn a_golden_record_with_a_non_numeric_line_is_malformed() {
    let _ = golden_keys("domain/mod_a.rs\txx\tuse\tcrate::domain::Production\n");
}

#[test]
#[should_panic(expected = "line must be >= 1")]
fn a_golden_record_with_line_zero_is_malformed() {
    let _ = golden_keys("domain/mod_a.rs\t0\tuse\tcrate::domain::Production\n");
}

#[test]
#[should_panic(expected = "kind must be one of use|inline|choke")]
fn a_golden_record_with_an_unknown_kind_is_malformed() {
    let _ = golden_keys("domain/mod_a.rs\t7\tbogus\tcrate::domain::Production\n");
}

#[test]
#[should_panic(expected = "file and path must be non-empty")]
fn a_golden_record_with_an_empty_file_is_malformed() {
    let _ = golden_keys("\t7\tuse\tcrate::domain::Production\n");
}

#[test]
#[should_panic(expected = "file and path must be non-empty")]
fn a_golden_record_with_an_empty_path_is_malformed() {
    let _ = golden_keys("domain/mod_a.rs\t7\tuse\t\n");
}

#[test]
fn the_extractor_sees_past_the_doc_comment_blind_spot() {
    let tree = TempTree::new("blindspot");
    tree.write("domain/ssrf_guard.rs", BLIND_SPOT_FILE);

    let records = tree.records();
    assert!(
        records
            .iter()
            .any(|record| record.ends_with("\tuse\tcrate::application::llm_extraction::LLM_SSRF_TEST_HATCH_ENV")),
        "the extractor must see the import that follows a doc comment mentioning #[cfg(test)]: {records:?}"
    );
}
