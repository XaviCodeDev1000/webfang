//! #3079 / E13 — the settled (terminal-verdict) half of checkpoint resume.
//!
//! `CrawlCheckpoint.visited` is marked at DISPATCH, so it cannot be read as
//! "done": the resume decision is `visited ∩ settled` (skip) versus the rest
//! (re-drive), and a settled URL is never queued again. These three tests drive
//! the engine + scheduler surface a resumed run actually uses; the binary-level
//! probe lives in `tests/checkpoint_resume_crash_test.rs`.
//!
//! Split from `tests_checkpoint.rs` by the file-size ratchet (#2584): the
//! scenarios there cover the verdict/close contract, these cover the resume
//! decision itself.

use super::tests_checkpoint::{checkpoint_file_for, checkpoint_session_engine};
use super::tests_common::{entry_off, session_engine};
use super::*;
use crate::domain::downloader_port::DownloadError;
use crate::domain::CrawlError;
use url::Url;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

// ——— #3079 / E13: `visited` is dispatch, not completion ———

/// A checkpoint whose `visited` set holds pages that were never durably
/// exported must leave them PENDING on resume.
///
/// `CrawlScheduler::next_url` marks a URL visited when it HANDS IT OUT, so a
/// page still in memory when the process died is in `visited` and was never
/// exported (E13: 11 visited, 6 exported, exit 0). Reading `visited` as
/// "done" silently drops those pages; the truthful reading restores only the
/// URLs whose outcome is terminal (`visited ∩ settled`) and re-drives the
/// rest. Asserted through the scheduler surface a resume actually uses:
/// `next_url` must hand the page out again once it is rediscovered.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn visited_but_not_settled_pages_are_pending_on_resume() {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let config = CrawlerConfig::builder(seed).build();
    let mut engine = session_engine(config);

    let never_exported = "http://127.0.0.1:9/never-exported";
    let mut checkpoint = CrawlCheckpoint::new();
    checkpoint.visited.insert(never_exported.to_string());
    checkpoint.pages_crawled = 1;
    engine.checkpoint_state = Some(checkpoint);

    engine.restore_checkpoint_state();

    assert!(
        !engine.scheduler.snapshot_visited().contains(never_exported),
        "a visited-but-unsettled URL must NOT be restored as visited: it was \
         dispatched, never exported (#3079)"
    );

    // Discovery re-adds it on the resumed run; the scheduler must hand it out.
    engine
        .scheduler
        .restore_pending(&[never_exported.to_string()]);
    let next = engine
        .scheduler
        .next_url(0)
        .expect("the never-exported page must be re-driven by the resume");
    assert_eq!(next.url.as_str(), never_exported);
}

/// A settled URL is filtered out of the restored frontier and restored as
/// visited, so a resume can neither dispatch it nor replay it.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn settled_urls_are_restored_as_visited_and_never_queued() {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let config = CrawlerConfig::builder(seed).build();
    let mut engine = session_engine(config);

    let gone = "http://127.0.0.1:9/gone";
    let mut checkpoint = CrawlCheckpoint::new();
    checkpoint.visited.insert(gone.to_string());
    checkpoint.settled.insert(gone.to_string());
    checkpoint.queued = vec![gone.to_string()];
    engine.checkpoint_state = Some(checkpoint);

    engine.restore_checkpoint_state();

    assert!(
        engine.scheduler.snapshot_visited().contains(gone),
        "a settled URL must be restored as visited, or rediscovery replays it"
    );
    assert_eq!(
        engine.scheduler.pending_len(),
        0,
        "a settled URL must be filtered out of the restored frontier"
    );
    assert!(
        engine.scheduler.next_url(0).is_none(),
        "a settled URL must never be dispatched by a resumed run"
    );
    assert!(
        engine.scheduler.snapshot_settled().contains(gone),
        "the verdict must survive the restore so later saves keep it"
    );
}

