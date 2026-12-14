//! Infrastructure layer errors
//!
//! Errors for HTTP, network, persistence, and other infrastructure concerns.

use thiserror::Error;

/// Infrastructure-level errors representing external system failures.
///
/// These errors represent failures in infrastructure components (HTTP,
/// persistence, ingestion) that are independent of business logic.
#[derive(Error, Debug)]
pub enum InfraError {
    /// HTTP request failed with a status code
    #[error("http error {status} accessing {url}")]
    Http {
        /// The HTTP status code
        status: u16,
        /// The URL that was being accessed
        url: String,
    },

    /// Network error (connection failed, timeout, etc.)
    #[error("network error: {0}")]
    Network(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// Middleware error reported by the HTTP stack (e.g., retry failures)
    #[error("middleware error: {0}")]
    Middleware(String),

    /// WAF/CAPTCHA challenge detected in HTTP 200 response
    #[error("WAF/CAPTCHA detected in {url}: {provider}")]
    WafBlocked {
        /// URL that was blocked
        url: String,
        /// Detected WAF provider (e.g., "Cloudflare", "DataDome", "reCAPTCHA")
        provider: String,
    },

    /// Asset download failed
    #[error("Download error: {0}")]
    Download(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// Global download timeout (30s)
    #[error("download exceeded the global time limit of 30 seconds")]
    GlobalTimeout,

    /// Slowloris attack detected (per-chunk timeout)
    #[error("download exceeded inactivity timeout of 5 seconds per chunk")]
    SlowlorisTimeout,

    /// Payload exceeded 25MB limit
    #[error("resource exceeded size limit of 25 MB")]
    PayloadTooLarge,

    /// Semaphore exhausted (backpressure)
    #[error("semaphore exhausted: no permits available")]
    SemaphoreInanition,

    /// Persistence error (SQLite storage layer)
    #[error("Persistence error: {0}")]
    Persistence(String),

    /// Elastic ingestion pipeline error
    #[error("Ingestion error: {0}")]
    Ingestion(String),

    /// HTTP/2 configuration error (ALPN, settings, or handshake failure)
    #[error("HTTP/2 configuration error: {0}")]
    H2Config(String),

    /// URL parse error
    #[error("URL parse error: {0}")]
    UrlParse(#[from] url::ParseError),

    /// I/O error (file system, etc.)
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Feature not compiled in (e.g. chromium disabled) — typed Display.
    #[error("feature unavailable: {0}")]
    FeatureGated(String),
}

impl From<crate::infrastructure::downloader::DownloadError> for InfraError {
    fn from(err: crate::infrastructure::downloader::DownloadError) -> Self {
        match err {
            crate::infrastructure::downloader::DownloadError::FeatureGated(msg) => {
                InfraError::FeatureGated(msg)
            },
            other => InfraError::Download(Box::new(other)),
        }
    }
}

#[cfg(test)]
#[allow(clippy::io_other_error)]
mod tests {
    use super::*;

    #[test]
    fn test_infra_error_http() {
        let err = InfraError::Http {
            status: 404,
            url: "https://example.com".to_string(),
        };
        assert!(err.to_string().contains("404"));
        assert!(err.to_string().contains("example.com"));
    }

    #[test]
    fn test_infra_error_network() {
        let err = InfraError::Network(Box::new(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused,
            "connection refused",
        )));
        assert!(err.to_string().contains("connection refused"));
        assert!(err.to_string().contains("network error"));
    }

    #[test]
    fn test_infra_error_waf_blocked() {
        let err = InfraError::WafBlocked {
            url: "https://example.com".to_string(),
            provider: "Cloudflare".to_string(),
        };
        assert!(err.to_string().contains("example.com"));
        assert!(err.to_string().contains("Cloudflare"));
    }

    #[test]
    fn test_infra_error_global_timeout() {
        let err = InfraError::GlobalTimeout;
        assert!(err.to_string().contains("30 seconds"));
    }

    #[test]
    fn test_infra_error_is_std_error() {
        let err = InfraError::Network(Box::new(std::io::Error::new(
            std::io::ErrorKind::Other,
            "test",
        )));
        let _: &dyn std::error::Error = &err;
    }
}
