//! Crawler port — domain-owned SitemapConfig and helper surface.
//!
//! Extracted from `infrastructure::crawler::sitemap_config` and helpers
//! (`extract_links`, `is_internal_link`, `normalize_url`, `derive_filename`)
//! so `application::crawler::*` can depend on `domain::*` without
//! `application→infrastructure` (the intra-crate direction gate). Infrastructure keeps a `pub use`
//! shim and the `LinkExtractor` impl.
//!
//! # Sub-slice 3.A (intra-crate port extraction)
//!
//! Moves the `UrlSource` enum from `infrastructure::crawler::url_queue`
//! into domain. The remaining `infrastructure::crawler` types
//! (`UrlQueue`, `RobotsFetcher`, `FsBinaryWriter`,
//! `extract_links`, `parse_sitemap`, `binary_utils::*`) are
//! infrastructure concerns and will be addressed in dedicated
//! sub-slices — `RobotsFetcher` needs a domain trait (3.C), the rest
//! are pure re-exports to be bundled in 3.A+ (DTO migration).
//!
//! # Sitemap port (follow-up of #1082)
//!
//! The sitemap surface (`SitemapUrl` VO, `SitemapError`, and the new
//! `SitemapParserPort` trait) moved into [`sitemap`](crate::domain::crawler_port::sitemap) (this module's
//! `crawler_port/sitemap.rs`); the concrete `SitemapParser` stays in
//! `infrastructure::crawler` behind a `pub use` shim, wired through the
//! `application::container::build_sitemap_parser` seam.

pub mod filename;
pub mod http_fetch;
pub mod resource_download;
pub mod sitemap;
pub mod url_queue;

pub use filename::{
    derive_filename_from_content_disposition, parse_content_disposition, percent_decode,
    sanitize_filename_component,
};
pub use http_fetch::{HttpFetchResult, StaticFetchPort};
pub use resource_download::ResourceDownloadPort;
pub use url_queue::UrlQueuePort;

use futures::future::BoxFuture;
use std::time::Duration;

use crate::domain::CompressionType;

// Re-export pure helpers that already live in domain (inward-only surface).
pub use crate::domain::link_extractor::{LinkExtractor, LinkProcessor};
pub use crate::domain::url_validation::{
    canonical_path, extract_domain, is_internal_link, normalize_seed_host, normalize_url,
    DedupQueryPolicy, NormalizeConfig,
};
pub use url_normalize::RemoveQueryParameters;

// ============================================================================
// UrlSource — moved from infrastructure::crawler::url_queue in sub-slice 3.A
// ============================================================================

/// Source of a discovered URL, used for priority scoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlSource {
    /// Seed URL (the initial URL to crawl)
    Seed,
    /// URL discovered from a sitemap
    Sitemap,
    /// URL discovered from page links
    Link,
}

// ============================================================================
// SitemapConfig — moved from infrastructure::crawler::sitemap_config
// ============================================================================

