//! The run's ONE dedup identity: the query policy and the key function that
//! every dedup surface derives from (issue #3185, S2/S4).
//!
//! Moved out of `url_validation.rs` unchanged (file-size ratchet): the
//! definitions below are verbatim, re-exported from the parent module so
//! `crate::domain::url_validation::{DedupQueryPolicy, dedup_key}` keeps
//! resolving.
//!
//! # The decision: the default stays `drop` (#3297, S1/S2)
//!
//! [`DedupQueryPolicy::Drop`] is frozen as the default bit-for-bit, and that is
//! a decision with a reason, not an omission. The dedup key is the PRIMARY KEY
//! of every record in the
//! [`RecordStore`](crate::infrastructure::export::RecordStore) envelope, so it
//! is also the definition of what `--resume` means by "already done".
//! Redefining it does not re-label an existing checkpoint; it silently redefines
//! the question the resume gate asks. The stored keys were produced by the old
//! rule, the gate computes the new one, the lookups miss, and pages that were
//! already committed are fetched, exported and counted again — with a successful
//! exit code and no signal. A checkpoint proves which rule wrote it only through
//! the `dedup_query_policy` field of the v2 envelope, and older files carry no
//! such proof at all, so the honest position is: never move the rule underneath
//! bytes that already exist. [`DedupQueryPolicy::Keep`] stays the opt-in, and a
//! store records the policy that produced its keys so a run under the other one
//! is re-keyed on load instead of re-driving.
//!
//! # What staying on `drop` costs
//!
//! S2 asks for the cost as well as the reason, because the operator pays it:
//!
//! - `/list?page=1`, `/list?page=2`, … are ONE document. The path is the
//!   identity; the query only selects a slice of it.
//! - The paginated remainder is never exported and never counted as a page.
//!   Whichever variant is written first owns the key; every later variant is the
//!   same document, so it produces no second record, no second output file and
//!   no second line in the export.
//! - The loss is visible but not recoverable. On the crawl path the frontier
//!   rejects a query-bearing duplicate before the request, and each rejection
//!   increments `UrlQueue::query_duplicates_rejected` — emitted as
//!   `query_duplicates_rejected` by the `crawl completed` summary — and logs the
//!   dropped URL next to the key that survived. It is a VOLUME metric (the same
//!   variant seen twice counts twice), so it reports how much collapse happened,
//!   never how many pages were lost, and nothing re-enqueues the dropped
//!   variant. A path handed a list of seeds can still request each variant — the
//!   source decides what it offers — and the collapse then happens at the record
//!   key instead: one document, silently, with no counter at all.
//! - Reaching those pages is the operator's job: pass the paginated URLs as
//!   explicit seeds, or run with `--dedup-query-policy keep`.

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

/// A value that is not one of the two dedup identity labels (#3185).
///
/// A typed error, not a `String`: the type is public domain surface, and the
/// CLI maps it onto a clap `InvalidValue` while the message stays owned here.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct InvalidDedupQueryPolicy {
    input: String,
}

impl InvalidDedupQueryPolicy {
    /// The offending input, verbatim.
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }
}

impl std::fmt::Display for InvalidDedupQueryPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "'{}' is not a dedup query policy (expected `{}` or `{}`)",
            self.input,
            DedupQueryPolicy::DROP_LABEL,
            DedupQueryPolicy::KEEP_LABEL
        )
    }
}

impl std::error::Error for InvalidDedupQueryPolicy {}

impl std::str::FromStr for DedupQueryPolicy {
    type Err = InvalidDedupQueryPolicy;

