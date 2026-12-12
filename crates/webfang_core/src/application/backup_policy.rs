//! Per-abandonment backup slots for persisted state artifacts (#1617, #3292, #3333).
//!
//! A reader that refuses persisted bytes (corrupt envelope, stale version,
//! torn tail) calls `preserve_abandoned_bytes` at that decision point — the
//! last moment the rejected bytes are provably the ones on disk — BEFORE the
//! caller starts fresh and a later write renames over them. First bytes win
//! their slot; later abandonments take the next free one (`.bak`, `.bak-1`,
//! `.bak-2`); byte equality is the only proof a slot protects THESE bytes.
//! When no slot holds or could write them, the `abandoned_bytes` ledger
//! arms and every later destructive write refuses (#3292).
//!
//! `preserve_pre_migration_backup` shares the slots for stale-version
//! discards (#1587) and feeds the backup-failed ledger (#3334) under the
//! same rule: only a slot provably holding these bytes spends the refusal.
//!
//! #3444: every arm of either ledger ALSO persists one marker file per
//! artifact (see [`persistent_overwrite_refusal`]) — the single on-disk representation
//! of the refusal, encoding both kinds as sections. Checkpoint writers and
//! `RecordStore::save` (via `overwrite_refusal_cause`) consult it, so the
//! refusal survives a process restart instead of living only in
//! `abandoned_bytes` memory. A section is
//! spent exactly where its in-memory counterpart is cleared. Writing the
//! marker is best-effort: it shares the artifact's directory, so a backup
//! that failed because the directory itself is unwritable can fail the
//! marker too — the in-memory ledger still protects that process.
//!
//! Split out of `resume.rs` (#3333 follow-up): the resume gate reached the
//! file-size hard limit carrying both policies.

use std::path::Path;

use crate::application::abandoned_bytes::{
    clear_backup_failed, clear_unbacked, record_backup_failed, record_unbacked,
    record_unbacked_exhausted, write_backup,
};

mod marker;

use marker::{arm_marker, spend_marker, RefusalKind};
pub(crate) use marker::{
    arm_unbacked_refusal, persistent_overwrite_refusal, persistent_refusal_cause,
    persistent_unbacked_stage, spend_persistent_backup_failed,
};

/// The `.bak` sibling path for `path`, preserving the artifact's extension.
///
/// `state.json` -> `state.json.bak`, `export.jsonl` -> `export.jsonl.bak`,
/// no-extension -> `<name>.bak`. Extending the EXISTING extension rather than
/// replacing it keeps every artifact recognizable by eye, which is the whole
/// point of leaving a copy behind.
///
/// Bytes, never text (#3333): this appends `.bak` to the path's own `OsString`
/// instead of going through `extension()`/`with_extension()`. A non-UTF-8
/// final extension makes `extension().to_str()` return `None`, and
/// `with_extension("bak")` would REPLACE those bytes — `a.\xff` and `a.\xfe`
/// would both collapse onto `a.bak`, sharing a slot. Appending preserves every
/// byte, and coincides with extension-extending on every UTF-8 path.
#[must_use]
pub(crate) fn backup_sibling(path: &std::path::Path) -> std::path::PathBuf {
    let mut raw = path.as_os_str().to_os_string();
    raw.push(".bak");
    raw.into()
}

/// Sibling backups one artifact may carry (#3333): `.bak`, `.bak-1`,
/// `.bak-2`. Bounded so a long-lived export cannot grow backups without
/// limit; numbering is deterministic, so it is stable across processes.
const MAX_BACKUP_SLOTS: usize = 3;

/// The candidate backup paths for `path`, in preference order (#3333):
/// the historic `.bak` first (existing exports keep their first slot),
/// then numbered siblings.
pub(crate) fn backup_slots(path: &std::path::Path) -> Vec<std::path::PathBuf> {
    let first = backup_sibling(path);
    // Bytes, not text (#3333): `display()` would substitute U+FFFD for a
    // non-UTF-8 artifact path, so two distinct artifacts could share a slot.
    // Slot indices run 0..MAX_BACKUP_SLOTS: 0 is the historic `.bak`, the
    // rest append `-<index>`.
    (0..MAX_BACKUP_SLOTS)
        .map(|slot| {
            if slot == 0 {
                first.clone()
            } else {
                let mut raw = first.clone().into_os_string();
                raw.push(format!("-{slot}"));
                raw.into()
            }
        })
        .collect()
}

