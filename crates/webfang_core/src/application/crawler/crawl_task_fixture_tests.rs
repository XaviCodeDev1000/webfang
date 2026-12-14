//! Arrange fixtures shared by the crawl-task test modules (#1616, #3138).
//!
//! The pipeline, fetch, robots and session scenarios differ in the VERDICT they
//! inject and in what they assert, not in how a context is wired: the builder
//! chain, the mock construction and the sink clone were copied into every
//! scenario, so a change to the mock surface had to be repeated file by file.
//! Each fixture below is one of those shared arrange shapes — the scenario keeps
//! its own data (URLs, verdicts, assertions), the wiring lives here once.

use super::tests_support::*;
use super::*;

use crate::application::crawler::crawl_delay::CrawlDelayPolicy;
use crate::domain::clock::MockClock;
use crate::domain::session_port::SessionId;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The collector's recorded sends: what a scenario asserts reached it.
pub(super) type SentSink = Arc<Mutex<Vec<DiscoveredUrl>>>;

/// The session pool's recorded `report_success` calls.
pub(super) type SuccessCalls = Arc<Mutex<Vec<(String, SessionId)>>>;

/// A `TestCtx` whose pipeline answers `behavior`, plus the collector's
/// sent-sink — the exact pair every pipeline scenario arranges and asserts on.
pub(super) fn ctx_with_pipeline(behavior: PipelineBehavior) -> (Arc<CrawlTaskCtx>, SentSink) {
    let (collector, sent) = mock_collector();
    let ctx = TestCtxBuilder::new(collector)
        .pipeline(Arc::new(MockPipeline { behavior }))
        .build();
    (ctx, sent)
}

/// A builder whose link extractor answers exactly `links`, so a scenario only
/// declares what it discovered.
pub(super) fn extracting(links: &[&str]) -> TestCtxBuilder {
    let (collector, _) = mock_collector();
    TestCtxBuilder::new(collector).link_extractor(Arc::new(MockLinkExtractor {
        behavior: ExtractBehavior::Links(links.iter().map(|link| (*link).to_string()).collect()),
    }))
}

/// A builder whose fetcher answers `behavior`.
pub(super) fn fetching(behavior: FetchBehavior) -> TestCtxBuilder {
    let (collector, _) = mock_collector();
    TestCtxBuilder::new(collector).fetcher(Arc::new(MockPageFetcher {
        behavior,
        final_url: None,
    }))
}

/// A `TestCtx` whose session pool answers `acquire_result`, plus the calls it
/// recorded as successful and the collector's sent-sink.
pub(super) fn ctx_with_session_pool(
    acquire_result: Option<SessionId>,
) -> (Arc<CrawlTaskCtx>, SuccessCalls, SentSink) {
    let success_calls = Arc::new(Mutex::new(Vec::new()));
    let (collector, sent) = mock_collector();
    let ctx = TestCtxBuilder::new(collector)
        .session_pool(Arc::new(MockSessionPool {
            acquire_result,
            success_calls: Arc::clone(&success_calls),
        }))
        .build();
    (ctx, success_calls, sent)
}

/// A builder whose `Crawl-delay` policy is opted IN with a 60s declared delay
/// on an injected clock (#3138 T2), plus that clock and the shared policy — a
/// scenario advances the clock to prove the spacing, or cancels mid-wait to
/// prove the window was not consumed.
pub(super) fn spaced_crawl_delay() -> (TestCtxBuilder, MockClock, CrawlDelayPolicy, SentSink) {
    let clock = MockClock::new(Instant::now());
    let policy = CrawlDelayPolicy::new(
        true,
        clock.handle(),
        Arc::new(MockCrawlDelaySource {
            secs: Some(60.0),
            reads: Arc::new(AtomicUsize::new(0)),
        }),
    );
    let (collector, sent) = mock_collector();
    let builder = TestCtxBuilder::new(collector).crawl_delay(policy.clone());
    (builder, clock, policy, sent)
}
