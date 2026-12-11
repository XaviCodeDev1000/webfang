//! The abandoned-bytes refusal shared by every destructive writer (#3292).
//!
//! A reader that refuses persisted bytes (a corrupt envelope, a stale-version
//! discard, a torn tail) drops them and the caller starts fresh. The last moment
//! those bytes are provably the ones on disk is that decision point, so
//! `resume::preserve_abandoned_bytes` copies them to a `.bak` sibling first.
//!
//! That backup is best-effort and its failure used to be a `warn!` on a stream
//! nobody reads — after which the next `save` renamed a fresh artifact over the
//! only copy. This module is the missing memory of that failure: the artifact is
//! recorded as UNBACKED for the rest of the process, and the writers that would
//! destroy it consult `unbacked_abandoned_bytes` first:
//!
//! - [`RecordStore::save`](crate::infrastructure::export::RecordStore::save)
//!   refuses with [`RecordStoreError`](crate::domain::persistence::RecordStoreError);
//! - `BincodeCheckpoint::save` returns `Err`;
//! - `delete_checkpoint_file` keeps the checkpoint instead of deleting it at
//!   the end of a completed crawl;
//! - `preserve_abandoned_or_refuse` (this module) turns the failure into an
//!   error for the torn-tail recovery, which truncates or wipes a JSONL export.
//!
//! Two classes are NOT covered, both tracked in #3308: a `.bak` that already
//! holds DIFFERENT bytes from an earlier run (the readable-backup path keeps
//! "first bytes win", so it cannot tell whether those are the bytes about to be
//! destroyed), and `preserve_pre_migration_backup`, whose failed copy is still
//! only a warning.
//!
//! The record lives in this process, not on disk, on purpose: writing a marker
//! file needs the same directory the backup just failed to write to, so it would
//! fail exactly when it is needed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Typed refusal: the bytes on disk were abandoned and their backup failed.
///
/// The artifact is then the ONLY copy of what a previous run wrote, so every
/// writer that would rename or truncate over it returns this (#3292).
#[derive(Debug)]
pub(crate) struct UnbackedAbandonedBytes {
    path: PathBuf,
    stage: &'static str,
}

impl UnbackedAbandonedBytes {
    /// The refusal WITHOUT the path: for a caller whose own error names it.
    ///
    /// [`RecordStoreError`](crate::domain::persistence::RecordStoreError)
    /// already renders the path in its own variant, and an operator must not
    /// read the same path twice with the cause pushed to the end of the line.
    pub(crate) fn cause(&self) -> String {
        format!(
            "its abandoned bytes were never backed up (stage {}), so the write is refused",
            self.stage
        )
    }
}

impl std::fmt::Display for UnbackedAbandonedBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "refusing to overwrite {}: its abandoned bytes were never backed up (stage {})",
            self.path.display(),
            self.stage
        )
    }
}

impl std::error::Error for UnbackedAbandonedBytes {}

/// Abandoned-byte backup failures, per artifact, for the rest of the process.
///
/// Process-scoped on purpose: the refusal has to outlive the read that
/// abandoned the bytes, because the write that destroys them happens in a
/// different function, thread or store instance (`load_preserving` → `save`).
/// What the ledger keeps per artifact: the path AS THE CALLER SPELLED IT, and
/// the stage whose backup failed.
///
/// The spelling is kept separately from the canonical form because the
/// canonical form is an identity, not a message. On Windows
/// [`std::fs::canonicalize`] rewrites a path into extended-length syntax
/// (`\\?\C:\...`), which the standard library documents as "incompatible with
/// other applications" when written out; an operator reading a refusal must
/// see the path they configured, never that spelling.
#[derive(Debug, Clone)]
struct LedgerEntry {
    spelled_path: PathBuf,
    stage: &'static str,
}

static UNBACKED_ABANDONED: Mutex<BTreeMap<PathBuf, LedgerEntry>> = Mutex::new(BTreeMap::new());

