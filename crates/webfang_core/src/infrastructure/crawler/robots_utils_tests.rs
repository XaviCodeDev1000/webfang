use super::*;

#[test]
fn test_parse_crawl_delay_basic() {
    let robots_body = "\
User-agent: *
Crawl-delay: 5
Disallow: /tmp/";

    assert_eq!(parse_crawl_delay(robots_body), Some(5.0));
}

#[test]
fn test_parse_crawl_delay_none() {
    let no_delay = "User-agent: *\nDisallow: /";
    assert_eq!(parse_crawl_delay(no_delay), None);
}

#[test]
fn test_parse_crawl_delay_fractional() {
    let fractional = "User-agent: *\nCrawl-delay: 0.5\n";
    assert_eq!(parse_crawl_delay(fractional), Some(0.5));
}

#[test]
fn test_parse_crawl_delay_case_insensitive() {
    let robots_body = "user-agent: *\nCrawl-Delay: 10\n";
    assert_eq!(parse_crawl_delay(robots_body), Some(10.0));

    let robots_body_upper = "User-Agent: *\nCRAWL-DELAY: 3\n";
    assert_eq!(parse_crawl_delay(robots_body_upper), Some(3.0));
}

/// #3138 / S8c: ONLY the `*` group's `Crawl-delay` applies to webfang.
///
/// The parser used to return the first numeric value anywhere in the file, so a
/// directive declared for `Bingbot` — a foreign crawler's politeness budget —
/// was applied to us. Google, the largest publisher of robots.txt, does not
/// support the directive at all, which is why honoring it is opt-in and why the
/// value must at least be OURS.
#[test]
fn issue_3138_a_foreign_groups_crawl_delay_is_not_applied() {
    let foreign_group_first = "\
User-agent: Bingbot
Crawl-delay: 30
Disallow: /

User-agent: *
Crawl-delay: 4
Disallow: /private
";
    assert_eq!(
        parse_crawl_delay(foreign_group_first),
        Some(4.0),
        "the `*` group's own directive is the one that applies"
    );

    let foreign_group_only = "\
User-agent: GPTBot
Crawl-delay: 20
Disallow: /
";
    assert_eq!(
        parse_crawl_delay(foreign_group_only),
        None,
        "a foreign group's directive must never be applied to webfang"
    );
}

/// #3138 / S8c: consecutive `User-agent` lines extend ONE group's agent list,
/// so `*` listed among them inherits that group's directive.
#[test]
fn issue_3138_the_crawl_delay_of_a_multi_agent_group_is_applied() {
    let body = "User-agent: FooBot\nUser-agent: *\nCrawl-delay: 2\n";
    assert_eq!(parse_crawl_delay(body), Some(2.0));
}

/// #3138: a `Crawl-delay` written before ANY `User-agent` header belongs to no
/// named group, i.e. the default (wildcard) group, so it applies to webfang.
/// Only a foreign group's directive is somebody else's budget.
#[test]
fn issue_3138_a_crawl_delay_outside_any_group_is_the_default_groups() {
    assert_eq!(parse_crawl_delay("Crawl-delay: 0\n"), Some(0.0));
    assert_eq!(parse_crawl_delay("Crawl-delay: 3"), Some(3.0));

    // A foreign group declared BEFORE it must still be the one that owns the
    // directive: the default group ends at the first `User-agent` header.
    assert_eq!(
        parse_crawl_delay("User-agent: Bingbot\nCrawl-delay: 30\n"),
        None
    );
}

#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[test]
fn test_fetcher_new_builds_client_for_profiles() {
    let fetcher = RobotsFetcher::new(Profile::Chrome145, 30).expect("client should build");
    // A freshly built fetcher has no cached rules for any domain.
    assert_eq!(fetcher.get_crawl_delay("example.com"), None);

    // The constructor honors the caller's profile selection.
    assert!(RobotsFetcher::new(Profile::Firefox135, 5).is_ok());
}

