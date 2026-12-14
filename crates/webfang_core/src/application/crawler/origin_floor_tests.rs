//! #3138 floor suite + #3312 gate tests, split out of `origin_floor.rs`
//! by the 500-line ratchet (same module, same helpers via `super::*`).

use super::*;

/// The period the isolation tests use: long enough that "not granted within
/// a 200ms probe" can only mean "paced", never "slow machine".
const LONG_PERIOD_MS: u64 = 60_000;

fn origin_of(url: &str) -> Origin {
    Origin::of(&Url::parse(url).expect("valid test URL")).expect("tuple origin")
}

/// #3138 / S8a: quota is per origin. One origin's spend must not pace
/// another's, and spelling one origin differently must not escape it.
#[tokio::test]
async fn issue_3138_two_origins_do_not_share_the_per_origin_quota() {
    let floor = PerOriginFloor::with_capacity(LONG_PERIOD_MS, 8);
    let cancel = CancellationToken::new();
    let ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE);

    // Spend origin A's single burst permit.
    floor
        .until_ready_or_cancel_observed(&origin_of("https://a.example.com/page"), &ctx, &cancel)
        .await
        .expect("the first call on a fresh origin is never paced");

    // A is spent: a second page on the SAME origin cannot be granted inside
    // the period. The other spelling must resolve to the same key.
    let same_origin = tokio::time::timeout(
        Duration::from_millis(200),
        floor.until_ready_or_cancel_observed(
            &origin_of("https://A.EXAMPLE.com:443/other"),
            &ctx,
            &cancel,
        ),
    )
    .await;
    assert!(
        same_origin.is_err(),
        "a spent origin must pace its next request, got {same_origin:?}"
    );

    // B spent nothing: it must NOT inherit A's spend.
    let other_origin = tokio::time::timeout(
        Duration::from_millis(200),
        floor.until_ready_or_cancel_observed(
            &origin_of("https://b.example.com/page"),
            &ctx,
            &cancel,
        ),
    )
    .await;
    assert!(
        matches!(other_origin, Ok(Ok(_))),
        "one origin's spend must not pace another origin, got {other_origin:?}"
    );
    assert_eq!(floor.tracked_origins(), 2, "one bucket per distinct origin");
}

/// #3138 / S8b: the keyed map is bounded by its own ceiling, numerically.
///
/// A crawl that discovers a huge number of origins inflates the map, and
/// residency time alone never shrinks it back (that is what `retain_recent`
/// bounds). The ceiling is therefore a hard one, asserted here as an exact
/// count of how many origins stay tracked.
#[tokio::test]
async fn issue_3138_the_keyed_map_stays_bounded_under_massive_discovery() {
    const CAPACITY: usize = 64;
    const DISCOVERED: usize = 10_000;

    let floor = PerOriginFloor::with_capacity(1, CAPACITY);
    let cancel = CancellationToken::new();
    let ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE);

    for n in 0..DISCOVERED {
        floor
            .until_ready_or_cancel_observed(
                &origin_of(&format!("https://host{n}.example.com/page")),
                &ctx,
                &cancel,
            )
            .await
            .expect("a fresh origin is never paced");
    }

    assert_eq!(
        floor.tracked_origins(),
        CAPACITY,
        "{DISCOVERED} discovered origins must not keep {DISCOVERED} buckets"
    );
    assert_eq!(
        floor.capacity(),
        CAPACITY,
        "the bound asserted above is the one the floor was built with"
    );
}

