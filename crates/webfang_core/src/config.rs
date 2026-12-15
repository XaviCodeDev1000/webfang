//! Centralized configuration.
//!
//! Provides a single entry point for all application configuration.

use crate::domain::config::ScraperConfig;
use crate::domain::site::CrawlerConfig;

/// Central application configuration
///
/// Combines all configuration types into a single structure.
/// Following Clean Architecture: configuration is infrastructure concern.
#[derive(Debug, Clone)]
pub struct Config {
    /// Scraping configuration
    pub scraper: ScraperConfig,
    /// Crawling configuration
    pub crawler: CrawlerConfig,
}

impl Config {
    /// Create a new config with default values
    ///
    /// The default crawler URL is a hardcoded constant that cannot fail to
    /// parse; `new` returns `Self`, so the error cannot be propagated.
    #[allow(clippy::expect_used)]
    pub fn new() -> Self {
        Self {
            scraper: ScraperConfig::default(),
            crawler: CrawlerConfig::builder(
                "https://example.com"
                    .parse()
                    // LCOV_EXCL_LINE defensive: hardcoded-url — a constant URL cannot fail to parse
                    .expect("example.com is a valid URL"),
            )
            .build(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::new()
    }
}
