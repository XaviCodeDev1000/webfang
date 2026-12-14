//! #3334 — a failed pre-migration backup refuses the next overwrite.
//!
//! Sibling of `tests.rs` (500-line ratchet): the behavioural pins for the
//! backup-failed ledger state — the overwrite refuses and names the path,
//! the stale checkpoint is still deletable at close, and a successful
//! backup never arms anything. Removing the guard turns the first test
//! red at its `expect_err`.

use tempfile::TempDir;

use super::*;

/// Seed a stale-version checkpoint at `checkpoint.json` in a fresh temp
/// directory, returning the directory (kept alive by the caller) and the
/// checkpoint path.
fn seeded_stale_checkpoint() -> (TempDir, std::path::PathBuf) {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    let stale = CrawlCheckpoint {
        version: 1,
        ..CrawlCheckpoint::new()
    };
    BincodeCheckpoint::new()
        .save(&stale, &path)
        .expect("seed the stale checkpoint");
    (tmp, path)
}

/// The error of a save refused by a persisted overwrite refusal (#3444):
/// the save must be refused, and the caller asserts it names the path.
fn refused_save_error(path: &std::path::Path) -> String {
    BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), path)
        .expect_err("the persisted refusal must refuse the overwrite after a restart")
}

/// A stale-version checkpoint whose pre-migration backup cannot be written
/// must refuse the next save, naming the path — and must still be
/// deletable at close (the backup-failed marker never spares deletion).
#[test]
fn a_failed_premigration_backup_refuses_the_next_save_and_names_the_path() {
    let (_tmp, path) = seeded_stale_checkpoint();

    // Arm the backup-write failure, then load: the version gate discards
    // the stale payload and tries to preserve it as `.bak` — the copy
    // fails, so the bytes on disk are the only copy left.
    let guard = crate::application::abandoned_bytes::FailingBackup::arm(&path);
    assert!(
        BincodeCheckpoint::new().load(&path).is_none(),
        "stale version must be discarded"
    );
    drop(guard);

    let err = BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect_err("the overwrite must be refused while the backup is missing");
    assert!(
        err.contains(&path.display().to_string()),
        "the refusal names the path: {err}"
    );

    // The stale checkpoint is still removed at close: a failed backup copy
    // does not spare deletion the way unbacked abandoned bytes do (#3334).
    assert_eq!(
        delete_checkpoint_file(&path),
        CheckpointRemoval::Removed,
        "a backup-failed marker must never resurrect the stale checkpoint"
    );
    assert!(!path.exists(), "the stale file is gone");

    // And the refusal is spent with the file: the next save proceeds.
    BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect("after removal the save proceeds");
}

/// A successful pre-migration backup never arms a refusal: the `.bak`
/// holds the exact pre-migration bytes and the next save proceeds.
#[test]
fn a_successful_premigration_backup_never_arms_the_refusal() {
    let (_tmp, path) = seeded_stale_checkpoint();
    let original = std::fs::read(&path).unwrap();

    assert!(BincodeCheckpoint::new().load(&path).is_none());
    let backup = crate::application::backup_policy::backup_sibling(&path);
    assert_eq!(
        std::fs::read(&backup).unwrap(),
        original,
        "the .bak holds the pre-migration bytes byte for byte"
    );
    BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect("a backed-up artifact overwrites freely");
}

/// Pre-existing backup slots must not spend the refusal: a failed write can
/// leave truncated remains rather than a copy of these bytes, and their mere
/// existence proves nothing about holding them, so when every slot holds
/// other bytes the refusal stays armed (#3334 under the #3333 slot policy,
/// mirroring the #3292 rule).
#[test]
fn an_existing_bak_does_not_spend_the_backup_failed_refusal() {
    let (_tmp, path) = seeded_stale_checkpoint();

    let guard = crate::application::abandoned_bytes::FailingBackup::arm(&path);
    assert!(
        BincodeCheckpoint::new().load(&path).is_none(),
        "stale version must be discarded"
    );
    drop(guard);

    // The injected failure landed nothing; a real one can leave a truncated
    // `.bak` behind. Under the #3333 slot policy the refusal is spent only
    // when a slot provably holds these bytes, so seed EVERY slot with
    // truncated remains: a second load still cannot back these bytes up.
    for slot in crate::application::backup_policy::backup_slots(&path) {
        std::fs::write(&slot, b"truncated").unwrap();
    }
    assert!(BincodeCheckpoint::new().load(&path).is_none());

    BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect_err("an existing .bak must not disarm the backup-failed refusal");
}

