//! MCP parameter structs — shared request parameter types
//!
//! These structs define the input parameters for MCP tool invocations.
//!
//! Every tool-parameter struct in this module carries
//! `#[serde(deny_unknown_fields)]` and, except `ValidateUrlParams` (its tool
//! reports invalid URLs as a JSON payload, not a protocol error) and the
//! zero-argument `ListWafProvidersParams`/`GetScrapeMetricsParams` (no
//! fields to validate), a `validate()` method.

use rmcp::ErrorData as McpError;
use schemars::JsonSchema;
use serde::Deserialize;
use webfang_core::domain::options_spec::{self as options_spec, export};
use webfang_core::domain::ValidUrl;

use crate::mcp_server::validation::{
    invalid_params_with_reason, require_max_len, require_max_value_u64, require_non_empty,
    require_one_of, require_range_u64, require_safe_domain, require_safe_filename,
    require_safe_name, require_safe_path, require_safe_path_allow_absolute, require_safe_seed,
    MAX_BLOB_LEN, MAX_URL_LEN, REASON_EMPTY, REASON_MALFORMED, REASON_NOT_IN_ALLOWED_SET,
    REASON_OUT_OF_RANGE,
};

/// A URL parsed and hardened EXACTLY ONCE, at the MCP deserialization
/// boundary (#1116).
///
/// It wraps the domain [`ValidUrl`] newtype, so the #675 hardening runs at
/// the edge: `data:`/`blob:`/`file:`/`ftp:` schemes are rejected and
/// embedded `user:pass@` credentials are stripped by `ValidUrl::parse`
/// BEFORE any handler body executes. Previously every URL field was a raw
/// `String` validated imperatively by `params.validate()` (which used
/// `require_http_url`, NOT `ValidUrl`), and each handler then RE-PARSED the
/// string with `url::Url::parse` — a double parse per request that also
/// bypassed the credential strip, so `user:pass@host` could reach logs,
/// frontmatter and exports.
///
/// Deserialization runs through `TryFrom<String>` over the JSON tool
/// arguments. On failure, rmcp 1.8.0 wraps the error in a `CallToolResult`
/// with `isError: true` (its router's `into_tool_argument_error`), NOT a
/// JSON-RPC `-32602`, so the Spanish `ValidUrl` reason reaches the client as
/// content text. `params_rejection_test` pins that shape: rejected before any
/// fetch, with a reason naming the scheme.
///
/// Following **api-parse-dont-validate** and the repo's own
/// [`crate::mcp_server::validation::SanitizedFilename`] newtype.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct McpUrl(ValidUrl);

impl McpUrl {
    /// The parsed `url::Url` — what the SSRF guard and fetch ports consume.
    #[must_use]
    pub fn as_url(&self) -> &url::Url {
        self.0.as_url()
    }

    /// The URL string (already credential-stripped by `ValidUrl`).
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Consume into the inner domain newtype.
    #[must_use]
    pub fn into_inner(self) -> ValidUrl {
        self.0
    }
}

impl std::fmt::Display for McpUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl TryFrom<String> for McpUrl {
    type Error = McpError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        // Preserve the wire-level length cap `require_http_url` enforced,
        // then apply the domain hardening (scheme allow-list + credential
        // strip) — the single parse this type exists to guarantee.
        require_max_len("url", &s, MAX_URL_LEN)?;
        // `ValidUrl` collapses "unparseable" and "scheme not http(s)" into one
        // `ScraperError::InvalidUrl`, and the taxonomy is deliberately coarse,
        // so both land on `malformed`: the slug says the URL is not acceptable,
        // and the message still names the real cause. Splitting them would mean
        // string-matching the error, which is exactly the brittleness the
        // machine-readable reason exists to remove.
        ValidUrl::parse(&s)
            .map(McpUrl)
            .map_err(|e| invalid_params_with_reason("url", e.to_string(), REASON_MALFORMED))
    }
}

impl std::str::FromStr for McpUrl {
    type Err = McpError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::try_from(s.to_string())
    }
}

// The wire representation is a plain string
// (`{"type":"string","format":"uri"}`).
impl JsonSchema for McpUrl {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("McpUrl")
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "format": "uri",
        })
    }
}

impl serde::Serialize for McpUrl {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

/// Accepted `format` values for the export tools, derived from the
/// OptionsSpec SSOT (`export::EXPORT_FORMAT`) — the same closed set the CLI
/// `--export-format` flag accepts. Never duplicated as a literal here.
#[must_use]
fn export_formats() -> &'static [&'static str] {
    export::EXPORT_FORMAT.enum_variants().unwrap_or(&[])
}

/// THE single enforcement point for the MCP `max_pages` parameter, shared
/// by `crawl_site` and `scrape_with_options` (#940): bounds come from the
/// OptionsSpec SSOT (`crawler::MAX_PAGES`) via its `check_bound` policy.
/// `check_bound` returns a typed [`BoundError`](webfang_core::domain::options_spec::BoundError) (issue #948 F7) — no
/// re-comparison of the value, no policy re-access, the MCP-stable wording
/// renders directly from the variant.
///
/// # Errors
/// Returns `McpError::invalid_params` when `value` violates the spec's
/// inclusive bounds.
pub(crate) fn validate_max_pages(value: u32) -> Result<(), McpError> {
    let raw = u64::from(value);
    if let Err(bound) = options_spec::crawler::MAX_PAGES.check_bound(raw) {
        return Err(invalid_params_with_reason(
            "max_pages",
            bound.to_string(),
            REASON_OUT_OF_RANGE,
        ));
    }
    Ok(())
}

