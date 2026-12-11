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
use crate::application::backup_policy::{backup_sibling, backup_slots, preserve_abandoned_bytes};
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
/// a byte. Under the slot policy (#3333) it is skipped, not fatal: the
/// bytes land in the next slot and no refusal arms (the directory held
/// nothing, and losing the first slot loses no bytes).
#[test]
fn a_directory_wearing_the_backup_name_falls_through_to_the_next_slot() {
    let (_dir, artifact) = abandoned_artifact();
    fs::create_dir(backup_sibling(&artifact)).expect("a directory where the backup would be");

    preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");

    let slot1 = backup_slots(&artifact)[1].clone();
    assert_eq!(
        fs::read(&slot1).expect("read the second slot"),
        b"abandoned bytes",
        "the bytes landed in the next free slot"
    );
    assert!(
        unbacked_abandoned_bytes(&artifact).is_none(),
        "backed up in slot 1: a directory in slot 0 arms no refusal"
    );
}

/// The mirror case, and the reason arming on ANY `.bak` is wrong (the rejected
/// Option A): an artifact that already carries a readable backup keeps the
/// documented corruption policy — first bytes win their slot, the rewrite is
/// legitimate, and the later bytes take the NEXT slot (#3333) instead of being
/// dropped. Arming here would turn every second tear on the same export into
/// a refusal.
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
    let slot1 = backup_slots(&artifact)[1].clone();
    assert_eq!(
        fs::read(&slot1).expect("read the second slot"),
        b"later abandoned bytes",
        "the later abandonment is kept in its own slot, not dropped (#3333)"
    );
    assert!(
        unbacked_abandoned_bytes(&artifact).is_none(),
        "no refusal was ever armed here, and a readable backup does not invent one"
    );
}

