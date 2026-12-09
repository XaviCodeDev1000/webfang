//! Site configuration with builder pattern
//!
//! Configuration for crawling a specific site.

use std::num::NonZeroUsize;

use url::Url;
use wreq_util::Profile;

use crate::domain::budget::BudgetOverrides;
use crate::domain::pattern_matching::matches_pattern;
use crate::domain::url_validation::DedupQueryPolicy;

mod sitemap_mode;

pub(crate) use sitemap_mode::SitemapConfig;

/// Default crawl concurrency (3) as a non-zero value — the literal is
/// checked at compile time; `concurrency: 0` is unrepresentable (#1132).
/// Default transient-failure bound across resumes (#3314): after this
/// many recorded transient failures a resume settles the URL instead of
/// re-driving it. The ONE definition — `CrawlerConfig::new` and the
/// builder both derive their default from it, so the bound cannot drift
/// between a stated constant and the enforced value.
pub const DEFAULT_MAX_TRANSIENT_ATTEMPTS: u32 = 3;

const fn default_concurrency() -> NonZeroUsize {
    match NonZeroUsize::new(3) {
        Some(v) => v,
        None => panic!("default concurrency literal is non-zero"),
    }
}

mod matching;

/// Crawler configuration with builder pattern
///
/// Following **api-builder**: Provides fluent builder API.
/// Following **api-non-exhaustive**: Can evolve without breaking changes.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CrawlerConfig {
    /// Seed URL to start crawling from
    pub seed_url: Url,
    /// Maximum depth to crawl (0 = only seed)
    pub max_depth: u8,
    /// Maximum number of pages to crawl
    pub max_pages: usize,
    /// URL patterns to include (glob-style)
    pub include_patterns: Vec<String>,
    /// URL patterns to exclude (glob-style)
    pub exclude_patterns: Vec<String>,
    /// Concurrency level (number of parallel requests).
    ///
    /// `NonZeroUsize` makes a zero spawn bound — which previously hung the
    /// crawl in `buffer_unordered(0)` — unrepresentable (#1132).
    pub concurrency: NonZeroUsize,
    /// Delay between requests in milliseconds (rate limiting)
    pub delay_ms: u64,
    /// Random addition to each paced interval, in milliseconds (#2610).
    ///
    /// The effective interval is uniform over
    /// `[delay_ms, delay_ms + jitter_ms]`: never faster than the configured
    /// delay, never the same twice. `0` — the default — keeps the fixed
    /// cadence exactly as it is today.
    pub jitter_ms: u64,
    /// User agent string
    pub user_agent: String,
    /// Timeout for each request in seconds
    pub timeout_secs: u64,
    /// Whether [`Self::timeout_secs`] was operator-configured (`--timeout-secs`
    /// / `WEBFANG_TIMEOUT_SECS`) rather than the spec default (#2490).
    ///
    /// Consumed by the sitemap discovery seam: the parser's fetch client
    /// inherits the deadline only when the operator expressed one, because the
    /// spec default is not an operator decision and would silently replace the
    /// parser's own default on the no-flag path.
    pub timeout_secs_explicit: bool,
    /// Sitemap discovery mode (FASE 3), resolved at the projection boundary
    /// (#1190): the raw `use_sitemap: bool` + `sitemap_url: Option<String>`
    /// pair is deleted — `false + Some(..)` can no longer be named, and an
    /// explicit URL is parsed once via [`SitemapConfig::resolve`] instead of
    /// failing late at fetch time. Private because the mode type is
    /// `pub(crate)`; read it through [`CrawlerConfig::sitemap_config`].
    sitemap: SitemapConfig,
    /// Skip robots.txt enforcement.
    pub ignore_robots: bool,
    /// Honor the site's declared robots.txt `Crawl-delay` (#3138 T2), spacing
    /// every subsequent request to that origin. OFF by default and OFF unless
    /// the operator opts in: the directive is widely mis-grouped (Google does
    /// not support it at all), so honoring a foreign group's value would be a
    /// silent politeness decision the site never asked for.
    pub honor_crawl_delay: bool,
    /// TLS/HTTP2 fingerprint emulation preset applied to the crawl HTTP client.
    ///
    /// Threaded from the CLI `--h2-profile` value. Defaults to
    /// [`Profile::Chrome145`], preserving the historical crawl fingerprint.
    pub tls_emulation: Profile,
    /// Operator-level budget overrides (design D4) forwarded into the crawl
    /// Engine. Its machinery builder feeds them to `BudgetModel::build`, so an explicit
    /// `--concurrency` / `--rate-limit-burst` reaches the scheduler spawn bound
    /// and rate-limiter burst instead of being silently dropped (bug R2-1).
    /// The default reproduces the auto-derived numbers exactly.
    pub budget_overrides: BudgetOverrides,
    /// Seconds an autoscale `Critical` pause may last before the engine
    /// reports it once as a distinct event (#2313). Default 300.
    pub pause_alert_after_secs: u64,
    /// Seconds an autoscale `Critical` pause may last before the engine gives
    /// up on the run (#2338). Configurable — the hardcoded 30 minutes ended a
    /// legitimately longer RAM-pressure ride-out with an error. Default 1800,
    /// still the ceiling a nextest run survives before its own harness kills
    /// it; `build` clamps it to at least `pause_alert_after_secs`.
    pub pause_give_up_after_secs: u64,
    /// The run's ONE dedup identity query policy (issue #3185, S2).
    ///
    /// Read once at the composition root (`Container::new`) and threaded into
    /// the frontier, the visited set, the resume gate and the record keys the
    /// export writes. Defaults to [`DedupQueryPolicy::Drop`] — today's bytes.
    pub dedup_query_policy: DedupQueryPolicy,
    /// Transient-failure bound across resumes (#3314): a URL whose
    /// transient failures reach this count is settled at restore and
    /// never re-driven again. Defaults to
    /// [`DEFAULT_MAX_TRANSIENT_ATTEMPTS`]; flaky origins may raise it,
    /// strict budgets may lower it.
    pub max_transient_attempts: u32,
}

