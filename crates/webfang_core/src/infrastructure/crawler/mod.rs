//! Crawler infrastructure module
//!
//! Technical implementations for web crawling:
//! - HTTP client with rate limiting
//! - Link extraction from HTML
//! - Concurrent URL queue
//! - Sitemap parsing (Phase 3)
//! - Resource downloading with byte-weighted semaphore backpressure

pub mod batch_processor;
pub mod binary_utils;
pub mod binary_writer;
pub mod compression_handler;
pub mod http_client;
pub mod link_extractor;
pub mod memory_manager;
pub mod resource_downloader;
pub mod retry_policy;
pub mod robots_utils;
pub mod sitemap_parser;
pub mod url_queue;
pub mod url_validator;

pub use binary_utils::{derive_filename_from_response, parse_content_disposition, percent_decode};
pub use binary_writer::FsBinaryWriter;
pub use http_client::{create_rate_limited_client, fetch_url};
pub use link_extractor::{extract_links, is_internal_link, normalize_url};
pub use resource_downloader::{
    DownloadedResource, PermitGuard, ResourceDownloadConfig, ResourceDownloader,
};
pub use robots_utils::{RobotsFetcher, RobotsRules};
pub use sitemap_parser::{parse_sitemap, resolve_url, SitemapError, SitemapParser, SitemapUrl};
pub use url_queue::UrlQueue;
// UrlSource moved to domain::crawler_port in sub-slice 3.A; infra keeps
// a re-export shim for backwards compatibility (application/* can still
// use `crate::infrastructure::crawler::UrlSource` while migration lands).
pub use crate::domain::crawler_port::UrlSource;
