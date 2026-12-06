use super::tests_fixtures::*;
use super::tests_support::*;
use super::*;

use crate::application::crawler::checkpoint::BannedDomain;
use crate::application::crawler::crawl_delay::{CrawlDelayPolicy, CRAWL_DELAY_SCOPE};
use crate::application::crawler::origin_floor::{Origin, PerOriginFloor, ORIGIN_FLOOR_SCOPE};
use crate::application::rate_limiter::PacingContext;
use crate::domain::session_port::SessionId;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use url::Url;

// ── Tests: per-origin politeness floor (#3138) ──

/// #3138 / S8c: pacing happens BEFORE the dial on the crawl fetch path.
///
/// A wait cancelled by shutdown is a SKIP: the worker reports
/// `CrawlError::Cancelled`, records no page, and NEVER calls the fetcher — a
/// shutdown is not a failed fetch, and no request may leave the process while
/// its origin is still being paced.
#[tokio::test]
async fn issue_3138_cancelled_origin_wait_never_dials_the_fetcher() {
    let (collector, sent) = mock_collector();
    let dials = Arc::new(AtomicUsize::new(0));
    let cancel = CancellationToken::new();
    let url = test_url("https://example.com/page1", 0);
    let origin = Origin::of(&url.url).expect("tuple origin");

    // Spend the origin's single burst permit: the worker's wait is then a real,
    // blocking one — the state a shutdown interrupts.
    let floor = PerOriginFloor::with_capacity(60_000, 8);
    floor
        .until_ready_or_cancel_observed(
            &origin,
            &PacingContext::bare(ORIGIN_FLOOR_SCOPE),
            &CancellationToken::new(),
        )
        .await
        .expect("the first call on a fresh origin is never paced");

    let ctx = TestCtxBuilder::new(collector)
        .fetcher(Arc::new(CountingPageFetcher {
            dials: Arc::clone(&dials),
        }))
        .origin_floor(floor)
        .cancel_token(cancel.clone())
        .build();

    let worker = tokio::spawn(async move { run_crawl_task(ctx, url).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    cancel.cancel();

    let result = tokio::time::timeout(Duration::from_secs(1), worker)
        .await
        .expect("a cancelled wait must end the worker")
        .expect("the worker task must not panic");
    assert!(
        matches!(result, Err(CrawlError::Cancelled)),
        "a cancelled wait is a skip, not a fetch failure, got {result:?}"
    );
    assert_eq!(
        dials.load(Ordering::SeqCst),
        0,
        "the per-origin floor must be waited on BEFORE the fetcher dials"
    );
    assert!(
        sent.lock().expect("lock not poisoned").is_empty(),
        "a skipped page must not reach the collector"
    );
}

// ── Tests: opt-in Crawl-delay spacing (#3138 T2) ──

/// #3138 / S7: the site's `Crawl-delay` is honored ONLY when the operator
/// opted in — with the opt-in ON, the second page of one origin waits the
/// declared delay before anything is dialed.
#[tokio::test]
async fn issue_3138_crawl_delay_spacing_applies_when_opted_in() {
    let ctx = spaced_crawl_delay().0.build();

    run_crawl_task(
        Arc::clone(&ctx),
        test_url("https://slow.example.com/one", 0),
    )
    .await
    .expect("the first page on a fresh origin is never paced");

    let second = tokio::time::timeout(
        Duration::from_millis(200),
        run_crawl_task(
            Arc::clone(&ctx),
            test_url("https://slow.example.com/two", 0),
        ),
    )
    .await;
    assert!(
        second.is_err(),
        "the second page of the same origin must wait the declared Crawl-delay, got {second:?}"
    );
}

/// #3138 / S7 + wiring proof: with the opt-in OFF there is no crawl-delay wait
/// at all — and the directive is not even read, so no pacing decision can
/// depend on it.
#[tokio::test]
async fn issue_3138_crawl_delay_is_never_applied_when_the_opt_in_is_off() {
    let reads = Arc::new(AtomicUsize::new(0));
    let policy = CrawlDelayPolicy::new(
        false,
        Arc::new(crate::domain::clock::SystemClock),
        Arc::new(MockCrawlDelaySource {
            secs: Some(60.0),
            reads: Arc::clone(&reads),
        }),
    );
    let (collector, sent) = mock_collector();
    let ctx = TestCtxBuilder::new(collector).crawl_delay(policy).build();

    for path in ["one", "two"] {
        tokio::time::timeout(
            Duration::from_secs(1),
            run_crawl_task(
                Arc::clone(&ctx),
                test_url(&format!("https://slow.example.com/{path}"), 0),
            ),
        )
        .await
        .expect("with the opt-in off no page waits for a Crawl-delay")
        .expect("the page is fetched");
    }

    assert_eq!(
        reads.load(Ordering::SeqCst),
        0,
        "with the opt-in off the Crawl-delay directive must not even be read"
    );
    assert_eq!(
        sent.lock().expect("lock not poisoned").len(),
        2,
        "both pages are fetched, in order, with no crawl-delay pacing"
    );
}

/// #3138 / S8d: cancelling during the crawl-delay wait consumes NO window,
/// dials nothing, and the page counts as a skip — not a blocked fetch.
#[tokio::test]
async fn issue_3138_cancelling_the_crawl_delay_wait_consumes_no_window() {
    let (builder, clock, policy, sent) = spaced_crawl_delay();
    let dials = Arc::new(AtomicUsize::new(0));
    let cancel = CancellationToken::new();
    let ctx = builder
        .fetcher(Arc::new(CountingPageFetcher {
            dials: Arc::clone(&dials),
        }))
        .crawl_delay(policy.clone())
        .cancel_token(cancel.clone())
        .build();

    // First page of the origin: released at t0, one dial.
    run_crawl_task(
        Arc::clone(&ctx),
        test_url("https://slow.example.com/one", 0),
    )
    .await
    .expect("the first page on a fresh origin is never paced");
    assert_eq!(dials.load(Ordering::SeqCst), 1);

    // Half the declared window passes on the injected clock, then shutdown.
    clock.advance(Duration::from_secs(30));
    let worker = {
        let ctx = Arc::clone(&ctx);
        tokio::spawn(async move {
            run_crawl_task(ctx, test_url("https://slow.example.com/two", 0)).await
        })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    cancel.cancel();

    let result = tokio::time::timeout(Duration::from_secs(1), worker)
        .await
        .expect("a cancelled wait must end the worker")
        .expect("the worker task must not panic");
    assert!(
        matches!(result, Err(CrawlError::Cancelled)),
        "a cancelled Crawl-delay wait is a skip, not a fetch failure, got {result:?}"
    );
    assert_eq!(
        dials.load(Ordering::SeqCst),
        1,
        "nothing may be dialed while its origin is still being paced"
    );

    assert_eq!(
        sent.lock().expect("lock not poisoned").len(),
        1,
        "a skipped page must not reach the collector"
    );

    // The run's shared spacing state is untouched: exactly the ORIGINAL
    // release + the declared delay, so the next worker is granted at once. A
    // leaked window would still be 60s away from here.
    clock.advance(Duration::from_secs(30));
    let origin = Origin::of(&Url::parse("https://slow.example.com/three").expect("valid URL"))
        .expect("tuple origin");
    let granted = tokio::time::timeout(
        Duration::from_millis(200),
        policy.wait(
            &origin,
            &PacingContext::bare(CRAWL_DELAY_SCOPE),
            &CancellationToken::new(),
        ),
    )
    .await;
    assert!(
        matches!(granted, Ok(Ok(_))),
        "the cancelled wait leaked a window: the origin is still paced, got {granted:?}"
    );
}

// ── Tests: fetch success path ──

#[tokio::test]
async fn test_fetch_success_sends_to_collector() {
    let (collector, sent) = mock_collector();
    let ctx = TestCtxBuilder::new(collector).build();
    let url = test_url("https://example.com/page1", 0);

    let result = run_crawl_task(ctx, url).await;
    assert!(result.is_ok());
    let sent = sent.lock().expect("lock not poisoned");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].url.as_str(), "https://example.com/page1");
}

#[tokio::test]
async fn test_redirect_propagates_final_url_to_collector() {
    // Bug 3 (#651): a redirect /redirect/5 -> /final must be recorded under
    // /final, not the requested /redirect/5, or aliases collapse into
    // duplicate content.
    let (collector, sent) = mock_collector();
    let ctx = TestCtxBuilder::new(collector)
        .fetcher(Arc::new(MockPageFetcher {
            behavior: FetchBehavior::Success("<html></html>".to_string(), Vec::new()),
            final_url: Some(Url::parse("https://example.com/final").expect("valid URL")),
        }))
        .build();
    let url = test_url("https://example.com/redirect/5", 0);

    let result = run_crawl_task(ctx, url).await;
    assert!(
        result.is_ok(),
        "redirect crawl should succeed, got: {:?}",
        result.err()
    );
    let sent = sent.lock().expect("lock not poisoned");
    assert_eq!(
        sent.len(),
        1,
        "exactly one result must reach the collector after a redirect"
    );
    assert_eq!(sent[0].url.as_str(), "https://example.com/final");
}

#[tokio::test]
async fn test_fetch_success_increments_pages_crawled() {
    let (collector, _) = mock_collector();
    let ctx = TestCtxBuilder::new(collector).build();
    let pages = Arc::clone(&ctx.pages_crawled);

    run_crawl_task(ctx, test_url("https://example.com/", 0))
        .await
        .expect("crawl should succeed");
    assert_eq!(pages.load(Ordering::Relaxed), 1);
}

// ── Tests: WAF error handling ──

/// Test helper: a task context whose fetcher answers with a WAF challenge —
/// the arrange every WAF test shares.
fn ctx_with_waf_challenge() -> Arc<CrawlTaskCtx> {
    let (collector, _) = mock_collector();
    TestCtxBuilder::new(collector)
        .fetcher(Arc::new(MockPageFetcher {
            behavior: FetchBehavior::WafError("Cloudflare".to_string()),
            final_url: None,
        }))
        .build()
}

#[tokio::test]
async fn test_fetch_waf_error_bans_domain() {
    let ctx = ctx_with_waf_challenge();
    let banned = Arc::clone(&ctx.banned_domains);

    let result = run_crawl_task(ctx, test_url("https://protected.com/page", 0)).await;
    assert!(result.is_err());
    let domains = banned.read().expect("lock not poisoned");
    assert_eq!(domains.len(), 1);
    assert_eq!(domains[0].domain, "protected.com");
}

#[tokio::test]
async fn test_fetch_waf_error_returns_err() {
    let ctx = ctx_with_waf_challenge();

    let result = run_crawl_task(ctx, test_url("https://protected.com/", 0)).await;
    assert!(result.is_err());
}

/// Poison the shared ban list the way production poisons it: a panic while the
/// write guard is held. `RwLock` stays poisoned from then on, and the marker it
/// pushed stays in the list.
fn poison_banned_domains(list: &Arc<std::sync::RwLock<Vec<BannedDomain>>>) {
    let list = Arc::clone(list);
    let _ = std::thread::spawn(move || {
        let mut guard = list.write().expect("test lock is fresh");
        guard.push(BannedDomain {
            domain: "poison.example.com".to_string(),
            banned_until: None,
            reason: "injected poison (#3163)".to_string(),
        });
        panic!("poison the banned-domain list (#3163)");
    })
    .join();
}

/// #3163: a poisoned ban list must still RECORD the WAF ban.
///
/// `ban_waf_domain` used `if let Ok(mut domains) = self.banned_domains.write()`,
/// so once the lock was poisoned — one panic anywhere while it was held — the ban
/// was dropped in silence and the next fetch walked straight back into the same
/// challenge, with nothing in the checkpoint naming the domain (#3163).
#[tokio::test]
async fn issue_3163_fetch_waf_error_bans_domain_despite_poisoned_lock() {
    let ctx = ctx_with_waf_challenge();
    let banned = Arc::clone(&ctx.banned_domains);
    poison_banned_domains(&banned);

    let result = run_crawl_task(ctx, test_url("https://protected.com/page", 0)).await;
    assert!(result.is_err(), "a WAF challenge still fails the page");
    let domains = banned
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(
        domains.iter().any(|d| d.domain == "protected.com"),
        "a poisoned lock must not drop the ban, got: {domains:?}"
    );
}

#[tokio::test]
async fn test_fetch_generic_error_returns_err_no_ban() {
    let ctx = fetching(FetchBehavior::NetworkError(
        "connection refused".to_string(),
    ))
    .build();
    let banned = Arc::clone(&ctx.banned_domains);

    let result = run_crawl_task(ctx, test_url("https://example.com/", 0)).await;
    assert!(result.is_err());
    let domains = banned.read().expect("lock not poisoned");
    assert!(domains.is_empty());
}

// ── Tests: session pool ──

#[tokio::test]
async fn test_session_pool_acquire_none_skips_url() {
    let (ctx, _success_calls, sent) = ctx_with_session_pool(None);

    let result = run_crawl_task(ctx, test_url("https://example.com/", 0)).await;
    assert!(result.is_ok());
    let sent = sent.lock().expect("lock not poisoned");
    assert!(sent.is_empty());
}

#[tokio::test]
async fn test_session_pool_acquire_some_continues() {
    let (ctx, _success_calls, sent) = ctx_with_session_pool(Some(SessionId(0)));

    let result = run_crawl_task(ctx, test_url("https://example.com/", 0)).await;
    assert!(result.is_ok());
    let sent = sent.lock().expect("lock not poisoned");
    assert_eq!(sent.len(), 1);
}

/// Budget-consumption accounting (issue #1599): a pipeline-rejected
/// page consumes neither budget (no collector send) nor error budget
/// (no error-counter increment) — the run simply continues, so further
/// dispatch stays permitted. Characterization pin: accounting was
/// already correct pre-fix (only dispatch overshot); this guards GREEN
/// against a fix that miscounts rejections.
#[tokio::test]
async fn test_pipeline_rejection_consumes_neither_budget_nor_errors() {
    let (ctx, sent) = ctx_with_pipeline(PipelineBehavior::Rejected(
        crate::domain::pipeline_item::RejectReason::EmptyContent,
    ));

    let result = run_crawl_task(Arc::clone(&ctx), test_url("https://example.com/", 0)).await;
    assert!(result.is_ok());
    assert!(sent.lock().expect("lock not poisoned").is_empty());
    assert_eq!(
        ctx.error_count.load(Ordering::SeqCst),
        0,
        "rejection must not touch the error counters"
    );
    assert!(
        ctx.error_breakdown
            .iter()
            .all(|counter| counter.load(Ordering::Relaxed) == 0),
        "rejection must not touch the error breakdown"
    );
}

#[tokio::test]
async fn test_session_pool_report_success_called() {
    let (ctx, success_calls, _sent) = ctx_with_session_pool(Some(SessionId(0)));

    run_crawl_task(ctx, test_url("https://example.com/", 0))
        .await
        .expect("crawl should succeed");
    let calls = success_calls.lock().expect("lock not poisoned");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "example.com");
    assert_eq!(calls[0].1, SessionId(0));
}

