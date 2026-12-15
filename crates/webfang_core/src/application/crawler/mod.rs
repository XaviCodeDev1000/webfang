//! Crawler module — crawling orchestration and result collection
//!
//! This module contains the crawler service and its supporting components.

pub mod bounded_sink;
pub mod checkpoint;
pub mod collector;
pub mod concurrency_level;
pub mod content_sink;
pub(crate) mod crawl_delay;
pub(crate) mod crawl_scheduler;
pub(crate) mod crawl_task;
pub mod crawl_task_ctx;
pub mod discovery;
pub mod engine;
pub(crate) mod origin_floor;
pub(crate) mod ports;
pub mod progress;
pub(crate) mod session;
pub mod sitemap_discovery;
pub mod sitemap_session;
#[cfg(test)]
pub(crate) mod test_gauge;

pub use bounded_sink::{BoundedFileSink, BoundedSinkError, CapturedPageReader};
pub use collector::{ResultsAdapter, ResultsCollector};
pub use concurrency_level::{ConcurrencyLevel, SharedConcurrencyLevel};
pub use content_sink::{CapturedPage, CrawlContentSink, InMemoryContentSink};
pub use discovery::{
    crawl_with_sitemap, discover_urls_single_fetch, extract_content, scrape_single_url,
};
pub use engine::{crawl_site_with_options, EngineOptions};
pub use sitemap_session::crawl_with_sitemap_session;
// Deprecated shims stay exported at their historical paths; the lint on the
// `pub use` itself is inherent to that contract (callers must still see the
// warning at their own use sites).
#[allow(deprecated)]
pub use engine::{crawl_site, crawl_site_capturing};
pub use progress::CrawlProgress;
