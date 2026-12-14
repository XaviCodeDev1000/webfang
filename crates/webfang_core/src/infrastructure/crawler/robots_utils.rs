//! Robots.txt utilities
//!
//! Components for handling robots.txt rules:
//! - Parsing Crawl-delay directives
//! - Fetching and caching robots.txt rules with a TLS-fingerprinted client
//! - Checking URL permissions
//!
//! The [`RobotsFetcher`] owns a shared `wreq::Client` built with the caller's
//! TLS/HTTP2 emulation profile (#337). Previously robots.txt was fetched with a
//! bare `wreq::get()`, which spun up a throwaway client carrying the *default*
//! TLS fingerprint — a bot signal for WAFs that compared it against the main
//! page downloader's fingerprint. Routing the fetch through an emulated client
//! keeps the robots.txt fingerprint consistent with the rest of the crawl.
//!
//! Every outcome is cached per ORIGIN, and each failure mode gets its own
//! contract (D4, issue #3137): a definitive 4xx is "no robots.txt" — allowed
//! per RFC 9309 §2.3.1.3; a 5xx / network / body-read failure is
//! *unreachable* — fail-CLOSED (§2.3.1.4) behind a restartable failure window
//! (see `robots_cache`). The write-once fail-open state #794 shipped for
//! *every* failure is gone: flipping that shape to fail-closed would have let
//! a five-second 503 poison a whole session.

use std::sync::Arc;
use std::time::Duration;

use robotstxt::DefaultMatcher;
use tokio::sync::OnceCell;
use url::Url;
use wreq::Client;
use wreq_util::Profile;

use crate::domain::clock::{Clock, SystemClock};
use crate::domain::crawler_port::{origin_key, RobotsDecision, RobotsPort};
use crate::infrastructure::error::InfraError;

mod robots_cache;
mod robots_fetch;

#[cfg(test)]
use robots_cache::init_cache_cell;
use robots_cache::{
    entry_label, new_robots_cache, unreachable_expired, RobotsCache, RobotsCacheEntry,
    ROBOTS_FAILURE_TTL,
};

use futures::future::BoxFuture;

/// Parsed robots.txt rules for a domain.
///
/// Following **api-non-exhaustive**: can add fields without breaking changes.
/// Following **own-arc-shared**: wrapped in `Arc` for cache sharing.
#[derive(Debug, Clone)]
pub struct RobotsRules {
    /// Raw robots.txt content for the robotstxt matcher. An oversized body
    /// arrives truncated to the cap (D4): the prefix the RFC obliges us to
    /// parse, never the whole file discarded.
    pub content: String,
    /// Parsed Crawl-delay in seconds, if present.
    pub crawl_delay_secs: Option<f64>,
}

/// Parse the `Crawl-delay` that applies to the `*` group.
///
/// robots.txt is a list of GROUPS: one or more `User-agent:` lines introduce a
/// group and the directives that follow belong to it until the next
/// `User-agent` line. Only a `Crawl-delay` inside a group naming `*` applies to
/// webfang: a foreign group's value (`User-agent: Bingbot`) is somebody else's
/// politeness budget and is never applied here (#3138 S8c).
///
/// # Arguments
///
/// * `content` - Raw robots.txt content
///
/// # Returns
///
/// The first valid numeric `Crawl-delay` of the `*` group, in seconds, or
/// `None` when that group declares none. A directive written outside any group
/// (no preceding `User-agent` header) is the default group's, so it applies.
///
/// # Examples
///
/// ```
/// use webfang_core::infrastructure::crawler::robots_utils::parse_crawl_delay;
///
/// assert_eq!(parse_crawl_delay("User-agent: *\nCrawl-delay: 5\n"), Some(5.0));
/// assert_eq!(parse_crawl_delay("User-agent: *\n"), None);
/// // No group at all: the default group applies.
/// assert_eq!(parse_crawl_delay("Crawl-delay: 0\n"), Some(0.0));
/// // A foreign group's directive never leaks into ours.
/// assert_eq!(
///     parse_crawl_delay("User-agent: Bingbot\nCrawl-delay: 30\n\nUser-agent: *\nDisallow: /\n"),
///     None
/// );
/// ```
pub fn parse_crawl_delay(content: &str) -> Option<f64> {
    // A directive written before the first `User-agent` header belongs to no
    // named group, so it is the default (wildcard) group's: it applies. Only a
    // directive under an explicitly named FOREIGN group is somebody else's.
    let mut in_star_group = true;
    let mut agent_block_open = false;
    for line in content.lines() {
        let trimmed = line.trim();
        // Blank lines and comments are not directives, and they never close a
        // group on their own.
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((field, value)) = trimmed.split_once(':') else {
            continue;
        };
        if field.trim().eq_ignore_ascii_case("user-agent") {
            // A `User-agent` line AFTER a rule opens a new group; consecutive
            // ones extend the current group's agent list instead.
            if !agent_block_open {
                in_star_group = false;
                agent_block_open = true;
            }
            in_star_group |= value.trim() == "*";
            continue;
        }
        // Any other directive ends the agent list.
        agent_block_open = false;
        if in_star_group && field.trim().eq_ignore_ascii_case("crawl-delay") {
            if let Ok(secs) = value.trim().parse::<f64>() {
                return Some(secs);
            }
        }
    }
    None
}

