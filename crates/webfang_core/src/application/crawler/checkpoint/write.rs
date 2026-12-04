//! The atomic write half of checkpoint persistence (#3163).
//!
//! `[CRC32][JSON]` → `<path>.tmp` → `sync_all` → `rename`. Every failure AFTER
//! the tmp file exists removes it, so a failed save can never leave an orphan
//! beside the checkpoint it failed to replace.
//!
//! Only the rename arm used to clean up: a `write_all`/`sync_all` failure
//! returned early and left the tmp file behind. The atomicity test that claimed
//! to cover the arms set a read-only PARENT directory, so `File::create` failed
//! first and no tmp file ever existed — the cleanup it asserted was vacuous.

use std::io::Write;
use std::path::Path;

use super::tmp_path_for;

/// Write `payload` to `path` atomically: CRC32 header plus payload into a
/// sibling `.tmp`, forced to disk, then renamed over `path`.
///
/// # Errors
///
/// Returns a message naming the step that failed. The tmp file is removed on
/// EVERY arm after its creation, so the caller can rely on "old content or new
/// content, never a leftover".
pub(super) fn write_atomically(path: &Path, payload: &[u8]) -> Result<(), String> {
    let tmp_path = tmp_path_for(path);
    if let Err(e) = write_tmp(&tmp_path, payload) {
        remove_tmp(&tmp_path);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        remove_tmp(&tmp_path);
        return Err(format!("atomic rename checkpoint: {e}"));
    }
    Ok(())
}

/// Write the CRC32 header plus payload into `tmp_path` and force it to disk.
fn write_tmp(tmp_path: &Path, payload: &[u8]) -> Result<(), String> {
    let checksum = crc32fast::hash(payload);
    let mut file =
        std::fs::File::create(tmp_path).map_err(|e| format!("create checkpoint tmp file: {e}"))?;
    file.write_all(&checksum.to_ne_bytes())
        .map_err(|e| format!("write checkpoint checksum: {e}"))?;
    file.write_all(payload)
        .map_err(|e| format!("write checkpoint payload: {e}"))?;
    file.sync_all()
        .map_err(|e| format!("sync checkpoint file: {e}"))?;
    Ok(())
}

/// Remove the tmp file a failed save created. Best effort by design: the save
/// already failed, and a second failure would hide the reason that matters.
fn remove_tmp(tmp_path: &Path) {
    let _ = std::fs::remove_file(tmp_path);
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::super::tmp_path_for;
    use crate::application::crawler::checkpoint::CheckpointStore;
    use crate::{BincodeCheckpoint, CrawlCheckpoint};

    /// #3163 (finding 3): a CREATE failure leaves nothing behind either.
    ///
    /// The `/dev/full` case in `tests.rs` pins the WRITE arm, and only on
    /// Linux. Here the tmp path sits under a regular file, so `create` fails
    /// with `ENOTDIR` on every host: the save never starts, no tmp file may
    /// appear, and no checkpoint may be renamed into place — the other half
    /// of "old content or new content, never a leftover".
    #[test]
    fn issue_3163_create_failure_leaves_no_orphan_tmp() {
        let tmp = TempDir::new().unwrap();
        let parent = tmp.path().join("not_a_dir");
        fs::write(&parent, b"file").unwrap();
        let path = parent.join("checkpoint.json");
        let tmp_path = tmp_path_for(&path);

        let err = BincodeCheckpoint::new()
            .save(&CrawlCheckpoint::new(), &path)
            .expect_err("no tmp file can be created under a regular file");

        assert!(err.contains("create checkpoint tmp file"), "got: {err}");
        assert!(!tmp_path.exists(), "a failed create must leave no .tmp");
        assert!(
            !path.exists(),
            "no checkpoint may exist after a failed create"
        );
    }
}
