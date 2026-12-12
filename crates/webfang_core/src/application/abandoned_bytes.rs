//! The abandoned-bytes refusal shared by every destructive writer (#3292).
//!
//! A reader that refuses persisted bytes (a corrupt envelope, a stale-version
//! discard, a torn tail) drops them and the caller starts fresh. The last moment
//! those bytes are provably the ones on disk is that decision point, so
//! `backup_policy::preserve_abandoned_bytes` copies them to the next free `.bak` slot first.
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
//! A `.bak` holding DIFFERENT bytes was an uncovered class; the
//! per-abandonment slots of #3333 closed it: those bytes now take their own
//! slot, and the marker arms only when no slot holds or could write them.
//! `preserve_pre_migration_backup` shares the slots and feeds the separate
//! backup-failed ledger (#3334) under the same rule: only a slot provably
//! holding the pre-migration bytes spends that refusal.
//!
//! The record lives in this process AND on disk (#3444): every arm in
//! `backup_policy` also persists one `<artifact>.bak-failed` marker
//! (`backup_policy::marker`), the single on-disk representation of both
//! refusal kinds. The marker shares the directory, so an unwritable
//! directory can fail it too — the in-memory ledger still protects that
//! process, and writers consult disk via [`overwrite_refusal_cause`].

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
    /// Backup slots probed before arming (#3333): empty when a write failed
    /// outright, the full slot list when every slot held other bytes. Kept so
    /// the refusal can name where an operator must look.
    slots: Vec<PathBuf>,
}

impl UnbackedAbandonedBytes {
    /// The refusal WITHOUT the path: for a caller whose own error names it.
    ///
    /// [`RecordStoreError`](crate::domain::persistence::RecordStoreError)
    /// already renders the path in its own variant, and an operator must not
    /// read the same path twice with the cause pushed to the end of the line.
    pub(crate) fn cause(&self) -> String {
        format!(
            "its abandoned bytes were never backed up (stage {}){}, so the write is refused",
            self.stage,
            self.slot_detail()
        )
    }

    /// The probed-slots suffix: names every slot that was tried and the remedy,
    /// so an operator hitting the exhausted case is told what to clear (#3333)
    /// instead of discovering three occupied `.bak` files by hand.
    fn slot_detail(&self) -> String {
        if self.slots.is_empty() {
            String::new()
        } else {
            let probed = self
                .slots
                .iter()
                .map(|slot| slot.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            format!(" (backup slots probed: {probed} — free or remove one and retry)")
        }
    }
}

impl std::fmt::Display for UnbackedAbandonedBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "refusing to overwrite {}: its abandoned bytes were never backed up (stage {}){}",
            self.path.display(),
            self.stage,
            self.slot_detail()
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
    /// Slots probed when the marker armed for exhaustion (#3333); empty for a
    /// plain failed write, which never got far enough to probe slots.
    slots: Vec<PathBuf>,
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
    record_unbacked_with_slots(path, stage, Vec::new());
}

/// Remember that `path`'s abandoned bytes could not be backed up because
/// EVERY backup slot already held other bytes (#3333). The probed slots ride
/// along so the refusal names them and the remedy.
pub(crate) fn record_unbacked_exhausted(path: &Path, stage: &'static str, slots: Vec<PathBuf>) {
    record_unbacked_with_slots(path, stage, slots);
}

fn record_unbacked_with_slots(path: &Path, stage: &'static str, slots: Vec<PathBuf>) {
    ledger().insert(
        ledger_key(path),
        LedgerEntry {
            spelled_path: path.to_path_buf(),
            stage,
            slots,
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
        slots: entry.slots.clone(),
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
            slots: Vec::new(),
        },
    );
}

/// Forget the backup-failed marker: a slot provably holds these bytes for
/// `path`, or the artifact is gone (close-time deletion clears it — see
/// close.rs).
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
///
/// #3444: when neither in-memory ledger knows the artifact, the persisted
/// marker is consulted last — a fresh process still refuses, from the one
/// on-disk representation, instead of overwriting the only copy.
pub(crate) fn overwrite_refusal_cause(path: &Path) -> Option<String> {
    if let Some(refusal) = unbacked_abandoned_bytes(path) {
        return Some(refusal.cause());
    }
    if let Some(refusal) = backup_failed_bytes(path) {
        return Some(refusal.cause());
    }
    crate::application::backup_policy::persistent_refusal_cause(path)
}

/// [`preserve_abandoned_bytes`](crate::application::backup_policy::preserve_abandoned_bytes)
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
    crate::application::backup_policy::preserve_abandoned_bytes(path, bytes, stage);
    unbacked_abandoned_bytes(path).map_or(Ok(()), |refusal| {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            refusal,
        ))
    })
}