/// Build the robots.txt URL for a page URL, preserving its scheme and port.
///
/// The previous implementation hardcoded `https://{domain}/robots.txt`, which
/// broke robots enforcement for plain-HTTP sites and non-standard ports (the
/// port was dropped and the scheme forced to https). Deriving the URL from the
/// page's own origin fixes both. Falls back to the https form if parsing fails.
fn robots_txt_url(url: &str, domain: &str) -> String {
    format!("{}/robots.txt", origin_key(url, domain))
}

/// Fetches and caches robots.txt rules using a TLS-fingerprinted HTTP client.
///
/// The internal `wreq::Client` is built once with the caller's TLS/HTTP2
/// emulation [`Profile`] and shared via `Arc` (#337). This keeps the robots.txt
/// fingerprint consistent with the main page downloader instead of leaking the
/// default fingerprint through a throwaway `wreq::get()` client.
///
/// Following **own-arc-shared**: the client is `Arc`-wrapped so the fetcher can
/// be shared cheaply across spawned crawl tasks.
pub struct RobotsFetcher {
    /// Shared HTTP client built with the configured TLS emulation profile.
    client: Arc<Client>,
    /// Per-origin robots.txt cache (lock-free, shared across tasks) — see
    /// `robots_cache` for the entry contracts and the restartable failure
    /// windows.
    cache: RobotsCache,
    /// Injected monotonic clock: timestamps the failure windows and expires
    /// them. Production uses [`SystemClock`]; tests inject a `MockClock` so a
    /// TTL restart is deterministic instead of wall-clock-flaky.
    clock: Arc<dyn Clock>,
}

impl RobotsFetcher {
    /// Create a new fetcher whose client uses the given TLS/HTTP2 `profile`.
    ///
    /// The client is built once and shared via `Arc` for connection pooling. It
    /// mirrors the main downloader's fingerprint and enables gzip/brotli plus a
    /// bounded redirect policy so the robots.txt fetch is indistinguishable from
    /// a regular page fetch (#337).
    ///
    /// # Arguments
    ///
    /// * `profile` - TLS/HTTP2 fingerprint emulation preset applied to the client
    /// * `timeout_secs` - Request timeout in seconds; the connect timeout is
    ///   clamped to `min(timeout_secs, 10)`
    ///
    /// # Errors
    ///
    /// Returns [`InfraError::Network`] if the wreq client cannot be built.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use webfang_core::infrastructure::crawler::robots_utils::RobotsFetcher;
    ///
    /// let fetcher = RobotsFetcher::new(wreq_util::Profile::Chrome145, 30).unwrap();
    /// ```
    pub fn new(profile: Profile, timeout_secs: u64) -> Result<Self, InfraError> {
        let connect_timeout_secs = timeout_secs.min(10);

        let builder = Client::builder()
            .emulation(profile)
            .timeout(Duration::from_secs(timeout_secs))
            .connect_timeout(Duration::from_secs(connect_timeout_secs))
            .gzip(true)
            .brotli(true);

        // SSRF guard (#703) applied through the domain `SsrfGuard` port:
        // default 10-hop limit + stops redirects that target a literal
        // forbidden IP (belt-and-suspenders). Hostname targets — including
        // every redirect hop — are enforced at connect time by the
        // validating DNS resolver the guard installs.
        let client = crate::domain::ssrf_guard::ssrf_guard()
            .secure_client(builder)
            .build()
            .map_err(|e| InfraError::Network(Box::new(e)))?;

        tracing::debug!(
            "RobotsFetcher created: timeout={}s, connect_timeout={}s",
            timeout_secs,
            connect_timeout_secs
        );

        Ok(Self {
            client: Arc::new(client),
            cache: new_robots_cache(),
            clock: Arc::new(SystemClock),
        })
    }

