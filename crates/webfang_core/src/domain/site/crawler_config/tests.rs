use super::*;
use crate::domain::ValidUrl;

/// Test helper: non-zero literal (the production API is typed on
/// `NonZeroUsize`, so a raw `0` cannot even be named at the call site).
fn nz(n: usize) -> NonZeroUsize {
    NonZeroUsize::new(n).expect("test literal is non-zero")
}

#[test]
fn test_crawler_config_builder() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .max_depth(5)
        .max_pages(500)
        .concurrency(nz(5))
        .delay_ms(1000)
        .include_pattern("*.example.com/*".to_string())
        .exclude_pattern("*/admin/*".to_string())
        .build();

    assert_eq!(config.max_depth, 5);
    assert_eq!(config.max_pages, 500);
    assert_eq!(config.concurrency.get(), 5);
    assert_eq!(config.delay_ms, 1000);
    assert_eq!(config.include_patterns.len(), 1);
    assert_eq!(config.exclude_patterns.len(), 1);
}

// -- Default values for all fields --

#[test]
fn test_all_defaults() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::new(seed);

    assert_eq!(config.max_depth, 3);
    assert_eq!(config.max_pages, 100);
    assert_eq!(config.concurrency.get(), 3);
    assert_eq!(config.delay_ms, 500);
    assert_eq!(
        config.user_agent,
        "webfang/2.0.0 (High-Performance Extraction)"
    );
    assert_eq!(config.timeout_secs, 30);
    assert_eq!(config.sitemap_config(), &SitemapConfig::Disabled);
    assert!(!config.ignore_robots);
    assert_eq!(config.tls_emulation, Profile::Chrome145);
    assert!(config.include_patterns.is_empty());
    assert!(config.exclude_patterns.is_empty());
    // #2313/#2338 defaults: alert at 5 min, give up at 30 min.
    assert_eq!(config.pause_alert_after_secs, 300);
    assert_eq!(config.pause_give_up_after_secs, 1800);
    // #3138 T2: honoring `Crawl-delay` is never a silent default.
    assert!(!config.honor_crawl_delay);
}

/// #3138 / S7: the opt-in is a plain config field, so every path carrying a
/// [`CrawlerConfig`] reads the SAME value — engine, discovery, MCP and batch
/// (whose per-URL config is rebuilt from the run's base config).
#[test]
fn honor_crawl_delay_is_opt_in_only() {
    let seed = Url::parse("https://example.com").unwrap();
    let off = CrawlerConfig::builder(seed.clone()).build();
    let on = CrawlerConfig::builder(seed).honor_crawl_delay(true).build();
    assert!(!off.honor_crawl_delay);
    assert!(on.honor_crawl_delay);
}

// -- pause watchdog thresholds (#2313 / #2338) --

#[test]
fn pause_watchdog_thresholds_are_configurable() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .pause_alert_after_secs(30)
        .pause_give_up_after_secs(3600)
        .build();

    assert_eq!(config.pause_alert_after_secs, 30);
    assert_eq!(config.pause_give_up_after_secs, 3600);
}

#[test]
fn pause_give_up_never_builds_below_the_alert_threshold() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .pause_alert_after_secs(60)
        .pause_give_up_after_secs(10)
        .build();

    assert_eq!(
        config.pause_give_up_after_secs, 60,
        "a give-up earlier than the alert would silence the alert forever"
    );
}

// -- matches_include tests --

#[test]
fn matches_include_empty_patterns_returns_true() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::new(seed);
    assert!(config.matches_include("https://example.com/anything"));
}

#[test]
fn matches_include_host_pattern() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .include_pattern("example.com".to_string())
        .build();

    assert!(config.matches_include("https://example.com/page"));
    assert!(!config.matches_include("https://other.com/page"));
}

#[test]
fn matches_include_path_pattern() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .include_pattern("/blog/*".to_string())
        .build();

    assert!(config.matches_include("https://example.com/blog/post"));
    assert!(!config.matches_include("https://example.com/about"));
}