impl CrawlerConfig {
    /// Create a new config with seed URL
    ///
    /// Following **api-builder**: Returns builder for fluent configuration.
    pub fn builder(seed_url: Url) -> CrawlerConfigBuilder {
        CrawlerConfigBuilder::new(seed_url)
    }

    /// Create a new config with default values
    pub fn new(seed_url: Url) -> Self {
        Self {
            seed_url,
            max_depth: 3,
            max_pages: 100,
            include_patterns: Vec::new(),
            exclude_patterns: Vec::new(),
            concurrency: default_concurrency(), // Hardware-aware: nproc - 1 for 4C CPU
            delay_ms: 500,                      // Hardware-aware: 500ms for HDD
            jitter_ms: 0,
            user_agent: "webfang/2.0.0 (High-Performance Extraction)".to_string(),
            timeout_secs: 30,
            timeout_secs_explicit: false,
            sitemap: SitemapConfig::Disabled,
            ignore_robots: false,
            honor_crawl_delay: false,
            tls_emulation: Profile::Chrome145,
            budget_overrides: BudgetOverrides::default(),
            pause_alert_after_secs: 300,
            pause_give_up_after_secs: 1800,
            dedup_query_policy: DedupQueryPolicy::default(),
            max_transient_attempts: DEFAULT_MAX_TRANSIENT_ATTEMPTS,
        }
    }

    /// Read the resolved sitemap mode (#1190).
    ///
    /// Infallible: the config stores the validated [`SitemapConfig`]
    /// directly — parsing happens once at the projection boundary
    /// ([`SitemapConfig::resolve`]), never here.
    #[must_use]
    pub(crate) fn sitemap_config(&self) -> &SitemapConfig {
        &self.sitemap
    }
}

/// Builder for CrawlerConfig
///
/// Following **api-builder** and **api-must-use**.
#[derive(Debug)]
#[must_use]
pub struct CrawlerConfigBuilder {
    seed_url: Url,
    max_depth: u8,
    max_pages: usize,
    include_patterns: Vec<String>,
    exclude_patterns: Vec<String>,
    concurrency: NonZeroUsize,
    delay_ms: u64,
    jitter_ms: u64,
    user_agent: String,
    timeout_secs: u64,
    timeout_secs_explicit: bool,
    sitemap: SitemapConfig,
    ignore_robots: bool,
    honor_crawl_delay: bool,
    tls_emulation: Profile,
    budget_overrides: BudgetOverrides,
    pause_alert_after_secs: u64,
    pause_give_up_after_secs: u64,
    dedup_query_policy: DedupQueryPolicy,
    max_transient_attempts: u32,
}