    /// Create a fetcher with the default production TLS fingerprint
    /// (`Profile::Chrome145`), matching `HttpClientConfig::default()`.
    ///
    /// Lets callers build a robots.txt fetcher without depending on
    /// `wreq-util` themselves (e.g. the MCP crate, which must not add that
    /// dependency — issue #705).
    ///
    /// # Errors
    ///
    /// Returns [`InfraError::Network`] if the wreq client cannot be built.
    pub fn with_default_profile(timeout_secs: u64) -> Result<Self, InfraError> {
        Self::new(Profile::Chrome145, timeout_secs)
    }

    /// Inject the monotonic clock that timestamps and expires failure windows.
    ///
    /// Tests inject a [`MockClock`](crate::domain::clock::MockClock) (share its
    /// `handle()` with the test) so the TTL restart of an `Unreachable` cell is
    /// deterministic. Production keeps the [`SystemClock`] default from
    /// [`Self::new`].
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// Resolve the cached robots.txt decision for an origin, fetching on first
    /// access and caching every outcome (D4 re-keying of #794).
    ///
    /// The cache key is the ORIGIN of `url` (`origin_key`) — never the bare
    /// host: two schemes or ports of one host are two robots.txt authorities,
    /// and the first origin's failure must not silence the second (D4 defect
    /// 5). A successful probe is cached as
    /// [`RobotsCacheEntry::Rules`]; a definitive 4xx as
    /// [`RobotsCacheEntry::NoRobots`] (allowed, §2.3.1.3); a transient failure
    /// as [`RobotsCacheEntry::Unreachable`] (fail-closed, §2.3.1.4) whose cell
    /// RESTARTS once [`ROBOTS_FAILURE_TTL`] measured on the injected clock has
    /// elapsed.
    ///
    /// # Concurrency
    ///
    /// Each origin maps to a [`OnceCell`]: the first check to win the `entry`
    /// slot inserts it, then `get_or_init` runs exactly one probe while every
    /// concurrent first-check for that origin awaits the same initialization.
    /// The shard guard is dropped before the fetch (no lock held across
    /// `.await`). Restarting an expired cell removes the generation and lets
    /// the fresh cell restart single-flight; two probes may overlap at the
    /// expiry boundary — a bounded, benign window.
    async fn resolve_entry(&self, domain: &str, url: &str) -> Arc<RobotsCacheEntry> {
        let key = origin_key(url, domain);
        if let Some(cell) = self.cache.get(&key) {
            if let Some(entry) = cell.value().get().cloned() {
                if unreachable_expired(&entry, self.clock.now()) {
                    // The failure window elapsed: drop the generation so the
                    // fresh cell below re-probes. The shared read guard is
                    // dropped before the map write and before any `.await`.
                    drop(cell);
                    self.cache.remove(&key);
                    tracing::debug!(
                        origin = %key,
                        ttl_secs = ROBOTS_FAILURE_TTL.as_secs(),
                        "robots_txt_failure_window_elapsed"
                    );
                    return Box::pin(self.resolve_entry(domain, url)).await;
                }
                tracing::trace!(
                    origin = %key,
                    entry = entry_label(&entry),
                    "robots_txt_cache_hit"
                );
                return entry;
            }
        }
        let cell: Arc<OnceCell<Arc<RobotsCacheEntry>>> = self
            .cache
            .entry(key.to_string())
            .or_insert_with(|| Arc::new(OnceCell::new()))
            .value()
            .clone();

        if let Some(entry) = cell.get().cloned() {
            tracing::trace!(
                origin = %key,
                entry = entry_label(&entry),
                "robots_txt_cache_hit"
            );
            return entry;
        }
        cell.get_or_init(|| self.fetch_entry(domain, url))
            .await
            .clone()
    }