// ── Tests: caller-owned cancellation ──

/// T15 (#3196): a run whose cancellation authority already fired starts NO
/// fetch for its next page.
///
/// Behaviour-level on purpose: the two gates that can refuse the request — the
/// pacing wait and the explicit pre-fetch check — are allowed to race, and
/// whichever answers, the observable invariant is the same. `Err(Cancelled)`
/// keeps it a control signal (`handle_task_error` never counts it as a
/// failure) and an empty collector proves no page was fetched: a completed
/// fetch always reaches the collector (`test_fetch_success_sends_to_collector`).
#[tokio::test]
async fn test_cancelled_run_starts_no_fetch() {
    let (collector, sent) = mock_collector();
    let cancel = tokio_util::sync::CancellationToken::new();
    cancel.cancel();
    let ctx = TestCtxBuilder::new(collector).cancel_token(cancel).build();

    let result = run_crawl_task(ctx, test_url("https://example.com/next", 0)).await;

    assert!(
        matches!(result, Err(CrawlError::Cancelled)),
        "a cancelled run must report the control signal, got: {result:?}"
    );
    let sent = sent.lock().expect("lock not poisoned");
    assert!(
        sent.is_empty(),
        "no page may be fetched after the run's cancellation fired, got: {}",
        sent.len()
    );
}
