//! Domain-level errors representing business rule violations.
//!
//! Each variant carries English identifiers for programmatic matching
//! and English `Display` messages for user-facing output.

use thiserror::Error;

/// Domain-level errors representing business rule violations.
///
/// These errors represent domain-level failures that are independent of
/// infrastructure or application concerns. Each variant maps to a
/// `ScraperError` variant via `From` for backward compatibility.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum DomainError {
    /// URL is invalid or cannot be parsed
    #[error("invalid URL: {0}")]
    InvalidUrl(String),

    /// Content extraction failed (e.g., Readability algorithm failure)
    #[error("readability error: {0}")]
    Readability(String),

    /// Asset extraction failed
    #[error("extraction error: {0}")]
    Extraction(String),

    /// Content extraction failed (poor fallback content)
    #[error("extraction failed for {url}: {reason}")]
    ExtractionFailed {
        /// URL that failed
        url: String,
        /// Reason for failure
        reason: String,
    },

    /// URL validation failed
    #[error("URL validation failed: {0}")]
    Validation(String),

    /// Carries the name of a feature that is not available.
    #[error("feature not available: {0}")]
    FeatureGated(String),

    /// Conversion error (HTML to Markdown, YAML, etc.)
    #[error("conversion error: {0}")]
    Conversion(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_domain_error_invalid_url() {
        let err = DomainError::InvalidUrl("empty URL".to_string());
        assert_eq!(err.to_string(), "invalid URL: empty URL");
    }

    #[test]
    fn test_domain_error_extraction_failed() {
        let err = DomainError::ExtractionFailed {
            url: "https://example.com".to_string(),
            reason: "no content".to_string(),
        };
        assert!(err.to_string().contains("example.com"));
        assert!(err.to_string().contains("no content"));
    }

    #[test]
    fn test_domain_error_is_std_error() {
        let err = DomainError::Validation("invalid".to_string());
        let _: &dyn std::error::Error = &err;
    }
}
