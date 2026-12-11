//! Checkpoint read path: bytes, CRC/format verification, version gate and
//! deserialization (extracted from the hub under the file-size ratchet).

use super::*;

/// small to contain the 4-byte CRC32 header.
pub(super) fn read_checkpoint_bytes(path: &Path) -> Option<Vec<u8>> {
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            debug!("checkpoint file not readable: {e}");
            return None;
        },
    };

    if data.len() < 4 {
        warn!("checkpoint file too small ({} bytes)", data.len());
        return None;
    }

    Some(data)
}

/// Verify the CRC32 header, deserialize the payload, and apply the schema version
/// gate. Falls back to the legacy pure-JSON schema when the checksum does not
/// match.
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
        if let Some(state) = migrate_legacy_checkpoint(data, path) {
            return Some(state);
        }
        // M3 (#1617): a checksum mismatch is an abandoned-bytes decision, not
        // a discard decision, so it never reached the `.bak` policy #1587 put
        // on the version gate. The caller starts fresh and the next save
        // renames over this file; back up the exact rejected bytes first.
        crate::application::backup_policy::preserve_abandoned_bytes(
            path,
            data,
            "checkpoint_crc_mismatch",
        );
        warn!(
            "checkpoint CRC32 mismatch: stored={:#x}, computed={:#x}",
            stored_checksum, computed_checksum
        );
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
