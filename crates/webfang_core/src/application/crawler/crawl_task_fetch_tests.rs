use super::tests_support::*;
use super::*;

use crate::application::crawler::checkpoint::BannedDomain;
use crate::domain::session_port::SessionId;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use url::Url;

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
    let (collector, _) = mock_collector();
    let ctx = TestCtxBuilder::new(collector)
        .fetcher(Arc::new(MockPageFetcher {
            behavior: FetchBehavior::NetworkError("connection refused".to_string()),
            final_url: None,
        }))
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
    let (collector, sent) = mock_collector();
    let ctx = TestCtxBuilder::new(collector)
        .session_pool(Arc::new(MockSessionPool {
            acquire_result: None,
            success_calls: Arc::new(Mutex::new(Vec::new())),
        }))
        .build();

    let result = run_crawl_task(ctx, test_url("https://example.com/", 0)).await;
    assert!(result.is_ok());
    let sent = sent.lock().expect("lock not poisoned");
    assert!(sent.is_empty());
}

#[tokio::test]
async fn test_session_pool_acquire_some_continues() {
    let (collector, sent) = mock_collector();
    let ctx = TestCtxBuilder::new(collector)
        .session_pool(Arc::new(MockSessionPool {
            acquire_result: Some(SessionId(0)),
            success_calls: Arc::new(Mutex::new(Vec::new())),
        }))
        .build();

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
    let (collector, sent) = mock_collector();
    let ctx = TestCtxBuilder::new(collector)
        .pipeline(Arc::new(MockPipeline {
            behavior: PipelineBehavior::Rejected(
                crate::domain::pipeline_item::RejectReason::EmptyContent,
            ),
        }))
        .build();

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
    let (collector, _) = mock_collector();
    let success_calls = Arc::new(Mutex::new(Vec::new()));
    let ctx = TestCtxBuilder::new(collector)
        .session_pool(Arc::new(MockSessionPool {
            acquire_result: Some(SessionId(0)),
            success_calls: Arc::clone(&success_calls),
        }))
        .build();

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
