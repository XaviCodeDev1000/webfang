use super::tests::{disc, sched};
use super::*;

// -- query-collapse survivor (#3336) --

/// Under `drop`, the first query-bearing duplicate the frontier rejects
/// records its surviving canonical key, so the crawl summary can name it at
/// info level instead of only in the per-instance debug line.
#[tokio::test]
async fn query_collapse_survivor_is_the_first_surviving_key() {
    let s = sched(4);
    let queue = s.queue();
    assert!(
        queue
            .push_prioritized(disc("/list?page=1"), UrlSource::Link)
            .await,
        "the first variant enqueues"
    );
    assert!(
        !queue
            .push_prioritized(disc("/list?page=2"), UrlSource::Link)
            .await,
        "the second variant is a query duplicate under drop"
    );
    assert_eq!(s.query_duplicates_rejected(), 1);
    assert_eq!(
        s.query_collapse_survivor().as_deref(),
        Some("https://example.com/list"),
        "the summary survivor is the canonical key the duplicate collapsed into"
    );
}

/// Under `keep` both variants enqueue, so no collapse happens and no survivor
/// is recorded.
#[tokio::test]
async fn keep_policy_records_no_query_collapse_survivor() {
    let s = CrawlScheduler::with_dedup_query_policy(
        CrawlConcurrency::new(4).expect("test concurrency non-zero"),
        DedupQueryPolicy::Keep,
    );
    let queue = s.queue();
    assert!(
        queue
            .push_prioritized(disc("/list?page=1"), UrlSource::Link)
            .await
    );
    assert!(
        queue
            .push_prioritized(disc("/list?page=2"), UrlSource::Link)
            .await,
        "keep treats the variants as two documents"
    );
    assert_eq!(s.query_duplicates_rejected(), 0);
    assert_eq!(s.query_collapse_survivor(), None);
}