/// The `.bak` write itself: the single place the test seam can fail on purpose.
///
/// Claims the slot atomically with `create_new` (#3333): an existing slot is
/// NEVER truncated, so a slot that appears between the caller's check and
/// this write — another process's abandonment — cannot be destroyed here.
/// `AlreadyExists` is the caller's signal to try the next slot; a symlink
/// planted at `backup` also fails instead of being followed. (On Windows,
/// `create_new`'s no-replace guarantee is best-effort; POSIX is exact.)
pub(crate) fn write_backup(artifact: &Path, backup: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    if backup_write_injected(artifact) {
        return Err(std::io::Error::other("injected backup failure"));
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(backup)?;
    file.write_all(bytes)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::backup_policy::{backup_sibling, backup_slots};

    /// `write_backup` claims a slot with `create_new`: a second writer for the
    /// same slot gets `AlreadyExists` instead of truncating the first one's
    /// bytes (#3333). Deterministic on purpose: no threads, no race window.
    #[test]
    fn write_backup_claims_a_slot_exactly_once() {
        let dir = tempfile::TempDir::new().unwrap();
        let artifact = dir.path().join("state.json");
        let backup = backup_sibling(&artifact);

        write_backup(&artifact, &backup, b"first bytes")
            .expect("the first claim of an absent slot succeeds");
        let err = write_backup(&artifact, &backup, b"second bytes")
            .expect_err("a claimed slot must never be truncated");
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::AlreadyExists,
            "create_new must refuse an existing slot"
        );
        assert_eq!(
            std::fs::read(&backup).unwrap(),
            b"first bytes",
            "the first claim's bytes must survive the second attempt"
        );
    }

    /// The escalated #3387 review question: the operator-facing refusal keeps
    /// the historic `(stage X)` marker, and names the probed slots only when
    /// the exhaustion path armed them.
    #[test]
    fn refusal_keeps_the_stage_marker_and_names_slots_only_when_probed() {
        let dir = tempfile::TempDir::new().unwrap();
        let artifact = dir.path().join("state.json");

        record_unbacked(&artifact, "corrupt");
        let plain = unbacked_abandoned_bytes(&artifact)
            .expect("the plain refusal is armed")
            .to_string();
        clear_unbacked(&artifact);
        assert!(
            plain.contains("(stage corrupt)"),
            "the historic stage marker must survive: {plain}"
        );
        assert!(
            !plain.contains("backup slots probed"),
            "a plain failed write names no slots: {plain}"
        );

        let slots = backup_slots(&artifact);
        record_unbacked_exhausted(&artifact, "corrupt", slots.clone());
        let exhausted = unbacked_abandoned_bytes(&artifact)
            .expect("the exhaustion refusal is armed")
            .to_string();
        clear_unbacked(&artifact);
        assert!(
            exhausted.contains("(stage corrupt)"),
            "the stage marker survives exhaustion: {exhausted}"
        );
        assert!(
            exhausted.contains("backup slots probed:"),
            "exhaustion names the probed slots: {exhausted}"
        );
        assert!(
            exhausted.contains("free or remove one and retry"),
            "exhaustion names the remedy: {exhausted}"
        );
        for slot in &slots {
            assert!(
                exhausted.contains(&slot.display().to_string()),
                "every probed slot is named: {exhausted}"
            );
        }
    }

    /// #3444: `overwrite_refusal_cause` — the ONE consult RecordStore::save
    /// makes — must still refuse after the in-memory ledger is forgotten
    /// (the simulated restart), from the persisted marker alone. The cause
    /// stays pathless: RecordStoreError already names the path once.
    #[test]
    fn overwrite_refusal_cause_reads_the_persisted_marker_after_a_restart() {
        let dir = tempfile::TempDir::new().unwrap();
        let artifact = dir.path().join("state.json");
        std::fs::write(&artifact, b"abandoned bytes").unwrap();
        {
            let _fuse = FailingBackup::arm(&artifact);
            crate::application::backup_policy::preserve_abandoned_bytes(
                &artifact,
                b"abandoned bytes",
                "record_store_corrupt_envelope",
            );
        }

        // Simulate the restart: a fresh process has no in-memory ledger.
        clear_unbacked(&artifact);
        assert!(
            unbacked_abandoned_bytes(&artifact).is_none(),
            "the in-memory ledger is gone after the simulated restart"
        );

        let cause = overwrite_refusal_cause(&artifact)
            .expect("the persisted marker must still refuse after the restart (#3444)");
        assert!(
            cause.contains("(stage record_store_corrupt_envelope)"),
            "the historic stage marker survives the restart: {cause}"
        );
        assert!(
            !cause.contains(&artifact.display().to_string()),
            "the cause stays pathless (the caller's error names the path): {cause}"
        );
    }
}