/// #3314 review: a transient count whose URL was never dispatched (absent from
/// `visited`) can never resolve — no run will re-drive it, so no success,
/// settle or cap will ever clear it. Restored verbatim it would pin
/// `has_transient_attempts` true forever and `completed_fully` could never
/// hold, so the checkpoint would survive a completed crawl. The restore must
/// prune it, and must keep the counts that can still resolve.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn orphan_transient_counts_are_pruned_at_restore() {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let config = CrawlerConfig::builder(seed).build();
    let mut engine = session_engine(config);

    let orphan = "http://127.0.0.1:9/never-dispatched";
    let driven = "http://127.0.0.1:9/driven-but-failed";
    let mut checkpoint = CrawlCheckpoint::new();
    checkpoint.visited.insert(driven.to_string());
    checkpoint.transient_attempts.insert(orphan.to_string(), 1);
    checkpoint.transient_attempts.insert(driven.to_string(), 2);
    engine.checkpoint_state = Some(checkpoint);

    // The prune is operator-visible state, not just scheduler state: the
    // resume-decision event must carry the count this restore dropped, or
    // an operator cannot tell a pruned lineage from a clean one (R3-002).
    let captured = crate::infrastructure::observability::test_log_capture::LogBuffer::run(|| {
        engine.restore_checkpoint_state();
    });
    let decision = captured.text();
    assert!(
        decision.contains("pruned=1"),
        "the resume decision must report the one pruned orphan count: {decision:?}"
    );

    let restored = engine.scheduler.snapshot_transient_attempts();
    assert!(
        !restored.contains_key(orphan),
        "a count for a URL that was never dispatched can never resolve and \
         must be pruned at restore: {restored:?}"
    );
    assert_eq!(
        restored.get(driven),
        Some(&2),
        "the count of a dispatched URL must survive the restore verbatim: {restored:?}"
    );
}

/// #3314 review: the configured bound is the enforced bound. With
/// `max_transient_attempts(1)`, a single recorded transient failure must cap
/// the URL at restore — a restore that read a hardcoded literal instead of
/// the config would leave it re-drivable and this test would fail.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn configured_transient_bound_caps_at_one() {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let config = CrawlerConfig::builder(seed)
        .max_transient_attempts(1)
        .build();
    let mut engine = session_engine(config);

    let flaky = "http://127.0.0.1:9/flaky-once";
    let mut checkpoint = CrawlCheckpoint::new();
    checkpoint.visited.insert(flaky.to_string());
    checkpoint.transient_attempts.insert(flaky.to_string(), 1);
    engine.checkpoint_state = Some(checkpoint);

    engine.restore_checkpoint_state();

    assert!(
        engine.scheduler.snapshot_settled().contains(flaky),
        "one failure at a bound of one must settle the URL at restore"
    );
    assert!(
        engine.scheduler.snapshot_visited().contains(flaky),
        "a capped URL joins the done set, so discovery cannot replay it"
    );
    assert!(
        !engine
            .scheduler
            .snapshot_transient_attempts()
            .contains_key(flaky),
        "the spent count is cleared so completed_fully can hold"
    );
}

/// Mount a seed page linking to one live page and one 404. The bodies clear
/// the minimum-content guard so the live page is exported.
async fn mount_site_with_missing_page(server: &MockServer) {
    Mock::given(path("/"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            "<html><body><article><h1>Seed</h1>\
             <p>The seed page carries enough substantive text to clear the minimum content guard.</p>\
             <a href=\"/page-1\">live</a><a href=\"/missing\">missing</a>\
             </article></body></html>",
        ))
        .mount(server)
        .await;
    Mock::given(path("/page-1"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            "<html><body><article><h1>Live</h1>\
             <p>The live page carries enough substantive text to clear the minimum content guard.</p>\
             </article></body></html>",
        ))
        .mount(server)
        .await;
    Mock::given(path("/missing"))
        .respond_with(ResponseTemplate::new(404))
        .mount(server)
        .await;
}

