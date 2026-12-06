//! Tests for the opt-in `Crawl-delay` spacing (#3138 T2; S5, S7, S8d).
use super::*;

use crate::domain::clock::MockClock;
use std::sync::atomic::{AtomicUsize, Ordering};
use url::Url;

/// Declared delay long enough that "did not finish within a 200ms probe" can
/// only mean "paced", never "slow machine". The MOCK clock keeps the test fast:
/// only the probe sleeps.
const LONG_DECLARED_SECS: f64 = 60.0;

fn origin_of(url: &str) -> Origin {
    Origin::of(&Url::parse(url).expect("valid test URL")).expect("tuple origin")
}

/// A source whose reads are counted, so "off means not even read" is
/// observable.
struct CountingSource {
    secs: Option<f64>,
    reads: Arc<AtomicUsize>,
}

impl CrawlDelaySource for CountingSource {
    fn crawl_delay_secs(&self, _origin: &str) -> Option<f64> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.secs
    }
}

fn counting_source(secs: Option<f64>) -> (Arc<CountingSource>, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    (
        Arc::new(CountingSource {
            secs,
            reads: Arc::clone(&reads),
        }),
        reads,
    )
}

/// #3138 / S7: the policy is OFF by default, and off means the directive is
/// never read — not "read and ignored".
#[tokio::test]
async fn issue_3138_crawl_delay_is_off_unless_opted_in() {
    let clock = MockClock::new(Instant::now());
    let (source, reads) = counting_source(Some(LONG_DECLARED_SECS));
    let policy = CrawlDelayPolicy::new(false, clock.handle(), source);
    let cancel = CancellationToken::new();
    let ctx = PacingContext::bare(CRAWL_DELAY_SCOPE);
    let origin = origin_of("https://example.com/page");

    for _ in 0..2 {
        let waited = policy
            .wait(&origin, &ctx, &cancel)
            .await
            .expect("an off policy never waits, so it cannot be cancelled");
        assert_eq!(waited, Duration::ZERO, "off means no wait at all");
    }
    assert_eq!(
        reads.load(Ordering::SeqCst),
        0,
        "with the opt-in off the Crawl-delay directive must not even be read"
    );
}

/// #3138 / S5: spacing is per origin and measured on the injected clock —
/// advancing that clock past the declared delay releases the origin WITHOUT any
/// wall-clock wait.
#[tokio::test]
async fn issue_3138_crawl_delay_spaces_one_origin_on_the_injected_clock() {
    let clock = MockClock::new(Instant::now());
    let (source, _reads) = counting_source(Some(LONG_DECLARED_SECS));
    let policy = CrawlDelayPolicy::new(true, clock.handle(), source);
    let cancel = CancellationToken::new();
    let ctx = PacingContext::bare(CRAWL_DELAY_SCOPE);
    let origin = origin_of("https://slow.example.com/page");
    let other = origin_of("https://fast.example.com/page");

    // First request of a fresh origin: nothing to wait for.
    policy
        .wait(&origin, &ctx, &cancel)
        .await
        .expect("the first request on a fresh origin is never paced");

    // Same origin, immediately after: the declared delay is pending.
    let paced = tokio::time::timeout(
        Duration::from_millis(200),
        policy.wait(&origin, &ctx, &cancel),
    )
    .await;
    assert!(
        paced.is_err(),
        "a released origin must pace its next request, got {paced:?}"
    );

    // Another origin has its own state: untouched by the first one's release.
    let unrelated = tokio::time::timeout(
        Duration::from_millis(200),
        policy.wait(&other, &ctx, &cancel),
    )
    .await;
    assert!(
        matches!(unrelated, Ok(Ok(_))),
        "one origin's release must not pace another origin, got {unrelated:?}"
    );

    // The SAME state, advanced on the injected clock: released instantly.
    clock.advance(Duration::from_secs_f64(LONG_DECLARED_SECS));
    let released = tokio::time::timeout(
        Duration::from_millis(200),
        policy.wait(&origin, &ctx, &cancel),
    )
    .await;
    assert!(
        matches!(released, Ok(Ok(_))),
        "the declared delay must be measured on the injected clock, got {released:?}"
    );
}