/// Preserve abandoned state bytes as a `.bak` sibling BEFORE a destructive
/// rewrite can destroy them (M3, #1617).
///
/// This is the *second* entry point of the backup policy and the one that
/// closes the asymmetry the upgrade audit found: #1587 taught two version
/// discard paths to back up, but every OTHER path that drops bytes a previous
/// run wrote — an integrity failure, an unreadable envelope, a torn tail — did
/// not. Each of those is the same shape as the version discard: the reader
/// refuses the file, the caller starts fresh, and the next save renames a new
/// file over the old one. Backing up at that decision point is the only place
/// where the original bytes are still provably the ones on disk.
///
/// `bytes` are passed explicitly rather than re-read from disk: the caller
/// holds the exact rejected bytes, and re-reading would race a concurrent
/// writer into copying the REPLACEMENT instead of what was just rejected.
///
/// Best-effort for the caller, never fatal: a failed backup is logged AND marks
/// the artifact as unbacked, so every later write refuses instead of destroying
/// the only copy (#3292).
///
/// Backups are per-abandonment slots (#3333): `.bak`, `.bak-1`, `.bak-2`
/// ([`MAX_BACKUP_SLOTS`], bounded so a long-lived export cannot grow backups
/// without limit). A slot already holding THESE bytes is the protection; a
/// slot holding other bytes — or unable to hold bytes at all — is skipped
/// for the next free one. The marker arms only when no slot holds or could
/// write these bytes.
pub(crate) fn preserve_abandoned_bytes(path: &Path, bytes: &[u8], stage: &'static str) {
    let slots = backup_slots(path);
    for backup in &slots {
        if backup.exists() {
            // A slot protects THESE bytes only when it provably holds them
            // (#3333): byte equality is the only proof. A slot with other
            // bytes is an earlier abandonment's copy (kept — first bytes
            // win their slot); an unreadable slot (a directory wearing the
            // backup name) holds nothing. Either way the next slot is
            // tried; equality spends any marker armed for other bytes,
            // because those bytes are superseded on disk and THESE are now
            // provably backed up.
            // Length first: a foreign slot of a different size cannot hold
            // these bytes, and there is no reason to read it whole to learn
            // that. A non-file (a directory wearing the name) never matches.
            let holds_these_bytes = std::fs::metadata(backup)
                .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
                && std::fs::read(backup).is_ok_and(|existing| existing == bytes);
            if holds_these_bytes {
                clear_unbacked(path);
                spend_marker(path, RefusalKind::Unbacked);
                return;
            }
            continue;
        }
        match write_backup(path, backup, bytes) {
            Ok(()) => {
                clear_unbacked(path);
                spend_marker(path, RefusalKind::Unbacked);
                return;
            },
            // The slot was claimed between the exists() check and the write
            // (a concurrent process): `create_new` refused to truncate it.
            // That is not a failure — the next slot is tried (#3333).
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                tracing::warn!(
                    path = %path.display(),
                    backup = %backup.display(),
                    stage,
                    error = %e,
                    "abandoned state backup failed; the bytes on disk are the only copy and the next write is refused"
                );
                record_unbacked(path, stage);
                arm_marker(path, RefusalKind::Unbacked, stage);
                return;
            },
        }
    }
    // Every slot holds other bytes (or cannot hold bytes): these bytes are
    // the only copy anywhere (#3333). Arm the marker (naming the probed
    // slots and the remedy); the next overwrite refuses until an operator
    // frees a slot.
    tracing::warn!(
        path = %path.display(),
        stage,
        slots = ?slots,
        "every backup slot holds other bytes; the bytes on disk are the only copy and the next write is refused"
    );
    record_unbacked_exhausted(path, stage, slots);
    // Persisted marker carries the stage; the probed slots stay in the
    // in-memory refusal, which names them while this process lives (#3444).
    arm_marker(path, RefusalKind::Unbacked, stage);
}

