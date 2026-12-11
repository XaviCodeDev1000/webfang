//! The one `.bak` preservation policy (#1587, #3292, #3334): every
//! destructive rewrite backs the doomed bytes up first, and a failed
//! backup arms the refusal the overwrite writers consult.

use std::path::Path;

/// The `.bak` sibling path for `path`, preserving the artifact's extension.
///
/// `state.json` -> `state.json.bak`, `export.jsonl` -> `export.jsonl.bak`,
/// no-extension -> `<name>.bak`. Extending the EXISTING extension rather than
/// replacing it keeps every artifact recognizable by eye, which is the whole
/// point of leaving a copy behind.
#[must_use]
pub(crate) fn backup_sibling(path: &std::path::Path) -> std::path::PathBuf {
    match path.extension().and_then(std::ffi::OsStr::to_str) {
        Some(ext) => path.with_extension(format!("{ext}.bak")),
        None => path.with_extension("bak"),
    }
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
/// the only copy (#3292). An existing READABLE backup still wins over later
/// ones — it keeps the FIRST abandoned bytes — and leaves the marker exactly as
/// it was; a `.bak` that cannot hold the bytes arms the marker instead.
pub(crate) fn preserve_abandoned_bytes(path: &Path, bytes: &[u8], stage: &'static str) {
    let backup = backup_sibling(path);
    if backup.exists() {
        // A backup protects THESE bytes only if it can hold them (#3292). A
        // `.bak` that is a directory, or that cannot be read, never does, so
        // the marker has to be armed: the bytes on disk are the only copy.
        // A readable `.bak` proves nothing about whether it holds these
        // bytes — it may hold an earlier abandonment's — so the ledger is
        // left untouched rather than cleared: clearing would silently
        // disarm a refusal armed for different bytes and re-permit the
        // destructive rewrite. A marker's only source is a failed backup
        // write, and only a successful write clears it.
        if std::fs::read(&backup).is_ok() {
            return;
        }
        tracing::warn!(
            path = %path.display(),
            backup = %backup.display(),
            stage,
            "abandoned state backup path is not a readable file; the bytes on disk are the only copy and the next write is refused"
        );
        crate::application::abandoned_bytes::record_unbacked(path, stage);
        return;
    }
    match crate::application::abandoned_bytes::write_backup(path, &backup, bytes) {
        Ok(()) => {
            crate::application::abandoned_bytes::clear_unbacked(path);
        },
        Err(e) => {
            tracing::warn!(
                path = %path.display(),
                backup = %backup.display(),
                stage,
                error = %e,
                "abandoned state backup failed; the bytes on disk are now the only copy and the next write is refused"
            );
            crate::application::abandoned_bytes::record_unbacked(path, stage);
        },
    }
}

/// Preserve a pre-migration state file as a `.bak` sibling (#1587).
///
/// Stale-version discards return a fresh state while the old file is still on
/// disk, so the next save would silently overwrite work the new schema refused
/// to read. Copying first keeps the original bytes available for inspection.
/// Shared by the export `StateStore` and the crawl checkpoint stores so the
/// policy lives in exactly one place (duplication ratchet, #516).
///
/// Best-effort about the RUN, never about the bytes: a backup failure is
/// logged and the run continues with fresh state, but it also arms the
/// backup-failed marker (#3334) every later overwrite of this artifact
/// consults — the copy failed, so the bytes on disk are the only copy and
/// the next write is refused by name. An existing backup is kept as-is so
/// the FIRST (pre-migration) bytes win over later fresh-version writes,
/// and a readable one leaves any earlier marker untouched (#3292
/// discipline): existing proves nothing about holding THESE bytes, so
/// only a successful write spends the refusal; an unreadable one arms it.
pub(crate) fn preserve_pre_migration_backup(path: &std::path::Path) {
    let backup = backup_sibling(path);
    if backup.exists() {
        // #3292 discipline, mirrored: a readable `.bak` proves nothing about
        // whether it holds THESE bytes — it may hold an earlier backup's, or
        // the truncated remains of the very write that failed — so the
        // marker is left exactly as it was. Clearing it here would silently
        // disarm a refusal armed for different bytes and re-permit the
        // destructive rewrite. Only a successful write spends the marker.
        if std::fs::read(&backup).is_ok() {
            return;
        }
        tracing::warn!(
            path = %path.display(),
            backup = %backup.display(),
            "pre-migration state backup path is not a readable file; the bytes on disk are the only copy and the next overwrite is refused"
        );
        crate::application::abandoned_bytes::record_backup_failed(path, "pre-migration backup");
        return;
    }
    // Through the same seam as abandoned-byte backups: the test fuse can
    // fail this copy on purpose (#3334), and a real failure arms the marker
    // the checkpoint/record-store saves consult before overwriting.
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            tracing::warn!(
                path = %path.display(),
                backup = %backup.display(),
                error = %e,
                "pre-migration state file unreadable; its backup was not taken and the next overwrite is refused"
            );
            crate::application::abandoned_bytes::record_backup_failed(path, "pre-migration backup");
            return;
        },
    };
    match crate::application::abandoned_bytes::write_backup(path, &backup, &bytes) {
        Ok(()) => {
            crate::application::abandoned_bytes::clear_backup_failed(path);
        },
        Err(e) => {
            tracing::warn!(
                path = %path.display(),
                backup = %backup.display(),
                error = %e,
                "pre-migration state backup failed; the bytes on disk are the only copy and the next overwrite is refused"
            );
            crate::application::abandoned_bytes::record_backup_failed(path, "pre-migration backup");
        },
    }
}