#[test]
fn matches_include_subdomain_wildcard() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .include_pattern("*.example.com/*".to_string())
        .build();

    assert!(config.matches_include("https://blog.example.com/post"));
    assert!(!config.matches_include("https://evil.com/page"));
}

#[test]
fn matches_include_multiple_patterns() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .include_pattern("/blog/*".to_string())
        .include_pattern("/docs/*".to_string())
        .build();

    assert!(config.matches_include("https://example.com/blog/post"));
    assert!(config.matches_include("https://example.com/docs/guide"));
    assert!(!config.matches_include("https://example.com/about"));
}

// -- matches_exclude tests --

#[test]
fn matches_exclude_empty_patterns_returns_false() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::new(seed);
    assert!(!config.matches_exclude("https://example.com/anything"));
}

#[test]
fn matches_exclude_path_pattern() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .exclude_pattern("/admin/*".to_string())
        .build();

    assert!(config.matches_exclude("https://example.com/admin/settings"));
    assert!(!config.matches_exclude("https://example.com/blog/post"));
}

#[test]
fn matches_exclude_host_pattern() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .exclude_pattern("cdn.example.com".to_string())
        .build();

    assert!(config.matches_exclude("https://cdn.example.com/static.js"));
    assert!(!config.matches_exclude("https://example.com/page"));
}

#[test]
fn matches_exclude_multiple_patterns() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .exclude_pattern("/admin/*".to_string())
        .exclude_pattern("/api/*".to_string())
        .build();

    assert!(config.matches_exclude("https://example.com/admin/users"));
    assert!(config.matches_exclude("https://example.com/api/v1/data"));
    assert!(!config.matches_exclude("https://example.com/blog/post"));
}

// -- Builder with all options --

#[test]
fn builder_all_options() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed.clone())
        .max_depth(10)
        .max_pages(1000)
        .concurrency(nz(8))
        .delay_ms(200)
        .user_agent("custom-bot/1.0".to_string())
        .timeout_secs(60)
        .sitemap(
            SitemapConfig::resolve(true, Some("https://example.com/sitemap.xml"))
                .expect("test URL resolves"),
        )
        .ignore_robots(true)
        .tls_emulation(Profile::Chrome131)
        .include_pattern("/blog/*".to_string())
        .exclude_pattern("/admin/*".to_string())
        .build();

    assert_eq!(config.seed_url, seed);
    assert_eq!(config.max_depth, 10);
    assert_eq!(config.max_pages, 1000);
    assert_eq!(config.concurrency.get(), 8);
    assert_eq!(config.delay_ms, 200);
    assert_eq!(config.user_agent, "custom-bot/1.0");
    assert_eq!(config.timeout_secs, 60);
    match config.sitemap_config() {
        SitemapConfig::Enabled { url } => assert_eq!(
            url.as_ref().map(ValidUrl::as_str),
            Some("https://example.com/sitemap.xml")
        ),
        SitemapConfig::Disabled => panic!("explicit mode must enable"),
    }
    assert!(config.ignore_robots);
    assert_eq!(config.tls_emulation, Profile::Chrome131);
    assert_eq!(config.include_patterns.len(), 1);
    assert_eq!(config.exclude_patterns.len(), 1);
}

#[test]
fn builder_tls_emulation_defaults_to_chrome145_and_is_settable() {
    let seed = Url::parse("https://example.com").unwrap();

    let default_config = CrawlerConfig::builder(seed.clone()).build();
    assert_eq!(default_config.tls_emulation, Profile::Chrome145);

    let custom_config = CrawlerConfig::builder(seed)
        .tls_emulation(Profile::Firefox135)
        .build();
    assert_eq!(custom_config.tls_emulation, Profile::Firefox135);
}

#[test]
fn builder_include_patterns_bulk() {
    let seed = Url::parse("https://example.com").unwrap();
    let patterns = vec![
        "/blog/*".to_string(),
        "/docs/*".to_string(),
        "/guides/*".to_string(),
    ];
    let config = CrawlerConfig::builder(seed)
        .include_patterns(patterns)
        .build();

    assert_eq!(config.include_patterns.len(), 3);
}