/// SSRF choke-point wiring proof (#1060): the client `RobotsFetcher::new`
/// actually builds must carry the guard. `localhost` resolves to loopback
/// through getaddrinfo with no network dependency, so a connect attempt must
/// be rejected by the validating resolver the `SsrfGuard` port installs —
/// proving the site consumes the port instead of hand-wiring (or dropping)
/// the layers.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn fetcher_client_enforces_ssrf_guard_from_the_port() {
    // Env hermeticity (#926): `ValidatingResolver::new()` captures the escape
    // hatch at client-build time, so this mutation must be serialized against
    // siblings that set it. `cargo test` (and the Coverage job's `cargo
    // llvm-cov` run) shares one process env across threads; only nextest
    // isolates. `EnvGuard` holds the shared lock and restores on drop.
    let _env = webfang_test_utils::EnvGuard::clean(&[
        crate::domain::ssrf_guard::DISABLE_VALIDATING_RESOLVER_ENV,
    ]);
    let fetcher = RobotsFetcher::new(Profile::Chrome145, 30).expect("client should build");

    let err = fetcher
        .client
        .get("http://localhost:9/")
        .send()
        .await
        .expect_err("hostname resolving to loopback must fail at connect");
    assert!(
        format!("{err:?}").contains("ForbiddenResolutionError"),
        "failure must come from the SSRF resolver, not the network: {err:?}"
    );
}

/// Seed a cached `Rules` decision for the ORIGIN of `url`, bypassing the
/// fetch. The inserted key must be the same `origin_key(url, domain)` an
/// `is_allowed(url, domain)` call computes (D4 origin keying).
fn seed_rules(
    fetcher: &RobotsFetcher,
    url: &str,
    domain: &str,
    content: &str,
    crawl_delay: Option<f64>,
) {
    fetcher.cache.insert(
        origin_key(url, domain),
        init_cache_cell(RobotsCacheEntry::Rules(Arc::new(RobotsRules {
            content: content.to_string(),
            crawl_delay_secs: crawl_delay,
        }))),
    );
}

#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn test_robots_cache_hit() {
    let fetcher = RobotsFetcher::new(Profile::Chrome145, 30).expect("client should build");
    seed_rules(
        &fetcher,
        "https://example.com/public",
        "example.com",
        "User-agent: *\nDisallow: /private/\n",
        Some(2.0),
    );

    // Should allow public URL
    assert!(fetcher
        .is_allowed("https://example.com/public", "example.com")
        .await
        .allows());
    // Should disallow private URL
    assert!(!fetcher
        .is_allowed("https://example.com/private/secret", "example.com")
        .await
        .allows());
}

#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[test]
fn test_get_crawl_delay_returns_cached_value() {
    let fetcher = RobotsFetcher::new(Profile::Chrome145, 30).expect("client should build");
    seed_rules(
        &fetcher,
        "https://slow-site.com/",
        "slow-site.com",
        "",
        Some(7.5),
    );

    let origin = origin_key("https://slow-site.com/", "slow-site.com");
    assert_eq!(fetcher.get_crawl_delay(&origin), Some(7.5));
    assert_eq!(
        fetcher.get_crawl_delay(&origin_key("https://unknown.com/", "unknown.com")),
        None
    );
}

#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[test]
fn test_get_crawl_delay_is_none_for_negative_entry() {
    let fetcher = RobotsFetcher::new(Profile::Chrome145, 30).expect("client should build");
    let origin = origin_key("https://no-robots.com/", "no-robots.com");
    fetcher
        .cache
        .insert(origin.clone(), init_cache_cell(RobotsCacheEntry::NoRobots));

    assert_eq!(fetcher.get_crawl_delay(&origin), None);
}

#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn issue_3137_cached_no_robots_entry_allows_without_fetch() {
    // A cached definitive-4xx entry must be served from the cache — the URL
    // used points at a host with no routes, so any fetch attempt would fail
    // (and be observable via timing); correctness here is enforced by the
    // entry being served synchronously from the map.
    let fetcher = RobotsFetcher::new(Profile::Chrome145, 1).expect("client should build");
    let origin = origin_key("http://dead.example/anything", "dead.example");
    fetcher
        .cache
        .insert(origin, init_cache_cell(RobotsCacheEntry::NoRobots));

    assert!(fetcher
        .is_allowed("http://dead.example/anything", "dead.example")
        .await
        .allows());
}

#[test]
fn test_robots_txt_empty_disallow_all() {
    let robots_body = "User-agent: *\nDisallow: /\n";
    let mut matcher = DefaultMatcher::default();
    assert!(
        !matcher.one_agent_allowed_by_robots(robots_body, "*", "https://example.com/anything"),
        "Disallow: / should block everything"
    );
}

#[test]
fn test_robots_txt_empty_permissive() {
    let robots_body = "User-agent: *\n";
    let mut matcher = DefaultMatcher::default();
    assert!(
        matcher.one_agent_allowed_by_robots(robots_body, "*", "https://example.com/anything"),
        "Empty robots.txt (no Disallow) should allow everything"
    );
}
