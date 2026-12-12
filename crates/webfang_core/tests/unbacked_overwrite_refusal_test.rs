#![cfg(feature = "crash-injection")]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! #3292 — a store whose abandoned bytes were never backed up refuses the next
//! write, instead of renaming over them.
//!
//! The failure this pins is silent by construction: a `.bak` write that fails is
//! only a `warn!` on a stream nobody is reading, and the next `save` renames a
//! fresh artifact over the bytes that warning was about. These tests put the
//! store in exactly that state — bytes a reader refuses, and a `.bak` that
//! cannot be written — and demand the refusal plus the survival of the bytes.
//!
//! The failing backup is injected through the library's own fuse
//! (`abandoned_bytes::arm_failing_backup`), not arranged on the filesystem: no
//! platform can make a `.bak` sibling write fail hermetically. Permissions are
//! bypassed by root and elevated CI runners, a dangling symlink needs elevation
//! on Windows, a name over `NAME_MAX` collides with the 260-character `PATH_MAX`
//! there, and a readable pre-existing `.bak` short-circuits
//! `preserve_abandoned_bytes` before any write. The fuse keeps these tests running on every platform the
//! project builds for; it exists only in `crash-injection` builds, the feature
//! #3148 declares test-only by contract and by gate. The seam itself, and the
//! guard's own unit coverage, live in `record_store/refusal_tests.rs` and need
//! no feature.
//!
//! Every assertion drives the PUBLIC surface (`RecordStorePort`, `CheckpointStore`,
//! `JsonlSession::open`), never internal state.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use webfang_core::application::abandoned_bytes::arm_failing_backup;
use webfang_core::domain::persistence::{DomainRecords, RecordStoreError};
use webfang_core::infrastructure::export::jsonl_writer::JsonlSession;
use webfang_core::infrastructure::export::RecordStore;
use webfang_core::{BincodeCheckpoint, CheckpointStore, CrawlCheckpoint};

/// Bytes a previous run wrote and this one refuses to read.
const ABANDONED_STORE: &[u8] = b"{{{{not json";
/// Bytes a previous run wrote, long enough to clear the 4-byte CRC header, with
/// a checksum that cannot match.
const ABANDONED_CHECKPOINT: &[u8] = b"not a checkpoint at all";

/// The `.bak` sibling `preserve_abandoned_bytes` writes before a destructive
/// rewrite (`backup_policy::backup_sibling`, which extends the artifact's extension).
fn backup_of(path: &Path) -> PathBuf {
    let mut raw = path.as_os_str().to_os_string();
    raw.push(".bak");
    raw.into()
}

/// The second backup slot (`<artifact>.bak-1`): where a later abandonment's
/// bytes land when the first slot already holds an earlier abandonment's.
fn second_backup_of(path: &Path) -> PathBuf {
    let mut raw = backup_of(path).into_os_string();
    raw.push("-1");
    raw.into()
}

/// A torn JSONL export: one durable record plus an unterminated tail.
///
/// Returns the `TempDir` that owns the file, the file, the durable prefix that
/// survives recovery, and the abandoned tail that recovery destroys.
fn seed_torn_jsonl() -> (TempDir, PathBuf, String, String) {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("torn.jsonl");
    let prefix = "{\"n\":1,\"checksum_sha256\":\"hash-1\"}\n".to_string();
    let abandoned = "{\"n\":2,\"checksum_sha256\":\"ha".to_string();
    fs::write(&path, format!("{prefix}{abandoned}")).expect("seed the torn file");
    (dir, path, prefix, abandoned)
}

/// `state.json` in a fresh temp dir, seeded with abandoned bytes. The returned
/// `TempDir` owns the directory; the fuse is armed by the caller BEFORE the
/// reader runs, so the backup it attempts fails.
fn unbacked_store(domain: &str) -> (TempDir, RecordStore, PathBuf) {
    let dir = TempDir::new().expect("temp dir");
    let store = RecordStore::new(domain).with_state_dir(dir.path().to_path_buf());
    let path = store.state_path();
    fs::write(&path, ABANDONED_STORE).expect("seed the abandoned store");
    (dir, store, path)
}

