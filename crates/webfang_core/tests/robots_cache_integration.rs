// Test policy (#1951): tokio::spawn in tests is deliberate harness
// concurrency — blanket exemption; production keeps per-site supervision.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

//! Robots.txt failure caching against a live HTTP wire (#794, re-keyed and
//! split by D4 #3137).
//!
//! `RobotsFetcher` fetches robots.txt at most once per ORIGIN per cell
//! generation, whatever the outcome: a definitive 4xx caches "no robots.txt"
//! (allowed, RFC 9309 §2.3.1.3); a 5xx / network failure caches an
//! `Unreachable` verdict that fails CLOSED (§2.3.1.4) behind a restartable
//! failure window. Every test asserts the request count on the wire
//! (wiremock's `received_requests`), which is the exact behavior the issue
//! measured (459 robots fetches for a 5-page crawl → 1).

use webfang_core::domain::crawler_port::RobotsDecision;
use webfang_core::infrastructure::crawler::robots_utils::RobotsFetcher;
use webfang_test_utils::EnvGuard;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// A fetcher whose internal wreq client talks to the wiremock origin
/// (`RobotsFetcher` derives the robots.txt URL from the page URL's origin).
/// Construction is offline — only the checks perform network I/O, entirely
/// against the mock server.
///
/// Arms BOTH SSRF hatches via [`EnvGuard::wiremock_robots`] (#1329, #1308
/// lesson): every check below addresses a wiremock loopback literal, which
/// the entry guard rejects at entry, and no robots test may arm a single
/// hatch by hand. The returned guard must stay alive for the whole test.
fn fetcher_for_server() -> (EnvGuard, RobotsFetcher) {
    let guard = EnvGuard::wiremock_robots();
    let fetcher =
        RobotsFetcher::with_default_profile(5).expect("robot fetcher construction is offline");
    (guard, fetcher)
}

/// Count `/robots.txt` requests on the wiremock server.
async fn count_robots_requests(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .expect("request recording is enabled")
        .iter()
        .filter(|r| r.url.path() == "/robots.txt")
        .count()
}

/// Mount a robots.txt mock answering `status` with `body`.
async fn mount_robots(server: &MockServer, status: u16, body: &str) {
    Mock::given(method("GET"))
        .and(path("/robots.txt"))
        .respond_with(ResponseTemplate::new(status).set_body_string(body))
        .mount(server)
        .await;
}

/// A 404 robots.txt must be fetched exactly once: the first `is_allowed`
/// probes and caches the fail-open decision; every later call is served from
/// the cache. This is the 459-fetch-to-1 contract that motivated #794.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn negative_result_cached_after_first_missing_robots() {
    let server = MockServer::start().await;
    // No mock for /robots.txt → wiremock falls back to 404 by default, which
    // is exactly the "site without robots.txt" shape of the issue.
    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    for page in 0..50 {
        assert!(
            fetcher
                .is_allowed(&format!("{base}/page/{page}"), &domain)
                .await
                .allows(),
            "missing robots.txt must fail open as allowed"
        );
    }

    let robots_fetches = count_robots_requests(&server).await;
    assert_eq!(
        robots_fetches, 1,
        "a 404 robots.txt must be fetched exactly once and cached (fail-open remembered) — \
         got {robots_fetches} fetches on the wire; any count above 1 reproduces the \
         459-fetch regression"
    );
}

/// A successful robots.txt is fetched once, cached as `Rules`, and enforced
/// on every subsequent check (behavior identical to before #794).
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn successful_rules_cached_and_enforced_once() {
    let server = MockServer::start().await;
    mount_robots(&server, 200, "User-agent: *\nDisallow: /private/\n").await;

    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    for page in 0..10 {
        assert!(
            fetcher
                .is_allowed(&format!("{base}/public/{page}"), &domain)
                .await
                .allows(),
            "public URLs must stay allowed"
        );
        assert!(
            !fetcher
                .is_allowed(&format!("{base}/private/{page}"), &domain)
                .await
                .allows(),
            "disallowed URLs must stay denied across repeated checks"
        );
    }

    assert_eq!(
        count_robots_requests(&server).await,
        1,
        "a successful robots.txt must be fetched exactly once and cached"
    );
}

