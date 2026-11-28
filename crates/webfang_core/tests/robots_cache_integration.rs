// Test policy (#1951): tokio::spawn in tests is deliberate harness
// concurrency — blanket exemption; production keeps per-site supervision.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

//! Robots.txt failure caching against a live HTTP wire (#794).
//!
//! `RobotsFetcher` must fetch robots.txt at most once per domain even when the
//! fetch fails: a 404 / non-2xx / network error stores a cached fail-open
//! decision, so later `is_allowed` calls for the same domain never re-fetch.
//! Every test asserts the request count on the wire (wiremock's
//! `received_requests`), which is the exact behavior the issue measured
//! (459 robots fetches for a 5-page crawl → 1).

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

/// A non-404 non-2xx response (503) follows the same negative-caching path.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn non_success_status_is_cached_as_allow_all() {
    let server = MockServer::start().await;
    mount_robots(&server, 503, "Service Unavailable").await;

    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    for page in 0..10 {
        assert!(
            fetcher
                .is_allowed(&format!("{base}/page/{page}"), &domain)
                .await
                .allows(),
            "a 503 robots.txt must fail open as allowed"
        );
    }

    assert_eq!(
        count_robots_requests(&server).await,
        1,
        "a non-2xx robots.txt must be fetched exactly once and cached"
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

/// A robots.txt body larger than the 1 MiB robots cap must not balloon memory:
/// the read aborts and the domain is cached as fail-open (AllowAll), matching
/// the #794 structured-failure contract. Closes audit finding F-R3-5.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn oversized_robots_body_fails_open_without_reading_unbounded() {
    let server = MockServer::start().await;
    // 2 MiB body: twice the ROBOTS_MAX_BODY_BYTES cap (1 MiB).
    let oversized = "a".repeat(2 * 1024 * 1024);
    mount_robots(&server, 200, &oversized).await;
    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    // Fail-open: an unreadable robots.txt must not block the site.
    assert!(
        fetcher
            .is_allowed(&format!("{base}/page"), &domain)
            .await
            .allows(),
        "oversized robots.txt must fail open as allowed"
    );
    // The failure is cached: exactly one fetch for the domain (#794).
    assert_eq!(count_robots_requests(&server).await, 1);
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
async fn unreachable_robots_fails_closed_not_open() {
    let server = MockServer::start().await;
    mount_robots(&server, 503, "Service Unavailable").await;

    let (_guard, fetcher) = fetcher_for_server();
    let base = server.uri();
    let domain = format!("127.0.0.1:{}", server.address().port());

    let decision = fetcher
        .is_allowed(&format!("{base}/page"), &domain)
        .await;
    assert!(
        !decision.allows(),
        "a 503 robots.txt is UNREACHABLE (RFC 9309 §2.3.1.4) and must fail closed, \
         got: {decision:?}"
    );
    // The unreachable verdict is still a cached state: the origin is probed
    // exactly once while the failure window is fresh (the TTL restart is a
    // separate, clock-driven test).
    assert_eq!(
        count_robots_requests(&server).await,
        1,
        "an unreachable robots.txt must be probed once and remembered, not re-fetched per check"
    );
}

/// RED (D4): an oversized robots.txt must TRUNCATE to the cap and parse the
/// prefix (RFC 9309 §2.5: parse at least 500 KiB; Google ignores content
/// past the limit). Today the read aborts with `BodyTooLarge`, the error is
/// mapped to fail-open, and the `Disallow` rules inside the first 1 MiB —
/// which the RFC obliges us to honor — are lost for the whole crawl.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn oversized_robots_prefix_rules_still_apply() {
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
async fn different_ports_do_not_share_the_robots_cache() {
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

/// RED (D4): on the scrape path, an unreachable robots.txt must surface as an
/// ERROR (its own cause, transient class), never as a silent allow. Today
/// `enforce_robots_policy` sees `Allowed` and returns `Ok(())`.
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
async fn enforce_robots_policy_errors_on_unreachable_robots() {
    use webfang_core::application::scraper_service::enforce_robots_policy;
    use url::Url;

    let server = MockServer::start().await;
    mount_robots(&server, 503, "Service Unavailable").await;

    let (_guard, fetcher) = fetcher_for_server();
    let page: Url = format!("{}/page", server.uri()).parse().expect("valid url");

    let result = enforce_robots_policy(&page, Some(&fetcher), false).await;
    assert!(
        result.is_err(),
        "an unreachable robots.txt must stop the scrape with a typed error — \
         got Ok(()) (silent fail-open)"
    );
}