impl CrawlerConfigBuilder {
    /// Create a new builder with seed URL
    pub fn new(seed_url: Url) -> Self {
        Self {
            seed_url,
            max_depth: 3,
            max_pages: 100,
            include_patterns: Vec::new(),
            exclude_patterns: Vec::new(),
            concurrency: default_concurrency(),
            delay_ms: 500,
            jitter_ms: 0,
            user_agent: "webfang/2.0.0 (High-Performance Extraction)".to_string(),
            timeout_secs: 30,
            timeout_secs_explicit: false,
            sitemap: SitemapConfig::Disabled,
            ignore_robots: false,
            honor_crawl_delay: false,
            tls_emulation: Profile::Chrome145,
            budget_overrides: BudgetOverrides::default(),
            pause_alert_after_secs: 300,
            pause_give_up_after_secs: 1800,
            dedup_query_policy: DedupQueryPolicy::default(),
            max_transient_attempts: DEFAULT_MAX_TRANSIENT_ATTEMPTS,
        }
    }

    /// Set maximum crawl depth
    pub fn max_depth(mut self, depth: u8) -> Self {
        self.max_depth = depth;
        self
    }

    /// Set maximum number of pages
    pub fn max_pages(mut self, pages: usize) -> Self {
        self.max_pages = pages;
        self
    }

    /// Add an include pattern
    pub fn include_pattern(mut self, pattern: impl Into<String>) -> Self {
        self.include_patterns.push(pattern.into());
        self
    }

    /// Add multiple include patterns
    pub fn include_patterns(mut self, patterns: Vec<String>) -> Self {
        self.include_patterns.extend(patterns);
        self
    }

    /// Add an exclude pattern
    pub fn exclude_pattern(mut self, pattern: impl Into<String>) -> Self {
        self.exclude_patterns.push(pattern.into());
        self
    }

    /// Add multiple exclude patterns
    pub fn exclude_patterns(mut self, patterns: Vec<String>) -> Self {
        self.exclude_patterns.extend(patterns);
        self
    }

    /// Set concurrency level.
    ///
    /// The parameter is a [`NonZeroUsize`]: zero — the value that used to
    /// produce a dead `buffer_unordered(0)` spawn bound — cannot even be
    /// named here (#1132).
    pub fn concurrency(mut self, level: NonZeroUsize) -> Self {
        self.concurrency = level;
        self
    }

    /// Set delay between requests in milliseconds
    pub fn delay_ms(mut self, ms: u64) -> Self {
        self.delay_ms = ms;
        self
    }

    /// Set the random addition to each paced interval, in milliseconds
    /// (#2610).
    ///
    /// The effective interval becomes uniform over
    /// `[delay_ms, delay_ms + jitter_ms]`. Zero — the default — keeps the
    /// fixed cadence.
    pub fn jitter_ms(mut self, ms: u64) -> Self {
        self.jitter_ms = ms;
        self
    }

