//! Crawl error types
//!
//! Following **err-thiserror-for-libraries**: Uses thiserror for library error types.
//! Following **api-non-exhaustive**: Can add variants without breaking changes.
//! Following **clean-architecture**: NO dependencies on reqwest/anyhow (Infra layer)
//!
//! # Architecture Note
//!
//! This error type does NOT contain `reqwest::Error` or `anyhow::Error`.
//! Those are infrastructure details. The Infrastructure layer converts
//! `reqwest::Error` → `CrawlError::Network` and `anyhow::Error` → specific variants.

use thiserror::Error;

mod classify;
mod conversions;

/// WAF detection classification for observability and retry decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WafDetectionKind {
    /// WAF detected via control/response headers
    ControlHeader,
    /// WAF detected via body signature patterns
    BodySignature,
    /// WAF detected via silent JavaScript challenge
    SilentChallenge,
    /// WAF detected via entropy anomaly in response
    EntropyAnomaly,
}

/// Resource type for resource exhaustion errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    /// Sitemap URL count limit
    SitemapUrls,
    /// Sitemap crawl depth limit
    SitemapDepth,
    /// RAM budget limit
    RamBudget,
}

impl std::fmt::Display for ResourceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let label = match self {
            Self::SitemapUrls => "sitemap URLs",
            Self::SitemapDepth => "sitemap depth",
            Self::RamBudget => "RAM budget",
        };
        f.write_str(label)
    }
}

/// Crawl errors
///
/// Following **err-thiserror-for-libraries**: Uses thiserror for library error types.
/// Following **error-classification-matrix**: workspace-internal enum, NOT
/// `#[non_exhaustive]` — every variant must be classified in [`Self::classify`]
/// and in the matrix doc in the same change; the compiler enforces it.
/// Following **clean-architecture**: NO dependencies on reqwest/anyhow (Infra layer)
#[derive(Debug, Error)]
pub enum CrawlError {
    /// Network error during HTTP request
    ///
    /// Note: Does NOT contain reqwest::Error (that's Infra detail).
    /// Infrastructure layer converts reqwest::Error → this variant.
    #[error("network error: {message} (status: {status_code:?})")]
    Network {
        /// Human-readable error description.
        message: String,
        /// HTTP status code if the server responded; `None` for connection failures.
        status_code: Option<u16>,
        /// The original transport error (#2784): without it the cause dies.
        source: Option<crate::domain::error::cause::ErrorSource>,
    },

    /// HTTP error with structured status code and URL
    #[error("HTTP error {status} at {url}")]
    Http {
        /// HTTP status code (e.g. 403, 429, 500)
        status: u16,
        /// URL that triggered the error
        url: String,
        /// The honored `Retry-After` wait in ms when the ladder read one
        /// (#3312 gate feed); `None` when no ask was read.
        retry_after_ms: Option<u64>,
    },

    /// URL parsing error
    #[error("invalid URL: {0}")]
    InvalidUrl(String),

    /// HTML parsing error
    #[error("parse error: {0}")]
    Parse(String),

    /// Maximum depth exceeded
    #[error("maximum depth {max} exceeded at depth {current}")]
    MaxDepthExceeded {
        /// Depth at which the limit was exceeded.
        current: u8,
        /// Configured maximum crawl depth.
        max: u8,
    },

    /// Maximum pages exceeded
    #[error("maximum pages {max} exceeded")]
    MaxPagesExceeded {
        /// Configured maximum page count.
        max: usize,
    },

    /// URL excluded by pattern
    #[error("URL excluded: {0}")]
    UrlExcluded(String),

    /// Invalid content type
    #[error("invalid content type: {0}")]
    InvalidContentType(String),

    /// I/O error
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Internal error (unspecified)
    #[error("internal error: {0}")]
    Internal(String),

    /// Session-derived invalid run description (P6-2 slice 2, matrix row
    /// 33). Surfaces a `CrawlSessionError` build failure: a run that
    /// cannot be described validly fails before any worker spawns, never
    /// falling back to a legacy path. The payload is the rendered session
    /// error ("invalid crawl session: …", "checkpoint unwritable …") so
    /// the cause is not double-prefixed. Maps to `ScraperError::Config`
    /// (exit 78) upstream.
    #[error("{0}")]
    InvalidSession(String),

    /// Sitemap not found during auto-discovery
    #[error("no sitemap found for {0}")]
    SitemapNotFound(String),

    /// Storage error (append-only log corruption, backpressure, serialization)
    #[error("error de almacenamiento: {0}")]
    Storage(String),

    /// Checkpoint serialization/deserialization error
    #[error("checkpoint error: {0}")]
    Checkpoint(String),

    /// Session pool error (connection or lifecycle failure)
    #[error("session pool error: {0}")]
    SessionPool(String),

    /// Discovery error (robots.txt or sitemap auto-discovery failure)
    #[error("discovery error: {0}")]
    Discovery(String),

