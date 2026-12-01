//! The sitemap discovery mode type-state, moved out of `crawler_config.rs`
//! verbatim (file-size ratchet) and re-exported from the parent module so
//! `crate::domain::site::crawler_config::SitemapConfig` keeps resolving.

use crate::domain::ValidUrl;

/// Sitemap discovery mode as a type-state (#1162, resto de #1132; adopted #1190).
///
/// The single home of the `use_sitemap: bool` + `sitemap_url: Option<String>`
/// pair — where `false + Some(..)` was silently ignored and
/// `true + Some("not-a-url")` travelled unchecked into `resolve_sitemap_url`
/// (an explicit URL passed through without parsing, so it failed late at
/// fetch/parse time). The pair is deleted: build the mode with
/// [`SitemapConfig::resolve`] (which parses the explicit URL NOW, at the
/// domain boundary) and read it through [`CrawlerConfig::sitemap_config`].
///
/// Not to be confused with the sitemap-*parser* `SitemapConfig`
/// (pagination/batch knobs in `crate::domain::crawler_port`): this one is
/// the domain discovery-mode decision.
///
/// `pub(crate)` on purpose: the type lives in the private `site::crawler_config`
/// module, so a wider visibility would leak through `CrawlerConfig`'s public
/// interface (`private_interfaces`). Intra-crate consumers resolve it from
/// the projection (CLI) or match on it from the config (discovery).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SitemapConfig {
    /// Sitemap discovery off; the crawler uses DOM link extraction.
    Disabled,
    /// Sitemap discovery on; `url` is an explicitly configured sitemap
    /// ([`ValidUrl`] — scheme-hardened, credentials stripped) or `None` for
    /// auto-discovery from the seed.
    Enabled { url: Option<ValidUrl> },
}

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