/// #3138 / S8c: a wait abandoned by shutdown consumes NO token.
///
/// If the cancelled wait had spent the permit it was queued for, the next
/// caller would pay a SECOND period. That next wait must therefore land on
/// the first refill (~1 period after the start), not on the one after it.
#[tokio::test]
async fn issue_3138_cancelling_the_origin_wait_consumes_no_token() {
    const PERIOD_MS: u64 = 500;

    let floor = PerOriginFloor::with_capacity(PERIOD_MS, 8);
    let origin = origin_of("https://a.example.com/page");
    let ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE);
    let never = CancellationToken::new();

    // Spend the origin's burst permit.
    floor
        .until_ready_or_cancel_observed(&origin, &ctx, &never)
        .await
        .expect("burst permit");

    let start = tokio::time::Instant::now();
    let cancel = CancellationToken::new();
    let waiter = {
        let floor = floor.clone();
        let origin = origin.clone();
        let cancel = cancel.clone();
        tokio::spawn(async move {
            let ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE);
            floor
                .until_ready_or_cancel_observed(&origin, &ctx, &cancel)
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    cancel.cancel();
    assert!(
        matches!(
            tokio::time::timeout(Duration::from_secs(1), waiter).await,
            Ok(Ok(Err(RateLimitCancelled)))
        ),
        "a wait cancelled before its permit must report the cancellation"
    );

    // The permit is still there for the first refill (~500ms from start).
    let next = tokio::time::timeout(
        Duration::from_secs(2),
        floor.until_ready_or_cancel_observed(&origin, &ctx, &never),
    )
    .await;
    assert!(
        matches!(next, Ok(Ok(_))),
        "the next caller must be granted, got {next:?}"
    );
    assert!(
        start.elapsed() < Duration::from_millis(900),
        "the cancelled wait leaked a token: the next grant took {:?}",
        start.elapsed()
    );
}

/// #3312 (S5): the gate's cap IS the constant the bound charges —
/// pinned by value and by measurement, so mutating either side alone
/// fails here (the #3293 battery's surviving mutation).
#[test]
fn the_gate_never_sleeps_past_the_shared_cap_the_bound_charges() {
    assert_eq!(
        SHARED_PER_HOST_WAIT,
        Duration::from_secs(10),
        "the charged term: the page ladder's own Retry-After ceiling"
    );
    let floor = PerOriginFloor::with_capacity(1, 8);
    let origin = origin_of("https://a.example.com/page");
    // One hour asked: the gate imposes exactly the cap, never more.
    let taught = floor.teach_rate_limited(&origin, Duration::from_secs(3600));
    assert_eq!(
        taught, SHARED_PER_HOST_WAIT,
        "a hostile ask is cut at the charged term"
    );
}

/// #3312: the taught wait is the honored ask plus a deterministic
/// jitter in [0, 1s) for (origin, teach sequence). The jitter VALUE is
/// a hasher output and stays unpinned (R3-002): the behaviour under
/// test is the range plus determinism, not one hasher's output.
#[test]
fn teach_adds_deterministic_jitter_within_the_documented_range() {
    let origin = origin_of("https://a.example.com/page");
    let taught =
        PerOriginFloor::with_capacity(1, 8).teach_rate_limited(&origin, Duration::from_millis(30));
    assert!(
        (Duration::from_millis(30)..Duration::from_millis(1030)).contains(&taught),
        "30 ms honored + jitter in [0, 1000 ms): {taught:?}"
    );
    let replayed =
        PerOriginFloor::with_capacity(1, 8).teach_rate_limited(&origin, Duration::from_millis(30));
    assert_eq!(taught, replayed, "same origin + teach tick, same jitter");
}

/// #3312: a taught origin waits; an untaught one is never paced by the
/// gate — delay only after the server asked.
#[tokio::test]
async fn a_taught_origin_waits_and_an_untaught_one_does_not() {
    let floor = PerOriginFloor::with_capacity(1, 8);
    let ctx = PacingContext::bare(ORIGIN_FLOOR_SCOPE);
    let cancel = CancellationToken::new();
    let taught_origin = origin_of("https://a.example.com/page");
    floor.teach_rate_limited(&taught_origin, Duration::from_millis(200));

    let waiting = tokio::time::timeout(
        Duration::from_millis(100),
        floor.until_ready_or_cancel_observed(&taught_origin, &ctx, &cancel),
    )
    .await;
    assert!(
        waiting.is_err(),
        "a taught origin must hold its workers: {waiting:?}"
    );

    let free_origin = origin_of("https://b.example.com/page");
    let free = tokio::time::timeout(
        Duration::from_millis(200),
        floor.until_ready_or_cancel_observed(&free_origin, &ctx, &cancel),
    )
    .await;
    assert!(
        matches!(free, Ok(Ok(_))),
        "an untaught origin is never paced by the gate: {free:?}"
    );

    let opened = tokio::time::timeout(
        Duration::from_secs(2),
        floor.until_ready_or_cancel_observed(&taught_origin, &ctx, &cancel),
    )
    .await;
    assert!(
        matches!(opened, Ok(Ok(_))),
        "the gate opens after the taught wait: {opened:?}"
    );
}
