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

/// The seam makes the backup write fail: the artifact is recorded as unbacked
/// and no `.bak` appears, so nothing on disk pretends those bytes are safe.
#[test]
fn a_failing_backup_write_records_the_artifact_as_unbacked() {
    let (_dir, artifact) = abandoned_artifact();
    {
        let _fuse = FailingBackup::arm(&artifact);
        preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");
    }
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

/// The refusal is not sticky: once a backup write finally succeeds, the ledger
/// forgets the artifact and the next destructive step is allowed again.
#[test]
fn a_later_successful_backup_clears_the_refusal() {
    let (_dir, artifact) = abandoned_artifact();
    {
        let _fuse = FailingBackup::arm(&artifact);
        preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");
    }
    assert!(unbacked_abandoned_bytes(&artifact).is_some());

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