/// Single-flight contract (REQ-ROBOTS-NEG-CACHE-05): N concurrent first-fetches
/// for the same domain share ONE robots.txt probe. The per-domain `OnceCell`
/// guarantees exactly-once initialization; every call must return the same
/// fail-open result.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn concurrent_first_fetches_are_bounded() {
    let server = MockServer::start().await;
    // Delayed 404 so concurrent calls overlap in the uncached window.
    Mock::given(method("GET"))
        .and(path("/robots.txt"))
        .respond_with(
            ResponseTemplate::new(404)
                .set_body_string("not found")
                .set_delay(std::time::Duration::from_millis(100)),
        )
        .mount(&server)
        .await;

    let (_guard, fetcher) = fetcher_for_server();
    let fetcher = std::sync::Arc::new(fetcher);
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    const N: usize = 8;
    let mut handles = Vec::with_capacity(N);
    for task in 0..N {
        let fetcher = std::sync::Arc::clone(&fetcher);
        let url = format!("{base}/page/{task}");
        let domain = domain.clone();
        handles.push(tokio::spawn(async move {
            fetcher.is_allowed(&url, &domain).await.allows()
        }));
    }

    let mut allowed = Vec::with_capacity(N);
    for handle in handles {
        allowed.push(handle.await.expect("is_allowed task panicked"));
    }

    assert!(
        allowed.iter().all(|&a| a),
        "every concurrent call must fail open as allowed"
    );

    let robots_fetches = count_robots_requests(&server).await;
    assert_eq!(
        robots_fetches, 1,
        "N concurrent first-fetches for one domain must share exactly one robots.txt probe \
         (OnceCell single-flight), got {robots_fetches}"
    );
}

/// A successful fetch fills the cache as `Rules`; a site that starts failing
/// afterwards must NOT cause a re-fetch nor downgrade the cached decision —
/// the cached rules keep being enforced and the wire count stays at 1.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn cached_rules_are_not_downgraded_by_later_failures() {
    let server = MockServer::start().await;
    mount_robots(&server, 200, "User-agent: *\nDisallow: /private/\n").await;

    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    assert!(
        fetcher
            .is_allowed(&format!("{base}/public/a"), &domain)
            .await
            .allows(),
        "public URL must be allowed by the fetched rules"
    );
    assert!(
        !fetcher
            .is_allowed(&format!("{base}/private/a"), &domain)
            .await
            .allows(),
        "private URL must be denied by the fetched rules"
    );
    assert_eq!(count_robots_requests(&server).await, 1);

    // The site now errors. A later-mounted wiremock mock takes precedence for
    // the same path, so any subsequent robots.txt probe would get a 500 — if
    // a probe happens at all (the request count proves it does not).
    mount_robots(&server, 500, "broken").await;

    assert!(
        fetcher
            .is_allowed(&format!("{base}/public/b"), &domain)
            .await
            .allows(),
        "cached rules must keep allowing public URLs after the site starts failing"
    );
    assert!(
        !fetcher
            .is_allowed(&format!("{base}/private/b"), &domain)
            .await
            .allows(),
        "cached rules must keep denying private URLs after the site starts failing"
    );
    assert_eq!(
        count_robots_requests(&server).await,
        1,
        "an already-cached domain must trigger no further robots.txt fetch, \
         even after the site starts returning errors"
    );
}

// ============================================================================
// D4 (issue #3137, slice T11): robots.txt UNREACHABLE fails closed.
//
// RFC 9309 §2.3.1.4: a 5xx / network failure makes robots.txt *unreachable*
// and the crawler MUST complete-disallow. The three tests below reproduce the
// fail-open defects this slice replaces; each fails on the current tree for
// the reason its name states, and turns green when the typed
// `RobotsDecision::Unreachable` verdict, the truncating prefix read and the
// origin-keyed cache land.
// ============================================================================

/// RED (D4): a 503 robots.txt must fail CLOSED, not open. Today every
/// non-2xx status lands in `RobotsCacheEntry::AllowAll`, so the URL is
/// allowed in silence — a direct RFC 9309 §2.3.1.4 violation.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn issue_3137_unreachable_robots_fails_closed_not_open() {
    let server = MockServer::start().await;
    mount_robots(&server, 503, "Service Unavailable").await;

    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    let decision = fetcher.is_allowed(&format!("{base}/page"), &domain).await;
    assert!(
        !decision.allows(),
        "a 503 robots.txt is UNREACHABLE (RFC 9309 §2.3.1.4) and must fail closed, \
         got: {decision:?}"
    );
    // The unreachable verdict is still a cached state: the origin is probed
    // through ONE ladder (three attempts, two backoffs) while the failure
    // window is fresh, and the verdict is then remembered — the TTL restart
    // is a separate, clock-driven test.
    assert_eq!(
        count_robots_requests(&server).await,
        3,
        "one unreachable probe = one bounded ladder (3 attempts), then the \
         verdict is cached — not one request per check"
    );
}

