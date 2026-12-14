use super::crawl_loop::CrawlTaskOutcome;
use super::tests_common::{
    entry_off, loop_harness, nz, pool_session, run_loop_bounded, session_engine, TEST_WATCHDOG,
};
use super::*;
use crate::application::crawler::crawl_task_ctx::CrawlTaskCtx;
use crate::application::crawler::origin_floor::SHARED_PER_HOST_WAIT;
use crate::domain::site::RetryBudget;
use crate::domain::CrawlError;
use url::Url;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Test helper: a session-built engine with an injected pipeline — the
/// seam a test wedges to hold a worker past its wait bound through a
/// real async await point (#2338).
fn session_engine_with_pipeline(config: CrawlerConfig, pipeline: Arc<PipelineExecutor>) -> Engine {
    Engine::from_session(pool_session(config, None, false, Some(pipeline)))
        .expect("engine must build")
}

/// The `max_depth(0)` shape shared by the two stall tests (#2313): one
/// dispatchable page, room for a second worker, and a frontier that
/// empties the moment the seed leaves — exactly one worker in flight.
fn stalled_shape() -> (
    Engine,
    Arc<CrawlTaskCtx>,
    tokio::task::JoinSet<CrawlTaskOutcome>,
) {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let config = CrawlerConfig::builder(seed)
        .max_pages(1)
        .concurrency(nz(2))
        .build();
    let mut engine = session_engine(config);
    let (task_ctx, tasks) = loop_harness(&mut engine);
    (engine, task_ctx, tasks)
}

/// #2313 (strict-TDD RED): a worker that never completes must END the run
/// with an error at `worker_wait_bound`.
///
/// Pre-fix `wait_for_task` only warned — and with an empty frontier it did
/// not even wait, so the loop spun on a core and the run outlived every
/// timeout the runner had (240 s in CI, reported as `TERMINATING`). The 2 s
/// guard turns a regression into a failed assertion instead of a hung test.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn wedged_worker_ends_the_run_instead_of_spinning() {
    let (mut engine, task_ctx, mut tasks) = stalled_shape();

    // A worker that never completes and never observes cancellation.
    tasks.spawn(async { std::future::pending::<(String, Result<(), CrawlError>)>().await });

    let bound = Duration::from_millis(100);
    let result = run_loop_bounded(&mut engine, &mut tasks, &task_ctx, bound, TEST_WATCHDOG).await;

    let err = result.expect_err("a wedged worker must fail the run");
    assert!(
        err.to_string().contains("crawl stalled"),
        "the failure must name the stall, got: {err}"
    );
    assert!(
        engine.cancel_token.is_cancelled(),
        "a stalled run must cancel the workers it is about to abandon"
    );
}

use crate::application::pipeline::{PipelineStage, ScrapedItem, StageOutcome};
use std::future::Future;
use std::pin::Pin;

/// A pipeline stage that never completes — the async wedge: the worker
/// awaits `process` forever, the same production shape as a hung stage
/// that ignores its own timeout and the cancel token (#2313). Unlike a
/// sync block, a pending future stays abortable, so the drain contract
/// stays exercisable.
struct NeverStage;

impl PipelineStage for NeverStage {
    fn name(&self) -> &str {
        "never"
    }

    fn process(
        &self,
        _item: ScrapedItem,
    ) -> Pin<Box<dyn Future<Output = StageOutcome> + Send + '_>> {
        Box::pin(std::future::pending())
    }
}