/// A readable `.bak` holding OTHER bytes proves nothing about THESE bytes
/// (#3333 slots): they take the next free slot instead, and only THAT write
/// — these bytes provably on disk somewhere — disarms the refusal.
/// (Pre-#3333 this branch returned early and left the marker untouched;
/// under slots the fresh write supersedes the ambiguity.)
#[test]
fn a_backup_of_other_bytes_gets_a_fresh_slot_and_clears_the_refusal() {
    let (_dir, artifact) = abandoned_with_a_failed_backup();
    let backup = backup_sibling(&artifact);
    fs::write(&backup, b"bytes an even earlier abandonment left").expect("seed an older backup");

    preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");

    assert_eq!(
        fs::read(&backup).expect("read the first slot"),
        b"bytes an even earlier abandonment left",
        "the earlier abandonment keeps its slot"
    );
    let slot1 = backup_slots(&artifact)[1].clone();
    assert_eq!(
        fs::read(&slot1).expect("read the second slot"),
        b"abandoned bytes",
        "these bytes landed in their own slot"
    );
    assert!(
        unbacked_abandoned_bytes(&artifact).is_none(),
        "backed up in slot 1: the refusal for these bytes is spent"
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

/// #3333: every slot holds OTHER bytes — these abandoned bytes have no
/// backup anywhere, so the marker arms and the destructive step refuses.
#[test]
fn a_second_abandonment_with_every_slot_holding_other_bytes_arms_the_refusal() {
    let (_dir, artifact) = abandoned_artifact();
    for (slot, bytes) in backup_slots(&artifact).iter().zip([
        b"first abandoned bytes".as_slice(),
        b"second abandoned bytes".as_slice(),
        b"third abandoned bytes".as_slice(),
    ]) {
        fs::write(slot, bytes).expect("seed the slot");
    }

    preserve_abandoned_bytes(&artifact, b"fourth distinct bytes", "seam_test");

    let message = unbacked_abandoned_bytes(&artifact)
        .expect("no slot holds these bytes, so the refusal must arm (#3333)")
        .to_string();
    assert!(
        message.contains(".bak-2"),
        "the refusal names the probed slots: {message}"
    );
    assert!(
        message.contains("free or remove one"),
        "the refusal names the remedy: {message}"
    );
    assert!(
        preserve_abandoned_or_refuse(&artifact, b"fourth distinct bytes", "seam_test").is_err(),
        "the destructive step refuses while these bytes are unbacked"
    );
}

/// #3333: a second abandonment with different bytes takes the next free
/// slot instead of being silently dropped — both abandonments survive,
/// and no refusal is armed once the bytes are backed up.
#[test]
fn a_second_abandonment_with_different_bytes_takes_the_next_slot() {
    let (_dir, artifact) = abandoned_artifact();
    fs::write(backup_sibling(&artifact), b"first abandoned bytes").expect("seed first backup");

    preserve_abandoned_bytes(&artifact, b"second abandoned bytes", "seam_test");

    assert_eq!(
        fs::read(backup_sibling(&artifact)).expect("read the first backup"),
        b"first abandoned bytes",
        "the first abandoned bytes still win their slot"
    );
    let slot1 = backup_slots(&artifact)[1].clone();
    assert_eq!(
        fs::read(&slot1).expect("read the second slot"),
        b"second abandoned bytes",
        "the second abandonment kept its own slot"
    );
    assert!(
        unbacked_abandoned_bytes(&artifact).is_none(),
        "backed up in slot 1: no refusal"
    );
}

/// #3333 (S2): re-abandoning bytes a slot already holds never arms a
/// refusal — including when another slot holds different bytes first.
#[test]
fn abandoning_bytes_a_slot_already_holds_never_arms() {
    let (_dir, artifact) = abandoned_artifact();
    fs::write(backup_sibling(&artifact), b"other bytes entirely").expect("seed foreign backup");
    let matching_slot = backup_slots(&artifact)[1].clone();
    fs::write(&matching_slot, b"abandoned bytes").expect("seed the matching slot");

    preserve_abandoned_bytes(&artifact, b"abandoned bytes", "seam_test");

    assert!(
        unbacked_abandoned_bytes(&artifact).is_none(),
        "these exact bytes are already backed up in slot 1: no refusal"
    );
}

/// #3333: slot naming must not round-trip through `display()`. A non-UTF-8
/// artifact path keeps its bytes, so two distinct artifacts can never
/// collapse onto one slot.
#[cfg(unix)]
#[test]
fn backup_slots_preserve_non_utf8_path_bytes() {
    use std::os::unix::ffi::OsStrExt;

    let slots_of = |name: &[u8]| {
        let path = std::path::PathBuf::from(std::ffi::OsStr::from_bytes(name));
        crate::application::backup_policy::backup_slots(&path)
    };
    let a = slots_of(b"/tmp/a.\xff");
    let b = slots_of(b"/tmp/a.\xfe");

    assert_ne!(
        a[0].as_os_str().as_bytes(),
        b[0].as_os_str().as_bytes(),
        "distinct non-UTF-8 extensions must not share the first slot"
    );
    assert!(
        a[0].as_os_str().as_bytes().ends_with(b"\xff.bak"),
        "the first slot keeps the artifact's own extension bytes: {:?}",
        a[0]
    );
    assert_ne!(
        a[1].as_os_str().as_bytes(),
        b[1].as_os_str().as_bytes(),
        "distinct non-UTF-8 artifacts must not share a slot"
    );
    assert!(
        a[1].as_os_str().as_bytes().ends_with(b"\xff.bak-1"),
        "the slot keeps the artifact's own bytes: {:?}",
        a[1]
    );
}

/// #3333: the last slot is written, not just counted — a third distinct
/// abandonment occupies `.bak-2` and arms no refusal. (If the slot range
/// shrank to two, this is the test that would notice.)
#[test]
fn a_third_distinct_abandonment_occupies_the_last_slot() {
    let (_dir, artifact) = abandoned_artifact();
    let slots = backup_slots(&artifact);
    for (slot, bytes) in slots[..2].iter().zip([
        b"first abandoned bytes".as_slice(),
        b"second abandoned bytes".as_slice(),
    ]) {
        fs::write(slot, bytes).expect("seed the slot");
    }

    preserve_abandoned_bytes(&artifact, b"third abandoned bytes", "seam_test");

    assert_eq!(
        fs::read(&slots[2]).expect("read the last slot"),
        b"third abandoned bytes",
        "the third abandonment kept the last slot"
    );
    assert!(
        unbacked_abandoned_bytes(&artifact).is_none(),
        "backed up in the last slot: no refusal"
    );
}