/// THE single enforcement point for the MCP `max_depth` parameter of
/// `crawl_site` (#940 F3, #948 F7): bounds come exclusively from the
/// OptionsSpec SSOT (`crawler::MAX_DEPTH`) via its `check_bound` policy.
/// The typed [`BoundError`](webfang_core::domain::options_spec::BoundError) carries the bound as data so the
/// MCP-stable wording renders without re-comparing the value or
/// re-reading the policy.
///
/// # Errors
/// Returns `McpError::invalid_params` when `value` violates the spec's
/// inclusive bounds.
pub(crate) fn validate_max_depth(value: u64) -> Result<(), McpError> {
    if let Err(bound) = options_spec::crawler::MAX_DEPTH.check_bound(value) {
        return Err(invalid_params_with_reason(
            "max_depth",
            bound.to_string(),
            REASON_OUT_OF_RANGE,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod ssot_tests {
    /// Test helper: build an `McpUrl` from a KNOWN-VALID http(s) string.
    fn vu(s: &str) -> super::McpUrl {
        s.parse().expect("test url must be valid http(s)")
    }

    use webfang_core::domain::options_spec;

    /// The SSOT accessor must yield the export variants; guards against the
    /// spec entry silently losing its Enum kind (which would empty this set).
    #[test]
    fn export_formats_derive_from_options_spec() {
        assert_eq!(super::export_formats(), &["jsonl", "vector", "auto"][..]);
    }

    /// Both `max_pages` parameters enforce the shared spec bounds: 0 is below
    /// the inclusive minimum, 100_001 above the inclusive cap — both rejected.
    #[test]
    fn max_pages_bounds_are_enforced_for_both_tools() {
        let crawl = super::CrawlSiteParams {
            url: vu("https://example.com"),
            max_depth: None,
            max_pages: Some(0),
            js_strategy: None,
            session_pool: None,
            checkpoint_dir: None,
        }
        .validate();
        assert!(crawl.is_err(), "crawl_site max_pages 0 must be rejected");
        let scrape = super::ScrapeWithOptionsParams {
            url: vu("https://example.com"),
            max_pages: Some(0),
            download_images: None,
            download_documents: None,
            selector: None,
            ignore_robots: None,
        }
        .validate();
        assert!(
            scrape.is_err(),
            "scrape_with_options max_pages 0 must be rejected"
        );
        let over = super::validate_max_pages(100_001);
        assert!(
            over.is_err(),
            "max_pages 100_001 must be rejected: {over:?}"
        );
    }

    /// Inclusive boundaries accept; violation messages keep today's stable
    /// MCP wording rendered from the spec bounds (no CLI flag names).
    #[test]
    fn max_pages_boundaries_accept_and_messages_stay_stable() {
        assert_eq!(super::validate_max_pages(1), Ok(()));
        assert_eq!(super::validate_max_pages(100_000), Ok(()));

        let err = super::validate_max_pages(0).expect_err("below minimum must fail");
        assert!(matches!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS));
        assert!(
            err.message.contains("must be at least 1"),
            "below-min message must keep today's wording, got: {err:?}"
        );

        let err = super::validate_max_pages(100_001).expect_err("above cap must fail");
        assert!(
            err.message.contains("must be at most 100000"),
            "above-cap message must keep today's wording, got: {err:?}"
        );
    }

    /// `max_depth` boundaries flow through `crawler::MAX_DEPTH`: zero
    /// stays valid (seed-only semantics) and the cap is accepted.
    #[test]
    fn max_depth_zero_and_cap_accept() {
        assert_eq!(super::validate_max_depth(0), Ok(()), "0 = seed-only crawl");
        assert_eq!(
            super::CrawlSiteParams {
                url: vu("https://example.com"),
                max_depth: Some(0),
                max_pages: None,
                js_strategy: None,
                session_pool: None,
                checkpoint_dir: None,
            }
            .validate(),
            Ok(())
        );
    }

    /// Drift-killer (#940 F3): the MCP rejection boundary is COMPUTED FROM
    /// the spec entry at runtime. Changing the spec cap moves the MCP
    /// boundary with it — a reintroduced duplicated literal would fail
    /// this test instead of silently disagreeing with the SSOT.
    #[test]
    fn max_depth_validation_boundary_follows_the_spec_cap() {
        let options_spec::ValueKind::Uint {
            policy: Some(policy),
        } = options_spec::crawler::MAX_DEPTH.kind
        else {
            panic!("crawler::MAX_DEPTH must carry its numeric policy");
        };
        let cap = policy.max.expect("MAX_DEPTH must record the shared cap");

        // Exactly at the spec cap: accepted.
        assert_eq!(super::validate_max_depth(cap), Ok(()));
        // One past the spec cap: rejected with the stable MCP wording
        // rendered from the SAME bound — not from a local literal.
        let err =
            super::validate_max_depth(cap + 1).expect_err("one past the spec cap must be rejected");
        assert!(matches!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS));
        assert!(
            err.message
                .contains(format!("must be at most {cap}").as_str()),
            "message must render the spec cap, got: {err:?}"
        );
    }

    /// The user-facing message keeps TODAY'S exact wording ("must be at
    /// most 10") — identical to what `require_max_value_u64` emitted
    /// before the spec routing (#940 F3).
    #[test]
    fn max_depth_message_keeps_todays_mcp_wording() {
        let err = super::validate_max_depth(11).expect_err("above cap must fail");
        assert_eq!(err.message, "must be at most 10");
        assert!(matches!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS));
    }
}

/// Parameters for the `scrape_url` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct ScrapeUrlParams {
    /// URL to scrape (must start with http:// or https://)
    pub url: McpUrl,
}

impl ScrapeUrlParams {
    /// `url` is parsed and hardened at the deserialization boundary by `McpUrl`.
    ///
    /// # Errors
    /// Never returns an error.
    pub fn validate(&self) -> Result<(), McpError> {
        // The URL is already parsed and hardened at the deserialization
        // boundary by `McpUrl` (#1116) — nothing imperative left to check.
        Ok(())
    }
}

/// Parameters for the `scrape_with_options` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct ScrapeWithOptionsParams {
    /// URL to scrape
    pub url: McpUrl,
    /// Maximum pages to crawl (default: 1)
    pub max_pages: Option<u32>,
    /// Download images if found (default: false)
    pub download_images: Option<bool>,
    /// Download documents if found (default: false)
    pub download_documents: Option<bool>,
    /// CSS selector for content extraction (default: "body").
    ///
    /// When provided, the scraper extracts only the HTML matching this
    /// selector. If the selector matches zero elements or is invalid, the
    /// full page HTML is returned with a diagnostic explaining the failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    /// Bypass the robots.txt check for this request (default: false).
    ///
    /// When false or omitted, the scrape is rejected with an error when the
    /// target site's robots.txt disallows the URL (#697).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_robots: Option<bool>,
}