/// #3292: the ledger refusal and the pre-existing corrupt-load refusal are
/// DIFFERENT mechanisms on the two write paths, and this test names both — the
/// `update` arm below is NOT coverage of the ledger guard.
#[test]
fn record_store_save_refuses_unbacked_bytes_and_update_refuses_them_as_corrupt() {
    let (_dir, store, path) = unbacked_store("refuse.test");
    let _fuse = arm_failing_backup(&path);

    assert!(
        matches!(store.load(), Err(RecordStoreError::Corrupt { .. })),
        "the abandoned bytes are still refused by the reader"
    );

    let error = store
        .save(&DomainRecords::new())
        .expect_err("a backup that failed must convert the next save into a refusal");
    let message = error.to_string();
    assert!(
        message.contains("never backed up"),
        "the refusal must say why it refused: {message}"
    );
    assert!(
        message.contains(&path.display().to_string()),
        "the refusal must name the path it protects: {message}"
    );
    assert_eq!(
        message.matches(&path.display().to_string()).count(),
        1,
        "the path must appear exactly once: the outer error already names it, and the \
         cause must not be pushed behind a repetition: {message}"
    );
    assert!(
        !backup_of(&path).exists(),
        "the refused save must not invent a backup it never wrote"
    );
    assert_eq!(
        fs::read(&path).expect("read the artifact"),
        ABANDONED_STORE,
        "a refused save must leave the unbacked bytes as the only copy"
    );
    // The transactional path refuses these bytes too, but for an OLDER reason
    // than the ledger: `update` cannot even start from state its own load
    // refused (P8-3), so it surfaces `Corrupt`. Asserting the VARIANT is what
    // keeps that honest — a ledger refusal comes back as `Io`, so this assertion
    // would not pass if the corrupt-load guard were what disappeared.
    assert!(
        matches!(
            store.update(&mut |_records| Ok(())),
            Err(RecordStoreError::Corrupt { .. })
        ),
        "update refuses by the pre-existing P8-3 corrupt-load path, not by the \
         #3292 ledger (whose refusal would be RecordStoreError::Io)"
    );
    assert_eq!(
        fs::read(&path).expect("read after update"),
        ABANDONED_STORE,
        "no write path may destroy the unbacked bytes"
    );
}

/// The refusal is CONDITIONAL: when the backup does succeed, the corruption
/// policy is exactly what it was before #3292 — the bytes are preserved in the
/// `.bak` and the next save replaces the live artifact. No fuse here: a healthy
/// backup write is the whole point.
#[test]
fn a_preserved_backup_still_allows_the_next_save_to_replace_the_artifact() {
    let (_dir, store, path) = unbacked_store("preserved.test");

    assert!(matches!(
        store.load(),
        Err(RecordStoreError::Corrupt { .. })
    ));
    store
        .save(&DomainRecords::new())
        .expect("a preserved backup makes the rewrite legitimate");

    assert_eq!(
        fs::read(backup_of(&path)).expect("read the backup"),
        ABANDONED_STORE,
        "the .bak carries the exact bytes the reader abandoned"
    );
    assert_ne!(
        fs::read(&path).expect("read the artifact"),
        ABANDONED_STORE,
        "the live artifact was replaced, as the corruption policy allows"
    );
}

#[test]
fn checkpoint_save_refuses_to_overwrite_unbacked_abandoned_bytes() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("crawl_checkpoint_ab12.json");
    fs::write(&path, ABANDONED_CHECKPOINT).expect("seed the abandoned checkpoint");
    let _fuse = arm_failing_backup(&path);
    let store = BincodeCheckpoint::new();

    assert!(
        store.load(&path).is_none(),
        "the abandoned checkpoint is still refused by the reader"
    );

    let error = store
        .save(&CrawlCheckpoint::new(), &path)
        .expect_err("a backup that failed must convert the next save into a refusal");
    assert!(
        error.contains("never backed up"),
        "the refusal must say why it refused: {error}"
    );
    assert!(
        error.contains(&path.display().to_string()),
        "the refusal must name the path it protects: {error}"
    );
    assert_eq!(
        fs::read(&path).expect("read the artifact"),
        ABANDONED_CHECKPOINT,
        "a refused save must leave the unbacked bytes as the only copy"
    );
}

