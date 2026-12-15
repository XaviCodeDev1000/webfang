use super::survivor_queue::{new_shared_survivor, survivor_of};
use super::tests::{disc, sched};
use super::*;

// -- query-collapse survivor (#3336) --

const LIST_PAGE_1: &str = "/list?page=1";
const LIST_PAGE_2: &str = "/list?page=2";
const GRID_PAGE_1: &str = "/grid?page=1";
const GRID_PAGE_2: &str = "/grid?page=2";
const LIST_KEY: &str = "https://example.com/list";
const GRID_KEY: &str = "https://example.com/grid";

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

/// Agreement between the two paths that read THE ONE query-collapse
/// criterion (epic #3570, S2): the frontier alone (its duplicate report) and
/// the same frontier behind the survivor decorator (the summary field) are
/// exercised with the SAME fixture and must name the same collapse.
///
/// The property named: the survivor the crawl summary reads is the canonical
/// key the family ALREADY holds in the frontier's seen set — the key of the
/// variant that was accepted, which is also the key the frontier's duplicate
/// report names for the rejected one. A drift between the two surfaces fails
/// this test instead of disagreeing in production.
#[test]
fn decorator_and_frontier_agree_on_the_query_collapse_decision() {
    use crate::infrastructure::crawler::UrlQueue;

    let (frontier_rejected, decorator_rejected, survivor) =
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("current-thread runtime")
            .block_on(async {
                // Path 1 — the frontier on its own: its duplicate report is the
                // decision, and its debug line names the surviving key.
                let frontier = UrlQueue::with_dedup_query_policy(DedupQueryPolicy::Drop);
                assert!(
                    frontier.push(disc(LIST_PAGE_1)).await,
                    "the first variant always enqueues"
                );
                assert!(
                    !frontier.push(disc(LIST_PAGE_2)).await,
                    "the second variant is a query duplicate under drop"
                );
                let frontier_rejected = frontier.query_duplicates_rejected();

                // Path 2 — the very same frontier behind the decorator the
                // scheduler installs, with the same fixture.
                let scheduler = sched(4);
                let queue = scheduler.queue();
                assert!(
                    queue
                        .push_prioritized(disc(LIST_PAGE_1), UrlSource::Link)
                        .await
                );
                assert!(
                    !queue
                        .push_prioritized(disc(LIST_PAGE_2), UrlSource::Link)
                        .await
                );
                (
                    frontier_rejected,
                    scheduler.query_duplicates_rejected(),
                    scheduler.query_collapse_survivor(),
                )
            });

    assert_eq!(
        frontier_rejected, 1,
        "the frontier path rejected exactly one query duplicate"
    );
    assert_eq!(
        decorator_rejected, frontier_rejected,
        "the decorator delegates the counter to the frontier untouched"
    );
    assert_eq!(
        survivor.as_deref(),
        Some(LIST_KEY),
        "the summary's survivor is the key the accepted variant holds"
    );
}

/// A poisoned survivor cell is recovered, never fatal and never SILENT
/// (#3570, S3): the read emits a structured event naming the lock and the
/// operation, and the recovered guard still returns the recorded key.
#[test]
fn poison_recovery_emits_a_structured_event_and_keeps_the_key() {
    use crate::infrastructure::observability::test_log_capture::LogBuffer;

    let cell = new_shared_survivor();
    *cell.lock().expect("seed the cell") = Some(LIST_KEY.to_string());

    // Poison the cell on purpose: a task that panics while holding the lock.
    let doomed = Arc::clone(&cell);
    let poisoner = std::thread::spawn(move || {
        let _guard = doomed.lock().expect("the lock is healthy here");
        panic!("poison the survivor cell on purpose");
    });
    assert!(
        poisoner.join().is_err(),
        "the poisoning thread must have panicked"
    );
    assert!(
        cell.is_poisoned(),
        "the cell is poisoned for the rest of the run"
    );

    let (log, _capture) = LogBuffer::capture();
    let recovered = survivor_of(&cell);
    assert_eq!(
        recovered.as_deref(),
        Some(LIST_KEY),
        "the recovered guard still grants access: never fatal"
    );

    let trace = log.text();
    assert!(
        trace.contains("query_collapse_survivor"),
        "the event must name the lock, got: {trace}"
    );
    assert!(
        trace.contains("poisoned") && trace.contains("never fatal"),
        "the event must state the recovery, got: {trace}"
    );
    assert!(
        trace.contains("read"),
        "the event must name the operation, got: {trace}"
    );
}

/// First-survivor semantics (epic #3570, S4): the winner is the first
/// ARRIVAL, never a ranking of the racing keys. Between two simultaneous
/// collapses of different families the result is non-deterministic by design,
/// so the pin ORDERS the arrivals with a rendezvous — zero sleeps, no timing
/// luck — and asserts the mechanism in both directions.
#[tokio::test]
async fn first_survivor_is_the_first_arrival_not_a_ranking() {
    for (first, second, expected) in [
        (LIST_PAGE_2, GRID_PAGE_2, LIST_KEY),
        (GRID_PAGE_2, LIST_PAGE_2, GRID_KEY),
    ] {
        let scheduler = sched(4);
        let queue = scheduler.queue();
        assert!(
            queue
                .push_prioritized(disc(LIST_PAGE_1), UrlSource::Link)
                .await,
            "the first variant of the list family owns its key"
        );
        assert!(
            queue
                .push_prioritized(disc(GRID_PAGE_1), UrlSource::Link)
                .await,
            "the first variant of the grid family owns its key"
        );

        // The rendezvous: the first collapse rejection completes before the
        // second push starts, so the arrival order is the test's, never the
        // scheduler's.
        let (arrived, wait) = tokio::sync::oneshot::channel::<()>();
        let racer = Arc::clone(&queue);
        let first_arrival = tokio::spawn(async move {
            assert!(
                !racer.push_prioritized(disc(first), UrlSource::Link).await,
                "the second variant of the family is a query collapse"
            );
            arrived
                .send(())
                .expect("the rendezvous reaches the waiting arrival");
        });
        wait.await
            .expect("the first collapse rejection completed before the second push");
        assert!(
            !queue.push_prioritized(disc(second), UrlSource::Link).await,
            "the second variant of the other family is a query collapse too"
        );
        first_arrival
            .await
            .expect("the first arrival joined without panicking");

        assert_eq!(
            scheduler.query_collapse_survivor().as_deref(),
            Some(expected),
            "the first arrival wins: no ranking, no timing"
        );
    }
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