impl ScrapeWithOptionsParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` is not a valid http(s) URL,
    /// `selector` exceeds 1024 bytes, or `max_pages` violates the shared spec
    /// bounds (`crawler::MAX_PAGES`, 1..=100_000).
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        if let Some(sel) = &self.selector {
            require_max_len("selector", sel, 1024)?;
        }
        if let Some(p) = self.max_pages {
            validate_max_pages(p)?;
        }
        Ok(())
    }
}

/// Bounds enforced for `scrape_batch`'s `concurrency` (#1294 NS-04).
///
/// Single source for the validator and for the schema bridge: the derive publishes
/// `"minimum": 0` for a `usize`, which is a value this validator must reject —
/// `concurrency: 0` deadlocked `buffer_unordered(0)` (#597).
pub const CONCURRENCY_MIN: usize = 1;

/// Upper bound of [`CONCURRENCY_MIN`]'s pair; beyond it a batch adds no throughput
/// and only competes for the category semaphore.
pub const CONCURRENCY_MAX: usize = 64;

/// Upper bound of `urls` in ONE `scrape_batch` call (#1611 F7).
///
/// F7 of the admission-control audit: `validate()` rejected only an EMPTY
/// array, so one call could carry an unbounded list. The whole array is
/// deserialized before any check runs (every element is already a parsed,
/// hardened [`McpUrl`], #1116) and the handler then hands it to
/// `scrape_multiple_with_limit_paced` in a single call, so one request claims
/// the shared category semaphore, the pre-fetch pacing budget, and a response
/// holding EVERY page's content.
///
/// 100 is picked so a legitimate frame can never be refused by the transport:
/// 100 × [`MAX_URL_LEN`] (8 KiB) = 800 KiB stays under the stdio
/// per-line cap of the binary (`MAX_STDIN_LINE_BYTES`, 1 MiB — F7's other
/// half), so the two caps cannot disagree about a valid batch. It is also the
/// point where a batch's RESPONSE, not its request, becomes the dominant
/// memory term: each page contributes up to `MAX_BLOB_LEN` (1 MiB) of content
/// to a single JSON-RPC result.
///
/// Larger sets are what `crawl_site` / `crawl_with_sitemap` exist for
/// (`max_pages` up to 100_000, #780); a client that needs more splits the
/// call, which the rejection message says out loud.
pub const URLS_MAX: usize = 100;

/// Parameters for the `scrape_batch` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct ScrapeBatchParams {
    /// List of URLs to scrape — each parsed+hardened at the boundary (#1116).
    ///
    /// Bounded by the advertised `maxItems` (#1611 F7): that machine-readable
    /// keyword, rendered from [`URLS_MAX`] by the derive below, is the single
    /// source for the bound — validator and schema read the same constant, and
    /// this sentence states no number of its own, exactly like `concurrency`
    /// and its `default` (#1294 NS-04). Oversize batches are split across
    /// calls, or served by `crawl_site`.
    #[schemars(extend("maxItems" = URLS_MAX))]
    pub urls: Vec<McpUrl>,
    /// Concurrency limit. When omitted the tool applies the advertised `default`
    /// (#1294 NS-04: the number used to live only in this sentence, and it was
    /// wrong — the machine-readable default in the bridge is the single source).
    pub concurrency: Option<usize>,
    /// Bypass the robots.txt check for every URL in the batch (default: false).
    ///
    /// When false or omitted, URLs disallowed by robots.txt fail their
    /// individual scrape with an error (#697).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_robots: Option<bool>,
    /// Scrape only each input URL itself — never discover or crawl linked
    /// pages (AUDIT-02 P6-4; CLI `--single-page` parity).
    ///
    /// Batch scraping already runs one page per URL by construction (#1215),
    /// exactly what the CLI batch pipeline means by "single-page is what
    /// batch always does". The flag is accepted and advertised for CLI↔MCP
    /// parity; there is no crawl-expansion mode to disable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub single_page: Option<bool>,
    /// Pre-fetch pacing in milliseconds between request STARTS (RC-1 slice 4,
    /// G2 parity with the CLI `--delay-ms` and the crawl engine).
    ///
    /// When set to a value > 0, every URL waits for a token from the SAME
    /// token-bucket implementation the engine uses (`SharedRateLimiter`,
    /// burst from the shared `BudgetModel`) BEFORE its fetch — guard-chain
    /// stage 2. Default (`None`/0) keeps the unthrottled behavior with zero
    /// overhead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_ms: Option<u64>,
}

impl ScrapeBatchParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `urls` is empty or longer than
    /// [`URLS_MAX`], or `concurrency` is outside
    /// [`CONCURRENCY_MIN`]..=[`CONCURRENCY_MAX`].
    pub fn validate(&self) -> Result<(), McpError> {
        if self.urls.is_empty() {
            return Err(invalid_params_with_reason(
                "urls",
                "urls must not be empty",
                REASON_EMPTY,
            ));
        }
        // #1611 F7: the count check lives HERE, beside the emptiness check, and
        // not in `validation.rs` — `require_max_len` is `&str`-only (bytes, not
        // elements), so the reuse that fits is `require_max_value_u64`, which
        // emits the identical `invalid_params("urls", …)` envelope as the check
        // above instead of a second, divergent one.
        require_max_value_u64("urls", self.urls.len() as u64, URLS_MAX as u64)?;
        // Each element is already a parsed `McpUrl` (#1116) — the per-url
        // `require_http_url("urls[]", u)` loop is gone.
        if let Some(c) = self.concurrency {
            require_range_u64(
                "concurrency",
                c as u64,
                CONCURRENCY_MIN as u64,
                CONCURRENCY_MAX as u64,
            )?;
        }
        Ok(())
    }
}

/// Parameters for the `crawl_site` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct CrawlSiteParams {
    /// Base URL to crawl
    pub url: McpUrl,
    /// Maximum crawl depth (default: 3, hard cap 10)
    #[schemars(range(min = 1, max = 10))]
    pub max_depth: Option<u8>,
    /// Maximum pages to crawl (default: 100)
    pub max_pages: Option<u32>,
    /// JS rendering strategy: static (default), hybrid, full (P6-2 run parity,
    /// #1343 — reaches the engine instead of being dropped at the tool boundary)
    pub js_strategy: Option<String>,
    /// Enable the per-domain session pool for rate limiting (default: false)
    pub session_pool: Option<bool>,
    /// Directory for crawl checkpoints: enables write on truncated runs and
    /// resume on subsequent calls with the same directory (default: none)
    pub checkpoint_dir: Option<String>,
}

impl CrawlSiteParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` is not a valid http(s) URL,
    /// `max_depth` violates the shared spec cap (`crawler::MAX_DEPTH`, 0..=10),
    /// or `max_pages` violates the shared spec bounds
    /// (`crawler::MAX_PAGES`, 1..=100_000), `js_strategy` is not a known
    /// strategy, or `checkpoint_dir` is empty.
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        if let Some(d) = self.max_depth {
            validate_max_depth(u64::from(d))?;
        }
        if let Some(p) = self.max_pages {
            validate_max_pages(p)?;
        }
        if let Some(s) = &self.js_strategy {
            s.parse::<webfang_core::domain::JsStrategy>().map_err(|e| {
                invalid_params_with_reason(
                    "js_strategy",
                    format!("estrategia JS no soportada '{s}': {e}"),
                    REASON_NOT_IN_ALLOWED_SET,
                )
            })?;
        }
        if let Some(d) = &self.checkpoint_dir {
            if d.trim().is_empty() {
                return Err(invalid_params_with_reason(
                    "checkpoint_dir",
                    "checkpoint_dir no puede estar vacío".to_string(),
                    REASON_EMPTY,
                ));
            }
        }
        Ok(())
    }
}