#[tokio::test]
async fn torn_tail_recovery_refuses_to_truncate_unbacked_abandoned_bytes() {
    let (_dir, path, prefix, abandoned) = seed_torn_jsonl();
    let _fuse = arm_failing_backup(&path);

    let error = JsonlSession::open(&path)
        .expect_err("a backup that failed must convert the truncation into a refusal");
    let message = error.to_string();
    assert!(
        message.contains("never backed up"),
        "the refusal must say why it refused: {message}"
    );
    assert!(
        message.contains(&path.display().to_string()),
        "the refusal must name the path it protects: {message}"
    );
    assert_eq!(
        fs::read_to_string(&path).expect("read the artifact"),
        format!("{prefix}{abandoned}"),
        "a refused recovery must not truncate the tail it could not back up"
    );
}

/// The mirror of the refused truncation above, and the PRODUCTION behaviour
/// that "arm the marker whenever a `.bak` exists" would have broken: a second
/// tear on an export that already carries the first run's backup must still
/// open. Under the slot policy (#3333) the new tail takes the NEXT slot, so
/// no refusal is armed, the tail is truncated, and neither abandonment is
/// clobbered.
#[tokio::test]
async fn a_torn_tail_reopens_when_a_backup_already_exists() {
    let (_dir, path, prefix, abandoned) = seed_torn_jsonl();
    let backup = backup_of(&path);
    fs::write(&backup, "the first run's abandoned tail").expect("seed the earlier backup");

    let session = JsonlSession::open(&path).expect("a readable backup must not refuse the reopen");

    assert_eq!(
        fs::read_to_string(&path).expect("read the recovered file"),
        prefix,
        "the torn tail is still truncated back to the last valid newline"
    );
    assert_eq!(
        fs::read_to_string(&backup).expect("read the backup"),
        "the first run's abandoned tail",
        "the earlier backup still wins its slot over the bytes abandoned now"
    );
    assert_eq!(
        fs::read_to_string(second_backup_of(&path)).expect("read the second slot"),
        abandoned,
        "the tail abandoned now is kept in the next slot, not dropped (#3333)"
    );
    session.close().await.expect("clean exit");
}

/// The persisted refusal marker (`backup_policy::refusal_marker_path`):
/// `<artifact>.bak-failed`, one TAB-separated section per refusal kind.
fn marker_of(path: &Path) -> PathBuf {
    let mut raw = path.as_os_str().to_os_string();
    raw.push(".bak-failed");
    raw.into()
}

/// #3444: a fresh process has no in-memory ledger, so RecordStore::save must
/// refuse from the persisted marker alone — the restart that used to forget
/// the refusal and rename over the only copy. The marker is seeded directly
/// (it is the on-disk state a previous process leaves behind); the arming
/// funnel that writes it is pinned by the checkpoint restart tests.
#[test]
fn record_store_save_refuses_a_persisted_marker_after_a_restart() {
    let (_dir, store, path) = unbacked_store("restart.test");
    fs::write(
        marker_of(&path),
        "unbacked\trecord_store_corrupt_envelope\n",
    )
    .expect("seed the persisted refusal marker a previous process left behind");

    let error = store
        .save(&DomainRecords::new())
        .expect_err("the persisted refusal must refuse the save in a fresh process");
    let message = error.to_string();
    assert!(
        message.contains("never backed up"),
        "the refusal must say why it refused: {message}"
    );
    assert_eq!(
        message.matches(&path.display().to_string()).count(),
        1,
        "the path must appear exactly once: {message}"
    );
    assert_eq!(
        fs::read(&path).expect("read the artifact"),
        ABANDONED_STORE,
        "a refused save must leave the only copy untouched across the restart"
    );
}
