// unwrap/expect are denied workspace-wide ([workspace.lints.clippy], #2354);
// this attribute is the test-only carve-out, preserving the semantics the old
// per-crate `cfg_attr(not(test), deny)` copies had.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
// The three rustdoc lints allowed below default to `allow` in rustdoc 1.100.0,
// so CI's `-D warnings` never reaches them;
// each allow is deliberate. Lints that default to `warn` are not covered here.
#![allow(rustdoc::missing_crate_level_docs)]
#![allow(rustdoc::private_doc_tests)]
#![allow(rustdoc::unescaped_backticks)]
//! WebFang Core — Core scraping library
//!
//! Contains domain, application, and infrastructure layers for web scraping.
//!
//! # Architecture
//!
//! ```text
//! Domain (entities, errors)
//!     ↓
//! Application (services, use cases)
//!     ↓
//! Infrastructure (HTTP, parsers, converters)
//!     ↓
//! Adapters (detectors, downloaders)
//! ```
//!
//! **Dependency Rule:** Dependencies point inward. Domain never imports frameworks.

// ============================================================================
// Lints
// ============================================================================
#![deny(clippy::correctness)]
#![warn(clippy::suspicious)]
#![warn(clippy::style)]
#![warn(clippy::complexity)]
#![warn(clippy::perf)]
// Specific lint levels go AFTER the group warns above, never before. A group
// mention re-implies its members, and the LAST mention of a lint wins: with
// the two denies below sitting before `warn(clippy::style)` (a group that
// contains both `disallowed_types` and `disallowed_methods`) they were
// silently reset to `warn` for the whole crate (#2392). The test-only
// carve-out `#![cfg_attr(test, allow(clippy::disallowed_methods))]` (#2385)
// must also land AFTER its deny, for the same rule.
#![cfg_attr(not(test), deny(clippy::disallowed_types))]
// Raw process-env mutations must go through webfang_test_utils (#1126,
// #1349). Ungated: the deny covers all non-test code in this crate, inline
// or not. Test builds are exempt from `disallowed_methods` as a whole per
// the blanket test policy of #1951; non-test code keeps the full deny.
#![deny(clippy::disallowed_methods)]
// Blanket test exemption for `disallowed_methods` (#1951), placed after its
// deny per the same last-mention-wins rule. Covers the inline cfg(test)
// spawn sites.
#![cfg_attr(test, allow(clippy::disallowed_methods))]
#![deny(missing_docs)]
#![warn(clippy::undocumented_unsafe_blocks)]
#![allow(clippy::module_name_repetitions)]

// ============================================================================
// Modules
// ============================================================================

pub mod config;
pub mod di;
pub mod error;

pub mod domain;

pub mod adapters;
pub mod application;
pub mod cli;

pub mod extractor;
pub mod infrastructure;

/// Shared test doubles for unit tests (compiled only under `cfg(test)`).
#[cfg(test)]
pub(crate) mod test_fixtures;

// ============================================================================
// Re-exports
// ============================================================================

// Domain layer
pub use domain::{
    ContentType, CrawlError, CrawlErrorCategory, CrawlResult, CrawlerConfig, CrawlerConfigBuilder,
    DiscoveredUrl, DownloadedAsset, ScrapedContent, SessionId, ValidUrl,
};

// Application layer
pub use application::{
    batch::{BatchJob, BatchProcessor, BatchProgress, BatchResult},
    crawl_options::CrawlOptions,
    crawl_site_with_options, crawl_with_sitemap, create_http_client,
    create_http_client_with_config, detect_spa_content, discover_urls_single_fetch,
    extract_content, extract_domain,
    http_client::{HttpClient, HttpClientConfig, HttpError},
    is_allowed, is_excluded, is_internal_link, matches_pattern, scrape_multiple_with_limit,
    scrape_single_url, scrape_with_config, scrape_with_readability, EngineOptions,
    SpaDetectionResult,
};
// #1369: the deprecated shim stays exported at its historical path until
// removal — the lint on the `pub use` itself is inherent to that contract
// (callers must still see the warning at their own use sites).
#[allow(deprecated)]
pub use application::crawl_site;

// Adaptive selector types (feature-gated)
#[cfg(feature = "adaptive-selectors")]
pub use application::adaptive_engine::{AdaptiveRepairOutcome, AdaptiveSelectorEngine};

// Infrastructure layer
pub use infrastructure::{
    converter, crawler,
    export::{jsonl_exporter, state_store, vector_exporter},
    http,
    network::session_pool::{DomainSessionPool, SessionManager, SessionPoolConfig},
    output::file_saver,
    scraper::readability,
};

// Checkpoint types (application layer — consolidated from infrastructure)
pub use application::crawler::checkpoint::{
    BannedDomain, BincodeCheckpoint, CheckpointPath, CheckpointStore, CrawlCheckpoint,
    CURRENT_CHECKPOINT_VERSION,
};

// Adapters
pub use adapters::url_path::{Domain, OutputPath, UrlPath};
pub use infrastructure::user_agent::{get_random_user_agent_from_pool, UserAgentCache};

// Export factory
pub use application::export_factory::{create_exporter, domain_from_url, process_results};

// CLI
pub use cli::{
    config::{
        init_logging_dual, is_no_color, load_config_defaults, should_emit_emoji, ConfigDefaults,
        ConfigLoadError,
    },
    error::{CliError, CliExit},
    summary::ScrapeSummary,
    Args, Commands, Shell,
};

// Observability - includes LogGuard for RAII logging
pub use infrastructure::observability::LogGuard;

// Config types (domain-owned; scripts/check_intra_crate_direction.sh enforces it)
pub use domain::config::{
    AssetNamingStrategy, AutotuningConfig, ConcurrencyConfig, ElasticOverrides, ExportFormat,
    OutputFormat, PipelineOutputFormat, ScraperConfig,
};

// Error and result types
pub use error::{Result, ScraperError};

// File saver
pub use infrastructure::output::file_saver::{save_results, ObsidianOptions};

// URL validation
pub use domain::url_validation::validate_and_parse_url;