    /// Set user agent string
    pub fn user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = ua.into();
        self
    }

    /// Set request timeout in seconds
    pub fn timeout_secs(mut self, secs: u64) -> Self {
        self.timeout_secs = secs;
        self
    }

    /// Record whether the request timeout was operator-configured (#2490).
    ///
    /// The CLI projection sets this from the argv boundary's `value_source`
    /// verdict; a config built without it keeps the sitemap parser's own
    /// fetch default on the no-flag path.
    pub fn timeout_secs_explicit(mut self, explicit: bool) -> Self {
        self.timeout_secs_explicit = explicit;
        self
    }

    /// Set the sitemap discovery mode, already resolved through
    /// [`SitemapConfig::resolve`] (#1190).
    ///
    /// `pub(crate)` like the mode itself: the raw bool+Option pair is
    /// deleted, so there is no `use_sitemap`/`sitemap_url` setter to reach
    /// for — resolve first, then set the validated mode (or use
    /// [`Self::auto_sitemap`] for URL-less discovery).
    pub(crate) fn sitemap(mut self, sitemap: SitemapConfig) -> Self {
        self.sitemap = sitemap;
        self
    }

    /// Enable sitemap auto-discovery (no explicit URL).
    ///
    /// Fully `pub` (unlike `Self::sitemap`): the signature names no
    /// `pub(crate)` type, so external adapters can enable URL-less discovery
    /// without resolving the boundary themselves.
    pub fn auto_sitemap(mut self) -> Self {
        self.sitemap = SitemapConfig::Enabled { url: None };
        self
    }

    /// Skip robots.txt enforcement.
    pub fn ignore_robots(mut self, ignore: bool) -> Self {
        self.ignore_robots = ignore;
        self
    }

    /// Honor the site's declared robots.txt `Crawl-delay` (#3138 T2).
    ///
    /// Default `false`: the crawl never reads the directive and never waits on
    /// it unless the operator asks for it.
    pub fn honor_crawl_delay(mut self, honor: bool) -> Self {
        self.honor_crawl_delay = honor;
        self
    }

    /// Set the TLS/HTTP2 fingerprint emulation preset.
    pub fn tls_emulation(mut self, profile: Profile) -> Self {
        self.tls_emulation = profile;
        self
    }

    /// Set the operator-level budget overrides forwarded into the Engine.
    pub fn budget_overrides(mut self, overrides: BudgetOverrides) -> Self {
        self.budget_overrides = overrides;
        self
    }

    /// Set how long an autoscale `Critical` pause is tolerated silently
    /// before the engine reports it (#2313).
    pub fn pause_alert_after_secs(mut self, secs: u64) -> Self {
        self.pause_alert_after_secs = secs;
        self
    }

    /// Set the run's dedup identity query policy (#3185).
    ///
    /// THE single value the frontier, the visited set, the resume gate and the
    /// record keys are all derived from; nothing downstream re-decides it.
    pub fn dedup_query_policy(mut self, policy: DedupQueryPolicy) -> Self {
        self.dedup_query_policy = policy;
        self
    }

    /// Set the transient-failure bound across resumes (#3314).
    ///
    /// At this many recorded transient failures a resume settles the URL
    /// instead of re-driving it. Default 3.
    pub fn max_transient_attempts(mut self, bound: u32) -> Self {
        self.max_transient_attempts = bound;
        self
    }

    /// Set how long an autoscale `Critical` pause is tolerated before the
    /// engine gives up on the run (#2338). Clamped to at least the alert
    /// threshold at `build` — a give-up earlier than the alert is a config
    /// mistake the compiler cannot see.
    pub fn pause_give_up_after_secs(mut self, secs: u64) -> Self {
        self.pause_give_up_after_secs = secs;
        self
    }

    /// Build the final [`CrawlerConfig`], consuming this builder.
    ///
    /// No coercion lives here anymore (#1190): the sitemap mode arrives
    /// already resolved — `SitemapConfig::resolve` is the single home of
    /// the `Some(url) implies intent` rule.
    #[must_use]
    pub fn build(self) -> CrawlerConfig {
        CrawlerConfig {
            seed_url: self.seed_url,
            max_depth: self.max_depth,
            max_pages: self.max_pages.max(1),
            include_patterns: self.include_patterns,
            exclude_patterns: self.exclude_patterns,
            concurrency: self.concurrency,
            delay_ms: self.delay_ms,
            jitter_ms: self.jitter_ms,
            user_agent: self.user_agent,
            timeout_secs: self.timeout_secs.max(1),
            timeout_secs_explicit: self.timeout_secs_explicit,
            sitemap: self.sitemap,
            ignore_robots: self.ignore_robots,
            honor_crawl_delay: self.honor_crawl_delay,
            tls_emulation: self.tls_emulation,
            budget_overrides: self.budget_overrides,
            pause_alert_after_secs: self.pause_alert_after_secs.max(1),
            dedup_query_policy: self.dedup_query_policy,
            max_transient_attempts: self.max_transient_attempts,
            pause_give_up_after_secs: self
                .pause_give_up_after_secs
                .max(self.pause_alert_after_secs)
                .max(1),
        }
    }
}

#[cfg(test)]
mod tests {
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
        // mpsc::channel(0) panic (SIGABRT). The builder is the last line of
        // defense for programmatic/config-file paths that bypass CLI parsing.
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
}
