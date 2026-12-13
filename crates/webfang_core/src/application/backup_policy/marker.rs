//! The persisted refusal marker (#3444), split out of `backup_policy`
//! under the file-size ratchet: one `.bak-failed` file per artifact is the
//! single on-disk representation of both refusal kinds, armed and spent at
//! the same funnel points as the in-memory ledgers in `abandoned_bytes`.

use std::path::{Path, PathBuf};

use crate::application::abandoned_bytes::record_unbacked;

/// The on-disk refusal marker for `path` (#3444): `<path>.bak-failed`.
///
/// ONE persistent representation per artifact (bytes appended to the path's
/// own `OsString`, like [`super::backup_sibling`]): its content carries one section
/// per refusal kind — `unbacked<TAB><stage>` and/or
/// `backup_failed<TAB><stage>` — so disk and the in-memory ledgers in
/// `abandoned_bytes` are spent in lockstep at the same funnel points instead
/// of diverging as two separate ledgers. The name can never collide with a
/// backup slot: slots are `.bak`, `.bak-1`, `.bak-2` (numeric), and no slot
/// probe ever reads this path. It is a marker, never a copy of the bytes.
#[must_use]
pub(super) fn refusal_marker_path(path: &std::path::Path) -> std::path::PathBuf {
    let mut raw = path.as_os_str().to_os_string();
    raw.push(".bak-failed");
    raw.into()
}

/// Which refusal kind a marker section (or an in-memory ledger arm) names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RefusalKind {
    /// Abandoned bytes whose backup failed (#3292).
    Unbacked,
    /// A pre-migration backup that failed (#3334).
    BackupFailed,
}

impl RefusalKind {
    fn token(self) -> &'static str {
        match self {
            RefusalKind::Unbacked => "unbacked",
            RefusalKind::BackupFailed => "backup_failed",
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        match token {
            "unbacked" => Some(RefusalKind::Unbacked),
            "backup_failed" => Some(RefusalKind::BackupFailed),
            _ => None,
        }
    }
}

/// The sections persisted in one artifact's marker, parsed fresh from disk
/// on every consult — no in-memory mirror of the file is kept (#3444).
#[derive(Debug, Default)]
struct MarkerSections {
    unbacked: Option<String>,
    backup_failed: Option<String>,
}

impl MarkerSections {
    fn stage(&self, kind: RefusalKind) -> Option<&str> {
        match kind {
            RefusalKind::Unbacked => self.unbacked.as_deref(),
            RefusalKind::BackupFailed => self.backup_failed.as_deref(),
        }
    }

    fn set(&mut self, kind: RefusalKind, stage: &str) {
        match kind {
            RefusalKind::Unbacked => self.unbacked = Some(stage.to_string()),
            RefusalKind::BackupFailed => self.backup_failed = Some(stage.to_string()),
        }
    }

    fn clear(&mut self, kind: RefusalKind) {
        match kind {
            RefusalKind::Unbacked => self.unbacked = None,
            RefusalKind::BackupFailed => self.backup_failed = None,
        }
    }

    fn is_empty(&self) -> bool {
        self.unbacked.is_none() && self.backup_failed.is_none()
    }
}

/// Read `path`'s marker sections; any failure (absent, unreadable, garbage
/// lines) reads as no refusal — the in-memory ledgers remain the fallback
/// those cases already had.
fn read_marker_sections(path: &Path) -> MarkerSections {
    let mut sections = MarkerSections::default();
    let Ok(content) = std::fs::read_to_string(refusal_marker_path(path)) else {
        return sections;
    };
    for line in content.lines() {
        let Some((token, stage)) = line.split_once('\t') else {
            continue;
        };
        if let Some(kind) = RefusalKind::from_token(token) {
            sections.set(kind, stage);
        }
    }
    sections
}

/// Persist `sections` as `path`'s marker, or remove the marker when both
/// sections are spent. Best-effort (#3444): a marker that cannot be written
/// is logged; the in-memory arm at the same funnel point still refuses for
/// the rest of this process.
///
/// The write is ATOMIC — `<marker>.tmp` → `sync_all` → `rename`. The marker is
/// the durable refusal, so a process killed after an in-place truncate would
/// erase the only on-disk record of it and the next write would overwrite the
/// artifact this file exists to protect.
fn write_marker_sections(path: &Path, sections: &MarkerSections) {
    let marker = refusal_marker_path(path);
    if sections.is_empty() {
        let _ = std::fs::remove_file(&marker);
        return;
    }
    let mut content = String::new();
    for kind in [RefusalKind::Unbacked, RefusalKind::BackupFailed] {
        if let Some(stage) = sections.stage(kind) {
            content.push_str(kind.token());
            content.push('\t');
            content.push_str(stage);
            content.push('\n');
        }
    }
    let published = write_and_rename(&marker, &content);
    if let Err(e) = published {
        tracing::warn!(
            path = %path.display(),
            marker = %marker.display(),
            error = %e,
            "refusal marker could not be persisted; the refusal survives only for this process"
        );
    }
}