/// Parameters for the `crawl_with_sitemap` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct CrawlWithSitemapParams {
    /// Base URL of the website
    pub url: McpUrl,
    /// Optional explicit sitemap URL
    pub sitemap_url: Option<McpUrl>,
    /// Maximum crawl depth (default: 3, hard cap 10)
    #[schemars(range(min = 1, max = 10))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<u8>,
    /// Maximum pages to crawl (default: 100)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_pages: Option<u32>,
}

impl CrawlWithSitemapParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` (or `sitemap_url` when
    /// present) is not a valid http(s) URL, `max_depth` violates the shared
    /// spec cap (`crawler::MAX_DEPTH`, 0..=10), or `max_pages` violates the
    /// shared spec bounds (`crawler::MAX_PAGES`, 1..=100_000).
    pub fn validate(&self) -> Result<(), McpError> {
        // Both `url` and `sitemap_url` are parsed+hardened at the boundary
        // by `McpUrl` (#1116).
        if let Some(d) = self.max_depth {
            validate_max_depth(u64::from(d))?;
        }
        if let Some(p) = self.max_pages {
            validate_max_pages(p)?;
        }
        Ok(())
    }
}

/// Parameters for the `discover_urls` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct DiscoverUrlsParams {
    /// URL to extract links from
    pub url: McpUrl,
}

impl DiscoverUrlsParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` is not a valid http(s) URL.
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        Ok(())
    }
}

/// Parameters for the `detect_spa` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct DetectSpaParams {
    /// URL to check for SPA content
    pub url: McpUrl,
}

impl DetectSpaParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` is not a valid http(s) URL.
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        Ok(())
    }
}

/// Parameters for the `clean_html` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct CleanHtmlParams {
    /// Raw HTML to clean
    pub html: String,
}

impl CleanHtmlParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `html` is empty or exceeds the
    /// maximum blob size.
    pub fn validate(&self) -> Result<(), McpError> {
        require_non_empty("html", &self.html)?;
        require_max_len("html", &self.html, MAX_BLOB_LEN)?;
        Ok(())
    }
}

/// Parameters for the `convert_html_to_markdown` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct HtmlToMarkdownParams {
    /// HTML to convert
    pub html: String,
}

impl HtmlToMarkdownParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `html` is empty or exceeds the
    /// maximum blob size.
    pub fn validate(&self) -> Result<(), McpError> {
        require_non_empty("html", &self.html)?;
        require_max_len("html", &self.html, MAX_BLOB_LEN)?;
        Ok(())
    }
}

/// Parameters for the `extract_links` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct ExtractLinksParams {
    /// HTML to extract links from
    pub html: String,
    /// Base URL for resolving relative links
    pub base_url: McpUrl,
}

impl ExtractLinksParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `html` exceeds the maximum blob
    /// size or `base_url` is not a valid http(s) URL.
    pub fn validate(&self) -> Result<(), McpError> {
        require_max_len("html", &self.html, MAX_BLOB_LEN)?;
        // `base_url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct HighlightCodeParams {
    /// Markdown with code blocks
    pub markdown: String,
}