/// #3444: the backup-failed refusal must survive a process restart. The
/// in-memory ledger is cleared to simulate the fresh process; the on-disk
/// marker alone must still refuse the overwrite and leave the only copy
/// byte-identical.
#[test]
fn backup_failure_refusal_survives_process_restart() {
    let (_tmp, path) = seeded_stale_checkpoint();
    let original = std::fs::read(&path).unwrap();

    let guard = crate::application::abandoned_bytes::FailingBackup::arm(&path);
    assert!(BincodeCheckpoint::new().load(&path).is_none());
    drop(guard);

    // Simulate the restart: a fresh process has no in-memory ledger.
    crate::application::abandoned_bytes::clear_backup_failed(&path);
    assert!(
        crate::application::abandoned_bytes::backup_failed_bytes(&path).is_none(),
        "the in-memory marker is gone after the simulated restart"
    );

    let err = refused_save_error(&path);
    assert!(
        err.contains(&path.display().to_string()),
        "the refusal names the path: {err}"
    );
    assert_eq!(
        std::fs::read(&path).unwrap(),
        original,
        "the refused write must leave the only copy untouched"
    );
}

/// #3444: a marker whose artifact no longer exists protects nothing. An
/// operator who deleted the only copy on purpose must be able to write the
/// artifact again; before the guard the persisted refusal blocked every future
/// save (and close kept a file that was not there).
#[test]
fn a_marker_whose_artifact_is_gone_refuses_nothing() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    // A previous process armed the refusal while the file existed; the
    // operator then removed the file, leaving the marker behind.
    crate::application::backup_policy::arm_unbacked_refusal(&path, "checkpoint_crc_mismatch");
    crate::application::abandoned_bytes::clear_unbacked(&path);

    assert!(
        crate::application::backup_policy::persistent_unbacked_stage(&path).is_none(),
        "a marker whose artifact is gone keeps nothing (#3444)"
    );
    BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect("a vanished artifact must not block the write that recreates it");
    assert_eq!(
        delete_checkpoint_file(&path),
        CheckpointRemoval::Removed,
        "the recreated checkpoint closes cleanly: the stale refusal was spent"
    );
}

/// #3444/#3308: the unbacked-abandoned refusal must also survive a restart,
/// at BOTH remaining writers: the next save refuses, and close-time
/// deletion keeps the file instead of unlinking the only copy.
#[test]
fn unbacked_refusal_survives_process_restart() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect("seed a valid checkpoint");
    let mut data = std::fs::read(&path).unwrap();
    let last = data.len() - 1;
    data[last] ^= 0xFF;
    std::fs::write(&path, &data).unwrap();

    let guard = crate::application::abandoned_bytes::FailingBackup::arm(&path);
    assert!(
        BincodeCheckpoint::new().load(&path).is_none(),
        "CRC-mismatched bytes are abandoned"
    );
    drop(guard);

    // Simulate the restart: a fresh process has no in-memory ledger.
    crate::application::abandoned_bytes::clear_unbacked(&path);
    assert!(
        crate::application::abandoned_bytes::unbacked_abandoned_bytes(&path).is_none(),
        "the in-memory marker is gone after the simulated restart"
    );

    let err = refused_save_error(&path);
    assert!(
        err.contains(&path.display().to_string()),
        "the refusal names the path: {err}"
    );
    assert_eq!(
        delete_checkpoint_file(&path),
        CheckpointRemoval::KeptUnbacked,
        "close-time deletion must keep the only copy after a restart"
    );
    assert_eq!(
        std::fs::read(&path).unwrap(),
        data,
        "both refused writers leave the only copy byte-identical"
    );
}