/// Sitemap parser configuration.
///
/// Following api-builder-pattern: clear, self-documenting API
#[derive(Debug, Clone)]
pub struct SitemapConfig {
    /// Enable gzip decompression (default: true)
    pub gzip_enabled: bool,
    /// Maximum recursion depth for sitemap indexes (default: 3)
    pub max_depth: u8,
    /// Concurrent requests for sitemap indexes (default: 5)
    pub concurrency: usize,
    /// Maximum HTTP response size in bytes (default: 50MB)
    pub max_response_size: usize,
    /// Maximum decompressed gzip size in bytes (default: 100MB)
    pub max_decompressed_size: usize,
    /// Enable pagination for large sitemaps (default: false)
    ///
    /// Reserved (A-09): currently NOT consumed by the sitemap parser. The
    /// field stays part of the public config surface, but no code path reads
    /// it; wiring pagination is tracked separately and is out of scope for
    /// #1822.
    pub pagination_enabled: bool,
    /// Batch size for pagination (default: 10,000)
    ///
    /// Reserved (A-09): currently NOT consumed by the sitemap parser. The
    /// field stays part of the public config surface, but no code path reads
    /// it; wiring pagination is tracked separately and is out of scope for
    /// #1822.
    pub batch_size: usize,
    /// Supported compression types (default: [`crate::domain::CompressionType::Gzip`])
    pub compression_types: Vec<CompressionType>,
    /// Enable URL validation and filtering (default: false)
    pub url_validation_enabled: bool,
    /// Memory limit in MB for processing (default: 500)
    ///
    /// Enforced by the parser's
    /// [`MemoryManager`](crate::infrastructure::crawler::memory_manager::MemoryManager):
    /// the per-parse URL set and the aggregate URL set of a sitemap index are
    /// both checked against this budget (~2 KB estimated per URL, #1822).
    pub memory_limit_mb: usize,
    /// Enable crawl budget optimization (default: false)
    pub crawl_budget_enabled: bool,
    /// Query policy used by the sitemap batch dedup (default: `drop`)
    ///
    /// Threaded from the run's `CrawlerConfig::dedup_query_policy` — the same
    /// value the frontier uses — so `keep` survives sitemap extraction instead
    /// of collapsing inside the batch dedup (#3185). `Drop` keeps today's bytes.
    pub dedup_query_policy: DedupQueryPolicy,
    /// Fetch deadline for the parser's HTTP client (#2490).
    ///
    /// `None` keeps the parser's own default (a 10 s request timeout, the
    /// pre-#2490 behavior for every caller that does not configure one).
    /// `Some(d)` is the operator's `--timeout-secs` inherited through the
    /// discovery seam: the client then times each request at `d` and applies
    /// the #281 connect policy (connect capped at 10 s).
    pub timeout: Option<Duration>,
}

impl Default for SitemapConfig {
    fn default() -> Self {
        Self {
            gzip_enabled: true,
            max_depth: 3,
            concurrency: 5,
            max_response_size: 52_428_800,      // 50MB
            max_decompressed_size: 104_857_600, // 100MB
            pagination_enabled: false,
            batch_size: 10_000,
            compression_types: vec![CompressionType::Gzip],
            url_validation_enabled: false,
            memory_limit_mb: 500,
            crawl_budget_enabled: false,
            dedup_query_policy: DedupQueryPolicy::default(),
            timeout: None,
        }
    }
}

impl SitemapConfig {
    /// Create new config builder
    pub fn builder() -> SitemapConfigBuilder {
        SitemapConfigBuilder::default()
    }
}

/// Builder for SitemapConfig
#[derive(Default)]
#[must_use = "builders do nothing unless you call build()"]
pub struct SitemapConfigBuilder {
    gzip_enabled: bool,
    max_depth: u8,
    concurrency: usize,
    max_response_size: usize,
    max_decompressed_size: usize,
    pagination_enabled: bool,
    batch_size: usize,
    compression_types: Vec<CompressionType>,
    url_validation_enabled: bool,
    memory_limit_mb: usize,
    crawl_budget_enabled: bool,
    dedup_query_policy: DedupQueryPolicy,
    timeout: Option<Duration>,
}

impl SitemapConfigBuilder {
    /// Enable or disable gzip decompression
    pub fn gzip_enabled(mut self, enabled: bool) -> Self {
        self.gzip_enabled = enabled;
        self
    }

    /// Set maximum recursion depth for sitemap indexes
    pub fn max_depth(mut self, depth: u8) -> Self {
        self.max_depth = depth;
        self
    }

    /// Set concurrency level for parallel sitemap parsing
    pub fn concurrency(mut self, count: usize) -> Self {
        self.concurrency = count;
        self
    }

    /// Set maximum HTTP response size in bytes
    pub fn max_response_size(mut self, size: usize) -> Self {
        self.max_response_size = size;
        self
    }

    /// Set maximum decompressed gzip size in bytes
    pub fn max_decompressed_size(mut self, size: usize) -> Self {
        self.max_decompressed_size = size;
        self
    }

    /// Enable or disable pagination for large sitemaps
    pub fn pagination_enabled(mut self, enabled: bool) -> Self {
        self.pagination_enabled = enabled;
        self
    }

    /// Set batch size for pagination
    pub fn batch_size(mut self, size: usize) -> Self {
        self.batch_size = size;
        self
    }

    /// Set supported compression types
    pub fn compression_types(mut self, types: Vec<CompressionType>) -> Self {
        self.compression_types = types;
        self
    }

    /// Enable or disable URL validation and filtering
    pub fn url_validation_enabled(mut self, enabled: bool) -> Self {
        self.url_validation_enabled = enabled;
        self
    }