    /// Download error (fetch failed, SPA detected, or WAF blocked during download)
    ///
    /// Carries the underlying error as `#[source]` so the cause chain is
    /// preserved through `Error::source()` (D4).
    #[error("download error: {0}")]
    Download(#[source] Box<dyn std::error::Error + Send + Sync>),

    // === New variants (Error Map V2) ===
    /// WAF challenge detected during crawl
    #[error("WAF challenge: {provider} ({kind:?}) at {url}")]
    WafChallenge {
        /// Name of the WAF provider (e.g., "Cloudflare", "AWS WAF").
        provider: String,
        /// How the WAF challenge was detected.
        kind: WafDetectionKind,
        /// URL that triggered the WAF challenge.
        url: String,
    },

    /// Retry attempts exhausted for a URL
    #[error("retry exhausted for {url} after {attempts} attempts")]
    RetryExhausted {
        /// URL that failed after exhausting retries.
        url: String,
        /// Total number of attempts made.
        attempts: usize,
    },

    /// Transient HTTP error (5xx, retryable)
    #[error("transient HTTP {status} at {url}")]
    TransientHttp {
        /// HTTP status code (typically 5xx).
        status: u16,
        /// URL that returned the transient error.
        url: String,
        /// The honored `Retry-After` wait in ms when the ladder read one
        /// (#3312 gate feed); `None` when no ask was read.
        retry_after_ms: Option<u64>,
    },

    /// Rate limited with retry-after duration in seconds
    #[error("rate limited, retry after {0}s")]
    RateLimited(u64),

    /// Request timeout — the `Display` text stays `"request timeout"`.
    ///
    /// The classified cause (`ConnectTimeout` / `ReadTimeout`) travels as the
    /// `source` when the producer still holds the transport error (#2841): the
    /// verdict and the `Display` text do not move, the cause is ADDED.
    #[error("request timeout")]
    Timeout {
        /// The classified transport failure, when one is available.
        source: Option<crate::domain::error::cause::ErrorSource>,
    },

    /// Connection error
    ///
    /// The cause travels as the `source` (#2784).
    #[error("connection error: {message}")]
    Connection {
        /// Human-readable message (unchanged from the former tuple payload).
        message: String,
        /// The original transport error, when one is available.
        source: Option<crate::domain::error::cause::ErrorSource>,
    },

    /// Request construction or body-read failure (non-transient)
    ///
    /// Produced when the HTTP request itself cannot be built or its body
    /// cannot be read — as opposed to timeout/connection failures, which are
    /// transient. Maps to `ScraperError::Internal` (InternalFatal).
    #[error("request failed: {0}")]
    RequestFailed(String),

    /// Transport failure that is neither a timeout nor a connection failure.
    ///
    /// The home of the failures the used-to-be `else` branch flattened into
    /// [`Self::RequestFailed`]: the transport error keeps its own text and the
    /// classified cause travels as `source` (#2841).
    #[error("transport error: {message}")]
    Transport {
        /// Human-readable message (the transport error's own text).
        message: String,
        /// The original transport error, when one is available.
        source: Option<crate::domain::error::cause::ErrorSource>,
    },

    /// Resource limit exhausted
    #[error("resource exhausted: {resource:?} limit={limit} actual={actual}")]
    ResourceExhausted {
        /// Which resource limit was hit.
        resource: ResourceKind,
        /// Configured limit value.
        limit: usize,
        /// Actual usage that exceeded the limit.
        actual: usize,
    },

    /// No sitemap found (empty sitemap)
    #[error("no sitemap found")]
    SitemapEmpty,

    /// Sitemap crawl depth exceeded
    #[error("sitemap depth exceeded")]
    SitemapDepthExceeded,

    /// Semaphore exhausted (backpressure)
    #[error("semáforo agotado: no hay permisos disponibles")]
    SemaphoreInanition,

    /// Task cancelled by engine shutdown (#509)
    ///
    /// Control signal, not an operational failure: the crawl engine cancelled
    /// this task while it waited for a rate-limit permit or a resource-governor
    /// permit. Handlers must NOT count it as a crawl error.
    #[error("task cancelled by engine shutdown")]
    Cancelled,

    /// The run ended early (stall, unrecovered pause) with pages already
    /// collected (#2338)
    ///
    /// The run is still FAILED — this variant preserves the #2313 contract
    /// (error exit, checkpoint kept for resume) while carrying the results
    /// the engine had already gathered, so the caller can persist them
    /// instead of discarding completed work. `message` is the rendered
    /// original failure; `partial` is the same summary a successful run
    /// would have returned, truncated to what completed before the end.
    #[error("crawl ended early with partial results: {message}")]
    PartialRun {
        /// Rendered reason the run ended early.
        message: String,
        /// Results collected before the run ended.
        ///
        /// BOXED (#2824): the summary grew a field per taxonomy counter, and
        /// embedding it by value made the whole error — and every `Result`
        /// that carried it — too big to move cheaply (clippy's
        /// `result_large_err`).
        partial: Box<crate::domain::CrawlResult>,
    },
}

impl CrawlError {
    /// A transport `Network` failure with no classified cause (#2784).
    #[must_use]
    pub fn network(message: impl Into<String>, status_code: Option<u16>) -> Self {
        Self::Network {
            message: message.into(),
            status_code,
            source: None,
        }
    }

    /// A timeout whose classified cause is not available.
    #[must_use]
    pub const fn timeout() -> Self {
        Self::Timeout { source: None }
    }

    /// A timeout that keeps the classified cause (#2841).
    #[must_use]
    pub fn timeout_with_cause(source: crate::domain::error::cause::ErrorSource) -> Self {
        Self::Timeout {
            source: Some(source),
        }
    }

    /// An unclassified transport failure (#2841).
    #[must_use]
    pub fn transport(
        message: impl Into<String>,
        source: Option<crate::domain::error::cause::ErrorSource>,
    ) -> Self {
        Self::Transport {
            message: message.into(),
            source,
        }
    }
}

#[cfg(test)]
#[path = "crawl_error_tests.rs"]
mod tests;
