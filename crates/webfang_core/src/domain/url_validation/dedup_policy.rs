//! The run's ONE dedup identity: the query policy and the key function that
//! every dedup surface derives from (issue #3185, S2/S4).
//!
//! Moved out of `url_validation.rs` unchanged (file-size ratchet): the
//! definitions below are verbatim, re-exported from the parent module so
//! `crate::domain::url_validation::{DedupQueryPolicy, dedup_key}` keeps
//! resolving.

use super::RemoveQueryParameters;

/// The ONE query policy the dedup identity of a run uses (issue #3185).
///
/// Every place that decides whether two URLs are the same document — the
/// frontier ([`crate::infrastructure::crawler::UrlQueue`]), the visited set
/// ([`crate::application::UrlDeduplicator`]), the resume gate
/// ([`crate::application::resume::filter_committed`]) and the record keys the
/// export writes — reads THIS value. None of them may decide the identity on
/// its own: a caller that keeps its own query literal is the defect S2
/// removes, because the value that produced a stored key and the value that
/// looks it up must be the same one.
///
/// The default is [`Self::Drop`] (today's bytes, S3). [`Self::Keep`] is the
/// opt-in that makes `/list?page=1` and `/list?page=2` two documents — which
/// changes stored keys, so a store records the policy that produced its keys
/// and a run that finds a different one reports it before driving (S4).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DedupQueryPolicy {
    /// Query strings are removed from the dedup identity (the default).
    #[default]
    Drop,
    /// Query strings stay part of the dedup identity.
    Keep,
}

impl DedupQueryPolicy {
    /// The label `drop` — the value the state envelope and every event print.
    pub const DROP_LABEL: &'static str = "drop";
    /// The label `keep`.
    pub const KEEP_LABEL: &'static str = "keep";

    /// Both values, in the order the CLI lists them.
    pub const ALL: [Self; 2] = [Self::Drop, Self::Keep];

    /// The stable label for logs, events and the state envelope.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Drop => Self::DROP_LABEL,
            Self::Keep => Self::KEEP_LABEL,
        }
    }

    /// The `url-normalize` removal policy this identity implies.
    ///
    /// THE single mapping from the typed policy to the normalizer argument:
    /// no caller may spell `RemoveQueryParameters` for a dedup key again.
    #[must_use]
    pub fn query_removal(self) -> RemoveQueryParameters {
        match self {
            Self::Drop => RemoveQueryParameters::All,
            Self::Keep => RemoveQueryParameters::None,
        }
    }
}

impl std::fmt::Display for DedupQueryPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for DedupQueryPolicy {
    type Err = String;

    fn from_str(raw: &str) -> std::result::Result<Self, Self::Err> {
        match raw {
            Self::DROP_LABEL => Ok(Self::Drop),
            Self::KEEP_LABEL => Ok(Self::Keep),
            other => Err(format!(
                "'{other}' is not a dedup query policy (expected `drop` or `keep`)"
            )),
        }
    }
}

/// The dedup identity of one URL under `policy`.
///
/// THE key a page is queued, deduplicated, stored and skipped under. The
/// `strip_www` unification and the `/index.html` collapse are identity rules
/// that predate the query policy and are not configurable here.
///
/// # Examples
///
/// ```
/// use webfang_core::domain::url_validation::{dedup_key, DedupQueryPolicy};
///
/// assert_eq!(
///     dedup_key("https://www.example.com/list?page=2", DedupQueryPolicy::Drop),
///     "https://example.com/list"
/// );
/// assert_eq!(
///     dedup_key("https://www.example.com/list?page=2", DedupQueryPolicy::Keep),
///     "https://example.com/list?page=2"
/// );
/// ```
#[inline]
#[must_use]
pub fn dedup_key(url: &str, policy: DedupQueryPolicy) -> String {
    normalize_url(
        url,
        &NormalizeConfig {
            strip_www: true,
            query_policy: policy.query_removal(),
        },
    )
}

/// Normalize a URL (remove fragments, strip www, remove default ports, etc.)
///
/// This is the **canonical** URL normalizer for the scraper. All URL
/// normalization should go through this function. It lives in the domain layer
/// so both the application deduplicators and the infrastructure crawlers share
/// one canonical form for URL equivalence — two URLs that normalize to the same
/// string are treated as the same document (#517).
///
/// Options:
/// - `strip_hash: true` — removes URL fragments (`#section`)
/// - `strip_www` — removes `www.` prefix when `true` (caller controls behavior)
/// - `remove_trailing_slash: false` — preserves trailing slashes on nested
///   paths (`/page/` stays distinct from `/page`); a bare root is still
///   canonicalized to `https://host` by url-normalize
/// - `remove_query_parameters: All` — strips query strings for dedup
/// - `sort_query_parameters: true` — consistent ordering
///
/// After normalization, a trailing `/index.html` or `/index.htm` path segment
/// is collapsed to `/` (case-insensitive, idempotent) so the same document is
/// not stored under two URLs.
///
/// Non-URLs (strings without a `://` scheme) are returned unchanged — a bare
/// `not-a-valid-url` is never coerced into `http://not-a-valid-url`.
///
/// # Arguments
///
/// Configuration for [`normalize_url`].
///
/// The URL rewriter must PRESERVE query strings on the URL that is actually
/// fetched (the query is part of the resource identity — e.g. paginated
/// `/list?page=N`), while the canonical (query-stripped) form is only used as a
/// dedup key. `NormalizeConfig` makes that intent injectable instead of
/// hard-coding `RemoveQueryParameters::All` for every call site.
///
/// * `strip_www` — if `true`, removes the `www.` prefix.
/// * `query_policy` — controls query-parameter removal. Use `All` for a dedup
///   key, `None` to preserve the query for fetching (issue #651).
pub struct NormalizeConfig {
    /// If `true`, removes the `www.` prefix (e.g. `www.example.com` → `example.com`).
    pub strip_www: bool,
    /// Query-parameter removal policy. `All` produces a canonical dedup key;
    /// `None` preserves the query string for fetching.
    pub query_policy: RemoveQueryParameters,
}

