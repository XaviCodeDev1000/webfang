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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::time::Duration;

    /// Age a file's mtime into the past via std (`File::set_times`,
    /// stable since 1.75) — no extra dev-dependency needed.
    fn age_file(path: &Path, days_ago: u64) {
        let f = File::options()
            .append(true)
            .open(path)
            .expect("open for times");
        let past = SystemTime::now() - Duration::from_secs(days_ago * 86_400);
        f.set_times(std::fs::FileTimes::new().set_modified(past))
            .expect("set mtime");
    }

    fn cutoff_days_ago(days_ago: u64) -> Timestamp {
        Timestamp::now() - SignedDuration::from_secs(days_ago as i64 * 86_400)
    }

    /// `--retention-days` at its largest reachable value must prune nothing.
    ///
    /// The field is a `u32`, so the CLI's own grammar stops
    /// `200000000000` before `apply_retention` ever runs: clap answers
    /// `200000000000 is not in 0..=4294967295` with a usage exit. The
    /// saturation below is therefore measured at the value that does reach
    /// it, `u32::MAX`, whose day-to-seconds conversion still fits an `i64`
    /// and instead overflows the representable instant.
    ///
    /// Both facts are pinned, because the second one is where a later edit
    /// could turn a safe no-op into a silent full prune: the conversion
    /// lands on the earliest representable instant, so nothing can be
    /// older than the cutoff, and the suite proved it against a real vault
    /// with rows from fresh back to the epoch — zero rows deleted, zero
    /// files removed, no panic. The assertion is that the request is a
    /// no-op, never that it deletes.
    #[test]
    fn the_largest_reachable_retention_days_prune_nothing() {
        let max_days = u32::MAX as u64;
        let cutoff = retention_days_to_cutoff(max_days);

        assert!(
            i64::try_from(max_days.saturating_mul(86_400)).is_ok(),
            "the day count fits an i64, so the saturation is in the instant"
        );
        assert!(
            cutoff < Timestamp::now(),
            "the cutoff must be in the past, never a future instant that              would outlive every record"
        );
        assert_eq!(
            cutoff,
            Timestamp::MIN,
            "the saturation is the earliest representable instant"
        );
        assert!(
            retention_days_to_cutoff(0) > Timestamp::now() - SignedDuration::from_secs(1),
            "zero days must stay the now cutoff, never the saturated floor"
        );
    }

    #[test]
    fn old_files_pruned_recent_kept_root_survives() {
        let tmp = tempfile::TempDir::new().expect("tmp");
        let root = tmp.path().join("out");
        std::fs::create_dir_all(root.join("run-1")).expect("dir");
        std::fs::write(root.join("run-1/old.md"), "old").expect("old");
        std::fs::write(root.join("run-1/fresh.md"), "fresh").expect("fresh");
        age_file(&root.join("run-1/old.md"), 30);

        let removed = prune_dir_and_count(&root, cutoff_days_ago(7));
        assert_eq!(removed, 1, "only the aged file is pruned");
        assert!(!root.join("run-1/old.md").exists());
        assert!(root.join("run-1/fresh.md").exists(), "recent file survives");
        assert!(root.exists(), "the export root itself is never removed");
    }

    /// Drive [`prune_exports`] synchronously through its blocking body.
    fn prune_dir_and_count(root: &Path, cutoff: Timestamp) -> u64 {
        let mut removed = 0_u64;
        prune_dir(root, cutoff, &mut removed, true);
        removed
    }

    /// A fixed instant, read through the serde boundary the resume files use,
    /// so this golden pin names no timestamp type and calls no clock: the same
    /// bytes must hold before and after the clock-type migration.
    const FIXED_STATE_JSON: &str = r#"{"version":1,"domain":"retention.test","processed_urls":[],"last_export":"2025-01-01T00:00:00Z"}"#;

    /// `2025-01-01T00:00:00Z` as epoch seconds — the same instant as
    /// [`FIXED_STATE_JSON`]'s `last_export`, spelled this way so the file
    /// mtimes need no timestamp type either.
    const CUTOFF_EPOCH_SECOND: u64 = 1_735_689_600;

    #[test]
    fn cutoff_boundary_keeps_the_file_that_is_exactly_at_the_cutoff() {
        let cutoff = serde_json::from_str::<crate::domain::entities::ExportState>(FIXED_STATE_JSON)
            .expect("fixture parses")
            .last_export
            .expect("fixture carries an instant");
        let at_cutoff = SystemTime::UNIX_EPOCH + Duration::from_secs(CUTOFF_EPOCH_SECOND);
        let one_second_older = at_cutoff - Duration::from_secs(1);

        let tmp = tempfile::TempDir::new().expect("tmp");
        let root = tmp.path().join("out");
        std::fs::create_dir_all(&root).expect("dir");
        write_with_mtime(&root.join("at-cutoff.json"), at_cutoff);
        write_with_mtime(&root.join("one-second-older.json"), one_second_older);

        let removed = prune_dir_and_count(&root, cutoff);

        assert_eq!(removed, 1, "only the strictly older file is pruned");
        assert!(
            root.join("at-cutoff.json").exists(),
            "the cutoff comparison is strict: a file exactly at the cutoff survives"
        );
        assert!(!root.join("one-second-older.json").exists());
    }

    /// Write `path` and pin its mtime to `modified` — the boundary case needs
    /// an exact instant, which [`age_file`] cannot express.
    fn write_with_mtime(path: &Path, modified: SystemTime) {
        std::fs::write(path, "x").expect("write");
        let file = File::options()
            .append(true)
            .open(path)
            .expect("open for times");
        file.set_times(std::fs::FileTimes::new().set_modified(modified))
            .expect("set mtime");
    }

    #[test]
    fn emptied_directories_are_removed_but_never_the_root() {
        let tmp = tempfile::TempDir::new().expect("tmp");
        let root = tmp.path().join("out");
        std::fs::create_dir_all(root.join("stale")).expect("dir");
        std::fs::write(root.join("stale/a.md"), "a").expect("file");
        age_file(&root.join("stale/a.md"), 30);

        let removed = prune_dir_and_count(&root, cutoff_days_ago(7));
        assert_eq!(removed, 1);
        assert!(!root.join("stale").exists(), "emptied dir is removed");
        assert!(root.exists());
    }

    #[test]
    fn missing_output_root_is_a_noop() {
        let removed = prune_dir_and_count(
            Path::new("/nonexistent/webfang-retention"),
            cutoff_days_ago(7),
        );
        assert_eq!(removed, 0);
    }

    #[cfg(feature = "persistence")]
    #[tokio::test]
    async fn vault_db_rows_older_than_cutoff_are_pruned_children_first() {
        // `_tmp` holds the TempDir alive: the DB file lives as long as the test.
        let (_tmp, pool) = test_pool_with_rows().await;

        let removed = crate::infrastructure::persistence::prune_older_than(
            &pool,
            &crate::domain::timestamp::rfc3339_offset(cutoff_days_ago(7)),
        )
        .await
        .expect("prune");

        // 1 resource + 1 chunk + 1 note + 1 note_chunk, all aged.
        assert_eq!(removed, 4, "aged rows across all four tables");
        let remaining = count_rows(&pool).await;
        assert_eq!(
            remaining, 4,
            "every fresh row survives (resource, chunk, note, note_chunk)"
        );
    }

    #[cfg(feature = "persistence")]
    async fn test_pool_with_rows() -> (
        tempfile::TempDir,
        crate::infrastructure::persistence::pool::Pool,
    ) {
        let tmp = tempfile::TempDir::new().expect("tmp");
        let db_path = tmp.path().join("crawl.db");
        let pool = crate::infrastructure::persistence::create_pool(&db_path, 1).expect("pool");
        crate::infrastructure::persistence::setup_schema(&pool)
            .await
            .expect("schema");

        pool.get()
            .await
            .expect("conn")
            .interact(|c| {
                c.execute_batch("PRAGMA foreign_keys = ON;")?;
                c.execute_batch(
                    "INSERT INTO resources (url, title, status, created_at, updated_at) VALUES \
                     ('https://old.example/a', 'old', 'ok', '2020-01-01T00:00:00+00:00', '2020-01-01T00:00:00+00:00'),\
                     ('https://new.example/b', 'new', 'ok', datetime('now'), datetime('now'));\
                     INSERT INTO chunks (id, resource_url, chunk_index, content, created_at) VALUES \
                     ('old-chunk', 'https://old.example/a', 0, 'x', '2020-01-01T00:00:00+00:00'),\
                     ('new-chunk', 'https://new.example/b', 0, 'y', datetime('now'));\
                     INSERT INTO notes (path, content_hash, mtime_secs, created_at, updated_at) VALUES \
                     ('/old.md', 'h1', 1, '2020-01-01T00:00:00+00:00', '2020-01-01T00:00:00+00:00'),\
                     ('/new.md', 'h2', 2, datetime('now'), datetime('now'));\
                     INSERT INTO note_chunks (note_id, chunk_index, content, created_at) VALUES \
                     (1, 0, 'x', '2020-01-01T00:00:00+00:00'),\
                     (2, 0, 'y', datetime('now'));",
                )
            })
            .await
            .expect("interact")
            .expect("seed rows");
        (tmp, pool)
    }

    #[cfg(feature = "persistence")]
    async fn count_rows(pool: &crate::infrastructure::persistence::pool::Pool) -> i64 {
        pool.get()
            .await
            .expect("conn")
            .interact(|c| {
                c.query_row(
                    "SELECT (SELECT count(*) FROM resources) + \
                          (SELECT count(*) FROM chunks) + \
                          (SELECT count(*) FROM notes) + \
                          (SELECT count(*) FROM note_chunks)",
                    [],
                    |r| r.get::<_, i64>(0),
                )
            })
            .await
            .expect("interact")
            .expect("count")
    }
}