/// Backup slots that exist but are not readable files never held the bytes:
/// when no slot can hold them, the refusal arms instead of being spent
/// (#3334 under the #3333 slot policy, mirroring #3292).
#[test]
fn an_unreadable_bak_arms_the_backup_failed_refusal() {
    let (_tmp, path) = seeded_stale_checkpoint();

    // Every slot is a directory wearing the backup name: no slot can hold
    // the bytes, so the refusal arms (#3334 under the #3333 slot policy).
    for slot in crate::application::backup_policy::backup_slots(&path) {
        std::fs::create_dir(&slot).unwrap();
    }
    assert!(BincodeCheckpoint::new().load(&path).is_none());

    let err = BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect_err("an unreadable .bak must arm the refusal, not spend it");
    assert!(
        err.contains(&path.display().to_string()),
        "the refusal names the path: {err}"
    );
}

// Read-path abandonments moved here under the file-size ratchet (#3308/#3299).

/// #3299 (G3): a checkpoint whose CRC32 does not match is rejected bytes,
/// never a legacy checkpoint to accept. A whole file that parses as the old
/// schema with the CURRENT version must still be refused — unverified bytes
/// are not resumed — and its exact bytes preserved before any later rewrite.
/// Before the fix the legacy fallback ran first and returned `Some(state)`.
#[test]
fn corrupt_checkpoint_is_not_accepted_as_legacy() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    let payload = format!(
        r#"{{"visited":["https://a.com"],"queued":[],"pages_crawled":3,"version":{CURRENT_CHECKPOINT_VERSION},"banned_domains":[]}}"#
    );
    let bytes = payload.into_bytes();
    let stored = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    assert_ne!(
        stored,
        crc32fast::hash(&bytes[4..]),
        "the fixture must land on the CRC-mismatch branch"
    );
    std::fs::write(&path, &bytes).unwrap();

    let store = BincodeCheckpoint::new();
    assert!(
        store.load(&path).is_none(),
        "CRC-mismatched bytes must never be accepted as a legacy checkpoint"
    );
    let backup = crate::application::backup_policy::backup_sibling(&path);
    assert_eq!(
        std::fs::read(&backup).expect("rejected bytes must be preserved as .bak"),
        bytes,
        "the .bak must carry the exact rejected bytes"
    );
}

/// #3308 leftover: a checkpoint too small to hold a CRC32 header is still
/// rejected bytes. The caller starts fresh and the next save renames over
/// the file, so the tiny original must be preserved first like every other
/// abandonment — before the fix this branch returned `None` with no backup.
#[test]
fn too_small_checkpoint_is_preserved_before_the_rewrite() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    let tiny: [u8; 2] = [0xAA, 0xBB];
    std::fs::write(&path, tiny).unwrap();

    let store = BincodeCheckpoint::new();
    assert!(
        store.load(&path).is_none(),
        "a truncated checkpoint is refused"
    );

    let backup = crate::application::backup_policy::backup_sibling(&path);
    assert_eq!(
        std::fs::read(&backup).expect("too-small bytes must be preserved as .bak"),
        tiny,
        "the .bak must carry the exact rejected bytes"
    );
}

/// #3308 leftover: a checkpoint that exists but cannot be read cannot be
/// backed up either, so the refusal must arm instead of letting the next
/// save silently rename over the only copy. A directory wearing the
/// checkpoint name makes the read fail hermetically on every host.
#[test]
fn unreadable_checkpoint_refuses_the_next_save() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    std::fs::create_dir(&path).unwrap();

    let store = BincodeCheckpoint::new();
    assert!(
        store.load(&path).is_none(),
        "an unreadable checkpoint is refused"
    );

    let err = store
        .save(&CrawlCheckpoint::new(), &path)
        .expect_err("the overwrite must refuse instead of destroying unreadable bytes");
    assert!(
        err.contains("refusing to overwrite"),
        "the refusal must name the overwrite: {err}"
    );
}