impl HighlightCodeParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `markdown` is empty or exceeds the
    /// maximum blob size.
    pub fn validate(&self) -> Result<(), McpError> {
        require_non_empty("markdown", &self.markdown)?;
        require_max_len("markdown", &self.markdown, MAX_BLOB_LEN)?;
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConvertWikiLinksParams {
    /// Markdown content
    pub markdown: String,
    /// Base domain for link conversion (e.g. example.com, without scheme)
    pub base_domain: String,
}

impl ConvertWikiLinksParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `markdown` exceeds the maximum
    /// blob size or `base_domain` is not a bare domain string.
    pub fn validate(&self) -> Result<(), McpError> {
        require_max_len("markdown", &self.markdown, MAX_BLOB_LEN)?;
        require_safe_domain("base_domain", &self.base_domain)?;
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct ValidateUrlParams {
    /// URL to validate
    pub url: String,
}

// Deliberately NO `validate()` (issue #1608, G-12): the only tool using this
// struct is `validate_url`, whose pinned contract (#590 bug #7) reports an
// invalid URL as a tool-level `valid:false` JSON payload, never as a
// protocol-level `McpError`. The handler routes the raw string through
// `require_http_url` itself so the hardened rules (length cap, empty
// rejection, scheme allow-list) still apply — just mapped to that JSON
// shape. Tools that CAN hard-error use `UrlToFilePathParams` or `McpUrl`.

/// Parameters for the `url_to_file_path` tool.
///
/// G-14 (issue #1608): unlike `validate_url` — whose JSON-not-error contract
/// (#590 bug #7) requires a raw `String` input so invalid URLs can be
/// reported as a `valid:false` payload — `url_to_file_path` has no such
/// contract and hard-errors like its siblings. The URL is therefore parsed
/// and hardened EXACTLY ONCE at the boundary as an [`McpUrl`] (#1116
/// pattern): unparseable input fails deserialization, and non-http(s)
/// schemes, oversized strings and embedded credentials never reach the
/// handler.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct UrlToFilePathParams {
    /// URL to convert to a file path
    pub url: McpUrl,
}

impl UrlToFilePathParams {
    /// # Errors
    /// Never returns an error: `url` is parsed+hardened at the boundary by
    /// [`McpUrl`].
    pub fn validate(&self) -> Result<(), McpError> {
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExtractDomainParams {
    /// URL to extract domain from
    pub url: McpUrl,
}

impl ExtractDomainParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` is not a valid http(s) URL.
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct NormalizeUrlParams {
    /// URL to normalize
    pub url: McpUrl,
}

impl NormalizeUrlParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` is not a valid http(s) URL.
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct MatchUrlPatternParams {
    /// URL to check
    pub url: McpUrl,
    /// Glob pattern to match against
    pub pattern: String,
}

impl MatchUrlPatternParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` is not a valid http(s) URL,
    /// `pattern` is empty, or `pattern` exceeds 1024 bytes.
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        require_non_empty("pattern", &self.pattern)?;
        require_max_len("pattern", &self.pattern, 1024)?;
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct IsInternalLinkParams {
    /// URL to check
    pub url: McpUrl,
    /// Seed domain to compare against (bare domain, e.g. example.com, or a full http(s) URL)
    pub seed_domain: String,
}

impl IsInternalLinkParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` is not a valid http(s) URL
    /// or `seed_domain` is not a well-formed bare domain string.
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        require_safe_seed("seed_domain", &self.seed_domain)?;
        Ok(())
    }
}

/// Parameters for the `list_waf_providers` tool (AUDIT-02 P5-3).
///
/// The tool takes no arguments; the empty `deny_unknown_fields` struct makes
/// the deserialization boundary reject any unexpected key instead of
/// silently accepting it.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct ListWafProvidersParams {}

/// Parameters for the `get_scrape_metrics` tool (AUDIT-02 P5-3).
///
/// Same pattern as [`ListWafProvidersParams`]: zero fields plus
/// `deny_unknown_fields` turns the tool call into a strict contract.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct GetScrapeMetricsParams {}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct DetectWafParams {
    /// HTML body to scan for WAF signatures
    pub html: String,
}

impl DetectWafParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `html` is empty or exceeds the
    /// maximum blob size.
    pub fn validate(&self) -> Result<(), McpError> {
        require_non_empty("html", &self.html)?;
        require_max_len("html", &self.html, MAX_BLOB_LEN)?;
        Ok(())
    }
}

/// Parameters for the `export_file` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct ExportFileParams {
    /// Output directory path
    pub output_dir: String,
    /// Filename (without extension)
    pub filename: String,
    /// Export format: jsonl, vector, auto
    ///
    /// Also accepted as `format` (#1612, SD-01/BC-01). They are aliases of
    /// one field, not two: sending both is a serde duplicate-field error, so
    /// the advertised `format` property must be treated as the alternative
    /// spelling of this required one, never as an addition to it.
    #[serde(alias = "format")]
    pub content_format: String,
    /// Content to export (written to the output file)
    pub content: String,
}

impl ExportFileParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `output_dir` is not a safe path
    /// (absolute paths allowed here — issue #600 — but the handler enforces
    /// the server export-root gate before any write, #756), `filename` is
    /// empty or too long, `content_format` is not one of the allowed formats,
    /// or `content` exceeds the maximum blob size.
    pub fn validate(&self) -> Result<(), McpError> {
        require_safe_path_allow_absolute("output_dir", &self.output_dir)?;
        require_safe_filename("filename", &self.filename)?;
        require_one_of("content_format", &self.content_format, export_formats())?;
        require_max_len("content", &self.content, MAX_BLOB_LEN)?;
        Ok(())
    }
}

/// Parameters for the `detect_obsidian_vault` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct DetectVaultParams {
    /// Explicit vault path (optional)
    pub vault_path: Option<String>,
}