/// #3138 / S8d: a wait abandoned by shutdown consumes NO spacing window.
///
/// If the cancelled wait had stamped its own release, the next caller would be
/// paced from the abandonment instead of from the original release. The clock
/// is advanced to exactly the ORIGINAL release + declared delay, so a leaked
/// stamp (recorded 30s later) would still be 60s away.
#[tokio::test]
async fn issue_3138_cancelling_the_crawl_delay_wait_consumes_no_window() {
    let clock = MockClock::new(Instant::now());
    let (source, _reads) = counting_source(Some(LONG_DECLARED_SECS));
    let policy = CrawlDelayPolicy::new(true, clock.handle(), source);
    let origin = origin_of("https://slow.example.com/page");
    let never = CancellationToken::new();

    policy
        .wait(&origin, &PacingContext::bare(CRAWL_DELAY_SCOPE), &never)
        .await
        .expect("the first request on a fresh origin is never paced");

    // Half the window passes, then the worker is cancelled mid-wait.
    clock.advance(Duration::from_secs(30));
    let cancel = CancellationToken::new();
    let waiter = {
        let policy = policy.clone();
        let origin = origin.clone();
        let cancel = cancel.clone();
        tokio::spawn(async move {
            let ctx = PacingContext::bare(CRAWL_DELAY_SCOPE);
            policy.wait(&origin, &ctx, &cancel).await
        })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    cancel.cancel();
    assert!(
        matches!(
            tokio::time::timeout(Duration::from_secs(1), waiter).await,
            Ok(Ok(Err(RateLimitCancelled)))
        ),
        "a wait cancelled before its window must report the cancellation"
    );

    // Exactly the original release + the declared delay: granted at once.
    clock.advance(Duration::from_secs(30));
    let next = tokio::time::timeout(
        Duration::from_millis(200),
        policy.wait(&origin, &PacingContext::bare(CRAWL_DELAY_SCOPE), &never),
    )
    .await;
    assert!(
        matches!(next, Ok(Ok(_))),
        "the cancelled wait leaked a window: the next caller is still paced, got {next:?}"
    );
}

/// #3138 / S4-S10: the spacing map is bounded by its own ceiling, exactly.
#[tokio::test]
async fn issue_3138_the_crawl_delay_map_stays_bounded() {
    const CAPACITY: usize = 32;
    const DISCOVERED: usize = 5_000;

    let clock = MockClock::new(Instant::now());
    let spacing = CrawlDelaySpacing::with_capacity(clock.handle(), CAPACITY);
    let cancel = CancellationToken::new();
    let ctx = PacingContext::bare(CRAWL_DELAY_SCOPE);

    for n in 0..DISCOVERED {
        spacing
            .wait(
                &origin_of(&format!("https://host{n}.example.com/page")),
                Duration::from_secs(1),
                &ctx,
                &cancel,
            )
            .await
            .expect("a fresh origin is never paced");
    }

    assert_eq!(
        spacing.tracked_origins(),
        CAPACITY,
        "{DISCOVERED} discovered origins must not keep {DISCOVERED} entries"
    );
    assert_eq!(
        spacing.capacity(),
        CAPACITY,
        "the bound asserted above is the one the spacing was built with"
    );
}

/// A directive that cannot be a wait is not a wait — and never a panic.
#[test]
fn declared_spacing_accepts_only_realizable_values() {
    assert_eq!(declared_spacing(0.5), Some(Duration::from_millis(500)));
    assert_eq!(declared_spacing(0.0), None, "zero is not a wait");
    assert_eq!(declared_spacing(-1.0), None, "negative is not a wait");
    assert_eq!(declared_spacing(f64::NAN), None, "NaN is not a wait");
    assert_eq!(
        declared_spacing(f64::INFINITY),
        None,
        "infinity is not a wait"
    );
    assert_eq!(
        declared_spacing(MAX_CRAWL_DELAY_SECS * 2.0),
        Some(Duration::from_secs_f64(MAX_CRAWL_DELAY_SECS)),
        "an absurd directive clamps to the ceiling instead of parking the run"
    );
}