/// RED (D4): an oversized robots.txt must TRUNCATE to the cap and parse the
/// prefix (RFC 9309 §2.5: parse at least 500 KiB; Google ignores content
/// past the limit). Today the read aborts with `BodyTooLarge`, the error is
/// mapped to fail-open, and the `Disallow` rules inside the first 1 MiB —
/// which the RFC obliges us to honor — are lost for the whole crawl.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn issue_3137_oversized_robots_prefix_rules_still_apply() {
    let server = MockServer::start().await;
    // Real rules in the first bytes, filler to push the body past the cap.
    let oversized = format!(
        "User-agent: *\nDisallow: /private/\n{}",
        "a".repeat(2 * 1024 * 1024)
    );
    mount_robots(&server, 200, &oversized).await;
    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    assert!(
        !fetcher
            .is_allowed(&format!("{base}/private/x"), &domain)
            .await
            .allows(),
        "a Disallow inside the parsed prefix must be enforced even when the \
         body exceeds the 1 MiB cap"
    );
    assert!(
        fetcher
            .is_allowed(&format!("{base}/public/x"), &domain)
            .await
            .allows(),
        "paths outside the prefix rules stay allowed"
    );
    assert_eq!(
        count_robots_requests(&server).await,
        1,
        "a truncated-but-parsed robots.txt is a successful fetch, cached as rules"
    );
}

/// RED (D4): the cache key must be the ORIGIN (scheme + host + port), not the
/// bare host the production caller passes (`scraper_service::enforce_robots_policy`
/// hands `url.host_str()` down). Today two ports of the same host share one
/// cache cell: the first origin's failure poisons the second — here a 503 on
/// server A silences server B's real `Disallow` rules.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn issue_3137_different_ports_do_not_share_the_robots_cache() {
    let server_a = MockServer::start().await;
    let server_b = MockServer::start().await;
    mount_robots(&server_a, 503, "Service Unavailable").await;
    mount_robots(&server_b, 200, "User-agent: *\nDisallow: /private/\n").await;

    let (_guard, fetcher) = fetcher_for_server();
    // The bare host is what `url.host_str()` yields in production: both
    // servers collapse onto ONE cache key today.
    let bare_host = "127.0.0.1";

    // Prime the shared key with server A's unreachable robots.
    let _ = fetcher
        .is_allowed(&format!("{}/page", server_a.uri()), bare_host)
        .await;

    // Server B's robots must be its OWN cache cell, keyed by its origin.
    assert!(
        !fetcher
            .is_allowed(&format!("{}/private/x", server_b.uri()), bare_host)
            .await
            .allows(),
        "server B's Disallow must be enforced: its origin differs from server A's, \
         so A's unreachable robots must not silence B"
    );
    assert_eq!(
        count_robots_requests(&server_b).await,
        1,
        "server B's robots.txt must actually be fetched — a zero count means the \
         bare-host cache key served A's failure for B's origin"
    );
}

/// SHAPE (b), D4 (#3137): a 200 with an EMPTY body is a DEFINITIVE answer —
/// "no rules" means allow — and must never be swept into the fail-closed
/// `Unreachable` verdict. The body read now splits three ways: truncation
/// parses the prefix, a read ERROR is transient, and an empty read is neither
/// — it is a successfully fetched, empty ruleset. Pinned so the failure split
/// cannot swallow the empty case into fail-closed and break every origin that
/// serves a zero-byte robots.txt.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn issue_3137_empty_robots_body_is_permissive_not_unreachable() {
    let server = MockServer::start().await;
    mount_robots(&server, 200, "").await;

    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    let decision = fetcher.is_allowed(&format!("{base}/page"), &domain).await;
    assert!(
        decision.allows(),
        "an empty 200 robots.txt carries no rules, so it must ALLOW — a denial \
         here means the empty body was classified as transient and failed closed, \
         got: {decision:?}"
    );

    // Empty rules are a successful fetch, so they are cached like real rules.
    for page in 0..5 {
        assert!(
            fetcher
                .is_allowed(&format!("{base}/page/{page}"), &domain)
                .await
                .allows(),
            "every URL stays allowed under an empty ruleset"
        );
    }

    assert_eq!(
        count_robots_requests(&server).await,
        1,
        "an empty 200 is a SUCCESSFUL fetch cached as empty rules — a count above \
         1 means the empty body was retried as a transient failure"
    );
}

