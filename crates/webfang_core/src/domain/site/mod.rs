//! Site configuration
//!
//! Configuration and builder for crawling a specific site.

mod crawler_config;

use std::time::Duration;

/// Re-exported for the intra-crate sitemap boundary (#1190): the live
/// discovery path resolves [`SitemapConfig`] from the config instead of
/// reading the raw `use_sitemap` + `sitemap_url` pair.
pub(crate) use crawler_config::SitemapConfig;
pub use crawler_config::{CrawlerConfig, CrawlerConfigBuilder};

/// The retry ladder ONE page may legitimately run, and the wall clock that
/// covers it (#3266).
///
/// ONE source of truth for the three knobs the fetch ladder is built from and
/// for the arithmetic that turns them into a duration: the downloader sleeps
/// exactly [`Self::backoff_delay_ms`] between attempts, and the crawl engine
/// bounds a worker with exactly [`Self::ladder_ceiling`] — so the budget a page
/// SPENDS and the budget it is MEASURED AGAINST cannot drift apart. Before this
/// type the engine derived its bound from unrelated constants (a
/// `FETCH_TIMEOUT_PHASES` doubling plus a flat grace) that never saw the ladder
/// at all, and landed 57 s short of a 127 s ladder at production defaults —
/// failing a slow page that went on to succeed as `crawl stalled` (#3266).
///
/// Lives here rather than in `crawler_config.rs`, its natural neighbour, because
/// that file sits at its file-size ratchet (`scripts/quality-baselines.json`)
/// and may not grow by a single line; this module is the same `domain::site`
/// boundary, and the type describes a configuration knob of that boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RetryBudget {
    /// Retries AFTER the first attempt: the ladder runs `1 + max_retries`
    /// attempts in total.
    pub(crate) max_retries: u32,
    /// First backoff delay in milliseconds; every further retry doubles it.
    pub(crate) backoff_base_ms: u64,
    /// Ceiling for a single backoff delay, in milliseconds.
    pub(crate) backoff_max_ms: u64,
}

impl RetryBudget {
    /// Build the budget from a run's three knobs.
    #[must_use]
    pub(crate) const fn new(max_retries: u32, backoff_base_ms: u64, backoff_max_ms: u64) -> Self {
        Self {
            max_retries,
            backoff_base_ms,
            backoff_max_ms,
        }
    }

    /// The exponential backoff delay before retry `attempt` (0-based), capped
    /// at [`Self::backoff_max_ms`].
    ///
    /// The single implementation of the rule: `WreqDownloader` sleeps this
    /// delay before its next attempt, and [`Self::backoff_sum_ms`] adds up the
    /// same values for the engine's bound.
    #[must_use]
    pub(crate) fn backoff_delay_ms(&self, attempt: u32) -> u64 {
        self.backoff_base_ms
            .saturating_mul(2_u64.saturating_pow(attempt))
            .min(self.backoff_max_ms)
    }

    /// Every backoff wait the ladder sleeps, added up.
    ///
    /// The ladder runs attempts `0..=max_retries` and waits only BEFORE a
    /// retry, so the waits are attempts `0..max_retries`: the final attempt
    /// never sleeps (`WreqDownloader::sleep_before_retry` short-circuits on it,
    /// where the delay would only add dead latency).
    #[must_use]
    pub(crate) fn backoff_sum_ms(&self) -> u64 {
        (0..self.max_retries).fold(0_u64, |sum, attempt| {
            sum.saturating_add(self.backoff_delay_ms(attempt))
        })
    }

    /// The longest wall clock ONE page's ladder may occupy.
    ///
    /// `1 + max_retries` attempts, each capped by `fetch_ceiling` — the
    /// client's TOTAL request timeout, with `.connect_timeout()` nested INSIDE
    /// it (a sub-limit, never an addend) — plus the backoff waits between them.
    #[must_use]
    pub(crate) fn ladder_ceiling(&self, fetch_ceiling: Duration) -> Duration {
        fetch_ceiling
            .saturating_mul(self.max_retries.saturating_add(1))
            .saturating_add(Duration::from_millis(self.backoff_sum_ms()))
    }
}

impl Default for RetryBudget {
    /// The domain's own fetch defaults, read from [`HttpClientConfig`] instead
    /// of restated here: 3 retries over a 1 s doubling capped at 10 s, i.e.
    /// waits of 1 + 2 + 4 s.
    fn default() -> Self {
        let http = crate::domain::HttpClientConfig::default();
        Self::new(http.max_retries, http.backoff_base_ms, http.backoff_max_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_from_the_base_until_the_cap() {
        let budget = RetryBudget::new(5, 1_000, 3_000);

        assert_eq!(budget.backoff_delay_ms(0), 1_000);
        assert_eq!(budget.backoff_delay_ms(1), 2_000);
        assert_eq!(
            budget.backoff_delay_ms(2),
            3_000,
            "the third doubling (4 s) is capped at backoff_max_ms"
        );
        assert_eq!(
            budget.backoff_delay_ms(u32::MAX),
            3_000,
            "an absurd attempt saturates instead of overflowing"
        );
    }

    #[test]
    fn the_sum_counts_only_the_waits_the_ladder_actually_sleeps() {
        let production = RetryBudget::default();

        assert_eq!(production.max_retries, 3);
        assert_eq!(
            production.backoff_sum_ms(),
            7_000,
            "3 retries sleep 1 + 2 + 4 s; the 4th attempt never waits"
        );

        let no_retries = RetryBudget::new(0, 1_000, 10_000);
        assert_eq!(
            no_retries.backoff_sum_ms(),
            0,
            "a ladder with no retry sleeps nothing"
        );
    }

    #[test]
    fn the_ceiling_covers_every_attempt_plus_every_wait() {
        // The production shape from #3266: 4 attempts x 30 s + 1 + 2 + 4 s.
        assert_eq!(
            RetryBudget::default().ladder_ceiling(Duration::from_secs(30)),
            Duration::from_secs(127),
            "the ladder ceiling is what the engine's no-progress bound must cover"
        );
        // The same ladder at the fixture's 1/3 scale.
        assert_eq!(
            RetryBudget::default().ladder_ceiling(Duration::from_secs(10)),
            Duration::from_secs(47)
        );
    }
}