impl DetectVaultParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `vault_path` is present but not a
    /// safe path (absolute paths allowed; `..` traversal still rejected).
    pub fn validate(&self) -> Result<(), McpError> {
        if let Some(p) = &self.vault_path {
            require_safe_path_allow_absolute("vault_path", p)?;
        }
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct BuildObsidianUriParams {
    /// Vault name
    pub vault_name: String,
    /// File path within vault
    pub file_path: String,
}

impl BuildObsidianUriParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `vault_name` is empty or too long,
    /// or `file_path` is not a safe relative path.
    pub fn validate(&self) -> Result<(), McpError> {
        require_safe_name("vault_name", &self.vault_name)?;
        require_safe_path("file_path", &self.file_path)?;
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct SearchObsidianParams {
    /// Search query
    pub query: String,
    /// Optional vault path to search in
    pub vault_path: Option<String>,
    /// Maximum results (default: 10)
    pub limit: Option<usize>,
}

impl SearchObsidianParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `query` is empty or exceeds 1024
    /// bytes, `vault_path` (when present) is not a safe path (absolute paths
    /// allowed — issue #600), or `limit` exceeds 1000.
    pub fn validate(&self) -> Result<(), McpError> {
        require_non_empty("query", &self.query)?;
        require_max_len("query", &self.query, 1024)?;
        if let Some(p) = &self.vault_path {
            require_safe_path_allow_absolute("vault_path", p)?;
        }
        if let Some(l) = self.limit {
            require_max_value_u64("limit", l as u64, 1000)?;
        }
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct DownloadAssetsParams {
    /// HTML containing asset references
    pub html: String,
    /// Base URL for resolving relative asset paths
    pub base_url: McpUrl,
    /// Download images (default: true)
    pub images: Option<bool>,
    /// Download documents (default: false)
    pub documents: Option<bool>,
    /// Output directory for downloaded assets.
    ///
    /// When omitted, defaults to the scraper output directory
    /// (`output/` relative to the current working directory). Only used when
    /// the server has no shared downloader injected; a shared downloader
    /// writes to its own configured output directory.
    pub output_dir: Option<String>,
}

impl DownloadAssetsParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `html` exceeds the maximum blob
    /// size, `base_url` is not a valid http(s) URL, or `output_dir` (when
    /// present) is not a safe path (absolute paths allowed — issue #600).
    pub fn validate(&self) -> Result<(), McpError> {
        require_max_len("html", &self.html, MAX_BLOB_LEN)?;
        // `base_url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        if let Some(d) = &self.output_dir {
            require_safe_path_allow_absolute("output_dir", d)?;
        }
        Ok(())
    }
}

// Params for tools that accept free-form JSON input
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct GenerateFrontmatterParams {
    /// Document title
    pub title: Option<String>,
    /// Source URL
    ///
    /// G-14 (issue #1608): parsed+hardened at the boundary as an
    /// [`McpUrl`] (#1116 pattern) instead of a raw `String` validated
    /// imperatively in `validate()` — unparseable input, non-http(s)
    /// schemes, oversize strings and embedded `user:pass@` credentials are
    /// unrepresentable, so a hostile URL can no longer reach the generated
    /// frontmatter verbatim, and cannot reach any tracing field that renders
    /// this struct (the handler records `url_present`, never the URL —
    /// #1615 DF-L2).
    pub url: Option<McpUrl>,
    /// Author name
    pub author: Option<String>,
    /// Excerpt or summary
    pub excerpt: Option<String>,
    /// Tags
    pub tags: Option<Vec<String>>,
}

impl GenerateFrontmatterParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if any optional string exceeds its
    /// per-field length cap, `tags` has more than 64 entries, or any tag
    /// exceeds 64 bytes. `url` (when present) is parsed+hardened at the
    /// boundary by [`McpUrl`].
    pub fn validate(&self) -> Result<(), McpError> {
        if let Some(t) = &self.title {
            require_max_len("title", t, 512)?;
        }
        if let Some(a) = &self.author {
            require_max_len("author", a, 256)?;
        }
        if let Some(e) = &self.excerpt {
            require_max_len("excerpt", e, 4096)?;
        }
        if let Some(tags) = &self.tags {
            require_max_value_u64("tags", tags.len() as u64, 64)?;
            for tag in tags {
                require_max_len("tags[]", tag, 64)?;
            }
        }
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct GenerateRichMetadataParams {
    /// Document content for analysis
    pub content: Option<String>,
}

impl GenerateRichMetadataParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `content` exceeds the maximum blob
    /// size.
    pub fn validate(&self) -> Result<(), McpError> {
        if let Some(c) = &self.content {
            require_max_len("content", c, MAX_BLOB_LEN)?;
        }
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportJsonlParams {
    /// Output directory path
    pub output_dir: Option<String>,
    /// Filename (without extension)
    pub filename: Option<String>,
}

impl ExportJsonlParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `output_dir` (when present) is
    /// not a safe path (absolute paths allowed here — issue #600 — but the
    /// handler enforces the server export-root gate before any write, #756)
    /// or `filename` (when present) is not a single flat component (no `..`,
    /// `/`, or subdirectory — issue #601).
    pub fn validate(&self) -> Result<(), McpError> {
        if let Some(d) = &self.output_dir {
            require_safe_path_allow_absolute("output_dir", d)?;
        }
        if let Some(f) = &self.filename {
            require_safe_filename("filename", f)?;
        }
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportVectorParams {
    /// Output directory path
    pub output_dir: Option<String>,
    /// Filename (without extension)
    pub filename: Option<String>,
}

impl ExportVectorParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `output_dir` (when present) is
    /// not a safe path (absolute paths allowed here — issue #600 — but the
    /// handler enforces the server export-root gate before any write, #756)
    /// or `filename` (when present) is not a single flat component (no `..`,
    /// `/`, or subdirectory — issue #601).
    pub fn validate(&self) -> Result<(), McpError> {
        if let Some(d) = &self.output_dir {
            require_safe_path_allow_absolute("output_dir", d)?;
        }
        if let Some(f) = &self.filename {
            require_safe_filename("filename", f)?;
        }
        Ok(())
    }
}

/// Parameters for the `process_export_pipeline` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct ProcessExportPipelineParams {
    /// URL to scrape and export
    pub url: Option<McpUrl>,
    /// Export format
    ///
    /// Also accepted as `format` and `export_format` (#1612, SD-02). All
    /// three are aliases of this one field: sending two of them is a serde
    /// duplicate-field error, and `export_format` -- the OptionsSpec id --
    /// is accepted but deliberately not advertised here until the MCP compat
    /// policy issue (#1614) decides whether the advertised surface keeps three
    /// spellings or collapses to one.
    #[serde(alias = "format", alias = "export_format")]
    pub pipeline_format: Option<String>,
}

impl ProcessExportPipelineParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` (when present) is not a
    /// valid http(s) URL or `pipeline_format` (when present) is not one of the
    /// allowed formats.
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` (when present) is parsed+hardened at the boundary (#1116).
        if let Some(f) = &self.pipeline_format {
            require_one_of("pipeline_format", f, export_formats())?;
        }
        Ok(())
    }
}

#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct VerifyWafIntegrityParams {
    /// HTML body to inspect
    pub html: Option<String>,
    /// Optional JSON object of HTTP headers to check (e.g. {"server": "cloudflare"})
    pub headers: Option<std::collections::HashMap<String, String>>,
    /// Optional HTTP status code for context-aware detection (REQ-WAF-09).
    /// When omitted, inspection runs in degraded mode (backward compatible):
    /// fingerprint evidence never blocks without a correlated WAF status.
    #[serde(default)]
    pub status: Option<u16>,
    /// Optional Content-Type header for the body-scan gate (REQ-WAF-09).
    /// When omitted, the body is scanned (degraded mode).
    #[serde(default)]
    pub content_type: Option<String>,
}

impl VerifyWafIntegrityParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `html` (when present) exceeds the
    /// maximum blob size or `status` (when present) is not a valid HTTP status
    /// code in the inclusive range \[100,599].
    pub fn validate(&self) -> Result<(), McpError> {
        if let Some(h) = &self.html {
            require_max_len("html", h, MAX_BLOB_LEN)?;
        }
        if let Some(s) = self.status {
            // HTTP status codes are in [100,599]; 0 and out-of-range values are
            // not valid status codes (issue #606). Reject at the param layer so
            // the inspector never receives a meaningless status.
            require_range_u64("status", u64::from(s), 100, 599)?;
        }
        Ok(())
    }
}

