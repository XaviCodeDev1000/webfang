//! Error-variant tests, split out of `crawl_error.rs` by the file-size
//! ratchet (#3312 field growth); same module via `super::*`.

use super::*;
use crate::domain::CrawlResult;

#[test]
fn test_partial_run_classifies_internal_fatal_and_displays_reason() {
    let error = CrawlError::PartialRun {
        message: "crawl stalled: test".to_string(),
        partial: Box::new(CrawlResult::empty()),
    };
    assert!(matches!(
        error.classify(),
        crate::domain::error::ErrorClass::InternalFatal
    ));
    let rendered = error.to_string();
    assert!(rendered.contains("partial results"));
    assert!(rendered.contains("crawl stalled: test"));
}

#[test]
fn test_crawl_error_network_no_reqwest() {
    let error = CrawlError::network("timeout", Some(408));
    assert!(error.to_string().contains("timeout"));
    assert!(error.to_string().contains("408"));
}

#[test]
fn test_crawl_error_network_no_status() {
    let error = CrawlError::network("connection refused", None);
    assert!(error.to_string().contains("connection refused"));
    assert!(error.to_string().contains("None"));
}

#[test]
fn test_crawl_error_io() {
    let io_error = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
    let error = CrawlError::from(io_error);
    assert!(matches!(error, CrawlError::Io(_)));
    assert!(error.to_string().contains("file not found"));
}

#[test]
fn test_crawl_error_semaphore_inanition() {
    let error = CrawlError::SemaphoreInanition;
    assert!(error.to_string().contains("semaphore exhausted"));
}

#[test]
fn test_crawl_error_cancelled_display() {
    let error = CrawlError::Cancelled;
    assert_eq!(error.to_string(), "task cancelled by engine shutdown");
}

#[test]
fn test_crawl_error_internal() {
    let error = CrawlError::Internal("something went wrong".to_string());
    assert!(error.to_string().contains("something went wrong"));
}

#[test]
fn test_crawl_error_storage_display() {
    let error = CrawlError::Storage("archivo corrupto".to_string());
    assert!(
        error.to_string().contains("error de almacenamiento"),
        "expected Storage display to contain 'error de almacenamiento', got: {error}"
    );
    assert!(error.to_string().contains("archivo corrupto"));
}

#[test]
fn test_crawl_error_storage_empty_message() {
    let error = CrawlError::Storage(String::new());
    assert!(error.to_string().contains("error de almacenamiento"));
}

#[test]
fn test_crawl_error_display_all_variants() {
    let error = CrawlError::InvalidUrl("bad-url".to_string());
    assert!(error.to_string().contains("bad-url"));

    let error = CrawlError::Parse("html parse failed".to_string());
    assert!(error.to_string().contains("html parse failed"));

    let error = CrawlError::RateLimited(60);
    assert!(error.to_string().contains("60"));

    let error = CrawlError::MaxDepthExceeded { current: 5, max: 3 };
    assert_eq!(error.to_string(), "maximum depth 3 exceeded at depth 5");

    let error = CrawlError::MaxPagesExceeded { max: 100 };
    assert_eq!(error.to_string(), "maximum pages 100 exceeded");

    let error = CrawlError::UrlExcluded("https://evil.com".to_string());
    assert!(error.to_string().contains("evil.com"));

    let error = CrawlError::InvalidContentType("image/png".to_string());
    assert!(error.to_string().contains("image/png"));
}

#[test]
fn test_crawl_error_checkpoint() {
    let error = CrawlError::Checkpoint("json decode failed".to_string());
    assert!(error.to_string().contains("checkpoint error"));
    assert!(error.to_string().contains("json decode failed"));
}

#[test]
fn test_crawl_error_session_pool() {
    let error = CrawlError::SessionPool("pool exhausted".to_string());
    assert!(error.to_string().contains("session pool error"));
    assert!(error.to_string().contains("pool exhausted"));
}

#[test]
fn test_crawl_error_discovery() {
    let error = CrawlError::Discovery("robots.txt unreachable".to_string());
    assert!(error.to_string().contains("discovery error"));
    assert!(error.to_string().contains("robots.txt unreachable"));
}

#[test]
fn test_crawl_error_download() {
    let error = CrawlError::Download(Box::new(std::io::Error::new(
        std::io::ErrorKind::ConnectionReset,
        "connection reset",
    )));
    assert!(error.to_string().contains("download error"));
    assert!(error.to_string().contains("connection reset"));
}