/// Normalize a URL to a canonical form.
///
/// # Arguments
///
/// * `url` - URL to normalize
/// * `config` - [`NormalizeConfig`] controlling `www` stripping and query handling
///
/// # Examples
///
/// ```
/// use webfang_core::domain::url_validation::{normalize_url, NormalizeConfig};
/// use url_normalize::RemoveQueryParameters;
///
/// let dedup = NormalizeConfig { strip_www: true, query_policy: RemoveQueryParameters::All };
/// assert_eq!(
///     normalize_url("https://example.com/page#section", &dedup),
///     "https://example.com/page"
/// );
/// assert_eq!(
///     normalize_url("https://www.example.com/page", &dedup),
///     "https://example.com/page"
/// );
///
/// let keep_query = NormalizeConfig { strip_www: true, query_policy: RemoveQueryParameters::None };
/// assert_eq!(
///     normalize_url("https://example.com/collection?page=1", &keep_query),
///     "https://example.com/collection?page=1"
/// );
///
/// assert_eq!(
///     normalize_url("https://example.com:443/page", &dedup),
///     "https://example.com/page"
/// );
/// assert_eq!(
///     normalize_url("https://example.com/index.html", &dedup),
///     "https://example.com"
/// );
/// ```
#[inline]
#[must_use]
pub fn normalize_url(url: &str, config: &NormalizeConfig) -> String {
    use url_normalize::{normalize_url as normalize, Options};

    // Non-URLs (no scheme) should not be normalized — return as-is.
    // This prevents "not-a-valid-url" → "http://not-a-valid-url" conversion.
    if !url.contains("://") {
        return url.to_string();
    }

    // RemoveQueryParameters is neither Copy nor Clone (the `List` variant owns a
    // Box<dyn Fn>), so an owned copy must be reconstructed from the borrowed
    // config. None/All round-trip exactly; `List` is never used by any caller,
    // so it falls back to All for the URL-rewriter path.
    let query_policy = match config.query_policy {
        RemoveQueryParameters::None => RemoveQueryParameters::None,
        RemoveQueryParameters::All => RemoveQueryParameters::All,
        RemoveQueryParameters::List(_) => RemoveQueryParameters::All,
    };

    let opts = Options {
        strip_hash: true,
        remove_trailing_slash: false,
        remove_query_parameters: query_policy,
        sort_query_parameters: true,
        strip_www: config.strip_www,
        force_https: false,
        ..Options::default()
    };

    // url-normalize handles WHATWG preprocessing (control chars, backslashes,
    // trailing whitespace) and produces idempotent output.
    let normalized = normalize(url, &opts).unwrap_or_else(|_| url.to_string());

    // Collapse /index.html and /index.htm to / so the same document is not
    // stored under two URLs (idempotent, case-insensitive).
    collapse_index_path(&normalized)
}

/// Collapse a trailing `/index.html` or `/index.htm` path segment to `/`.
///
/// Many servers serve identical content at both `/` and `/index.html`;
/// collapsing them lets the crawler deduplicate what would otherwise be two
/// URLs pointing at the same document.
///
/// Guarantees:
/// - Case-insensitive filename match (`/Index.HTML` collapses too).
/// - Idempotent — an already-collapsed `/` path is returned unchanged.
/// - Anchored on a `/` segment boundary, so `/my-index.html` is NOT collapsed.
/// - Only `index.html` / `index.htm` — never `/index.php`, `/default.aspx`, etc.
///
/// If the normalized URL cannot be re-parsed, it is returned unchanged.
#[inline]
#[must_use]
fn collapse_index_path(url: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(url) else {
        return url.to_string();
    };

    let lower = parsed.path().to_ascii_lowercase();
    let collapsed = lower
        .strip_suffix("/index.html")
        .or_else(|| lower.strip_suffix("/index.htm"))
        .map(|parent| format!("{parent}/"));

    match collapsed {
        Some(new_path) => {
            parsed.set_path(&new_path);
            let mut result = parsed.to_string();
            // The `url` crate serializes a root path as "https://host/", but
            // url-normalize canonicalizes a bare root to "https://host" (no
            // slash). Mirror that so "/" and "/index.html" produce the SAME
            // string and deduplicate (#344). Nested paths keep their slash.
            if parsed.path() == "/" {
                result.pop();
            }
            result
        },
        None => url.to_string(),
    }
}
