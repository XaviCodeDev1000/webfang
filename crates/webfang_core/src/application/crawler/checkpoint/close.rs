// ---------------------------------------------------------------------------
// Close-time IO helpers (P6-2 slice 2) — one implementation, two owners
// ---------------------------------------------------------------------------

use std::path::{Path, PathBuf};

use tracing::{debug, warn, Instrument};

use super::{BincodeCheckpoint, CheckpointStore, CrawlCheckpoint};

/// What [`delete_checkpoint_file`] did with the checkpoint (#3292).
///
/// Returned instead of logged, because this branch is the ONE close-time delete
/// outcome the verdict alone cannot describe: the crawl completed and the
/// checkpoint is still there. A `NotFound` is NOT a third variant — a
/// checkpoint that was already gone and one this call removed are the same
/// fact to the close: no checkpoint left behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckpointRemoval {
    /// The checkpoint file was removed, or was already gone.
    Removed,
    /// Kept: its abandoned bytes were never backed up, so it is the only copy.
    KeptUnbacked,
}

/// Delete the checkpoint file after a fully-completed crawl (F-01).
///
/// Owned by [`CrawlSession::finish`](super::super::session::CrawlSession::finish)
/// since P6-2 slice 2 (the engine's own close branch retired in slice 4).
/// A missing file is a no-op; any other failure is logged, never fatal — the
/// crawl result was already produced.
///
/// One case is not a failure and does not follow the verdict: a checkpoint
/// whose abandoned bytes were never backed up (#3292) is KEPT, because deleting
/// it would destroy the operator's only copy in the same process that recorded
/// the failed backup. That case is returned as
/// [`CheckpointRemoval::KeptUnbacked`] so the close can report it instead of it
/// disappearing into a log line inside this helper.
#[must_use]
pub(crate) fn delete_checkpoint_file(path: &Path) -> CheckpointRemoval {
    // #3292: a fully-completed crawl deletes the checkpoint, but a checkpoint
    // whose abandoned bytes were never backed up is the operator's only copy.
    // Deleting it here would destroy it in the same process that recorded the
    // failure, so keep it and let the close say why.
    if crate::application::abandoned_bytes::unbacked_abandoned_bytes(path).is_some()
        // #3444: the persisted marker survives the restart that forgot the
        // in-memory ledger — the only copy is kept either way.
        || crate::application::backup_policy::persistent_unbacked_stage(path).is_some()
    {
        return CheckpointRemoval::KeptUnbacked;
    }
    match std::fs::remove_file(path) {
        Ok(()) => {
            // The artifact is gone: a backup-failed marker for it is spent
            // (#3334) — the next lineage's first save must not inherit a
            // refusal for bytes that no longer exist.
            crate::application::abandoned_bytes::clear_backup_failed(path);
            crate::application::backup_policy::spend_persistent_backup_failed(path);
            debug!(path = %path.display(), "checkpoint removed after successful crawl");
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            crate::application::abandoned_bytes::clear_backup_failed(path);
            crate::application::backup_policy::spend_persistent_backup_failed(path);
        },
        Err(e) => {
            warn!(
                path = %path.display(),
                error = %e,
                "checkpoint cleanup failed"
            );
        },
    }
    CheckpointRemoval::Removed
}

/// Persist a checkpoint on a blocking thread (never blocks the event loop).
pub(crate) async fn persist_checkpoint_state(
    store: BincodeCheckpoint,
    state: CrawlCheckpoint,
    path: PathBuf,
) -> Result<Result<(), String>, tokio::task::JoinError> {
    tokio::task::spawn_blocking(move || store.save(&state, &path))
        .in_current_span()
        .await
}

/// Log the outcome of a checkpoint save attempt and report whether the state
/// actually reached the disk.
///
/// The messages are load-bearing: snapshots and the benchmark aggregator key
/// on them — change only with tripwire re-verification.
///
/// A failed save is declared NON-FATAL in the event itself (`fatal = false`)
/// and returned as `false`, so the caller can count it and the close verdict
/// can stop reporting a write that never happened (#3163). It must never be
/// silent: a stale checkpoint silently re-drives or skips the wrong pages on
/// the next resume.
pub(crate) fn log_checkpoint_save(
    outcome: Result<Result<(), String>, tokio::task::JoinError>,
) -> bool {
    match outcome {
        Ok(Ok(())) => {
            tracing::debug!("checkpoint saved successfully");
            true
        },
        Ok(Err(e)) => {
            tracing::error!(error = %e, fatal = false, "checkpoint save failed");
            false
        },
        // LCOV_EXCL_START defensive: checkpoint-join-error — a JoinError occurs only when the spawned task panicked, a bug
        Err(join_err) => {
            tracing::error!(
                error = %join_err,
                fatal = false,
                "checkpoint save task panicked"
            );
            false
        },
        // LCOV_EXCL_STOP
    }
}