/// The ledger; a poisoned lock is recovered, never escalated: the map is still
/// consistent, and a panic in one writer must not silence the other refusals.
fn ledger() -> MutexGuard<'static, BTreeMap<PathBuf, LedgerEntry>> {
    UNBACKED_ABANDONED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Ledger key: the artifact's canonical path, so two spellings agree.
///
/// It keys the map and nothing else: it is never rendered to an operator.
fn ledger_key(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Remember that `path`'s abandoned bytes could not be backed up (#3292).
pub(crate) fn record_unbacked(path: &Path, stage: &'static str) {
    ledger().insert(
        ledger_key(path),
        LedgerEntry {
            spelled_path: path.to_path_buf(),
            stage,
        },
    );
}

/// Forget the refusal: a backup for `path` finally succeeded.
pub(crate) fn clear_unbacked(path: &Path) {
    ledger().remove(&ledger_key(path));
}

/// The refusal `path` is under, if its abandoned bytes were never backed up;
/// every write that would replace those bytes consults this first (#3292).
pub(crate) fn unbacked_abandoned_bytes(path: &Path) -> Option<UnbackedAbandonedBytes> {
    let key = ledger_key(path);
    ledger().get(&key).map(|entry| UnbackedAbandonedBytes {
        path: entry.spelled_path.clone(),
        stage: entry.stage,
    })
}

/// A pre-migration backup that could not be written (#3334): the bytes on
/// disk are readable, but the COPY failed, so the next overwrite would
/// destroy the only copy. Distinct from [`UnbackedAbandonedBytes`]: those
/// bytes were ABANDONED by a writer that gave up on them; these were never
/// abandoned — only their preservation failed. Writers refuse under either
/// marker; close-time checkpoint deletion spares only the abandoned kind
/// (a stale-version checkpoint whose backup failed is still deletable —
/// the file, not its copy, is what close removes).
#[derive(Debug)]
pub(crate) struct BackupFailedBytes {
    path: PathBuf,
    stage: &'static str,
}

impl BackupFailedBytes {
    /// The refusal WITHOUT the path: for a caller whose own error names it
    /// (mirrors [`UnbackedAbandonedBytes::cause`]).
    pub(crate) fn cause(&self) -> String {
        format!(
            "its pre-migration backup failed (stage {}), so the write is refused",
            self.stage
        )
    }
}

impl std::fmt::Display for BackupFailedBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "refusing to overwrite {}: its pre-migration backup failed (stage {})",
            self.path.display(),
            self.stage
        )
    }
}

impl std::error::Error for BackupFailedBytes {}

/// Failed pre-migration backups, per artifact, for the rest of the process
/// (#3334). Same spelling discipline as [`UNBACKED_ABANDONED`]: canonical
/// key, spelled path for messages.
static BACKUP_FAILED: Mutex<BTreeMap<PathBuf, LedgerEntry>> = Mutex::new(BTreeMap::new());

