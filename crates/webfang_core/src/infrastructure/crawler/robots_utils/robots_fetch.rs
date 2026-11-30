//! The robots.txt probe — the bounded retry ladder and its transport
//! classification (D4, issue #3137).
//!
//! Split from `robots_utils.rs` (file-size rule). The fetcher resolves a
//! cache cell; THIS module owns how a cell generation gets filled: three
//! attempts, fixed backoffs, a 429's `Retry-After` honored up to the
//! ceiling, `Rules` on success, `NoRobots` on a definitive 4xx (§2.3.1.3),
//! and an `Unreachable` outcome once the ladder is exhausted (§2.3.1.4).

use std::sync::Arc;
use std::time::Duration;

use super::robots_cache::{RobotsCacheEntry, ROBOTS_FAILURE_TTL};
use super::{parse_crawl_delay, robots_txt_url, RobotsFetcher, RobotsRules};
use crate::domain::body_cap::read_body_prefix;

/// Maximum robots.txt body size (decompressed bytes). robots.txt files are
/// tiny by convention; 1 MiB bounds a malicious or broken origin without ever
/// being hit in practice. Closes audit finding F-R3-5 (AUDIT-02
/// rc3-closure-gate MATRIX.md): the robots fetcher must not read unbounded
/// bodies either. D4: overflowing this cap now TRUNCATES and parses the
/// prefix (RFC 9309 §2.5) instead of discarding the whole file.
const ROBOTS_MAX_BODY_BYTES: u64 = 1024 * 1024;

/// Bounded retry ladder for an unreachable robots.txt probe (D4): three
/// attempts total, fixed backoffs, a 429's `Retry-After` honored up to the
/// ceiling. Bounded so a doomed origin costs at most ~2.5 s of waiting.
const ROBOTS_PROBE_ATTEMPTS: u32 = 3;
const ROBOTS_RETRY_BACKOFFS: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(1)];
const ROBOTS_RETRY_AFTER_CEILING: Duration = Duration::from_secs(10);

/// Structured robots.txt probe failure — one attempt of the retry ladder
/// failed with a TRANSIENT cause (5xx / 429 / network / body-read). A
/// definitive 4xx never reaches this type: it resolves to
/// [`RobotsCacheEntry::NoRobots`] instead.
#[derive(Debug, Clone)]
pub(super) struct RobotsFetchFailure {
    /// Machine-readable failure reason: `network_error`, `http_status:<code>`,
    /// or `body_read_error`. Recorded on the WARN event so trace.jsonl shows
    /// *why* the origin went unreachable.
    pub(super) reason: String,
    /// A 429's `Retry-After` in seconds, when the origin sent one — it shapes
    /// the ladder's next wait (never the failure window itself).
    pub(super) retry_after: Option<Duration>,
}

/// Fixed ladder backoff for attempt `index` (0-based), honoring a 429's
/// `Retry-After` up to [`ROBOTS_RETRY_AFTER_CEILING`] and never below the
/// fixed step.
fn retry_backoff(index: usize, failure: Option<&RobotsFetchFailure>) -> Duration {
    let base = ROBOTS_RETRY_BACKOFFS[index.min(ROBOTS_RETRY_BACKOFFS.len() - 1)];
    failure
        .and_then(|f| f.retry_after)
        .map(|ra| ra.min(ROBOTS_RETRY_AFTER_CEILING).max(base))
        .unwrap_or(base)
}