    /// Set memory limit in MB for processing
    pub fn memory_limit_mb(mut self, mb: usize) -> Self {
        self.memory_limit_mb = mb;
        self
    }

    /// Enable or disable crawl budget optimization
    pub fn crawl_budget_enabled(mut self, enabled: bool) -> Self {
        self.crawl_budget_enabled = enabled;
        self
    }

    /// Set the query policy the sitemap batch dedup uses (#3185)
    pub fn dedup_query_policy(mut self, policy: DedupQueryPolicy) -> Self {
        self.dedup_query_policy = policy;
        self
    }

    /// Set the fetch deadline for the parser's HTTP client (#2490).
    ///
    /// Unset, the parser keeps its own default; set, this is the operator's
    /// `--timeout-secs` and the #281 connect cap applies on top.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Build the configuration
    #[must_use]
    pub fn build(self) -> SitemapConfig {
        let defaults = SitemapConfig::default();
        SitemapConfig {
            gzip_enabled: self.gzip_enabled,
            max_depth: self.max_depth,
            concurrency: self.concurrency,
            max_response_size: if self.max_response_size == 0 {
                defaults.max_response_size
            } else {
                self.max_response_size
            },
            max_decompressed_size: if self.max_decompressed_size == 0 {
                defaults.max_decompressed_size
            } else {
                self.max_decompressed_size
            },
            pagination_enabled: self.pagination_enabled,
            batch_size: if self.batch_size == 0 {
                defaults.batch_size
            } else {
                self.batch_size
            },
            compression_types: if self.compression_types.is_empty() {
                defaults.compression_types
            } else {
                self.compression_types
            },
            url_validation_enabled: self.url_validation_enabled,
            memory_limit_mb: if self.memory_limit_mb == 0 {
                defaults.memory_limit_mb
            } else {
                self.memory_limit_mb
            },
            crawl_budget_enabled: self.crawl_budget_enabled,
            dedup_query_policy: self.dedup_query_policy,
            timeout: self.timeout,
        }
    }
}

// ============================================================================
// RobotsPort — domain seam over robots.txt enforcement (allowlist win, #994)
// ============================================================================

/// Typed verdict of a robots.txt policy check (#1329).
///
/// A `bool` cannot distinguish "robots.txt rules deny the path" from "the SSRF
/// literal-IP entry guard refused the URL before robots.txt was ever
/// consulted" (#1301), nor from "robots.txt itself could not be obtained"
/// (D4, #3137). The verdict names the real cause once, at the only
/// guard call site in the `enforce_robots_policy → RobotsPort` chain, so
/// callers never re-validate the URL to label the denial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RobotsDecision {
    /// The URL is permitted: robots.txt rules allow the path, or the origin
    /// has no robots.txt at all — a definitive 4xx is "unavailable" and the
    /// crawler MAY access (RFC 9309 §2.3.1.3; #697, #794).
    Allowed,
    /// The robots.txt rules deny the path — a genuine robots denial.
    RulesDenied,
    /// robots.txt could not be obtained: 5xx, network or body-read failure —
    /// RFC 9309 §2.3.1.4 "unreachable", the crawler MUST complete-disallow
    /// (D4, #3137). The URL is neither allowed nor denied: it is DEFERRED.
    /// `retry_in` is the remaining failure window (5 minutes from the last
    /// failed probe); a caller may re-check — or re-queue the URL — once it
    /// elapses. Never mapped onto the WAF path: a dead origin is not a WAF
    /// block, and the error taxonomy does not lie.
    Unreachable {
        /// Remaining time until the robots.txt probe is retried.
        retry_in: Duration,
    },
    /// The SSRF literal-IP entry guard refused the URL before any socket
    /// opened and before robots.txt was consulted (#1301). Carries the
    /// guard's own [`ForbiddenLiteral`](crate::domain::ssrf_guard::ForbiddenLiteral) cause so the caller can surface the
    /// real reason ("SSRF detected: …") instead of a phantom robots denial.
    PolicyRefused(crate::domain::ssrf_guard::ForbiddenLiteral),
}