fn backup_failed_ledger() -> MutexGuard<'static, BTreeMap<PathBuf, LedgerEntry>> {
    BACKUP_FAILED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Remember that the pre-migration backup of `path` failed (#3334).
pub(crate) fn record_backup_failed(path: &Path, stage: &'static str) {
    backup_failed_ledger().insert(
        ledger_key(path),
        LedgerEntry {
            spelled_path: path.to_path_buf(),
            stage,
        },
    );
}

/// Forget the backup-failed marker: a backup for `path` exists, or the
/// artifact is gone (close-time deletion clears it — see close.rs).
pub(crate) fn clear_backup_failed(path: &Path) {
    backup_failed_ledger().remove(&ledger_key(path));
}

/// The refusal `path` is under for a failed pre-migration backup, if any;
/// overwrite writers consult this beside [`unbacked_abandoned_bytes`].
pub(crate) fn backup_failed_bytes(path: &Path) -> Option<BackupFailedBytes> {
    let key = ledger_key(path);
    backup_failed_ledger()
        .get(&key)
        .map(|entry| BackupFailedBytes {
            path: entry.spelled_path.clone(),
            stage: entry.stage,
        })
}

/// The pathless refusal cause from either marker, if any (#3292/#3334):
/// the ONE consult an overwrite writer whose own error already names the
/// path makes before replacing bytes. Writers consult THIS, not the two
/// markers individually: a writer that checks one re-permits the destruction
/// the other marker exists to refuse.
pub(crate) fn overwrite_refusal_cause(path: &Path) -> Option<String> {
    if let Some(refusal) = unbacked_abandoned_bytes(path) {
        return Some(refusal.cause());
    }
    backup_failed_bytes(path).map(|refusal| refusal.cause())
}

/// [`preserve_abandoned_bytes`](crate::application::resume::preserve_abandoned_bytes)
/// for a caller whose NEXT step destroys the bytes: a backup failure becomes an
/// error instead of a log line (#3292).
///
/// # Errors
///
/// [`std::io::ErrorKind::InvalidData`] naming the artifact, whose bytes on
/// disk are the only copy left.
pub(crate) fn preserve_abandoned_or_refuse(
    path: &Path,
    bytes: &[u8],
    stage: &'static str,
) -> std::io::Result<()> {
    crate::application::resume::preserve_abandoned_bytes(path, bytes, stage);
    unbacked_abandoned_bytes(path).map_or(Ok(()), |refusal| {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            refusal,
        ))
    })
}

/// The `.bak` write itself: the single place the test seam can fail on purpose.
pub(crate) fn write_backup(artifact: &Path, backup: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if backup_write_injected(artifact) {
        return Err(std::io::Error::other("injected backup failure"));
    }
    std::fs::write(backup, bytes)
}

/// Artifacts whose backup write the test seam must fail (#3292, S3).
#[cfg(any(test, feature = "crash-injection"))]
static FAILING_BACKUPS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Backup-write fuse: keeps one artifact's backup failing while it lives.
///
/// Keyed by artifact (parallel tests never share a fuse) and released on drop.
/// Present only in this crate's own unit tests and in `crash-injection` builds,
/// the feature #3148 already declares test-only by contract and by gate.
#[cfg(any(test, feature = "crash-injection"))]
#[doc(hidden)]
pub struct FailingBackup(PathBuf);

#[cfg(any(test, feature = "crash-injection"))]
impl FailingBackup {
    /// Make every backup write for `artifact` fail until the guard drops.
    pub(crate) fn arm(artifact: &Path) -> Self {
        let key = ledger_key(artifact);
        FAILING_BACKUPS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(key.clone());
        Self(key)
    }
}

#[cfg(any(test, feature = "crash-injection"))]
impl Drop for FailingBackup {
    fn drop(&mut self) {
        FAILING_BACKUPS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|armed| armed != &self.0);
    }
}

/// Arm the backup-write fuse for one artifact (#3292).
///
/// Exists for this guard's own behavioural tests in `tests/`: no platform can
/// make a `.bak` sibling write fail hermetically (permissions are bypassed by
/// root, a symlink needs elevation, a name over `NAME_MAX` collides with
/// `PATH_MAX` on Windows), so the failure is injected here instead of arranged
/// on the filesystem. Reachable only with `crash-injection`, the feature #3148
/// declares test-only by contract and by gate.
#[cfg(feature = "crash-injection")]
#[doc(hidden)]
pub fn arm_failing_backup(artifact: &Path) -> FailingBackup {
    FailingBackup::arm(artifact)
}

/// Whether the test seam armed a backup-write failure for `artifact`.
#[cfg(any(test, feature = "crash-injection"))]
fn backup_write_injected(artifact: &Path) -> bool {
    let key = ledger_key(artifact);
    FAILING_BACKUPS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&key)
}

/// A build without the test fuse can only fail a backup write for real.
#[cfg(not(any(test, feature = "crash-injection")))]
fn backup_write_injected(_artifact: &Path) -> bool {
    false
}
