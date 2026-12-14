//! Unit tests for `cli::retention`.

//! Extracted so the module stays inside the workspace file-size ratchet;
//! the wired `#[path]` keeps the module path of every test.

use super::*;
#[cfg(feature = "persistence")]
use crate::infrastructure::persistence::pool::rusqlite;
#[cfg(feature = "persistence")]
use crate::infrastructure::persistence::pool::Pool;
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

/// D78: the extracted cutoff is exactly the removed inline expression over
/// the whole reachable domain: the window is `days` before now, and an absurd
/// request saturates at the earliest instant instead of panicking.
#[test]
fn retention_days_to_cutoff_is_the_requested_window_before_now() {
    for days in [0u64, 1, 7, 365] {
        let secs = i64::try_from(days * 86_400).expect("fits");
        let before = Timestamp::now();
        let cutoff = retention_days_to_cutoff(days);
        let after = Timestamp::now();
        assert!(
            cutoff
                >= before
                    .checked_sub(SignedDuration::from_secs(secs))
                    .expect("repr"),
            "days={days}: cutoff is later than the window before `before`"
        );
        assert!(
            cutoff
                <= after
                    .checked_sub(SignedDuration::from_secs(secs))
                    .expect("repr"),
            "days={days}: cutoff is earlier than the window before `after`"
        );
    }
}

/// D78: `u32::MAX` (the largest `--retention-days` clap accepts) must land on
/// `Timestamp::MIN` -- every real instant is newer, so it prunes nothing --
/// never overflow and never move to the other end (which would wipe the vault).
#[test]
fn retention_days_to_cutoff_saturates_u32_max_to_timestamp_min() {
    let cutoff = retention_days_to_cutoff(u32::MAX as u64);
    assert_eq!(
        cutoff,
        Timestamp::MIN,
        "u32::MAX must saturate, not overflow"
    );
    assert!(
        Timestamp::now() > cutoff,
        "the saturated cutoff prunes nothing"
    );
    // Control: the same helper still moves for a realistic window.
    assert!(retention_days_to_cutoff(7) > Timestamp::MIN);
}

/// `created_at` ISO string at an epoch second.
#[cfg(feature = "persistence")]
fn at(secs: i64) -> String {
    use crate::domain::timestamp::rfc3339_offset;

    rfc3339_offset(Timestamp::from_second(secs).expect("representable"))
}

#[cfg(feature = "persistence")]
async fn count_resources(pool: &Pool) -> i64 {
    let conn = pool.get().await.expect("count conn");
    conn.interact(|c| {
        c.query_row("SELECT COUNT(*) FROM resources", rusqlite::params![], |r| {
            r.get::<_, i64>(0)
        })
    })
    .await
    .expect("count interact")
    .expect("count")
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
/// The largest reachable `--retention-days` deletes nothing, measured
/// against a real vault and a real export tree.
///
/// The pure conversion is pinned by `the_largest_reachable_retention_days_prune_nothing`
/// above; this test pins what the caller does with that cutoff, because
/// the arithmetic alone could move while `prune_older_than` and
/// `prune_exports` started deleting everything, and nothing else in the
/// suite would notice. Both arms carry a 7-day control that MUST delete
/// the aged rows and files, so a probe that had stopped observing
/// deletions at all would fail too.
#[cfg(feature = "persistence")]
#[tokio::test(flavor = "multi_thread")]
async fn the_largest_reachable_retention_days_delete_nothing_from_a_real_vault() {
    use crate::domain::timestamp::rfc3339_offset;
    let tmp = tempfile::TempDir::new().expect("tmp");
    let pool = create_pool(&tmp.path().join("vault.db"), 1).expect("pool");
    setup_schema(&pool).await.expect("schema");

    let now = Timestamp::now().as_second();
    let rows = [
        ("https://example.test/fresh", at(now)),
        ("https://example.test/one-year", at(now - 365 * 86_400)),
        ("https://example.test/epoch", at(0)),
    ];
    {
        let conn = pool.get().await.expect("conn");
        conn.interact(move |c| {
            for (url, created_at) in rows {
                c.execute(
                    "INSERT INTO resources (url, created_at) VALUES (?1, ?2)",
                    rusqlite::params![url, created_at],
                )?;
            }
            Ok::<_, rusqlite::Error>(())
        })
        .await
        .expect("interact")
        .expect("insert");
    }

    let before = count_resources(&pool).await;
    let cutoff_iso = rfc3339_offset(retention_days_to_cutoff(u32::MAX as u64));

    let removed = prune_older_than(&pool, &cutoff_iso)
        .await
        .expect("the real prune_older_than");
    let after = count_resources(&pool).await;

    let control_iso = rfc3339_offset(retention_days_to_cutoff(7));
    let removed_control = prune_older_than(&pool, &control_iso)
        .await
        .expect("the control prune");
    let after_control = count_resources(&pool).await;

    assert_eq!(removed, 0, "u32::MAX must report deleting nothing");
    assert_eq!(
        before, after,
        "u32::MAX must delete no row, from fresh back to the epoch"
    );
    assert_eq!(
        removed_control, 2,
        "the 7-day control must delete the two aged rows, or this probe \
         could not observe a deletion"
    );
    assert_eq!(
        after_control, 1,
        "the control must leave only the fresh row"
    );
}

/// The filesystem arm of the same contract, against the real
/// `prune_exports`: the saturated cutoff leaves every export file in
/// place, and a 7-day control removes the aged ones.
#[tokio::test(flavor = "multi_thread")]
async fn the_largest_reachable_retention_days_delete_no_export_file() {
    let tmp = tempfile::TempDir::new().expect("tmp");
    let now = SystemTime::now();
    let cutoff = retention_days_to_cutoff(u32::MAX as u64);

    let root = tmp.path().join("out");
    std::fs::create_dir_all(root.join("run-1")).expect("dir");
    write_with_mtime(&root.join("run-1/fresh.md"), now);
    write_with_mtime(
        &root.join("run-1/one-year.md"),
        now - Duration::from_secs(365 * 86_400),
    );
    write_with_mtime(&root.join("run-1/epoch.md"), SystemTime::UNIX_EPOCH);
    let before = std::fs::read_dir(root.join("run-1"))
        .expect("read out")
        .count();

    let removed = prune_exports(&root, cutoff).await;
    let after = std::fs::read_dir(root.join("run-1"))
        .expect("read out")
        .count();
    assert_eq!(before, 3, "arrange: three export files");
    assert_eq!(
        removed, 0,
        "the saturated cutoff must remove no export file"
    );
    assert_eq!(after, 3, "every export file must survive");

    let control_root = tmp.path().join("control");
    std::fs::create_dir_all(control_root.join("run-1")).expect("control dir");
    write_with_mtime(&control_root.join("run-1/fresh.md"), now);
    write_with_mtime(
        &control_root.join("run-1/one-year.md"),
        now - Duration::from_secs(365 * 86_400),
    );
    write_with_mtime(&control_root.join("run-1/epoch.md"), SystemTime::UNIX_EPOCH);

    let removed_control = prune_exports(&control_root, retention_days_to_cutoff(7)).await;
    assert_eq!(
        removed_control, 2,
        "the 7-day control must remove the aged files, or this probe could \
         not observe a deletion"
    );
}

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
