//! #3334 — a failed pre-migration backup refuses the next overwrite.
//!
//! Sibling of `tests.rs` (500-line ratchet): the behavioural pins for the
//! backup-failed ledger state — the overwrite refuses and names the path,
//! the stale checkpoint is still deletable at close, and a successful
//! backup never arms anything. Removing the guard turns the first test
//! red at its `expect_err`.

use tempfile::TempDir;

use super::*;

/// A stale-version checkpoint whose pre-migration backup cannot be written
/// must refuse the next save, naming the path — and must still be
/// deletable at close (the backup-failed marker never spares deletion).
#[test]
fn a_failed_premigration_backup_refuses_the_next_save_and_names_the_path() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    let stale = CrawlCheckpoint {
        version: 1,
        ..CrawlCheckpoint::new()
    };
    BincodeCheckpoint::new()
        .save(&stale, &path)
        .expect("seed the stale checkpoint");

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
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    let stale = CrawlCheckpoint {
        version: 1,
        ..CrawlCheckpoint::new()
    };
    BincodeCheckpoint::new()
        .save(&stale, &path)
        .expect("seed the stale checkpoint");
    let original = std::fs::read(&path).unwrap();

    assert!(BincodeCheckpoint::new().load(&path).is_none());
    let backup = crate::application::resume::backup_sibling(&path);
    assert_eq!(
        std::fs::read(&backup).unwrap(),
        original,
        "the .bak holds the pre-migration bytes byte for byte"
    );
    BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect("a backed-up artifact overwrites freely");
}

/// A pre-existing `.bak` must not spend the refusal: `write_backup` is a
/// plain `fs::write`, so the file a failed write leaves behind can be
/// truncated remains rather than a copy of these bytes. Its mere existence
/// proves nothing about holding them (#3334, mirroring the #3292 rule).
#[test]
fn an_existing_bak_does_not_spend_the_backup_failed_refusal() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    let stale = CrawlCheckpoint {
        version: 1,
        ..CrawlCheckpoint::new()
    };
    BincodeCheckpoint::new()
        .save(&stale, &path)
        .expect("seed the stale checkpoint");

    let guard = crate::application::abandoned_bytes::FailingBackup::arm(&path);
    assert!(
        BincodeCheckpoint::new().load(&path).is_none(),
        "stale version must be discarded"
    );
    drop(guard);

    // The injected failure landed nothing; a real one can leave a truncated
    // `.bak` behind. A second load sees it exists — that is not a backup.
    let backup = crate::application::resume::backup_sibling(&path);
    std::fs::write(&backup, b"truncated").unwrap();
    assert!(BincodeCheckpoint::new().load(&path).is_none());

    BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect_err("an existing .bak must not disarm the backup-failed refusal");
}

/// A `.bak` that exists but is not a readable file never held the bytes:
/// the refusal arms instead of being spent (#3334, mirroring #3292).
#[test]
fn an_unreadable_bak_arms_the_backup_failed_refusal() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("checkpoint.json");
    let stale = CrawlCheckpoint {
        version: 1,
        ..CrawlCheckpoint::new()
    };
    BincodeCheckpoint::new()
        .save(&stale, &path)
        .expect("seed the stale checkpoint");

    let backup = crate::application::resume::backup_sibling(&path);
    std::fs::create_dir(&backup).unwrap();
    assert!(BincodeCheckpoint::new().load(&path).is_none());

    let err = BincodeCheckpoint::new()
        .save(&CrawlCheckpoint::new(), &path)
        .expect_err("an unreadable .bak must arm the refusal, not spend it");
    assert!(
        err.contains(&path.display().to_string()),
        "the refusal names the path: {err}"
    );
}
