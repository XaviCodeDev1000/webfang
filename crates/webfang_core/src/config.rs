//! Centralized configuration.
//!
//! Provides a single entry point for all application configuration.

use crate::domain::config::HttpClientConfig;
use crate::domain::config::ScraperConfig;
use crate::domain::site::CrawlerConfig;
use crate::infrastructure::output::file_saver::ObsidianOptions;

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
    /// HTTP client configuration
    pub http: HttpClientConfig,
    /// Obsidian integration options
    pub obsidian: ObsidianOptions,
    /// AI feature settings
    pub ai: AiConfig,
}

/// AI-specific configuration
#[derive(Debug, Clone)]
pub struct AiConfig {
    /// Relevance threshold for semantic filtering
    pub threshold: f32,
    /// Maximum tokens per chunk
    pub max_tokens: usize,
    /// Offline mode
    pub offline: bool,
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
            http: HttpClientConfig::default(),
            obsidian: ObsidianOptions::default(),
            ai: AiConfig {
                threshold: 0.3,
                max_tokens: 512,
                offline: false,
            },
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::new()
    }
}