    fn from_str(raw: &str) -> std::result::Result<Self, Self::Err> {
        match raw {
            Self::DROP_LABEL => Ok(Self::Drop),
            Self::KEEP_LABEL => Ok(Self::Keep),
            other => Err(InvalidDedupQueryPolicy {
                input: other.to_string(),
            }),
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
    normalize_url(url, &NormalizeConfig::dedup(policy))
}

/// What [`normalize_url`] does with the query string, as an intent rather than
/// a raw `url-normalize` flag (#3185, S2).
///
/// The fields are private on purpose: the only way to build one is
/// [`NormalizeConfig::dedup`] (the run's identity decides) or
/// [`NormalizeConfig::preserving_query`] (the URL will be fetched as-is). A
/// caller therefore cannot spell `RemoveQueryParameters::All` and decide the
/// dedup identity on its own — the defect S2 removes is not representable, so
/// it needs no textual guard.
pub struct NormalizeConfig {
    /// If `true`, removes the `www.` prefix (e.g. `www.example.com` → `example.com`).
    strip_www: bool,
    /// Query-parameter removal policy; always `All` or `None`.
    query_policy: RemoveQueryParameters,
}

impl NormalizeConfig {
    /// The dedup identity's configuration: unify `www.` and keep or drop the
    /// query exactly as `policy` says.
    ///
    /// THE construction dedup identity keys go through: [`dedup_key`] and the other dedup surfaces construct through it; some pass the run's [`DedupQueryPolicy`], others an explicitly named `Drop` for non-identity projections.
    #[must_use]
    pub fn dedup(policy: DedupQueryPolicy) -> Self {
        Self {
            strip_www: true,
            query_policy: policy.query_removal(),
        }
    }

    /// The dedup identity's query handling WITHOUT unifying the host.
    ///
    /// For surfaces that canonicalize a URL but must keep the `www.` prefix
    /// (the MCP URL utilities): the query follows `policy`, the host is left
    /// exactly as the caller wrote it.
    #[must_use]
    pub fn dedup_keeping_www(policy: DedupQueryPolicy) -> Self {
        Self {
            strip_www: false,
            query_policy: policy.query_removal(),
        }
    }

    /// Configuration for a URL that is FETCHED: the query is part of the
    /// resource identity (a paginated `/list?page=N`), so it stays.
    #[must_use]
    pub fn preserving_query() -> Self {
        Self {
            strip_www: true,
            query_policy: RemoveQueryParameters::None,
        }
    }
}

/// Normalize a URL to a canonical form.
///
/// The **canonical** normalizer for the scraper: it lives in the domain layer
/// so the application deduplicators and the infrastructure crawlers share one
/// form for URL equivalence (#517). It removes fragments, unifies `www.` with
/// the apex, drops default ports, optionally drops the query, sorts the query
/// it keeps, and collapses a trailing `/index.html`/`/index.htm` to `/`.
///
/// Non-URLs (strings without a `://` scheme) are returned unchanged — a bare
/// `not-a-valid-url` is never coerced into `http://not-a-valid-url`.
///
/// # Arguments
///
/// * `url` — the URL to normalize.
/// * `config` — [`NormalizeConfig::dedup`] for an identity key, or
///   [`NormalizeConfig::preserving_query`] for a URL that is fetched as-is.
///
/// # Examples
///
/// ```
/// use webfang_core::domain::url_validation::{normalize_url, DedupQueryPolicy, NormalizeConfig};
///
/// let dedup = NormalizeConfig::dedup(DedupQueryPolicy::Drop);
/// assert_eq!(
///     normalize_url("https://example.com/page#section", &dedup),
///     "https://example.com/page"
/// );
/// assert_eq!(
///     normalize_url("https://www.example.com/page", &dedup),
///     "https://example.com/page"
/// );
///
/// let fetch = NormalizeConfig::preserving_query();
/// assert_eq!(
///     normalize_url("https://example.com/collection?page=1", &fetch),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The wire label and the human label are one mapping, not three: a serde
    /// rename that drifts from `as_str` would make the state envelope name a
    /// policy the operator cannot pass on the command line.
    #[test]
    fn serde_label_matches_as_str_for_every_variant() {
        for policy in DedupQueryPolicy::ALL {
            assert_eq!(
                serde_json::to_value(policy).expect("a unit enum always serializes"),
                serde_json::Value::String(policy.as_str().to_string()),
                "wire label drifted from as_str"
            );
        }
    }

    /// The error carries the offending input and names both legal values.
    #[test]
    fn invalid_policy_error_names_the_input_and_the_closed_set() {
        let err = "banana"
            .parse::<DedupQueryPolicy>()
            .expect_err("banana is not a policy");
        assert_eq!(err.input(), "banana");
        let message = err.to_string();
        assert!(message.contains("banana"), "{message}");
        assert!(
            message.contains("drop") && message.contains("keep"),
            "{message}"
        );
    }
}
