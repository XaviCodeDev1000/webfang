//! #3292 seam tests — the shared abandoned-bytes policy at unit level.
//!
//! Two layers pin the guard. These unit tests need NO feature: a bare
//! `cargo nextest run -p webfang_core` still exercises the ledger and the
//! fail-closed conversion. The public-API refusals in
//! `tests/unbacked_overwrite_refusal_test.rs` are the behavioural layer and need
//! the `crash-injection` fuse, because only an in-code seam can make a `.bak`
//! write fail on every platform.
//!
//! This module is its own file because `record_store.rs` sits inside the
//! 500-line hard limit (S6).

use crate::application::abandoned_bytes::{
    preserve_abandoned_or_refuse, unbacked_abandoned_bytes, FailingBackup,
};
use crate::application::resume::{backup_sibling, preserve_abandoned_bytes};
use std::fs;
use tempfile::TempDir;

/// An artifact holding bytes a reader abandoned, in a writable temp dir.
fn abandoned_artifact() -> (TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let artifact = dir.path().join("state.json");
    fs::write(&artifact, b"abandoned bytes").expect("seed the artifact");
    (dir, artifact)
}

/// An artifact whose ONE abandonment already failed to back up.
///
/// The fuse is armed inside the block and released on exit, so the marker is
/// armed and a later backup of the same artifact can still succeed. This is the
/// shared Arrange of every test that starts from a failed backup write.
fn abandoned_with_a_failed_backup() -> (TempDir, std::path::PathBuf) {
    let (dir, artifact) = abandoned_artifact();
    {
        let _fuse = FailingBackup::arm(&artifact);
        preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");
    }
    assert!(
        unbacked_abandoned_bytes(&artifact).is_some(),
        "the failed backup must arm the refusal"
    );
    (dir, artifact)
}

/// The seam makes the backup write fail: the artifact is recorded as unbacked
/// and no `.bak` appears, so nothing on disk pretends those bytes are safe.
#[test]
fn a_failing_backup_write_records_the_artifact_as_unbacked() {
    let (_dir, artifact) = abandoned_with_a_failed_backup();
    assert!(
        !backup_sibling(&artifact).exists(),
        "an injected failure writes no backup"
    );
    let message = unbacked_abandoned_bytes(&artifact)
        .expect("a failed backup must be recorded, not only logged")
        .to_string();
    assert!(
        message.contains("never backed up"),
        "the refusal says why: {message}"
    );
    assert!(
        message.contains(&artifact.display().to_string()),
        "the refusal names the path it protects: {message}"
    );
}

/// The fail-closed conversion S3 asks for: for a caller whose next step
/// destroys the bytes, the same failed write is an error carrying the path.
#[test]
fn the_fail_closed_conversion_carries_the_path() {
    let (_dir, artifact) = abandoned_artifact();
    let _fuse = FailingBackup::arm(&artifact);

    let error = preserve_abandoned_or_refuse(&artifact, b"abandoned bytes", "seam_test")
        .expect_err("a failed backup must refuse the destructive step");
    assert_eq!(
        error.kind(),
        std::io::ErrorKind::InvalidData,
        "the refusal is an invalid-data error, not a generic failure: {error}"
    );
    assert!(
        error.to_string().contains(&artifact.display().to_string()),
        "the refusal names the path it protects: {error}"
    );
}

/// A `.bak` that cannot hold the abandoned bytes is NOT a backup (#3292): a
/// directory wearing the backup name passes `Path::exists()` and never stores
/// a byte, so the early return it used to cause disarmed the guard on exactly
/// the artifacts whose bytes are the only copy.
#[test]
fn a_directory_wearing_the_backup_name_arms_the_refusal() {
    let (_dir, artifact) = abandoned_artifact();
    fs::create_dir(backup_sibling(&artifact)).expect("a directory where the backup would be");

    preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");

    assert!(
        unbacked_abandoned_bytes(&artifact).is_some(),
        "a backup that cannot hold the bytes must arm the refusal"
    );
}

/// The mirror case, and the reason arming on ANY `.bak` is wrong (the rejected
/// Option A): an artifact that already carries a readable backup keeps the
/// documented corruption policy — first bytes win, the rewrite is legitimate.
/// Arming here would turn every second tear on the same export into a refusal.
#[test]
fn a_preexisting_backup_still_allows_the_destructive_step() {
    let (_dir, artifact) = abandoned_artifact();
    let backup = backup_sibling(&artifact);
    fs::write(&backup, b"first abandoned bytes").expect("seed a readable backup");

    preserve_abandoned_bytes(&artifact, b"later abandoned bytes", "seam_test");

    assert_eq!(
        fs::read(&backup).expect("read the backup"),
        b"first abandoned bytes",
        "the first abandoned bytes still win over later ones"
    );
    assert!(
        unbacked_abandoned_bytes(&artifact).is_none(),
        "no refusal was ever armed here, and a readable backup does not invent one"
    );
}

/// A readable `.bak` proves nothing about THESE bytes: it may hold an earlier
/// abandonment's. Clearing the marker in that branch would silently disarm a
/// refusal armed for DIFFERENT bytes and re-permit the destructive rewrite, so
/// the ledger must come out of it exactly as it went in (#3292).
#[test]
fn a_readable_backup_does_not_disarm_a_refusal_armed_for_other_bytes() {
    let (_dir, artifact) = abandoned_with_a_failed_backup();
    let backup = backup_sibling(&artifact);
    fs::write(&backup, b"bytes an even earlier abandonment left").expect("seed an older backup");

    preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");

    assert!(
        unbacked_abandoned_bytes(&artifact).is_some(),
        "a readable backup holding OTHER bytes must not disarm the refusal for these ones"
    );
}

/// Re-reading the SAME abandoned bytes is what a caller does when it consults
/// the file twice; the second read sees the backup its own first read wrote and
/// must not turn that into a refusal of a legitimate write.
#[test]
fn rereading_the_same_abandoned_bytes_does_not_arm_a_false_refusal() {
    let (_dir, artifact) = abandoned_artifact();

    preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");
    preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");

    assert!(
        unbacked_abandoned_bytes(&artifact).is_none(),
        "identical bytes re-read must never refuse a legitimate write"
    );
}

/// The refusal is not sticky: once a backup write finally succeeds, the ledger
/// forgets the artifact and the next destructive step is allowed again.
#[test]
fn a_later_successful_backup_clears_the_refusal() {
    let (_dir, artifact) = abandoned_with_a_failed_backup();

    preserve_abandoned_or_refuse(&artifact, b"abandoned bytes", "seam_test")
        .expect("the fuse is released, so the backup succeeds and the step is allowed");

    assert_eq!(
        fs::read(backup_sibling(&artifact)).expect("read the backup"),
        b"abandoned bytes",
        "the backup now holds the abandoned bytes"
    );
    assert!(
        unbacked_abandoned_bytes(&artifact).is_none(),
        "a successful backup must clear the refusal"
    );
}
