//! End-of-run retention pruning (#1827 slice B).
//!
//! `--retention-days <N>` (default `0` = disabled) prunes, after a run that
//! exported:
//!
//! - files under the export output root whose mtime is older than the
//!   cutoff (now-empty directories are removed too; the root itself never
//!   is), and
//! - vault-DB rows (`chunks` → `resources`, `note_chunks` → `notes`) whose
//!   `created_at` is older than the cutoff — `persistence` feature only.
//!   In builds without the feature the DB cannot exist, so the step is a
//!   silent no-op.
//!
//! Retention is best-effort by design: individual failures log a warning
//! and the run continues (same contract as extraction fingerprinting) — a
//! cleanup step must never turn a successful scrape into a failed run.

use std::path::Path;
use std::time::SystemTime;

use jiff::{SignedDuration, Timestamp};

use crate::application::crawl_options::CrawlOptions;
#[cfg(all(test, feature = "persistence"))]
use crate::infrastructure::persistence::{create_pool, pool::Pool, prune_older_than, setup_schema};

/// What one retention pass removed. `files_removed` counts pruned files
/// (directories are not counted); `db_rows_removed` counts deleted rows
/// across all vault-DB tables (`0` without the `persistence` feature).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RetentionOutcome {
    pub files_removed: u64,
    pub db_rows_removed: u64,
}

impl RetentionOutcome {
    fn is_empty(self) -> bool {
        self.files_removed == 0 && self.db_rows_removed == 0
    }
}

/// The cutoff instant `--retention-days N` measures against.
///
/// Pure, so an absurd day count can be asserted without a filesystem or a
/// clock. The multiply saturates into the widest seconds value an `i64` holds
/// and the subtraction lands on the earliest representable instant, which is
/// the whole contract of this conversion: an absurd request must degrade,
/// never panic and never overflow.
pub(crate) fn retention_days_to_cutoff(days: u64) -> Timestamp {
    let clamped = i64::try_from(days.saturating_mul(86_400)).unwrap_or(i64::MAX);
    Timestamp::now()
        .checked_sub(SignedDuration::from_secs(clamped))
        .unwrap_or(Timestamp::MIN)
}

/// Apply `--retention-days` at the end of a run. Disabled (`0`) returns
/// immediately and performs no I/O — the default must be zero-cost.
pub(crate) async fn apply_retention(opts: &CrawlOptions) -> RetentionOutcome {
    let days = u64::from(opts.export.retention_days);
    if days == 0 {
        return RetentionOutcome::default();
    }
    // An absurd `--retention-days` saturates at the oldest timestamp we can
    // represent (everything is older than it) instead of overflowing.
    let cutoff = retention_days_to_cutoff(days);

    let files_removed = prune_exports(&opts.export.output_dir, cutoff).await;
    let db_rows_removed = prune_vault_db(opts, cutoff).await;
    let outcome = RetentionOutcome {
        files_removed,
        db_rows_removed,
    };

    if outcome.is_empty() {
        tracing::debug!(
            retention_days = days,
            "retention: nothing older than the cutoff"
        );
        return outcome;
    }
    tracing::info!(
        files_removed = outcome.files_removed,
        db_rows_removed = outcome.db_rows_removed,
        retention_days = days,
        "retention prune complete"
    );
    if !opts.export.quiet {
        println!(
            "Retention: {} archivo(s) y {} fila(s) de la vault DB purgados (> {} días).",
            outcome.files_removed, outcome.db_rows_removed, days
        );
    }
    outcome
}

/// Prune files under `root` (recursive) whose mtime is older than `cutoff`,
/// then prune directories left empty (the root itself is never removed).
async fn prune_exports(root: &Path, cutoff: Timestamp) -> u64 {
    if !root.exists() {
        return 0;
    }
    let root = root.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut removed = 0_u64;
        prune_dir(&root, cutoff, &mut removed, true);
        removed
    })
    .await
    .unwrap_or_else(|e| {
        tracing::warn!(error = %e, "retention: export prune join failed; skipping");
        0
    })
}

/// Depth-first walk: children first (so an emptied parent can be pruned),
/// files by mtime, directories by emptiness. `is_root` guards the export
/// root itself — it always survives.
fn prune_dir(dir: &Path, cutoff: Timestamp, removed: &mut u64, is_root: bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        tracing::warn!(dir = %dir.display(), "retention: output dir unreadable; skipping subtree");
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            prune_dir(&path, cutoff, removed, false);
        } else if meta
            .modified()
            .is_ok_and(|m| SystemTime::try_from(cutoff).is_ok_and(|cutoff| m < cutoff))
        {
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    *removed += 1;
                    tracing::debug!(file = %path.display(), "retention: pruned export file");
                },
                Err(e) => {
                    tracing::warn!(error = %e, file = %path.display(), "retention: could not prune file");
                },
            }
        }
    }
    if !is_root {
        // Succeeds only when the directory is empty — either it was pruned
        // empty just now or it was already empty and stale. A `NotEmpty`
        // error is the normal case and is deliberately ignored.
        let _ = std::fs::remove_dir(dir);
    }
}

/// Prune vault-DB rows older than the cutoff. The `persistence` feature
/// compiles the SQLite stack; without it no DB can exist and this is a
/// silent `0` (the release binary ships without `persistence`).
#[cfg(feature = "persistence")]
async fn prune_vault_db(opts: &CrawlOptions, cutoff: Timestamp) -> u64 {
    use crate::infrastructure::autotuning::{env_db_path, resolve_db_path};

    let db_path = resolve_db_path(opts.elastic.db_path.as_deref(), env_db_path());
    if !db_path.exists() {
        return 0;
    }
    let pool = match crate::infrastructure::persistence::create_pool(&db_path, 1) {
        Ok(pool) => pool,
        Err(e) => {
            tracing::warn!(error = %e, db = %db_path.display(), "retention: vault DB pool unavailable; skipping DB prune");
            return 0;
        },
    };
    let cutoff = crate::domain::timestamp::rfc3339_offset(cutoff);
    match crate::infrastructure::persistence::prune_older_than(&pool, &cutoff).await {
        Ok(n) => n,
        Err(e) => {
            tracing::warn!(error = %e, db = %db_path.display(), "retention: vault DB prune failed; continuing");
            0
        },
    }
}

#[cfg(not(feature = "persistence"))]
async fn prune_vault_db(_opts: &CrawlOptions, _cutoff: Timestamp) -> u64 {
    0
}

// Unit tests live in `retention_tests.rs`, wired below so the module path
// of every test is unchanged.
#[cfg(test)]
#[path = "retention_tests.rs"]
mod tests;