impl RobotsDecision {
    /// Boolean view of the verdict for callers whose contract is a plain
    /// allow/deny (crawl skip logic): `true` only for [`RobotsDecision::Allowed`].
    /// [`RobotsDecision::RulesDenied`], [`RobotsDecision::Unreachable`] and
    /// [`RobotsDecision::PolicyRefused`] all deny — but callers that can
    /// distinguish causes should match on the verdict instead.
    #[must_use]
    pub fn allows(&self) -> bool {
        matches!(self, Self::Allowed)
    }
}

/// Cache/queue key for an origin: scheme + host + port (`Url::origin`).
///
/// D4 (#3137): a robots.txt authority is the ORIGIN — `http://h` and
/// `https://h` (and distinct ports) are different authorities and must not
/// share cache cells or politeness budgets. Falls back to the https form of
/// `fallback_domain` when `url` does not parse, mirroring the concrete
/// fetcher's historical fallback.
#[must_use]
pub fn origin_key(url: &str, fallback_domain: &str) -> String {
    match url::Url::parse(url) {
        Ok(parsed) => parsed.origin().ascii_serialization(),
        Err(_) => format!("https://{fallback_domain}"),
    }
}

/// Domain-owned seam for robots.txt enforcement.
///
/// `application` (`scraper_service`, `crawler::engine`, `llm_extraction`)
/// consumes this trait; the concrete
/// `infrastructure::crawler::robots_utils::RobotsFetcher` — TLS-fingerprinted
/// `wreq` client (#337) + per-origin cache with negative caching (#794,
/// re-keyed and split by D4) — implements it and stays in infrastructure
/// (trait in domain, concrete in infra, DI via the `Container` composition
/// root).
///
/// Failure contracts (D4): a definitive 4xx is "no robots.txt" and the URL is
/// allowed (§2.3.1.3); an unreachable origin (5xx / network / body-read)
/// yields [`RobotsDecision::Unreachable`] — fail-closed behind a restartable
/// failure window, never silently allowed (§2.3.1.4).
pub trait RobotsPort: Send + Sync {
    /// Check `url` against `domain`'s robots.txt and return the typed verdict.
    ///
    /// Fetches robots.txt on first encounter (cached per origin, every
    /// outcome remembered — exactly one probe per origin per cell generation).
    /// An unreachable robots.txt yields [`RobotsDecision::Unreachable`] with
    /// the remaining window (D4); a definitive 4xx yields
    /// [`RobotsDecision::Allowed`] (§2.3.1.3). When the SSRF literal-IP entry
    /// guard rejects the URL before any socket opens, the verdict is
    /// [`RobotsDecision::PolicyRefused`] carrying the guard's cause (#1301,
    /// #1329) — the ONLY guard call in this chain.
    fn is_allowed<'a>(&'a self, url: &'a str, domain: &'a str) -> BoxFuture<'a, RobotsDecision>;

    /// The site's declared `Crawl-delay` for `origin`, in seconds (#3138).
    ///
    /// `origin` is exactly the key [`origin_key`] produces, so an
    /// implementation answers from the same per-origin cache it vets URLs
    /// with. `None` means "nothing declared": no directive, no reachable
    /// robots.txt, or an implementation that cannot expose the parsed value
    /// (this default).
    ///
    /// Reporting the value is all this port does. Honoring it is an explicit
    /// operator opt-in ([`crate::domain::CrawlerConfig::honor_crawl_delay`]);
    /// a crawl that has not opted in never asks.
    fn crawl_delay_secs(&self, _origin: &str) -> Option<f64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = SitemapConfig::default();
        assert!(config.gzip_enabled);
        assert_eq!(config.max_depth, 3);
        assert_eq!(config.concurrency, 5);
        assert_eq!(config.max_response_size, 52_428_800);
        assert_eq!(config.max_decompressed_size, 104_857_600);
    }

    #[test]
    fn test_builder_and_helpers_via_domain() {
        // Triangulate: helpers re-exported via domain are same as url_validation
        let cfg = SitemapConfig::builder().batch_size(5_000).build();
        assert_eq!(cfg.batch_size, 5_000);
        assert!(is_internal_link("https://example.com/a", "example.com"));
        let norm = normalize_url(
            "https://example.com/page#section",
            &NormalizeConfig::dedup(DedupQueryPolicy::Drop),
        );
        assert_eq!(norm, "https://example.com/page");
    }
}