impl RobotsFetcher {
    /// Probe robots.txt through the bounded retry ladder and return the cache
    /// entry the outcome earns. This is the per-origin single-flight
    /// initializer run by the cell's `get_or_init` — exactly once per cell
    /// generation.
    ///
    /// Ladder (D4): three attempts, fixed backoffs, a 429's `Retry-After`
    /// honored up to its ceiling. Exhausted attempts leave the origin
    /// `Unreachable` (fail-closed) — never silently allowed.
    pub(super) async fn fetch_entry(&self, domain: &str, url: &str) -> Arc<RobotsCacheEntry> {
        let robots_url = robots_txt_url(url, domain);
        tracing::debug!("Fetching robots.txt from {robots_url}");

        let mut last_failure = None;
        for attempt in 0..ROBOTS_PROBE_ATTEMPTS {
            if attempt > 0 {
                let backoff = retry_backoff((attempt - 1) as usize, last_failure.as_ref());
                tokio::time::sleep(backoff).await;
            }
            match self.probe_robots(domain, &robots_url).await {
                Ok(entry) => return Arc::new(entry),
                Err(failure) => last_failure = Some(failure),
            }
        }
        let failure = last_failure.unwrap_or_else(|| RobotsFetchFailure {
            reason: "network_error".to_string(),
            retry_after: None,
        });
        tracing::warn!(
            domain = %domain,
            reason = %failure.reason,
            attempts = ROBOTS_PROBE_ATTEMPTS,
            retry_in_secs = ROBOTS_FAILURE_TTL.as_secs(),
            "robots_txt_unreachable_failing_closed"
        );
        Arc::new(RobotsCacheEntry::Unreachable {
            fetched_at: self.clock.now(),
        })
    }

    /// One ladder attempt: classify the transport outcome into an entry
    /// (`Rules` / `NoRobots`) or a transient failure worth another attempt.
    async fn probe_robots(
        &self,
        domain: &str,
        robots_url: &str,
    ) -> Result<RobotsCacheEntry, RobotsFetchFailure> {
        let resp = match self.client.get(robots_url).send().await {
            Ok(resp) => resp,
            Err(e) => {
                tracing::debug!(
                    domain = %domain,
                    error = %e,
                    "robots_txt_probe_transport_failure"
                );
                return Err(RobotsFetchFailure {
                    reason: "network_error".to_string(),
                    retry_after: None,
                });
            },
        };

        let status = resp.status();
        if !status.is_success() {
            let code = status.as_u16();
            // A definitive 4xx (404 et al., never 429): the origin has no
            // reachable robots.txt — RFC 9309 §2.3.1.3 "unavailable", the
            // crawler MAY access. Terminal: no ladder, no retry window.
            if (400..500).contains(&code) && code != 429 {
                tracing::debug!(
                    domain = %domain,
                    status = code,
                    "robots_txt_definitively_absent"
                );
                return Ok(RobotsCacheEntry::NoRobots);
            }
            // 5xx and 429 are §2.3.1.4 "unreachable": transient — retried,
            // then fail-closed. A 429's Retry-After shapes the next wait.
            let retry_after = (code == 429)
                .then(|| resp.headers().get(wreq::header::RETRY_AFTER))
                .flatten()
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            tracing::debug!(
                domain = %domain,
                status = code,
                "robots_txt_probe_transient_status"
            );
            return Err(RobotsFetchFailure {
                reason: format!("http_status:{code}"),
                retry_after,
            });
        }

        self.read_robots_body(domain, resp).await
    }

    /// Read the body of a successful robots.txt response. An oversized body
    /// TRUNCATES to the cap and parses the prefix (RFC 9309 §2.5: parse at
    /// least 500 KiB; Google ignores content past the limit) instead of
    /// discarding the whole file — the pre-D4 behavior that disabled robots
    /// for the entire crawl whenever a body overflowed.
    async fn read_robots_body(
        &self,
        domain: &str,
        resp: wreq::Response,
    ) -> Result<RobotsCacheEntry, RobotsFetchFailure> {
        match read_body_prefix(resp, ROBOTS_MAX_BODY_BYTES).await {
            Ok((text, truncated)) => {
                if truncated {
                    tracing::info!(
                        domain = %domain,
                        limit = ROBOTS_MAX_BODY_BYTES,
                        "robots_txt_truncated_prefix_parsed"
                    );
                }
                let crawl_delay_secs = parse_crawl_delay(&text);
                Ok(RobotsCacheEntry::Rules(Arc::new(RobotsRules {
                    content: text,
                    crawl_delay_secs,
                })))
            },
            Err(e) => {
                tracing::warn!(
                    domain = %domain,
                    error = %e,
                    "robots_txt_body_read_failed"
                );
                Err(RobotsFetchFailure {
                    reason: "body_read_error".to_string(),
                    retry_after: None,
                })
            },
        }
    }
}
