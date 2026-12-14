//! Checkpoint read path: bytes, CRC/format verification, version gate and
//! deserialization (extracted from the hub under the file-size ratchet).

use super::*;

/// Read the checkpoint file's bytes, returning `None` when the file is missing
/// or too small to contain the 4-byte CRC32 header (preserving those bytes
/// first, #3308).
pub(super) fn read_checkpoint_bytes(path: &Path) -> Option<Vec<u8>> {
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            debug!("checkpoint file not readable: {e}");
            return None;
        },
        Err(e) => {
            // #3308 leftover: the file exists but its bytes could not be read,
            // so they cannot be backed up either. Arm the refusal (in memory
            // and on disk, #3444) instead of letting the next save rename
            // over the only copy.
            warn!(
                path = %path.display(),
                error = %e,
                stage = "checkpoint_unreadable",
                "checkpoint file exists but is unreadable; the next overwrite is refused"
            );
            crate::application::backup_policy::arm_unbacked_refusal(path, "checkpoint_unreadable");
            return None;
        },
    };

    if data.len() < 4 {
        // #3308 leftover: too small for a CRC32 header is still an
        // abandonment — preserve the exact bytes before the rewrite.
        crate::application::backup_policy::preserve_abandoned_bytes(
            path,
            &data,
            "checkpoint_too_small",
        );
        warn!("checkpoint file too small ({} bytes)", data.len());
        return None;
    }

    Some(data)
}

/// Verify the CRC32 header, deserialize the payload, and apply the schema version
/// gate. On a checksum mismatch the exact bytes are preserved FIRST and
/// refused (#3299): the legacy pure-JSON shape is then parsed only to drive
/// its discard logging, never to accept unverified bytes.
///
/// A payload whose `version` is not [`CURRENT_CHECKPOINT_VERSION`] is DISCARDED
/// with a `warn!` log (visible at the default level, #1587) — the Gate 0
/// discard+log contract `ExportState` already follows. Never resumed
/// half-understood, never a crash. Before #1234 the
/// `version` field was written and never read, so that contract was aspirational.
pub(super) fn verify_and_parse_checkpoint(data: &[u8], path: &Path) -> Option<CrawlCheckpoint> {
    let stored_checksum = u32::from_ne_bytes([data[0], data[1], data[2], data[3]]);
    let payload = &data[4..];
    let computed_checksum = crc32fast::hash(payload);

    if stored_checksum != computed_checksum {
        // #3299 (G3): preservation comes FIRST. The legacy fallback used to
        // run ahead of it and could return `Some(state)` for bytes whose
        // checksum failed — accepted before they were ever preserved, then
        // destroyed by the next save. M3 (#1617): a checksum mismatch is an
        // abandoned-bytes decision, so back up the exact rejected bytes
        // before anything else reads this file.
        crate::application::backup_policy::preserve_abandoned_bytes(
            path,
            data,
            "checkpoint_crc_mismatch",
        );
        warn!(
            "checkpoint CRC32 mismatch: stored={:#x}, computed={:#x}",
            stored_checksum, computed_checksum
        );
        // A genuine legacy pure-JSON checkpoint still goes through the
        // migration parse — its discard (stale version) and logging keep
        // their shape — but unverified bytes are never ACCEPTED on this
        // path, whatever the legacy shape claims its version is (#3299).
        let _legacy_verdict_discarded = migrate_legacy_checkpoint(data, path);
        return None;
    }

    deserialize_checkpoint(payload, data, path).and_then(|state| accept_version(state, path))
}

/// Try to read a legacy pure-JSON checkpoint (no CRC32 header), returning
/// `None` when `data` is not a valid legacy checkpoint.
pub(super) fn migrate_legacy_checkpoint(data: &[u8], path: &Path) -> Option<CrawlCheckpoint> {
    let old = serde_json::from_slice::<OldCheckpointSchema>(data).ok()?;
    info!(
        "migrated old-format checkpoint: {} (visited={}, pages={})",
        path.display(),
        old.visited.len(),
        old.pages_crawled
    );
    accept_version(old.into(), path)
}

/// Gate 0 discard+log: accept only the current checkpoint schema version.
///
/// A stale version means the on-disk shape predates a schema change, so its
/// fields cannot be interpreted. The run starts fresh; the pre-migration file
/// is preserved as a `.bak` sibling for inspection before the next save overwrites it (#1587).
pub(super) fn accept_version(state: CrawlCheckpoint, path: &Path) -> Option<CrawlCheckpoint> {
    if state.version == CURRENT_CHECKPOINT_VERSION {
        return Some(state);
    }
    warn!(
        found = state.version,
        current = CURRENT_CHECKPOINT_VERSION,
        visited = state.visited.len(),
        path = %path.display(),
        "checkpoint discarded: superseded schema version, starting fresh; pre-migration file preserved as .bak"
    );
    crate::application::backup_policy::preserve_pre_migration_backup(path);
    None
}

/// Deserialize a CRC32-verified payload, logging a warning on failure.
///
/// `file_bytes` is the whole on-disk file (CRC header included), not the
/// payload: the `.bak` sibling #1617 (M3) has to preserve the exact bytes a
/// later `save()` will rename over.
pub(super) fn deserialize_checkpoint(
    payload: &[u8],
    file_bytes: &[u8],
    path: &Path,
) -> Option<CrawlCheckpoint> {
    match serde_json::from_slice::<CrawlCheckpoint>(payload) {
        Ok(state) => {
            info!(
                "checkpoint loaded: {} (visited={}, queued={}, pages={})",
                path.display(),
                state.visited.len(),
                state.queued.len(),
                state.pages_crawled
            );
            Some(state)
        },
        Err(e) => {
            crate::application::backup_policy::preserve_abandoned_bytes(
                path,
                file_bytes,
                "checkpoint_deserialize_failed",
            );
            warn!("checkpoint deserialization failed: {e}");
            None
        },
    }
}