/// Publish `content` at `marker` in one step: a sibling `.tmp` gets the bytes
/// and replaces `marker` by rename, so a reader never sees a truncated file.
///
/// A failed `sync_all` is reported but does NOT abandon the publish: the page
/// cache already holds the bytes, so a process restart still sees the refusal;
/// only a machine crash in that window could lose it, and dropping a marker we
/// could write would be strictly worse. A failed create/write/rename removes
/// the tmp file, so the marker's directory gains no orphan.
fn write_and_rename(marker: &Path, content: &str) -> std::io::Result<()> {
    use std::io::Write as _;

    let mut raw = marker.as_os_str().to_os_string();
    raw.push(".tmp");
    let tmp = PathBuf::from(raw);
    let written = std::fs::File::create(&tmp).and_then(|mut file| {
        file.write_all(content.as_bytes())?;
        if let Err(e) = file.sync_all() {
            tracing::warn!(
                marker = %marker.display(),
                error = %e,
                "refusal marker could not be synced; a machine crash may drop it"
            );
        }
        Ok(())
    });
    let published = written.and_then(|()| std::fs::rename(&tmp, marker));
    if published.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    published
}

/// Read `path`'s marker sections on behalf of a caller about to WRITE the
/// artifact (#3444).
///
/// A marker whose artifact is gone protects nothing: it exists so the only copy
/// of those bytes is never overwritten, and a missing artifact has no copy left
/// to overwrite. Left in place it would refuse the FIRST write of the
/// artifact's replacement forever, so it is spent here, on sight.
fn sections_of_live_artifact(path: &Path) -> MarkerSections {
    if path.exists() {
        return read_marker_sections(path);
    }
    let stale = read_marker_sections(path);
    if !stale.is_empty() {
        write_marker_sections(path, &MarkerSections::default());
    }
    MarkerSections::default()
}

/// Arm `kind`'s marker section for `path` (#3444), keeping the other kind.
pub(super) fn arm_marker(path: &Path, kind: RefusalKind, stage: &str) {
    let mut sections = read_marker_sections(path);
    sections.set(kind, stage);
    write_marker_sections(path, &sections);
}

/// Spend `kind`'s marker section for `path` (#3444): a backup finally held
/// these bytes, or the artifact is gone. The other kind, if armed, stays.
pub(super) fn spend_marker(path: &Path, kind: RefusalKind) {
    let mut sections = read_marker_sections(path);
    sections.clear(kind);
    write_marker_sections(path, &sections);
}

/// Arm the unbacked refusal for bytes that could not even be attempted as a
/// backup — an existing artifact the reader could not read at all (#3308).
/// Records the in-memory ledger and persists the marker, like every other
/// arm in this module.
pub(crate) fn arm_unbacked_refusal(path: &Path, stage: &'static str) {
    record_unbacked(path, stage);
    arm_marker(path, RefusalKind::Unbacked, stage);
}

/// The persisted unbacked stage for `path`, if its marker names one (#3444):
/// the close-time consult that keeps an unbacked checkpoint after a restart.
#[must_use]
pub(crate) fn persistent_unbacked_stage(path: &Path) -> Option<String> {
    sections_of_live_artifact(path)
        .unbacked
        .filter(|stage| !stage.is_empty())
}

/// Spend the persisted backup-failed section for `path` (#3444): the
/// artifact is gone (close-time deletion), so its refusal is spent with it.
pub(crate) fn spend_persistent_backup_failed(path: &Path) {
    spend_marker(path, RefusalKind::BackupFailed);
}

/// The overwrite refusal `path`'s marker persists, if any (#3444): consulted
/// by writers whose in-memory ledger a restart has already forgotten. The
/// message mirrors the in-memory refusals — path, historic `(stage X)`
/// marker — and names the marker file as the thing to clear once an
/// operator has freed a backup slot or backed the bytes up by hand.
#[must_use]
pub(crate) fn persistent_overwrite_refusal(path: &Path) -> Option<String> {
    let sections = sections_of_live_artifact(path);
    let marker = refusal_marker_path(path);
    if let Some(stage) = sections
        .unbacked
        .as_deref()
        .filter(|stage| !stage.is_empty())
    {
        return Some(format!(
            "refusing to overwrite {}: its abandoned bytes were never backed up (stage {}); \
             refusal persisted in {} — free a backup slot or back up the bytes, remove the \
             marker, and retry",
            path.display(),
            stage,
            marker.display()
        ));
    }
    let stage = sections
        .backup_failed
        .as_deref()
        .filter(|stage| !stage.is_empty())?;
    Some(format!(
        "refusing to overwrite {}: its pre-migration backup failed (stage {}); \
         refusal persisted in {} — free a backup slot or back up the bytes, remove the \
         marker, and retry",
        path.display(),
        stage,
        marker.display()
    ))
}

/// The PATHLESS refusal cause `path`'s marker persists, if any (#3444): the
/// disk fallback behind `abandoned_bytes::overwrite_refusal_cause`, for a
/// caller whose own error already names the path — so the marker's full
/// path (which contains the artifact's) must never appear here either. The
/// wording mirrors the in-memory causes exactly, stage marker included.
#[must_use]
pub(crate) fn persistent_refusal_cause(path: &Path) -> Option<String> {
    let sections = sections_of_live_artifact(path);
    if let Some(stage) = sections
        .unbacked
        .as_deref()
        .filter(|stage| !stage.is_empty())
    {
        return Some(format!(
            "its abandoned bytes were never backed up (stage {stage}), so the write is \
             refused; the refusal is persisted in the artifact's .bak-failed marker"
        ));
    }
    let stage = sections
        .backup_failed
        .as_deref()
        .filter(|stage| !stage.is_empty())?;
    Some(format!(
        "its pre-migration backup failed (stage {stage}), so the write is refused; \
         the refusal is persisted in the artifact's .bak-failed marker"
    ))
}