/// #2338 (strict-TDD RED): a run a wedged worker kills must surface
/// `CrawlError::PartialRun`, not a bare `Internal`, so the caller keeps
/// whatever the crawl completed instead of discarding it. Also pins the
/// other half of the #2313 contract at the `run()` level: the loop error
/// propagates — deleting the `loop_result?` turns this test red.
///
/// The latency assertion pins the single-bound contract: the run ends at
/// loop detection + one short drain grace (~1 s), never the bound twice — the
/// old shape burned a second full bound draining the worker it had just
/// declared wedged. Both numbers now come from the APPLIED bound instead of a
/// remembered literal: at this fixture's `timeout_secs(1)` the bound is
/// `5 * 1 s + 3 * 10 s + 1 s` = 36 s since #3293 (it was 12 s while the bound
/// counted only the exponential `1 + 2 + 4 s` waits and never charged the 403
/// rotation request), so this test also spends ~24 s more wall clock than
/// before — a deliberate cost of measuring the bound the page ladder actually
/// runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn stalled_run_returns_partial_results_in_the_error() {
    let _entry_off = entry_off();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html><body>seed</body></html>"))
        .mount(&server)
        .await;
    let seed = Url::parse(&format!("{}/", server.uri())).expect("seed URL");
    let config = CrawlerConfig::builder(seed)
        .max_depth(0)
        .max_pages(10)
        .concurrency(nz(1))
        .timeout_secs(1)
        .ignore_robots(true)
        .build();
    // The production term (#3312): the run's budget carries the gate's
    // worst-case wait, so the bound under test must charge it too — a
    // bound computed without it understates the run by exactly the gate
    // term (the surviving mutation #3312 S5 exists to kill).
    let bound = Engine::worker_wait_bound(
        &config,
        &RetryBudget::default().with_per_host_wait(SHARED_PER_HOST_WAIT),
    );
    let mut executor = PipelineExecutor::new();
    executor.add_stage(Box::new(NeverStage));
    let mut engine = session_engine_with_pipeline(config, Arc::new(executor));

    let started = std::time::Instant::now();
    let result = tokio::time::timeout(bound.saturating_mul(3), engine.run())
        .await
        .expect("a stalled run must end within its own bounds");
    let elapsed = started.elapsed();
    let err = result.expect_err("a wedged worker must fail the run");
    assert!(
        err.to_string().contains("crawl stalled"),
        "the failure must name the stall, got: {err}"
    );
    let CrawlError::PartialRun { message, partial } = &err else {
        panic!("the stall must travel as PartialRun so partial results survive, got: {err:?}");
    };
    assert!(
        message.contains("crawl stalled"),
        "the rendered reason must be preserved, got: {message}"
    );
    assert!(
        partial.is_empty(),
        "no page reaches the collector through the wedged pipeline"
    );
    // CI-load tolerance on top of the applied bound; the DISCRIMINATOR is that
    // it is one bound, not two (the retired shape ended at ~2 x bound).
    const DRAIN_GRACE_ALLOWANCE: Duration = Duration::from_secs(10);
    assert!(
        elapsed < bound.saturating_add(DRAIN_GRACE_ALLOWANCE),
        "stall latency is one wait bound ({:?}) plus a short drain grace, never the bound twice; got {elapsed:?}",
        bound
    );
}

/// #2313: the shape of the four flaky tests — `max_depth(0)` empties the
/// frontier the moment the seed is dispatched, leaving exactly one worker
/// in flight. That is WAITING, not stalling: the loop must park on the
/// worker and finish `Ok`.
///
/// Pins the other side of the fix, so nobody "solves" the spin by failing
/// every iteration with an empty frontier.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn empty_frontier_with_worker_in_flight_is_not_a_stall() {
    let (mut engine, task_ctx, mut tasks) = stalled_shape();

    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = Arc::clone(&finished);
    tasks.spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
        ("http://127.0.0.1:9/".to_string(), Ok(()))
    });
    assert!(
        !engine.scheduler.has_pending_work(),
        "the fixture must reproduce the max_depth(0) shape: frontier empty"
    );

    let result = run_loop_bounded(
        &mut engine,
        &mut tasks,
        &task_ctx,
        Duration::from_secs(1),
        TEST_WATCHDOG,
    )
    .await;

    assert!(
        result.is_ok(),
        "an empty frontier with a worker in flight is not a stall: {result:?}"
    );
    assert!(
        finished.load(std::sync::atomic::Ordering::SeqCst),
        "the loop must have waited for the worker instead of returning early"
    );
}
