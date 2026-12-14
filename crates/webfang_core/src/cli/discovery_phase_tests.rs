//! Behavioural tests for [`super::discovery_phase`] — the sitemap/DOM
//! discovery arms, the seed pattern guard and the scraper-config build.
//!
//! Extracted from `discovery_phase.rs` (file-size ratchet): a pure move, so
//! the parent keeps room for the builder chain without growing past its
//! grandfathered line count. Nothing here is new behaviour.

use super::*;
#[test]
fn discovery_config_propagates_budget_overrides() {
    // Bug R2-1: recursive URL discovery runs the real crawl Engine via
    // crawl_site; the operator overrides staged on CrawlOptions must be
    // carried onto the config so the Engine honors them.
    let mut opts = CrawlOptions::default();
    opts.budget_overrides.crawl = crate::domain::budget::tiers::CrawlConcurrency::new(6).ok();
    opts.budget_overrides.rate_burst = crate::domain::budget::tiers::BurstPermits::new(11).ok();

    let config = build_crawler_config_for_discovery(&opts, wreq_util::Profile::Chrome145)
        .expect("valid test projection must build");

    assert_eq!(
        config.budget_overrides.crawl.map(|c| c.get()),
        Some(6),
        "explicit --concurrency must reach the discovery Engine"
    );
    assert_eq!(
        config.budget_overrides.rate_burst.map(|b| b.get()),
        Some(11),
        "explicit --rate-limit-burst must reach the discovery Engine"
    );
}

#[test]
fn discovery_config_invalid_sitemap_url_is_config_error() {
    // End-to-end projection rejection: an explicit but invalid URL
    // fails HERE (Spanish, typed) instead of travelling into
    // discovery and failing late at fetch/parse time.
    let mut opts = CrawlOptions::default();
    opts.crawl.use_sitemap = true;
    opts.crawl.sitemap_url = Some("not-a-url".to_string());

    let err = build_crawler_config_for_discovery(&opts, wreq_util::Profile::Chrome145)
        .expect_err("invalid sitemap URL must fail the projection");
    match err {
        CliExit::ConfigError(msg) => assert!(
            msg.contains("sitemap") && msg.contains("invalid"),
            "rejection must name the sitemap URL, got: {msg}"
        ),
        other => panic!("expected ConfigError, got: {other:?}"),
    }
}

#[test]
fn discovery_config_explicit_url_implies_enabled() {
    // The `Some(url) implies intent` coercion lives in the single
    // domain rule now: `false + Some(valid)` projects to enabled.
    let mut opts = CrawlOptions::default();
    opts.crawl.sitemap_url = Some("https://example.com/sitemap.xml".to_string());

    let config = build_crawler_config_for_discovery(&opts, wreq_util::Profile::Chrome145)
        .expect("valid sitemap URL must project");
    assert!(
        config.sitemap_config().is_enabled(),
        "explicit URL must imply intent through the projection"
    );
}

fn permissive_guard(seed: &url::Url) -> CrawlerConfig {
    CrawlerConfig::new(seed.clone())
}

#[test]
fn plan_urls_single_page_returns_seed_only() {
    let seed = url::Url::parse("https://example.com").unwrap();
    let discovered = vec![
        url::Url::parse("https://example.com/about").unwrap(),
        url::Url::parse("https://example.com/blog").unwrap(),
    ];
    let guard = permissive_guard(&seed);

    let result = plan_urls(true, false, seed.clone(), discovered, &guard);

    assert_eq!(result, vec![seed]);
}

#[test]
fn plan_urls_single_page_excluded_seed_yields_empty() {
    // F-35 (#1216): single-page mode never runs the Engine, so the
    // patterns-only guard must still refuse an excluded seed.
    let seed = url::Url::parse("https://example.com/article").unwrap();
    let guard = CrawlerConfig::builder(seed.clone())
        .exclude_pattern("/article")
        .build();

    let result = plan_urls(true, false, seed, Vec::new(), &guard);

    assert!(
        result.is_empty(),
        "excluded single-page seed must yield zero URLs, got {result:?}"
    );
}

fn discovered_urls(paths: &[&str]) -> Vec<url::Url> {
    paths
        .iter()
        .map(|p| url::Url::parse(&format!("https://example.com{p}")).unwrap())
        .collect()
}

#[test]
fn plan_urls_dom_mode_prepends_seed() {
    let seed = url::Url::parse("https://example.com").unwrap();
    let discovered = discovered_urls(&["/a", "/b", "/c"]);

    let guard = permissive_guard(&seed);
    let result = plan_urls(false, false, seed.clone(), discovered.clone(), &guard);

    // DOM mode: an allowed seed is prepended when absent so it gets scraped.
    let mut expected = vec![seed];
    expected.extend(discovered);
    assert_eq!(result, expected);
}

#[test]
fn plan_urls_sitemap_mode_does_not_prepend_seed() {
    let seed = url::Url::parse("https://example.com").unwrap();
    let discovered = discovered_urls(&["/a", "/b"]);

    let guard = permissive_guard(&seed);
    let result = plan_urls(false, true, seed, discovered.clone(), &guard);

    // Sitemap mode: the sitemap is the source of truth — seed is NOT injected.
    assert_eq!(result, discovered);
}