/// Serde default for `interactive_only = true` (spec R3).
fn default_true() -> bool {
    true
}

// Issue #1614: `#[non_exhaustive]` below is part of the MCP public-surface
// policy (`docs/src/mcp-public-surface-policy.md` §4.1). It is free here
// because this enum is only ever consumed — deserialized or defaulted — never
// matched exhaustively outside this crate, and `non_exhaustive` binds only
// crates outside the defining one.
//
// NOTE, and the reason the rationale above is a `//` comment and NOT a doc
// comment: schemars puts this type's doc comment into the ADVERTISED wire
// schema as the `$defs.SnapshotFormatParams.description` string. A doc comment
// is therefore a WIRE change, not documentation — which is why the doc comment
// below is frozen and the policy check pins it. The same trap applies to every
// other type named by a params struct's schema.

/// Snapshot serialization formats for `get_accessibility_snapshot` (spec R3).
#[derive(Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum SnapshotFormatParams {
    /// Interactive-only `@eN` refs with a `token_estimate` (default).
    #[default]
    Compact,
    /// Playwright MCP AXSnapshot format — not implemented yet.
    PlaywrightMcp,
}

/// Parameters for the `get_accessibility_snapshot` tool.
#[derive(Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct GetAccessibilitySnapshotParams {
    /// URL to snapshot (must start with http:// or https://)
    pub url: McpUrl,
    /// Optional case-insensitive substring to filter nodes by name or role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    /// Emit only interactive nodes (default: true)
    #[serde(default = "default_true")]
    pub interactive_only: bool,
    /// Snapshot format (default: compact)
    #[serde(default)]
    pub format: SnapshotFormatParams,
}