/// RED (D4): on the scrape path, an unreachable robots.txt must surface as an
/// ERROR (its own cause, transient class), never as a silent allow. Today
/// `enforce_robots_policy` sees `Allowed` and returns `Ok(())`.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn issue_3137_enforce_robots_policy_errors_on_unreachable_robots() {
    use url::Url;
    use webfang_core::application::scraper_service::enforce_robots_policy;

    let server = MockServer::start().await;
    mount_robots(&server, 503, "Service Unavailable").await;

    let (_guard, fetcher) = fetcher_for_server();
    let page: Url = format!("{}/page", server.uri()).parse().expect("valid url");

    let result = enforce_robots_policy(&page, Some(&fetcher), false).await;
    let err = result.expect_err(
        "an unreachable robots.txt must stop the scrape with a typed error — got Ok(()) (silent fail-open)",
    );
    assert!(
        matches!(
            err,
            webfang_core::error::ScraperError::RobotsUnreachable { ref origin, retry_in_secs }
                if origin.starts_with("http://127.0.0.1:")
                    && retry_in_secs > 0
                    && retry_in_secs <= 300
        ),
        "the error must be the typed RobotsUnreachable naming the origin with the \
         failure window (up to the 5-minute TTL), got: {err}"
    );
}

/// D4: an `Unreachable` cell restarts after the failure window (5 minutes):
/// the next check after TTL expiry RE-PROBES the origin instead of serving a
/// stale verdict forever. The clock is injected, so the restart is
/// deterministic instead of wall-clock-flaky.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn issue_3137_unreachable_cell_restarts_after_the_failure_window() {
    use std::time::Duration;
    use webfang_core::domain::clock::MockClock;

    let server = MockServer::start().await;
    mount_robots(&server, 503, "Service Unavailable").await;

    // Arms BOTH SSRF hatches for the wiremock loopback literal (see
    // `fetcher_for_server`); the guard must stay alive for the whole test.
    let _guard = webfang_test_utils::EnvGuard::wiremock_robots();
    let clock = MockClock::new(std::time::Instant::now());
    let fetcher = RobotsFetcher::with_default_profile(5)
        .expect("construction is offline")
        .with_clock(clock.handle());
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());
    let before = count_robots_requests(&server).await;

    let first = fetcher.is_allowed(&format!("{base}/page"), &domain).await;
    assert!(
        matches!(first, RobotsDecision::Unreachable { .. }),
        "first probe on a 503 origin must be Unreachable, got {first:?}"
    );
    let first_ladder = count_robots_requests(&server).await - before;

    // Still inside the window: the verdict is served from the cell — no new
    // probes on the wire — and carries the EXACT remaining window.
    clock.advance(Duration::from_secs(60));
    let second = fetcher.is_allowed(&format!("{base}/page"), &domain).await;
    assert!(
        matches!(second, RobotsDecision::Unreachable { retry_in } if retry_in == Duration::from_secs(240)),
        "inside the window the verdict must carry the exact remaining time, got {second:?}"
    );
    assert_eq!(
        count_robots_requests(&server).await - before,
        first_ladder,
        "no new probe may happen while the failure window is open"
    );

    // Window elapsed: the cell restarts and the origin is re-probed (a fresh
    // ladder). The origin never recovered in this test, so the verdict is
    // `Unreachable` again — but freshly measured, not stale.
    clock.advance(Duration::from_secs(300));
    let third = fetcher.is_allowed(&format!("{base}/page"), &domain).await;
    assert!(
        matches!(third, RobotsDecision::Unreachable { retry_in } if retry_in == Duration::from_secs(300)),
        "after the window the origin is re-probed and the window resets, got {third:?}"
    );
    assert_eq!(
        count_robots_requests(&server).await - before,
        first_ladder * 2,
        "the restart is a fresh probe cycle, not a served cache hit"
    );
}

/// D4: a 429 on the robots.txt probe is TRANSIENT (never "no robots.txt"):
/// it goes through the ladder and ends as `Unreachable`, never as the
/// allowed `NoRobots` verdict a bare 4xx earns.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn issue_3137_robots_429_is_transient_and_never_no_robots() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/robots.txt"))
        .respond_with(ResponseTemplate::new(429).set_body_string("slow down"))
        .mount(&server)
        .await;

    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    let verdict = fetcher.is_allowed(&format!("{base}/page"), &domain).await;
    assert!(
        matches!(verdict, RobotsDecision::Unreachable { .. }),
        "a 429 robots.txt is transient and must fail closed as Unreachable, got {verdict:?}"
    );
    assert_eq!(
        count_robots_requests(&server).await,
        3,
        "a 429 runs the bounded ladder before the verdict is cached"
    );
}