#[test]
fn test_crawl_error_waf_challenge() {
    let error = CrawlError::WafChallenge {
        provider: "Cloudflare".to_string(),
        kind: WafDetectionKind::BodySignature,
        url: "https://example.com".to_string(),
    };
    assert!(error.to_string().contains("Cloudflare"));
    assert!(error.to_string().contains("example.com"));
}

#[test]
fn test_crawl_error_retry_exhausted() {
    let error = CrawlError::RetryExhausted {
        url: "https://example.com".to_string(),
        attempts: 3,
    };
    assert!(error.to_string().contains("retry exhausted"));
    assert!(error.to_string().contains("3"));
}

#[test]
fn test_crawl_error_transient_http() {
    let error = CrawlError::TransientHttp {
        status: 503,
        url: "https://example.com".to_string(),
        retry_after_ms: None,
    };
    assert!(error.to_string().contains("503"));
}

#[test]
fn test_crawl_error_rate_limited() {
    let error = CrawlError::RateLimited(30);
    assert!(error.to_string().contains("30"));
}

#[test]
fn test_crawl_error_timeout() {
    let error = CrawlError::timeout();
    assert!(error.to_string().contains("timeout"));
}

#[test]
fn test_crawl_error_connection() {
    let error = CrawlError::Connection {
        message: "refused".to_string(),
        source: None,
    };
    assert!(error.to_string().contains("connection error"));
    assert!(error.to_string().contains("refused"));
}

#[test]
fn test_crawl_error_resource_exhausted() {
    let error = CrawlError::ResourceExhausted {
        resource: ResourceKind::RamBudget,
        limit: 1024,
        actual: 2048,
    };
    assert!(error.to_string().contains("RamBudget"));
    assert!(error.to_string().contains("1024"));
    assert!(error.to_string().contains("2048"));
}

#[test]
fn test_resource_kind_display() {
    // EC-RESOURCE-DISPLAY: human-friendly Display per variant.
    assert_eq!(ResourceKind::SitemapUrls.to_string(), "sitemap URLs");
    assert_eq!(ResourceKind::SitemapDepth.to_string(), "sitemap depth");
    assert_eq!(ResourceKind::RamBudget.to_string(), "RAM budget");

    // ResourceExhausted must keep rendering the resource via Debug
    // (`{resource:?}`), so the machine-readable variant name stays in the
    // error string even though Display now exists (type-display-vs-debug).
    let error = CrawlError::ResourceExhausted {
        resource: ResourceKind::RamBudget,
        limit: 1024,
        actual: 2048,
    };
    assert!(
        error.to_string().contains("RamBudget"),
        "ResourceExhausted must keep Debug rendering of the resource: {error}"
    );
}

#[test]
fn test_crawl_error_sitemap_empty() {
    let error = CrawlError::SitemapEmpty;
    assert!(error.to_string().contains("no sitemap found"));
}

#[test]
fn test_crawl_error_sitemap_depth_exceeded() {
    let error = CrawlError::SitemapDepthExceeded;
    assert!(error.to_string().contains("sitemap depth exceeded"));
}

#[test]
fn test_crawl_error_sitemap_not_found() {
    let error = CrawlError::SitemapNotFound("https://example.com".to_string());
    assert!(error.to_string().contains("no sitemap found"));
    assert!(error.to_string().contains("example.com"));
}

#[test]
fn test_http_error_to_crawl_error_conversion() {
    let http_err = crate::domain::http_error::HttpError::Forbidden;
    let crawl_err: CrawlError = http_err.into();
    assert!(matches!(crawl_err, CrawlError::Http { status: 403, .. }));
}

#[test]
fn test_http_error_rate_limited_to_crawl_error() {
    let http_err = crate::domain::http_error::HttpError::RateLimited(60);
    let crawl_err: CrawlError = http_err.into();
    assert!(matches!(crawl_err, CrawlError::RateLimited(60)));
}

#[test]
fn test_http_error_timeout_to_crawl_error() {
    let http_err = crate::domain::http_error::HttpError::timeout();
    let crawl_err: CrawlError = http_err.into();
    assert!(matches!(crawl_err, CrawlError::Timeout { .. }));
}

#[test]
fn test_http_error_waf_to_crawl_error() {
    let http_err = crate::domain::http_error::HttpError::WafChallenge("CF".to_string());
    let crawl_err: CrawlError = http_err.into();
    assert!(matches!(
        crawl_err,
        CrawlError::WafChallenge {
            provider,
            kind: WafDetectionKind::BodySignature,
            ..
        } if provider == "CF"
    ));
}