impl GetAccessibilitySnapshotParams {
    /// # Errors
    /// Returns `McpError::invalid_params` if `url` is not a valid http(s) URL
    /// or `selector` exceeds 1024 bytes.
    pub fn validate(&self) -> Result<(), McpError> {
        // `url` is parsed+hardened at the boundary by `McpUrl` (#1116).
        if let Some(sel) = &self.selector {
            require_max_len("selector", sel, 1024)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    /// Test helper: build an `McpUrl` from a KNOWN-VALID http(s) string.
    fn vu(s: &str) -> super::McpUrl {
        s.parse().expect("test url must be valid http(s)")
    }

    use super::*;

    // ========================================================================
    // ISSUE #600 — absolute paths MUST be accepted for output_dir / vault_path
    // across every affected tool (these structs are `pub(crate)`, so the
    // contract is exercised here rather than from an external test crate).
    // `..` traversal stays rejected. The shared `require_safe_path_allow_absolute`
    // helper is already covered in `validation::tests`; these pin the per-struct
    // `validate()` wiring without duplicating the helper's assertion body.
    // ========================================================================

    const ABS_DIR: &str = "/tmp/webfang_verify";

    /// Exercise every `output_dir`/`vault_path` param that was switched to
    /// `require_safe_path_allow_absolute` (issue #600) and assert absolute
    /// paths are accepted.
    #[test]
    fn issue_600_absolute_paths_accepted() {
        let jsonl = ExportJsonlParams {
            output_dir: Some(ABS_DIR.to_string()),
            filename: Some("out".to_string()),
        };
        let vector = ExportVectorParams {
            output_dir: Some(ABS_DIR.to_string()),
            filename: Some("out".to_string()),
        };
        let assets = DownloadAssetsParams {
            html: "<html></html>".to_string(),
            base_url: vu("https://example.com"),
            images: Some(true),
            documents: Some(false),
            output_dir: Some(ABS_DIR.to_string()),
        };
        let obsidian = SearchObsidianParams {
            query: "hello".to_string(),
            vault_path: Some("/home/user/vault".to_string()),
            limit: None,
        };
        for (name, params) in [
            ("export_jsonl", jsonl.validate()),
            ("export_vector", vector.validate()),
            ("download_assets", assets.validate()),
            ("search_obsidian", obsidian.validate()),
        ] {
            assert!(params.is_ok(), "{name}: absolute path must be accepted");
        }
    }

    /// Traversal must still be rejected even inside an absolute output_dir.
    #[test]
    fn issue_600_traversal_still_rejected() {
        let params = ExportJsonlParams {
            output_dir: Some("/tmp/webfang_verify/../etc".to_string()),
            filename: Some("out".to_string()),
        };
        assert!(
            params.validate().is_err(),
            "traversal must still be rejected"
        );
    }

    #[test]
    fn get_accessibility_snapshot_params_unknown_field_rejected() {
        let json = serde_json::json!({
            "url": "https://example.com",
            "foo": "bar"
        });
        let res = serde_json::from_value::<GetAccessibilitySnapshotParams>(json);
        assert!(
            res.is_err(),
            "deny_unknown_fields must reject foo, got: {res:?}"
        );
        let msg = res.unwrap_err().to_string();
        assert!(msg.contains("foo"), "error must mention foo, got: {msg}");
    }

    /// AUDIT-02 P5-3: the two zero-argument tools enforce the same strict
    /// boundary — any key at all is an unknown field.
    #[test]
    fn zero_arg_params_reject_any_unknown_field() {
        let waf = serde_json::from_value::<ListWafProvidersParams>(serde_json::json!({
            "unexpected": true
        }));
        assert!(
            waf.is_err(),
            "list_waf_providers must reject unknown fields, got: {waf:?}"
        );
        let msg = waf.unwrap_err().to_string();
        assert!(
            msg.contains("unknown field"),
            "error must mention the field, got: {msg}"
        );

        let metrics = serde_json::from_value::<GetScrapeMetricsParams>(serde_json::json!({
            "unexpected": true
        }));
        assert!(
            metrics.is_err(),
            "get_scrape_metrics must reject unknown fields, got: {metrics:?}"
        );

        // The canonical empty arguments remain representable.
        serde_json::from_value::<ListWafProvidersParams>(serde_json::json!({}))
            .expect("empty arguments must deserialize");
        serde_json::from_value::<GetScrapeMetricsParams>(serde_json::json!({}))
            .expect("empty arguments must deserialize");
    }

    /// AUDIT-02 P6-4: `single_page` deserializes on `scrape_batch` params
    /// and stays optional; unknown fields still rejected.
    #[test]
    fn scrape_batch_params_accept_single_page() {
        let with_flag: ScrapeBatchParams = serde_json::from_value(serde_json::json!({
            "urls": ["https://example.com"],
            "single_page": true
        }))
        .expect("single_page must deserialize");
        assert_eq!(with_flag.single_page, Some(true));

        let without: ScrapeBatchParams = serde_json::from_value(serde_json::json!({
            "urls": ["https://example.com"]
        }))
        .expect("absent single_page must deserialize");
        assert_eq!(without.single_page, None);
    }

    /// G2 (RC-1 slice 4): `delay_ms` is an optional pacing knob — accepted
    /// when present, `None` (unthrottled) when absent.
    #[test]
    fn scrape_batch_params_accept_delay_ms() {
        let paced: ScrapeBatchParams = serde_json::from_value(serde_json::json!({
            "urls": ["https://example.com"],
            "delay_ms": 250
        }))
        .expect("delay_ms must deserialize");
        assert_eq!(paced.delay_ms, Some(250));

        let unpaced: ScrapeBatchParams = serde_json::from_value(serde_json::json!({
            "urls": ["https://example.com"]
        }))
        .expect("absent delay_ms must deserialize");
        assert_eq!(unpaced.delay_ms, None);

        let unknown = serde_json::from_value::<ScrapeBatchParams>(serde_json::json!({
            "urls": ["https://example.com"],
            "single_page": true,
            "crawl_expansion": true
        }));
        assert!(
            unknown.is_err(),
            "deny_unknown_fields must still reject other unknowns, got: {unknown:?}"
        );
    }

    #[test]
    fn get_accessibility_snapshot_params_kebab_case_format() {
        let params: GetAccessibilitySnapshotParams = serde_json::from_value(serde_json::json!({
            "url": "https://example.com",
            "format": "playwright-mcp"
        }))
        .expect("kebab-case playwright-mcp must deserialize");
        assert_eq!(params.format, SnapshotFormatParams::PlaywrightMcp);
        let params2: GetAccessibilitySnapshotParams = serde_json::from_value(serde_json::json!({
            "url": "https://example.com",
            "format": "compact"
        }))
        .expect("compact must deserialize");
        assert_eq!(params2.format, SnapshotFormatParams::Compact);
    }

    #[test]
    fn snapshot_format_params_unknown_format_rejected() {
        let json = serde_json::json!({
            "url": "https://example.com",
            "format": "unknown"
        });
        let res = serde_json::from_value::<GetAccessibilitySnapshotParams>(json);
        assert!(res.is_err(), "unknown format must be rejected");
    }

    // ========================================================================
    // Issue #980 — persistencemode-5b: backward-compatible wire renames
    // ========================================================================

    /// `ExportFileParams` accepts `format` (legacy) as a serde alias for `content_format`.
    #[test]
    fn export_file_params_format_alias_deserializes() {
        let json = serde_json::json!({
            "output_dir": "/tmp/out",
            "filename": "test",
            "format": "jsonl",
            "content": "hello"
        });
        let params: ExportFileParams = serde_json::from_value(json)
            .expect("`format` alias must deserialize to `content_format`");
        assert_eq!(params.content_format, "jsonl");
    }

    /// `ProcessExportPipelineParams` accepts `export_format` (legacy) as a serde alias for `pipeline_format`.
    #[test]
    fn process_export_pipeline_params_export_format_alias_deserializes() {
        let json = serde_json::json!({
            "url": "https://example.com",
            "export_format": "vector"
        });
        let params: ProcessExportPipelineParams = serde_json::from_value(json)
            .expect("`export_format` alias must deserialize to `pipeline_format`");
        assert_eq!(params.pipeline_format, Some("vector".to_string()));
    }

    /// `ProcessExportPipelineParams` accepts `format` (legacy) as a serde alias for `pipeline_format`.
    #[test]
    fn process_export_pipeline_params_format_alias_deserializes() {
        let json = serde_json::json!({
            "url": "https://example.com",
            "format": "jsonl"
        });
        let params: ProcessExportPipelineParams = serde_json::from_value(json)
            .expect("`format` alias must deserialize to `pipeline_format`");
        assert_eq!(params.pipeline_format, Some("jsonl".to_string()));
    }
}

/// Phase 3 (#1429 RED 3.1): `CrawlWithSitemapParams` bounds mirror
/// `CrawlSiteParams` through the shared OptionsSpec-SSOT validators —
/// `max_depth` over the spec cap rejected, `max_pages` 0 rejected.
///
/// Note: `max_depth` 0 stays VALID (seed-only semantics, `zero_valid_capped`),
/// exactly like `crawl_site` (`max_depth_zero_and_cap_accept`) — the shared
/// validators are the arbiter, no new literals.
#[cfg(test)]
mod sitemap_crawl_parity_tests {
    use super::*;

    fn vu(s: &str) -> McpUrl {
        s.parse().expect("test url must be valid http(s)")
    }

    #[test]
    fn sitemap_max_depth_over_spec_cap_rejected() {
        let params = CrawlWithSitemapParams {
            url: vu("https://example.com"),
            sitemap_url: None,
            max_depth: Some(11),
            max_pages: None,
        };
        assert!(
            params.validate().is_err(),
            "sitemap max_depth 11 must be rejected: {:?}",
            params.validate().err()
        );
    }

    #[test]
    fn sitemap_max_depth_zero_stays_valid_seed_only() {
        let params = CrawlWithSitemapParams {
            url: vu("https://example.com"),
            sitemap_url: None,
            max_depth: Some(0),
            max_pages: None,
        };
        assert_eq!(params.validate(), Ok(()), "0 = seed-only crawl");
    }

    #[test]
    fn sitemap_max_pages_zero_rejected() {
        let params = CrawlWithSitemapParams {
            url: vu("https://example.com"),
            sitemap_url: None,
            max_depth: None,
            max_pages: Some(0),
        };
        assert!(
            params.validate().is_err(),
            "sitemap max_pages 0 must be rejected: {:?}",
            params.validate().err()
        );
    }

    #[test]
    fn sitemap_bounds_accept_valid_values() {
        let params = CrawlWithSitemapParams {
            url: vu("https://example.com"),
            sitemap_url: None,
            max_depth: Some(3),
            max_pages: Some(100),
        };
        assert_eq!(params.validate(), Ok(()));
    }
}