#[test]
fn builder_exclude_patterns_bulk() {
    let seed = Url::parse("https://example.com").unwrap();
    let patterns = vec!["/admin/*".to_string(), "/internal/*".to_string()];
    let config = CrawlerConfig::builder(seed)
        .exclude_patterns(patterns)
        .build();

    assert_eq!(config.exclude_patterns.len(), 2);
}

// -- CrawlerConfig Debug --

#[test]
fn config_debug_output() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::new(seed);
    let dbg = format!("{config:?}");
    assert!(dbg.contains("CrawlerConfig"));
    assert!(dbg.contains("example.com"));
}

// -- CrawlerConfig Clone --

#[test]
fn config_clone_produces_equal_copy() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed)
        .max_depth(7)
        .max_pages(200)
        .build();
    let cloned = config.clone();

    assert_eq!(config.max_depth, cloned.max_depth);
    assert_eq!(config.max_pages, cloned.max_pages);
    assert_eq!(config.seed_url, cloned.seed_url);
}

#[test]
fn builder_clamps_timeout_secs_to_minimum_one() {
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed).timeout_secs(0).build();
    assert_eq!(config.timeout_secs, 1);
}

#[test]
fn builder_clamps_max_pages_to_minimum_one() {
    // Bug #780: max_pages 0 reached ResultsCollector::new(0) →
    // mpsc::channel(0) panic (SIGABRT). The builder clamps max_pages to at
    // least 1, and ResultsCollector::new separately clamps channel capacity
    // to at least 1.
    let seed = Url::parse("https://example.com").unwrap();
    let config = CrawlerConfig::builder(seed).max_pages(0).build();
    assert_eq!(config.max_pages, 1);
}

/// #1132 reproduction: `concurrency: 0` used to be representable —
/// `CrawlerConfig::builder(seed).concurrency(0).build()` compiled and
/// produced a config whose zero spawn bound hung the crawl (no clamp
/// existed for this field, unlike max_pages/timeout_secs). The field is
/// now `NonZeroUsize`: the only way to name the value is through a
/// fallible constructor, and 0 is rejected there — the invalid state
/// cannot reach `build()` at all.
///
/// #1190: the raw pair these tests used to pin is deleted — the
/// rejection contract moved end-to-end into the discovery entries
/// (`sitemap_discovery` tests drive the invalid/non-http cases
/// through `crawl_with_sitemap`, the projection cases through the
/// orchestrator build fns). What stays here is the replacement
/// surface: absence of the pair is enforced at compile time (any
/// reader of the deleted fields or setters fails to build), and
/// this test pins that every mode builds only from the boundary.
#[test]
fn issue_1190_sitemap_modes_build_only_from_boundary() {
    let seed = Url::parse("https://example.com").unwrap();
    let off = CrawlerConfig::builder(seed.clone()).build();
    assert_eq!(off.sitemap_config(), &SitemapConfig::Disabled);
    assert!(!off.sitemap_config().is_enabled());

    let explicit = CrawlerConfig::builder(seed.clone())
        .sitemap(
            SitemapConfig::resolve(true, Some("https://example.com/sitemap.xml"))
                .expect("test URL resolves"),
        )
        .build();
    assert!(
        matches!(
            explicit.sitemap_config(),
            SitemapConfig::Enabled { url: Some(_) }
        ),
        "explicit resolve must enable with a URL"
    );

    let auto = CrawlerConfig::builder(seed).auto_sitemap().build();
    assert!(
        matches!(auto.sitemap_config(), SitemapConfig::Enabled { url: None }),
        "auto_sitemap must enable without a URL"
    );
}

#[test]
fn issue_1132_zero_concurrency_is_unrepresentable() {
    assert!(
        NonZeroUsize::new(0).is_none(),
        "0 must not be nameable as a concurrency level"
    );
    // The default is non-zero by construction (compile-time literal).
    let seed = Url::parse("https://example.com").unwrap();
    assert_eq!(CrawlerConfig::new(seed).concurrency.get(), 3);
}