    /// Check `url` against the site's robots.txt and return the typed verdict.
    ///
    /// Fetches robots.txt on first encounter (cached per origin — see
    /// `robots_cache`). Uses the `robotstxt` crate's `DefaultMatcher` for path
    /// matching. Verdicts by outcome (D4): rules → [`RobotsDecision::Allowed`]
    /// / [`RobotsDecision::RulesDenied`]; a definitive 4xx → `Allowed` (no
    /// robots.txt, §2.3.1.3); an unreachable origin →
    /// [`RobotsDecision::Unreachable`] carrying the remaining failure window —
    /// neither allowed nor denied, and NEVER mapped onto the WAF path.
    ///
    /// When the SSRF literal-IP entry guard (F-06 + F-32, #1217) rejects the
    /// URL, the verdict is [`RobotsDecision::PolicyRefused`] carrying the
    /// guard's cause (#1301, #1329): no socket ever opens and robots.txt was
    /// never consulted, so this is NOT a robots-rules denial. The guard
    /// itself emits the WARN with host+ip so the refusal stays traceable.
    ///
    /// # Arguments
    ///
    /// * `url` - The full URL to check
    /// * `domain` - The host the caller resolved (used to derive the origin
    ///   key and the robots.txt URL)
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use webfang_core::infrastructure::crawler::robots_utils::RobotsFetcher;
    ///
    /// # #[tokio::main]
    /// # async fn main() {
    /// let fetcher = RobotsFetcher::new(wreq_util::Profile::Chrome145, 30).unwrap();
    /// assert!(fetcher.is_allowed("https://example.com/page", "example.com").await.allows());
    /// # }
    /// ```
    pub async fn is_allowed(&self, url: &str, domain: &str) -> RobotsDecision {
        // SSRF entry guard (F-06 + F-32, #1217): deny literal-IP targets BEFORE
        // the robots.txt fetch opens a socket. The typed verdict (#1329) carries
        // the guard's own cause so callers name the real refusal without
        // re-validating the URL — this is the ONLY guard call in the
        // `enforce_robots_policy → RobotsPort` chain.
        if let Ok(parsed) = Url::parse(url) {
            if let Err(rejection) = crate::domain::ssrf_guard::reject_forbidden_literal_url(&parsed)
            {
                return RobotsDecision::PolicyRefused(rejection);
            }
        }
        let entry = self.resolve_entry(domain, url).await;
        match entry.as_ref() {
            RobotsCacheEntry::Rules(rules) => {
                let mut matcher = DefaultMatcher::default();
                if matcher.one_agent_allowed_by_robots(&rules.content, "*", url) {
                    RobotsDecision::Allowed
                } else {
                    RobotsDecision::RulesDenied
                }
            },
            RobotsCacheEntry::NoRobots => RobotsDecision::Allowed,
            RobotsCacheEntry::Unreachable { fetched_at, .. } => RobotsDecision::Unreachable {
                retry_in: (*fetched_at + ROBOTS_FAILURE_TTL)
                    .saturating_duration_since(self.clock.now()),
            },
        }
    }

    /// Get the crawl-delay for an origin in seconds, if configured.
    ///
    /// Returns `None` if the origin has not been fetched yet, if its cached
    /// decision is not `Rules` (no robots.txt reachable ⇒ no Crawl-delay
    /// directive can exist), or if no Crawl-delay directive was present.
    ///
    /// # Arguments
    ///
    /// * `origin` - The cache key origin, exactly as produced by
    ///   [`origin_key`] (scheme + host + port)
    ///
    /// # Returns
    ///
    /// Crawl-delay in seconds, or None if not configured
    pub fn get_crawl_delay(&self, origin: &str) -> Option<f64> {
        self.cache
            .get(origin)
            .and_then(|cell| match cell.value().get()?.as_ref() {
                RobotsCacheEntry::Rules(rules) => rules.crawl_delay_secs,
                RobotsCacheEntry::NoRobots | RobotsCacheEntry::Unreachable { .. } => None,
            })
    }
}

impl RobotsPort for RobotsFetcher {
    fn is_allowed<'a>(&'a self, url: &'a str, domain: &'a str) -> BoxFuture<'a, RobotsDecision> {
        // UFCS selects the inherent async method (inherent impls take
        // precedence over trait methods), avoiding trait recursion.
        Box::pin(RobotsFetcher::is_allowed(self, url, domain))
    }

    /// #3138 T2: the parsed `Crawl-delay`, answered from the SAME per-origin
    /// cache `is_allowed` filled — no second fetch, no second parse. `None`
    /// when the origin has no reachable robots.txt or declares no directive.
    fn crawl_delay_secs(&self, origin: &str) -> Option<f64> {
        RobotsFetcher::get_crawl_delay(self, origin)
    }
}

#[cfg(test)]
#[path = "robots_utils_tests.rs"]
mod tests;

// ============================================================================
// Task 5.1 memory probe — robots cache growth (BEFORE numbers).
// ============================================================================
#[cfg(test)]
#[path = "robots_utils_memory_probe_tests.rs"]
mod memory_probe_tests;