#[test]
fn plan_urls_dom_mode_empty_discovered() {
    // F-35 (#1216, INVERTED): the old assertion pinned the bug — "the
    // seed is always included in DOM mode". An excluded seed must NOT
    // be re-injected; an excluded seed with empty discovery yields zero URLs.
    let seed = url::Url::parse("https://example.com/article").unwrap();
    let guard = CrawlerConfig::builder(seed.clone())
        .exclude_pattern("/article")
        .build();

    let result = plan_urls(false, false, seed, Vec::new(), &guard);

    assert!(
        result.is_empty(),
        "excluded seed must yield zero URLs, got {result:?}"
    );
}

#[test]
fn plan_urls_dom_mode_empty_discovered_allowed_seed_still_included() {
    // Companion to the inversion above: an ALLOWED seed with empty
    // discovery is still re-injected (e.g. a link-less article page).
    let seed = url::Url::parse("https://example.com/article").unwrap();
    let guard = permissive_guard(&seed);

    let result = plan_urls(false, false, seed.clone(), Vec::new(), &guard);

    assert_eq!(result, vec![seed]);
}

#[test]
fn plan_urls_dom_mode_include_mismatch_drops_seed() {
    // F-35 (#1216): a seed matching no include-pattern yields zero URLs.
    let seed = url::Url::parse("https://example.com/article").unwrap();
    let guard = CrawlerConfig::builder(seed.clone())
        .include_pattern("/nothing-here/*")
        .build();

    let result = plan_urls(false, false, seed, Vec::new(), &guard);

    assert!(
        result.is_empty(),
        "seed matching no include-pattern must yield zero URLs, got {result:?}"
    );
}

#[test]
fn plan_urls_dom_mode_excluded_seed_stripped_from_discovered() {
    // F-35 (#1216): even if a discovery backend returned the excluded
    // seed, the planning boundary strips it; allowed URLs pass through.
    let seed = url::Url::parse("https://example.com/article").unwrap();
    let child = url::Url::parse("https://example.com/other").unwrap();
    let guard = CrawlerConfig::builder(seed.clone())
        .exclude_pattern("/article")
        .build();

    let result = plan_urls(false, false, seed, vec![child.clone()], &guard);

    assert_eq!(result, vec![child]);
}

#[test]
fn plan_urls_single_page_ignores_many_discovered() {
    let seed = url::Url::parse("https://example.com/only").unwrap();
    let discovered: Vec<_> = (0..100)
        .map(|i| url::Url::parse(&format!("https://example.com/page{i}")).unwrap())
        .collect();
    let guard = permissive_guard(&seed);

    let result = plan_urls(true, false, seed.clone(), discovered, &guard);

    assert_eq!(result, vec![seed]);
}

#[test]
fn plan_urls_dom_mode_preserves_order() {
    let seed = url::Url::parse("https://example.com").unwrap();
    let urls: Vec<_> = (0..10)
        .map(|i| url::Url::parse(&format!("https://example.com/page{i}")).unwrap())
        .collect();

    let guard = permissive_guard(&seed);
    let result = plan_urls(false, false, seed.clone(), urls.clone(), &guard);

    // Discovered order is preserved; an allowed seed is prepended when absent.
    let mut expected = vec![seed];
    expected.extend(urls);
    assert_eq!(result, expected);
}

// ===== Asset pattern decoupling tests (#639) =====

/// Regression test for #639: crawl include/exclude patterns must NOT
/// be forwarded to asset download config — assets have their own scope.
#[tokio::test]
async fn crawl_patterns_not_forwarded_to_asset_config() {
    use crate::application::crawl_options::{CrawlLimits, NetworkOptions};
    use crate::cli::discovery_phase::prepare_phase;

    let url = crate::domain::ValidUrl::parse("https://example.com").expect("valid url");
    let opts = CrawlOptions {
        url,
        crawl: CrawlLimits {
            include_patterns: vec!["/catalogue/*".to_string()],
            exclude_patterns: vec!["/media/*".to_string()],
            single_page: true, // Skip network discovery
            ..Default::default()
        },
        network: NetworkOptions::default(),
        ..Default::default()
    };

    let default_state_dir = crate::cli::scrape_flow::resolve_default_state_dir();
    let persistence_mode = opts.crawl.persistence_mode(&default_state_dir);
    let result = prepare_phase(
        &opts,
        &persistence_mode,
        &crate::domain::CorrelationId::new(),
    )
    .await;
    assert!(
        result.is_ok(),
        "prepare_phase must succeed: {:?}",
        result.err()
    );
    let prepare = result.unwrap();

    assert!(
        prepare.scraper_config.asset_include_patterns.is_empty(),
        "crawl include_patterns must NOT leak into asset config, got: {:?}",
        prepare.scraper_config.asset_include_patterns
    );
    assert!(
        prepare.scraper_config.asset_exclude_patterns.is_empty(),
        "crawl exclude_patterns must NOT leak into asset config, got: {:?}",
        prepare.scraper_config.asset_exclude_patterns
    );
}