/// Preserve a pre-migration state file as a `.bak` sibling (#1587).
///
/// Stale-version discards return a fresh state while the old file is still on
/// disk, so the next save would silently overwrite work the new schema refused
/// to read. Copying first keeps the original bytes available for inspection.
/// Shared by the export `StateStore` and the crawl checkpoint stores so the
/// policy lives in exactly one place (duplication ratchet, #516).
///
/// Best-effort about the RUN, never about the bytes (#3334): a backup failure
/// is logged and the run continues with fresh state, but it also arms the
/// backup-failed marker every later overwrite of this artifact consults —
/// the copy failed, so the bytes on disk are the only copy and the next write
/// is refused by name.
///
/// The copy walks the same per-artifact slots as `preserve_abandoned_bytes`
/// (#3333) and claims one atomically through `write_backup`: a slot already
/// holding other bytes — or unable to hold bytes at all — is skipped for the
/// next free one instead of being silently kept as-is. Byte equality is the
/// only proof a slot holds THESE bytes, so only a successful write (or a
/// slot already holding exactly them) spends the backup-failed marker; when
/// no slot holds or could write them, the marker arms (#3334/#3333).
pub(crate) fn preserve_pre_migration_backup(path: &std::path::Path) {
    // Through the same seam as abandoned-byte backups: the test fuse can
    // fail this copy on purpose (#3334), and a real failure arms the marker
    // the checkpoint/record-store saves consult before overwriting.
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::warn!(
                path = %path.display(),
                error = %e,
                stage = "pre-migration backup",
                "pre-migration state file unreadable; its backup was not taken and the next overwrite is refused"
            );
            record_backup_failed(path, "pre-migration backup");
            arm_marker(path, RefusalKind::BackupFailed, "pre-migration backup");
            return;
        },
    };
    let slots = backup_slots(path);
    for backup in &slots {
        if backup.exists() {
            // A slot protects THESE bytes only when it provably holds them
            // (#3333): byte equality is the only proof. A slot with other
            // bytes (including the truncated remains of a failed write) or
            // that cannot hold bytes at all is skipped for the next slot;
            // neither spending nor arming the marker here, because a later
            // slot may still take these bytes.
            let holds_these_bytes = std::fs::metadata(backup)
                .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
                && std::fs::read(backup).is_ok_and(|existing| existing == bytes);
            if holds_these_bytes {
                clear_backup_failed(path);
                spend_marker(path, RefusalKind::BackupFailed);
                return;
            }
            continue;
        }
        match write_backup(path, backup, &bytes) {
            Ok(()) => {
                clear_backup_failed(path);
                spend_marker(path, RefusalKind::BackupFailed);
                return;
            },
            // The slot was claimed between the exists() check and the write
            // (a concurrent process): `create_new` refused to truncate it.
            // That is not a failure — the next slot is tried (#3333).
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                tracing::warn!(
                    path = %path.display(),
                    backup = %backup.display(),
                    error = %e,
                    stage = "pre-migration backup",
                    "pre-migration state backup failed; the bytes on disk are the only copy and the next overwrite is refused"
                );
                record_backup_failed(path, "pre-migration backup");
                arm_marker(path, RefusalKind::BackupFailed, "pre-migration backup");
                return;
            },
        }
    }
    // Every slot holds other bytes (or cannot hold bytes): these bytes are
    // the only copy anywhere (#3334 under the #3333 slot policy).
    tracing::warn!(
        path = %path.display(),
        stage = "pre-migration backup",
        slots = ?slots,
        "every backup slot holds other bytes; pre-migration backup refused, the bytes on disk are the only copy and the next overwrite is refused"
    );
    record_backup_failed(path, "pre-migration backup");
    arm_marker(path, RefusalKind::BackupFailed, "pre-migration backup");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `.bak` sibling EXTENDS the artifact's own extension. `state.json`
    /// -> `state.json.bak` is the shape #1587 established and every existing
    /// assertion depends on it; a `.jsonl` output must not collapse to
    /// `.json.bak` and lose its artifact identity on the way.
    #[test]
    fn backup_sibling_extends_the_existing_extension() {
        let cases = [
            ("state.json", "state.json.bak"),
            ("export.jsonl", "export.jsonl.bak"),
            (
                "crawl_checkpoint_ab12.json",
                "crawl_checkpoint_ab12.json.bak",
            ),
            ("noext", "noext.bak"),
        ];
        for (input, expected) in cases {
            let got = backup_sibling(std::path::Path::new(input));
            assert_eq!(
                got.file_name().and_then(std::ffi::OsStr::to_str),
                Some(expected),
                "backup sibling of {input}"
            );
        }
    }

    /// `preserve_abandoned_bytes` writes the caller's rejected bytes verbatim
    /// — never a re-read of the live file — and never clobbers a slot that
    /// already holds other bytes: later abandonments take the next slot
    /// (#3333).
    #[test]
    fn preserve_abandoned_bytes_writes_rejected_bytes_once() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("abandoned.json");
        std::fs::write(&path, b"replacement bytes a concurrent writer produced").unwrap();

        // The caller passes the bytes it rejected, which differ from what is
        // on disk right now; the backup must carry the CALLER's bytes.
        preserve_abandoned_bytes(&path, b"rejected bytes", "corrupt");

        let backup = backup_sibling(&path);
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            "rejected bytes",
            "backup must carry the exact rejected bytes, not a re-read"
        );

        // A second abandonment must not overwrite the first backup: it
        // takes the next slot (#3333).
        preserve_abandoned_bytes(&path, b"later rejected bytes", "unsupported_version");
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            "rejected bytes",
            "the first abandoned bytes must win their slot over later ones"
        );
        let slot1 = backup_slots(&path)[1].clone();
        assert_eq!(
            std::fs::read_to_string(&slot1).unwrap(),
            "later rejected bytes",
            "the second abandonment kept its own slot"
        );
    }

    /// A pre-migration copy whose first slot already holds an earlier
    /// abandonment's bytes takes the next slot instead of being skipped
    /// (#3333 slot policy also governs the pre-migration copy).
    #[test]
    fn pre_migration_backup_takes_the_next_slot_when_the_first_is_foreign() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("state.json");
        std::fs::write(&path, b"pre-migration bytes").unwrap();
        std::fs::write(backup_sibling(&path), b"earlier abandoned bytes").unwrap();

        preserve_pre_migration_backup(&path);

        assert_eq!(
            std::fs::read(backup_sibling(&path)).unwrap(),
            b"earlier abandoned bytes",
            "the earlier abandonment keeps the first slot"
        );
        let slot1 = backup_slots(&path)[1].clone();
        assert_eq!(
            std::fs::read(&slot1).unwrap(),
            b"pre-migration bytes",
            "the pre-migration bytes landed in the next slot"
        );
    }
}
