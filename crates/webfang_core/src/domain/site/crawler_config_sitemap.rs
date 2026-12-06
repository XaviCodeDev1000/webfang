//! Behaviour of [`SitemapConfig`](super::SitemapConfig) — the sitemap
//! discovery-mode type-state (#1162, resto de #1132; adopted #1190).
//!
//! Extracted from `crawler_config.rs` (file-size ratchet): a pure move, so the
//! config file can gain the `honor_crawl_delay` knob without growing past its
//! grandfathered line count. The type and its doc contract stay in
//! `crawler_config.rs`; only its inherent `impl` lives here (legal anywhere in
//! the crate).

use super::SitemapConfig;
use crate::domain::ValidUrl;

impl SitemapConfig {
    /// Collapse the raw pair into the validated mode.
    ///
    /// An explicit URL always implies intent (mirrors the CLI preflight
    /// coercion `sitemap_url.is_some() → use_sitemap = true`): it is parsed
    /// NOW via [`ValidUrl::parse`] instead of failing late in the crawl.
    ///
    /// # Errors
    ///
    /// Returns [`ScraperError::InvalidUrl`](crate::ScraperError::InvalidUrl)
    /// (user-facing message) when the explicit URL is not a valid http(s) URL.
    pub(crate) fn resolve(
        use_sitemap: bool,
        sitemap_url: Option<&str>,
    ) -> crate::error::Result<Self> {
        match (use_sitemap, sitemap_url) {
            (false, None) => Ok(Self::Disabled),
            (_, Some(raw)) => {
                let url = ValidUrl::parse(raw).map_err(|e| {
                    crate::ScraperError::invalid_url(format!(
                        "URL de sitemap inválida {raw:?}: {e}"
                    ))
                })?;
                Ok(Self::Enabled { url: Some(url) })
            },
            (true, None) => Ok(Self::Enabled { url: None }),
        }
    }

    /// Whether sitemap discovery is on.
    #[must_use]
    pub(crate) fn is_enabled(&self) -> bool {
        matches!(self, Self::Enabled { .. })
    }
}