/// A 404-class outcome is a terminal verdict: the run records it as settled,
/// the checkpoint carries it, and a later `--resume` does not fetch it again.
///
/// This is the half of #3079 the old `visited`-only checkpoint broke in the
/// OTHER direction: without a terminal marker, a resume re-drove every 404 /
/// filtered / unsupported URL as if it could still produce a page.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn terminal_404_is_settled_and_not_redriven_by_resume() {
    use crate::application::crawler::checkpoint::CheckpointStore;

    let _entry_off = entry_off();
    let server = MockServer::start().await;
    mount_site_with_missing_page(&server).await;

    let tmp = tempfile::TempDir::new().expect("tempdir");
    let port = server.address().port();
    let seed = Url::parse(&format!("http://127.0.0.1:{port}/")).expect("valid seed URL");
    let missing = format!("http://127.0.0.1:{port}/missing");
    let config = || {
        CrawlerConfig::builder(seed.clone())
            .max_depth(1)
            .max_pages(10)
            .delay_ms(1)
            .timeout_secs(5)
            .ignore_robots(true)
            .build()
    };

    // Leg 1: the 404 completes as a terminal failure of the real task path.
    let mut engine = checkpoint_session_engine(config(), tmp.path(), 1000);
    let result = engine.run().await.expect("crawl must complete");
    assert_eq!(result.errors, 1, "the 404 is the run's only error");
    assert!(
        engine.scheduler.snapshot_settled().contains(&missing),
        "a 404 must be recorded as a terminal verdict"
    );

    // The completed run deletes its checkpoint; persist the state it decided
    // so leg 2 resumes from exactly what the run knew.
    engine.save_checkpoint().await;
    let file = checkpoint_file_for(tmp.path(), &seed);
    let stored = BincodeCheckpoint::new()
        .load(&file)
        .expect("leg-1 state must persist");
    assert!(
        stored.settled.contains(&missing),
        "the settled verdict must reach the checkpoint payload"
    );

    // Leg 2: the resume follows the terminal verdict instead of retrying it.
    let mut resumed = checkpoint_session_engine(config(), tmp.path(), 1000);
    let _ = resumed.run().await.expect("resume must complete");
    let fetches = server
        .received_requests()
        .await
        .expect("request log")
        .iter()
        .filter(|r| r.url.path() == "/missing")
        .count();
    assert_eq!(
        fetches, 1,
        "a terminal 404 must be fetched exactly once across the resume"
    );
}

// ── #3467: completion accounting — cancelled never spends, expiry does ──

/// Record one completed worker through the ONE completion path, with a
/// real JoinSet id minted the way dispatch mints it.
fn record_one(engine: &mut Engine, url: &str, error: CrawlError) {
    let mut tasks = tokio::task::JoinSet::new();
    let handle = tasks.spawn(async {});
    let id = handle.id();
    engine.record_completion(id, Ok((url.to_string(), Err(error))));
}

/// #3467 spend half: a cancellation — bare `CrawlError::Cancelled` or
/// the boxed download shape a fetcher that does not map it would
/// produce — is a control signal, never a transient attempt.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn cancelled_completion_does_not_spend_a_transient_attempt() {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let config = CrawlerConfig::builder(seed).build();
    let mut engine = session_engine(config);

    record_one(
        &mut engine,
        "http://127.0.0.1:9/cancelled-bare",
        CrawlError::Cancelled,
    );
    record_one(
        &mut engine,
        "http://127.0.0.1:9/cancelled-download",
        CrawlError::Download(Box::new(DownloadError::Cancelled)),
    );

    assert!(
        engine.scheduler.snapshot_transient_attempts().is_empty(),
        "a cancelled completion must spend no transient attempt: {:?}",
        engine.scheduler.snapshot_transient_attempts()
    );
}

/// #3467 non-regression: a REAL expiry — the ladder waited the honored
/// backoff out and exhausted — still consumes the attempt, on both the
/// status (429) and transport (timeout) shapes. The teach half of the
/// same expiry is pinned by
/// `crawl_task_gate_tests::a_429_teaches_the_shared_floor_so_the_second_worker_waits`.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn real_429_expiry_does_consume_the_attempt() {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let config = CrawlerConfig::builder(seed).build();
    let mut engine = session_engine(config);

    let limited = "http://127.0.0.1:9/real-429";
    record_one(
        &mut engine,
        limited,
        CrawlError::Download(Box::new(DownloadError::Http {
            status: 429,
            message: "retries exhausted at status 429".to_string(),
            retry_after_ms: Some(5000),
        })),
    );
    let timed_out = "http://127.0.0.1:9/real-transport-expiry";
    record_one(
        &mut engine,
        timed_out,
        CrawlError::Download(Box::new(DownloadError::timeout(30))),
    );

    let spent = engine.scheduler.snapshot_transient_attempts();
    assert_eq!(
        spent.get(limited),
        Some(&1),
        "a real 429 expiry must spend the attempt: {spent:?}"
    );
    assert_eq!(
        spent.get(timed_out),
        Some(&1),
        "a real transport expiry must spend the attempt: {spent:?}"
    );
}
